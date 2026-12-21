//! The practical records: every practical and exam, and each seat's check-in and collection,
//! in a SQLite database (`%ProgramData%\LabManager\practicals.db`, administrators only).
//!
//! The Lab Manager service writes it while a practical runs, so the list of past practicals
//! and exams stays complete, and a practical whose `practical-status.json` was lost (a crash,
//! a restart at the wrong moment) picks up its seats again. The window only reads it, except
//! when a backup is restored (`merge_from`). No password is needed and the lab PCs cannot
//! reach it. Student names are kept only as typed at that check-in, with that practical.
//! A practical that runs over several classes (Resume) keeps one row per student in `students`:
//! the classes they checked in, when they last submitted, and where their last collected file
//! is, so the next class can carry on from it.

use crate::client_link::{ActivityKind, CheckIn, FileState, Restore};
use crate::config::app_data_dir;
use crate::practical::{PracticalDef, PracticalStatus, Seat};
use chrono::NaiveDateTime;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The schema version (`PRAGMA user_version`).
const SCHEMA: i32 = 2;
/// How long a reader or writer waits for the other side's lock.
const BUSY: Duration = Duration::from_secs(5);
const TIME: &str = "%Y-%m-%d %H:%M:%S";

const CREATE: &str = "
CREATE TABLE IF NOT EXISTS practicals (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL,
    title         TEXT NOT NULL,
    session       TEXT NOT NULL,
    extension     TEXT NOT NULL,
    start_file    TEXT NOT NULL,
    ends_at       TEXT NOT NULL,
    started       TEXT,
    ended_at      TEXT,
    closed_at     TEXT,
    folder        TEXT NOT NULL,
    end_collected INTEGER NOT NULL,
    definition    TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS seats (
    practical_id  TEXT NOT NULL REFERENCES practicals(id) ON DELETE CASCADE,
    pc            TEXT NOT NULL,
    section       TEXT,
    roll          INTEGER,
    name          TEXT,
    file_state    TEXT NOT NULL,
    saved_at      TEXT NOT NULL,
    last_seen     TEXT,
    submitted_at  TEXT,
    collected_at  TEXT,
    files         INTEGER NOT NULL,
    open_at_end   INTEGER NOT NULL,
    problem       TEXT NOT NULL,
    PRIMARY KEY (practical_id, pc)
);
CREATE INDEX IF NOT EXISTS practicals_by_start ON practicals(kind, started);
CREATE TABLE IF NOT EXISTS students (
    practical_id  TEXT NOT NULL REFERENCES practicals(id) ON DELETE CASCADE,
    section       TEXT NOT NULL,
    roll          INTEGER NOT NULL,
    name          TEXT NOT NULL,
    pc            TEXT NOT NULL,
    classes       TEXT NOT NULL,
    submitted_at  TEXT,
    collected_at  TEXT,
    file          TEXT NOT NULL,
    PRIMARY KEY (practical_id, section, roll)
);
";

const PRACTICAL_COLUMNS: &str = "id, kind, title, session, extension, start_file, ends_at, \
     started, ended_at, closed_at, folder, end_collected, definition";
const SEAT_COLUMNS: &str = "practical_id, pc, section, roll, name, file_state, saved_at, \
     last_seen, submitted_at, collected_at, files, open_at_end, problem";
const STUDENT_COLUMNS: &str =
    "practical_id, section, roll, name, pc, classes, submitted_at, collected_at, file";

pub fn db_path() -> PathBuf {
    app_data_dir().join("practicals.db")
}

/// One practical or exam in the list of past ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastPractical {
    pub id: String,
    pub kind: ActivityKind,
    pub title: String,
    pub session: String,
    pub started: Option<NaiveDateTime>,
    pub closed_at: Option<NaiveDateTime>,
    /// Where the work was collected.
    pub folder: String,
    pub checked_in: u32,
    pub submitted: u32,
    pub collected: u32,
}

/// One student of a practical, over all its classes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudentRecord {
    pub section: String,
    pub roll: u8,
    /// As typed at the last check-in.
    pub name: String,
    /// The PC of the last check-in.
    pub pc: String,
    /// The classes checked in, "1,2,3" (1 = the first class).
    pub classes: String,
    pub submitted_at: Option<NaiveDateTime>,
    pub collected_at: Option<NaiveDateTime>,
    /// The last collected work file on the server, or empty.
    pub file: String,
}

/// One CSV field: quoted when it holds a comma, a quote or a line break.
fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The students of a practical as a CSV file for Excel: UTF-8 with a byte order mark (so
/// Excel reads names right), one row per student.
pub fn students_csv(records: &[StudentRecord]) -> String {
    let time = |t: &Option<NaiveDateTime>| {
        t.map(|t| t.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    };
    let mut out = String::from(
        "\u{feff}Section,Roll,Name,PC,Classes,Last submitted,Last collected,Collected file\r\n",
    );
    for r in records {
        // A Windows path, also when the tests run elsewhere.
        let file = r.file.rsplit(['\\', '/']).next().unwrap_or_default();
        let row = [
            csv_field(&r.section),
            r.roll.to_string(),
            csv_field(&r.name),
            csv_field(&r.pc),
            csv_field(&r.classes),
            time(&r.submitted_at),
            time(&r.collected_at),
            csv_field(file),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// The student's work file on the server after collection: `<folder>\<label> (<PC>)\<file>`,
/// the same place `Get-LabPracticalWork.ps1` copies it to.
pub fn collected_file(folder: &str, pc: &str, check_in: &CheckIn, def: &PracticalDef) -> String {
    let activity = def.activity(NaiveDateTime::default(), false, Restore::Unknown);
    format!(
        "{}\\{} ({pc})\\{}",
        folder.trim_end_matches('\\'),
        check_in.label(),
        crate::client_link::work_file_name(&activity, check_in)
    )
}

/// What the database knows of a practical's seats, to carry on after a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSeats {
    pub seats: BTreeMap<String, Seat>,
    pub folder: String,
    pub end_collected: bool,
}

pub struct History {
    conn: Connection,
}

fn sql_error(path: &Path) -> impl Fn(rusqlite::Error) -> String + '_ {
    move |e| format!("practical records ({}): {e}", path.display())
}

fn time_text(t: Option<NaiveDateTime>) -> Option<String> {
    t.map(|t| t.format(TIME).to_string())
}

fn parse_time(text: Option<String>) -> Option<NaiveDateTime> {
    text.and_then(|t| NaiveDateTime::parse_from_str(&t, TIME).ok())
}

fn kind_text(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Practical => "Practical",
        ActivityKind::Exam => "Exam",
    }
}

fn parse_kind(text: &str) -> ActivityKind {
    if text == "Exam" {
        ActivityKind::Exam
    } else {
        ActivityKind::Practical
    }
}

fn state_text(state: FileState) -> &'static str {
    match state {
        FileState::None => "None",
        FileState::Open => "Open",
        FileState::Saved => "Saved",
        FileState::Submitted => "Submitted",
    }
}

fn parse_state(text: &str) -> FileState {
    match text {
        "Open" => FileState::Open,
        "Saved" => FileState::Saved,
        "Submitted" => FileState::Submitted,
        _ => FileState::None,
    }
}

impl History {
    /// Opens (and creates, the first time) the database at `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let err = sql_error(path);
        let conn = Connection::open(path).map_err(&err)?;
        conn.busy_timeout(BUSY).map_err(&err)?;
        // WAL: the window can read while the service writes.
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(&err)?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(&err)?;
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(&err)?;
        if version > SCHEMA {
            return Err(format!(
                "{} was made by a newer Lab Manager. Update Lab Manager first.",
                path.display()
            ));
        }
        conn.execute_batch(CREATE).map_err(&err)?;
        conn.pragma_update(None, "user_version", SCHEMA)
            .map_err(&err)?;
        Ok(History { conn })
    }

    pub fn open_default() -> Result<Self, String> {
        Self::open(&db_path())
    }

    fn err(&self) -> impl Fn(rusqlite::Error) -> String {
        |e| format!("practical records: {e}")
    }

    /// Saves the practical and every seat as they are now.
    pub fn record(
        &mut self,
        def: &PracticalDef,
        status: &PracticalStatus,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        let err = self.err();
        let definition = serde_json::to_string(def).map_err(|e| e.to_string())?;
        let ended = def.is_over(now).then(|| now.format(TIME).to_string());
        let tx = self.conn.transaction().map_err(&err)?;
        tx.execute(
            &format!(
                "INSERT INTO practicals ({PRACTICAL_COLUMNS}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11, ?12) \
                 ON CONFLICT(id) DO UPDATE SET kind = ?2, title = ?3, session = ?4, \
                 extension = ?5, start_file = ?6, ends_at = ?7, started = ?8, \
                 ended_at = COALESCE(ended_at, ?9), closed_at = NULL, folder = ?10, \
                 end_collected = ?11, definition = ?12"
            ),
            params![
                def.id,
                kind_text(def.kind),
                def.title,
                def.session,
                def.extension,
                def.start_file,
                def.ends_at,
                time_text(def.started),
                ended,
                status.folder,
                status.end_collected,
                definition,
            ],
        )
        .map_err(&err)?;
        tx.execute("DELETE FROM seats WHERE practical_id = ?1", params![def.id])
            .map_err(&err)?;
        {
            let mut insert = tx
                .prepare(&format!(
                    "INSERT INTO seats ({SEAT_COLUMNS}) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
                ))
                .map_err(&err)?;
            for (pc, seat) in &status.seats {
                let c = seat.check_in.as_ref();
                insert
                    .execute(params![
                        def.id,
                        pc,
                        c.map(|c| c.section.clone()),
                        c.map(|c| c.roll),
                        c.map(|c| c.name.clone()),
                        state_text(seat.file_state),
                        seat.saved_at,
                        time_text(seat.last_seen),
                        time_text(seat.submitted_at),
                        time_text(seat.collected_at),
                        seat.files,
                        seat.open_at_end,
                        seat.problem,
                    ])
                    .map_err(&err)?;
            }
            let mut student = tx
                .prepare(&format!(
                    "INSERT INTO students ({STUDENT_COLUMNS}) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                     ON CONFLICT(practical_id, section, roll) DO UPDATE SET \
                     name = ?4, pc = ?5, \
                     classes = CASE WHEN instr(',' || classes || ',', ',' || ?6 || ',') > 0 \
                         THEN classes ELSE classes || ',' || ?6 END, \
                     submitted_at = COALESCE(?7, submitted_at), \
                     collected_at = COALESCE(?8, collected_at), \
                     file = CASE WHEN ?8 IS NOT NULL THEN ?9 ELSE file END"
                ))
                .map_err(&err)?;
            for (pc, seat) in &status.seats {
                let Some(c) = &seat.check_in else { continue };
                let collected = seat.collected_at.filter(|_| seat.problem.is_empty());
                let file = if collected.is_some() {
                    collected_file(&status.folder, pc, c, def)
                } else {
                    String::new()
                };
                student
                    .execute(params![
                        def.id,
                        c.section,
                        c.roll,
                        c.name,
                        pc,
                        (def.round + 1).to_string(),
                        time_text(seat.submitted_at),
                        time_text(collected),
                        file,
                    ])
                    .map_err(&err)?;
            }
        }
        tx.commit().map_err(&err)
    }

    /// The student's last collected work file for this practical, from any class.
    pub fn last_work(&self, id: &str, section: &str, roll: u8) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT file FROM students WHERE practical_id = ?1 AND section = ?2 \
                 AND roll = ?3 AND collected_at IS NOT NULL AND file <> ''",
                params![id, section, roll],
                |row| row.get(0),
            )
            .optional()
            .map_err(self.err())
    }

    /// Every student of a practical, by section and roll number.
    pub fn students(&self, id: &str) -> Result<Vec<StudentRecord>, String> {
        let err = self.err();
        let mut query = self
            .conn
            .prepare(
                "SELECT section, roll, name, pc, classes, submitted_at, collected_at, file \
                 FROM students WHERE practical_id = ?1 ORDER BY section, roll",
            )
            .map_err(&err)?;
        let rows = query
            .query_map(params![id], |row| {
                Ok(StudentRecord {
                    section: row.get(0)?,
                    roll: row.get(1)?,
                    name: row.get(2)?,
                    pc: row.get(3)?,
                    classes: row.get(4)?,
                    submitted_at: parse_time(row.get(5)?),
                    collected_at: parse_time(row.get(6)?),
                    file: row.get(7)?,
                })
            })
            .map_err(&err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(&err)
    }

    /// The practical as it was last started or resumed.
    pub fn definition(&self, id: &str) -> Result<Option<PracticalDef>, String> {
        let text: Option<String> = self
            .conn
            .query_row(
                "SELECT definition FROM practicals WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(self.err())?;
        text.map(|t| serde_json::from_str(&t).map_err(|e| format!("practical records ({id}): {e}")))
            .transpose()
    }

    /// Marks a practical as closed (it moves to the past list).
    pub fn close(&self, id: &str, now: NaiveDateTime) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE practicals SET closed_at = COALESCE(closed_at, ?2), \
                 ended_at = COALESCE(ended_at, ?2) WHERE id = ?1",
                params![id, now.format(TIME).to_string()],
            )
            .map(|_| ())
            .map_err(self.err())
    }

    /// Marks every practical that is still open as closed, except `keep` (the running one, or
    /// "" for none): a practical closed while the service was stopped is closed here too.
    pub fn close_others(&self, keep: &str, now: NaiveDateTime) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE practicals SET closed_at = ?2, ended_at = COALESCE(ended_at, ?2) \
                 WHERE closed_at IS NULL AND id <> ?1",
                params![keep, now.format(TIME).to_string()],
            )
            .map(|_| ())
            .map_err(self.err())
    }

    /// The seats saved for a practical that is still open, if any.
    pub fn open_seats(&self, id: &str) -> Result<Option<SavedSeats>, String> {
        let err = self.err();
        let found: Option<(String, bool)> = self
            .conn
            .query_row(
                "SELECT folder, end_collected FROM practicals \
                 WHERE id = ?1 AND closed_at IS NULL",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(&err)?;
        let Some((folder, end_collected)) = found else {
            return Ok(None);
        };
        let mut query = self
            .conn
            .prepare(
                "SELECT pc, section, roll, name, file_state, saved_at, last_seen, submitted_at, \
                 collected_at, files, open_at_end, problem FROM seats WHERE practical_id = ?1",
            )
            .map_err(&err)?;
        let rows = query
            .query_map(params![id], |row| {
                let section: Option<String> = row.get(1)?;
                let roll: Option<u8> = row.get(2)?;
                let name: Option<String> = row.get(3)?;
                let check_in = match (section, roll, name) {
                    (Some(section), Some(roll), Some(name)) => Some(CheckIn {
                        section,
                        roll,
                        name,
                        activity: id.to_string(),
                    }),
                    _ => None,
                };
                let seat = Seat {
                    check_in,
                    file_state: parse_state(&row.get::<_, String>(4)?),
                    saved_at: row.get(5)?,
                    last_seen: parse_time(row.get(6)?),
                    submitted_at: parse_time(row.get(7)?),
                    collected_at: parse_time(row.get(8)?),
                    files: row.get(9)?,
                    open_at_end: row.get(10)?,
                    problem: row.get(11)?,
                    restore: Restore::Unknown,
                };
                Ok((row.get::<_, String>(0)?, seat))
            })
            .map_err(&err)?;
        let seats = rows.collect::<Result<BTreeMap<_, _>, _>>().map_err(&err)?;
        Ok(Some(SavedSeats {
            seats,
            folder,
            end_collected,
        }))
    }

    /// Closed practicals (or exams), newest first.
    /// The closed practicals and exams, newest first; `kind` keeps only one of the two.
    pub fn past(
        &self,
        kind: Option<ActivityKind>,
        limit: usize,
    ) -> Result<Vec<PastPractical>, String> {
        let err = self.err();
        let mut query = self
            .conn
            .prepare(
                "SELECT p.id, p.kind, p.title, p.session, p.started, p.closed_at, p.folder, \
                 COUNT(s.name), COUNT(s.submitted_at), COUNT(s.collected_at) \
                 FROM practicals p LEFT JOIN seats s ON s.practical_id = p.id \
                 WHERE (?1 IS NULL OR p.kind = ?1) AND p.closed_at IS NOT NULL \
                 GROUP BY p.id ORDER BY p.started DESC, p.id DESC LIMIT ?2",
            )
            .map_err(&err)?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = query
            .query_map(params![kind.map(kind_text), limit], |row| {
                Ok(PastPractical {
                    id: row.get(0)?,
                    kind: parse_kind(&row.get::<_, String>(1)?),
                    title: row.get(2)?,
                    session: row.get(3)?,
                    started: parse_time(row.get(4)?),
                    closed_at: parse_time(row.get(5)?),
                    folder: row.get(6)?,
                    checked_in: row.get(7)?,
                    submitted: row.get(8)?,
                    collected: row.get(9)?,
                })
            })
            .map_err(&err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(&err)
    }

    /// Writes a consistent copy of the database to `path` (for a backup).
    pub fn snapshot_to(&self, path: &Path) -> Result<(), String> {
        if path.exists() {
            std::fs::remove_file(path)
                .map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
        }
        self.conn
            .execute("VACUUM INTO ?1", params![path.to_string_lossy()])
            .map(|_| ())
            .map_err(self.err())
    }

    /// Adds the practicals of another records file (a restored backup) that this one does not
    /// have yet. Returns how many were added.
    pub fn merge_from(&mut self, path: &Path) -> Result<usize, String> {
        let err = self.err();
        if !path.is_file() {
            return Ok(0);
        }
        // Check the other file first, and bring an older layout up to date there.
        drop(Self::open(path)?);
        self.conn
            .execute(
                "ATTACH DATABASE ?1 AS restored",
                params![path.to_string_lossy()],
            )
            .map_err(&err)?;
        let merged = (|| -> Result<usize, rusqlite::Error> {
            let tx = self.conn.transaction()?;
            let added = tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.practicals ({PRACTICAL_COLUMNS}) \
                     SELECT {PRACTICAL_COLUMNS} FROM restored.practicals"
                ),
                [],
            )?;
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.seats ({SEAT_COLUMNS}) \
                     SELECT {SEAT_COLUMNS} FROM restored.seats"
                ),
                [],
            )?;
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.students ({STUDENT_COLUMNS}) \
                     SELECT {STUDENT_COLUMNS} FROM restored.students"
                ),
                [],
            )?;
            tx.commit()?;
            Ok(added)
        })();
        let detached = self.conn.execute("DETACH DATABASE restored", []);
        let added = merged.map_err(&err)?;
        detached.map_err(&err)?;
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 16)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("labmanager-history-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn def(id: &str, kind: ActivityKind, started: NaiveDateTime) -> PracticalDef {
        PracticalDef {
            id: id.into(),
            kind,
            title: format!("Title {id}"),
            extension: "ods".into(),
            ends_at: "11:30".into(),
            started: Some(started),
            ..PracticalDef::default()
        }
    }

    fn status(id: &str) -> PracticalStatus {
        let mut status = PracticalStatus {
            id: id.into(),
            folder: format!(r"D:\LabWork\Practicals\{id}"),
            ..PracticalStatus::default()
        };
        status.seats.insert(
            "LAB-01".into(),
            Seat {
                check_in: Some(CheckIn {
                    section: "9 A".into(),
                    roll: 23,
                    name: "ASHA VERMA".into(),
                    activity: id.into(),
                }),
                file_state: FileState::Submitted,
                saved_at: "10:48".into(),
                last_seen: Some(at(10, 49)),
                submitted_at: Some(at(10, 49)),
                collected_at: Some(at(10, 50)),
                files: 1,
                open_at_end: false,
                problem: String::new(),
                restore: Restore::Unknown,
            },
        );
        status.seats.insert(
            "LAB-02".into(),
            Seat {
                last_seen: Some(at(10, 49)),
                problem: "off".into(),
                ..Seat::default()
            },
        );
        status
    }

    #[test]
    fn records_seats_and_brings_them_back() {
        let dir = temp("record");
        let mut history = History::open(&dir.join("p.db")).unwrap();
        let d = def("p1", ActivityKind::Practical, at(10, 40));
        let mut s = status("p1");
        history.record(&d, &s, at(10, 50)).unwrap();
        let saved = history.open_seats("p1").unwrap().unwrap();
        assert_eq!(saved.seats, s.seats);
        assert_eq!(saved.folder, s.folder);
        assert!(!saved.end_collected);
        // A later save replaces the seats.
        s.seats.remove("LAB-02");
        s.end_collected = true;
        history.record(&d, &s, at(11, 31)).unwrap();
        let saved = history.open_seats("p1").unwrap().unwrap();
        assert_eq!(saved.seats.len(), 1);
        assert!(saved.end_collected);
        assert!(history
            .past(Some(ActivityKind::Practical), 10)
            .unwrap()
            .is_empty());
        history.close_others("p1", at(11, 35)).unwrap();
        assert!(history.open_seats("p1").unwrap().is_some());
        history.close_others("", at(11, 40)).unwrap();
        assert!(history.open_seats("p1").unwrap().is_none());
        assert_eq!(
            history.past(Some(ActivityKind::Practical), 10).unwrap()[0].closed_at,
            Some(at(11, 40))
        );
        assert!(history.open_seats("missing").unwrap().is_none());
        // Windows cannot delete a database file that is still open.
        drop(history);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn students_are_kept_over_the_classes_of_a_practical() {
        let dir = temp("students");
        let mut history = History::open(&dir.join("p.db")).unwrap();
        let first = def("p", ActivityKind::Practical, at(10, 0));
        // Class 1: Asha at LAB-01 submits and is collected; LAB-02 nobody.
        history.record(&first, &status("p"), at(10, 50)).unwrap();
        history.close("p", at(11, 0)).unwrap();
        let file = history.last_work("p", "9 A", 23).unwrap().unwrap();
        assert_eq!(
            file,
            r"D:\LabWork\Practicals\p\9 A-23 ASHA VERMA (LAB-01)\Title p_9 A_23_ASHA VERMA.ods"
        );
        assert_eq!(history.last_work("p", "9 A", 24).unwrap(), None);
        assert_eq!(history.definition("p").unwrap().unwrap(), first);
        // Class 2: Asha sits at LAB-05 and has not been collected yet.
        let second = first.resumed(at(10, 0) + chrono::Duration::days(1));
        let mut next = PracticalStatus {
            id: "p".into(),
            round: 1,
            folder: r"D:\LabWork\Practicals\p".into(),
            ..PracticalStatus::default()
        };
        next.seats.insert(
            "LAB-05".into(),
            Seat {
                check_in: Some(CheckIn {
                    section: "9 A".into(),
                    roll: 23,
                    name: "ASHA VERMA".into(),
                    activity: "p".into(),
                }),
                ..Seat::default()
            },
        );
        history.record(&second, &next, at(10, 5)).unwrap();
        assert!(history.open_seats("p").unwrap().is_some(), "open again");
        let students = history.students("p").unwrap();
        assert_eq!(students.len(), 1);
        let asha = &students[0];
        assert_eq!((asha.pc.as_str(), asha.classes.as_str()), ("LAB-05", "1,2"));
        assert_eq!(
            asha.submitted_at,
            Some(at(10, 49)),
            "the last Submit is kept"
        );
        assert_eq!(asha.file, file, "the last collected file is kept");
        // Recording the same class again does not repeat it.
        history.record(&second, &next, at(10, 6)).unwrap();
        assert_eq!(history.students("p").unwrap()[0].classes, "1,2");
        let csv = students_csv(&history.students("p").unwrap());
        assert!(csv.starts_with("\u{feff}Section,Roll,Name,PC,Classes,"));
        assert!(
            csv.contains("9 A,23,ASHA VERMA,LAB-05,\"1,2\",2026-12-16 10:49,2026-12-16 10:50,Title p_9 A_23_ASHA VERMA.ods\r\n"),
            "{csv}"
        );
        drop(history);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn past_list_is_newest_first_per_kind_or_both() {
        let dir = temp("past");
        let mut history = History::open(&dir.join("p.db")).unwrap();
        for (id, kind, started) in [
            ("a", ActivityKind::Practical, at(9, 0)),
            ("b", ActivityKind::Practical, at(10, 0)),
            ("e", ActivityKind::Exam, at(11, 0)),
        ] {
            history
                .record(&def(id, kind, started), &status(id), started)
                .unwrap();
            history.close(id, started).unwrap();
        }
        let past = history.past(Some(ActivityKind::Practical), 10).unwrap();
        assert_eq!(
            past.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(
            (past[0].checked_in, past[0].submitted, past[0].collected),
            (1, 1, 1)
        );
        assert_eq!(past[0].started, Some(at(10, 0)));
        assert_eq!(
            history
                .past(Some(ActivityKind::Practical), 1)
                .unwrap()
                .len(),
            1
        );
        let exams = history.past(Some(ActivityKind::Exam), 10).unwrap();
        assert_eq!(exams.len(), 1);
        assert_eq!(exams[0].kind, ActivityKind::Exam);
        // Both kinds together, as the Practical & exam page lists them.
        let all = history.past(None, 10).unwrap();
        assert_eq!(
            all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["e", "b", "a"]
        );
        drop(history);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_backup_copy_merges_without_duplicates() {
        let dir = temp("merge");
        let mut old = History::open(&dir.join("old.db")).unwrap();
        old.record(
            &def("a", ActivityKind::Practical, at(9, 0)),
            &status("a"),
            at(9, 30),
        )
        .unwrap();
        old.close("a", at(9, 40)).unwrap();
        let copy = dir.join("copy.db");
        old.snapshot_to(&copy).unwrap();
        old.snapshot_to(&copy).unwrap();

        let mut new = History::open(&dir.join("new.db")).unwrap();
        new.record(
            &def("b", ActivityKind::Practical, at(10, 0)),
            &status("b"),
            at(10, 30),
        )
        .unwrap();
        new.close("b", at(10, 40)).unwrap();
        assert_eq!(new.merge_from(&copy).unwrap(), 1);
        assert_eq!(new.merge_from(&copy).unwrap(), 0);
        assert_eq!(
            new.past(Some(ActivityKind::Practical), 10).unwrap().len(),
            2
        );
        assert!(new
            .merge_from(&dir.join("missing.db"))
            .is_ok_and(|n| n == 0));
        assert!(!dir.join("missing.db").exists());
        std::fs::write(dir.join("bad.db"), b"not sqlite").unwrap();
        assert!(new.merge_from(&dir.join("bad.db")).is_err());
        drop((old, new));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

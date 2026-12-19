//! The daily practical: what the teacher started (`practical.json`, written by the window)
//! and how each seat is doing (`practical-status.json`, written by the service). Each file
//! has one writer, so the window and the service never overwrite each other.

use crate::client_link::{self, Activity, ActivityKind, CheckIn, FileState, Restore};
use crate::config::{self, app_data_dir, LabConfig};
use chrono::{NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Past practicals whose folders Lab Client may still find on a PC and delete.
pub const KEEP_PAST: usize = 20;

/// A practical as the teacher started it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct PracticalDef {
    /// `2026-12-15_1040_Spreadsheet-3`: [`client_link::is_activity_id`].
    pub id: String,
    /// A daily practical or an exam; only one runs at a time.
    pub kind: ActivityKind,
    /// Exams only: the academic session, e.g. `2026-27` (the folder in `<drive>\Exams`).
    pub session: String,
    /// Exams only: PC name -> "9 A-23" (section and roll number expected at that seat).
    pub seat_plan: BTreeMap<String, String>,
    pub title: String,
    /// The starting file in `<SoftwareRoot>\Practicals\<id>\`, or empty for a blank file.
    pub start_file: String,
    pub extension: String,
    /// The PCs taking part; empty means all lab PCs.
    pub computers: Vec<String>,
    /// `HH:MM` on the server's clock, or empty.
    pub ends_at: String,
    pub started: Option<NaiveDateTime>,
    /// The teacher pressed End practical.
    pub ended: bool,
    /// Raised by "Collect again": the service fetches every seat whose work is not in yet.
    pub collect_again: u32,
    /// Which class of this practical is running: 0 for the first, one more for each Resume.
    pub round: u32,
    /// When the current class began (Resume); `None` for the first class (see `started`).
    pub resumed: Option<NaiveDateTime>,
    /// A website practical: the address Lab Client opens in Edge's kiosk mode. No check-in,
    /// no file and nothing to collect. Empty for a file practical.
    pub url: String,
    /// Locked mode (full screen): PCs taking part sign in as the exam account, whose whole
    /// screen is Lab Client, until the practical is closed and the PCs restart.
    pub locked: bool,
}

impl PracticalDef {
    /// True when it was ended by hand or its end time has passed.
    pub fn is_over(&self, now: NaiveDateTime) -> bool {
        if self.ended {
            return true;
        }
        let (Some(started), Ok(end)) = (
            self.resumed.or(self.started),
            NaiveTime::parse_from_str(self.ends_at.trim(), "%H:%M"),
        ) else {
            return false;
        };
        // An end time earlier than the start means the next day.
        let mut end_at = started.date().and_time(end);
        if end_at <= started {
            end_at += chrono::Duration::days(1);
        }
        now >= end_at
    }

    pub fn takes_part(&self, pc: &str) -> bool {
        self.computers.is_empty() || self.computers.iter().any(|c| c.eq_ignore_ascii_case(pc))
    }

    /// The same practical as its next class: running again from `now`, no end time, and the
    /// work collected into the same folder.
    pub fn resumed(&self, now: NaiveDateTime) -> Self {
        PracticalDef {
            round: self.round + 1,
            resumed: Some(now),
            ended: false,
            ends_at: String::new(),
            ..self.clone()
        }
    }

    /// When the current class began.
    pub fn class_started(&self) -> Option<NaiveDateTime> {
        self.resumed.or(self.started)
    }

    pub fn activity(&self, now: NaiveDateTime, collected: bool, restore: Restore) -> Activity {
        Activity {
            id: self.id.clone(),
            kind: self.kind,
            title: self.title.clone(),
            start_file: self.start_file.clone(),
            extension: self.extension.clone(),
            ends_at: self.ends_at.clone(),
            ended: self.is_over(now),
            collected,
            round: self.round,
            restore,
            url: self.url.clone(),
            locked: self.locked,
        }
    }

    pub fn is_website(&self) -> bool {
        !self.url.is_empty()
    }

    pub fn is_exam(&self) -> bool {
        self.kind == ActivityKind::Exam
    }

    /// The seat plan's entry for `pc` when the check-in there does not match it.
    pub fn plan_mismatch(&self, pc: &str, check_in: Option<&CheckIn>) -> Option<String> {
        let planned = self.seat_plan.get(pc)?;
        let actual = check_in.map(|c| format!("{}-{}", c.section, c.roll));
        match actual {
            Some(a) if a.eq_ignore_ascii_case(planned) => None,
            _ => Some(planned.clone()),
        }
    }

    /// Why it cannot start, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        if self.title.trim().is_empty() {
            return Some(if self.is_exam() {
                "Give the exam a name."
            } else {
                "Give the practical a name."
            });
        }
        if self.is_exam() && !is_session(&self.session) {
            return Some("Write the session like 2026-27.");
        }
        if self.is_website() {
            if !client_link::is_web_address(self.url.trim()) {
                return Some("Write the website's address like https://www.example.org/test.");
            }
        } else if !client_link::is_extension(&self.extension) {
            return Some("Choose the kind of file.");
        }
        if !self.ends_at.trim().is_empty() && !crate::validate::is_clock_time(self.ends_at.trim()) {
            return Some("Write the end time like 11:30, or leave it empty.");
        }
        None
    }

    pub fn load() -> Result<Option<Self>, String> {
        let path = def_path();
        if path.exists() {
            config::load_json(&path).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&def_path(), self)
    }
}

/// An academic session such as `2026-27`: digits and one hyphen, used as a folder name.
pub fn is_session(text: &str) -> bool {
    let text = text.trim();
    let mut parts = text.split('-');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    a.len() == 4
        && (2..=4).contains(&b.len())
        && a.chars().chain(b.chars()).all(|c| c.is_ascii_digit())
}

/// Reads a seat plan: one seat per line, `LAB-07 = 9 A-23` or `LAB-07,9 A,23` (from a CSV).
/// Returns the plan, or the first line that could not be read.
pub fn parse_seat_plan(
    text: &str,
    pcs: &[String],
    sections: &[String],
    class_sizes: &BTreeMap<String, u8>,
) -> Result<BTreeMap<String, String>, String> {
    let mut plan = BTreeMap::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || {
            format!(
                "Seat plan line {}: \"{line}\" (write LAB-07 = 9 A-23)",
                n + 1
            )
        };
        let (pc, section, roll) = if let Some((pc, who)) = line.split_once('=') {
            let (section, roll) = who.trim().rsplit_once('-').ok_or_else(bad)?;
            (pc.trim(), section.trim(), roll.trim())
        } else {
            let fields: Vec<&str> = line.split([',', ';', '\t']).map(str::trim).collect();
            match fields.as_slice() {
                [pc, section, roll, ..] => (*pc, *section, *roll),
                _ => return Err(bad()),
            }
        };
        let pc = pcs
            .iter()
            .find(|p| p.eq_ignore_ascii_case(pc))
            .ok_or_else(|| format!("Seat plan line {}: {pc} is not a lab PC", n + 1))?;
        let section = sections
            .iter()
            .find(|s| s.eq_ignore_ascii_case(section))
            .ok_or_else(|| {
                format!(
                    "Seat plan line {}: class {section} is not in Settings, Students",
                    n + 1
                )
            })?;
        let roll: u8 = roll.parse().map_err(|_| bad())?;
        let students = client_link::roll_count(class_sizes, section);
        if !(1..=students).contains(&roll) {
            return Err(format!(
                "Seat plan line {}: {section} has roll numbers 1 to {students} (Settings, Students)",
                n + 1
            ));
        }
        if plan
            .insert(pc.clone(), format!("{section}-{roll}"))
            .is_some()
        {
            return Err(format!("Seat plan line {}: {pc} is planned twice", n + 1));
        }
    }
    Ok(plan)
}

/// `2026-12-15_1040_Spreadsheet-3`
pub fn new_id(title: &str, now: NaiveDateTime) -> String {
    let tidy: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let tidy: String = tidy.chars().take(40).collect();
    let stamp = now.format("%Y-%m-%d_%H%M%S");
    if tidy.is_empty() {
        stamp.to_string()
    } else {
        format!("{stamp}_{tidy}")
    }
}

/// One seat as the service sees it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Seat {
    pub check_in: Option<CheckIn>,
    pub file_state: FileState,
    pub saved_at: String,
    pub last_seen: Option<NaiveDateTime>,
    pub submitted_at: Option<NaiveDateTime>,
    pub collected_at: Option<NaiveDateTime>,
    /// Files collected the last time.
    pub files: u32,
    /// The file was still open when it was collected at the end.
    pub open_at_end: bool,
    /// Why the last collection failed.
    pub problem: String,
    /// In a later class: copying the student's earlier work back to this PC.
    pub restore: Restore,
    /// Signed in as the exam account ([`crate::client_link::Report::exam_account`]).
    pub exam_account: bool,
}

/// How the practical is going (written by the service).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct PracticalStatus {
    pub id: String,
    pub seats: BTreeMap<String, Seat>,
    /// Where the work is collected: `<drive>\LabWork\Practicals\<date> <title>`.
    pub folder: String,
    /// Collection after the end was started for every seat.
    pub end_collected: bool,
    /// The class of the practical these seats belong to ([`PracticalDef::round`]).
    pub round: u32,
    /// Earlier practicals, newest first.
    pub past: Vec<String>,
    pub updated: Option<NaiveDateTime>,
}

impl PracticalStatus {
    pub fn load() -> Result<Self, String> {
        let path = status_path();
        if path.exists() {
            config::load_json(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&status_path(), self)
    }

    /// Starts on a new practical, or a new class of the same one: the current one joins the
    /// past ones when it is another practical. A practical that is resumed leaves the past list,
    /// so Lab Client does not delete its folders.
    pub fn switch_to(&mut self, id: &str, round: u32, folder: String) {
        if !self.id.is_empty() && self.id != id {
            self.past.retain(|p| p != &self.id);
            self.past.insert(0, std::mem::take(&mut self.id));
            self.past.truncate(KEEP_PAST);
        }
        self.past.retain(|p| p != id);
        self.id = id.to_string();
        self.round = round;
        self.seats.clear();
        self.folder = folder;
        self.end_collected = false;
    }

    /// Same as [`switch_to`] without a new practical (it was closed).
    pub fn close(&mut self) {
        if !self.id.is_empty() {
            self.past.retain(|p| p != &self.id);
            self.past.insert(0, std::mem::take(&mut self.id));
            self.past.truncate(KEEP_PAST);
        }
        self.seats.clear();
        self.folder.clear();
        self.round = 0;
        self.end_collected = false;
    }
}

pub fn def_path() -> PathBuf {
    app_data_dir().join("practical.json")
}

pub fn status_path() -> PathBuf {
    app_data_dir().join("practical-status.json")
}

/// `<SoftwareRoot>\Practicals`: starting files, readable by the PCs.
pub fn share_dir(cfg: &LabConfig) -> PathBuf {
    Path::new(&cfg.software_root).join("Practicals")
}

/// The drive of `SoftwareRoot` ("D:"): the collected work and the exams live there.
fn data_drive(cfg: &LabConfig) -> String {
    // The drive from the path itself (Windows), else its first two characters, else D:.
    let prefix = Path::new(&cfg.software_root)
        .components()
        .next()
        .and_then(|c| match c {
            std::path::Component::Prefix(p) => Some(p.as_os_str().to_string_lossy().into_owned()),
            _ => None,
        });
    prefix
        .or_else(|| {
            let start: String = cfg.software_root.chars().take(2).collect();
            (start.len() == 2 && start.ends_with(':')).then_some(start)
        })
        .unwrap_or_else(|| "D:".to_string())
}

/// `<drive of SoftwareRoot>\LabWork\Practicals`: the collected work, administrators only.
pub fn work_root(cfg: &LabConfig) -> PathBuf {
    PathBuf::from(format!(r"{}\LabWork\Practicals", data_drive(cfg)))
}

/// `<drive of SoftwareRoot>\Exams`: the collected exams, administrators only, not shared.
pub fn exam_root(cfg: &LabConfig) -> PathBuf {
    PathBuf::from(format!(r"{}\Exams", data_drive(cfg)))
}

/// A title as a folder name: letters, digits, spaces and hyphens.
fn folder_title(title: &str) -> String {
    title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where the work is collected: `<drive>\LabWork\Practicals\2026-12-15 Spreadsheet 3` for a
/// practical, `<drive>\Exams\2026-27\Practical Exam` for an exam.
pub fn work_folder(cfg: &LabConfig, def: &PracticalDef) -> PathBuf {
    let title = folder_title(&def.title);
    if def.is_exam() {
        let name = if title.is_empty() {
            def.id.clone()
        } else {
            title
        };
        return exam_root(cfg).join(def.session.trim()).join(name);
    }
    let date = def
        .started
        .map(|s| s.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    work_root(cfg).join(format!("{date} {title}").trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    #[test]
    fn ends_by_hand_or_at_its_time() {
        let mut def = PracticalDef {
            id: "x".into(),
            title: "Spreadsheet 3".into(),
            extension: "ods".into(),
            ends_at: "11:30".into(),
            started: Some(at(10, 40)),
            ..PracticalDef::default()
        };
        assert!(!def.is_over(at(11, 29)));
        assert!(def.is_over(at(11, 30)));
        def.ends_at = "00:30".into();
        assert!(!def.is_over(at(23, 0)));
        def.ends_at.clear();
        assert!(!def.is_over(at(23, 0)));
        def.ended = true;
        assert!(def.is_over(at(10, 41)));
        assert!(def.problem().is_none());
        def.extension = "exe".into();
        assert!(def.problem().is_some());
    }

    #[test]
    fn ids_and_folders() {
        assert_eq!(
            new_id("Spreadsheet: 3!", at(10, 40)),
            "2026-12-15_104000_Spreadsheet-3"
        );
        assert!(client_link::is_activity_id(&new_id("Спред ä", at(10, 40))));
        let cfg = LabConfig {
            software_root: r"D:\Software".into(),
            ..LabConfig::default()
        };
        let def = PracticalDef {
            title: "Spreadsheet: 3".into(),
            started: Some(at(10, 40)),
            ..PracticalDef::default()
        };
        let folder = work_folder(&cfg, &def);
        assert!(folder.ends_with("2026-12-15 Spreadsheet 3"));
        assert!(folder
            .to_string_lossy()
            .starts_with(r"D:\LabWork\Practicals"));
    }

    #[test]
    fn exams_sessions_and_seat_plans() {
        assert!(is_session("2026-27"));
        assert!(is_session(" 2026-2027 "));
        assert!(!is_session("2026"));
        assert!(!is_session("26-27"));
        assert!(!is_session("2026-27-28"));
        assert!(!is_session("2026-2x"));
        let cfg = LabConfig {
            software_root: r"D:\Software".into(),
            ..LabConfig::default()
        };
        let mut def = PracticalDef {
            kind: ActivityKind::Exam,
            title: "Practical Exam".into(),
            session: "2026-27".into(),
            extension: "ods".into(),
            ..PracticalDef::default()
        };
        assert!(def.problem().is_none());
        assert!(work_folder(&cfg, &def)
            .to_string_lossy()
            .starts_with(r"D:\Exams"));
        assert!(work_folder(&cfg, &def).ends_with("Practical Exam"));
        def.session = "next year".into();
        assert!(def.problem().is_some());

        let pcs = vec!["LAB-01".to_string(), "LAB-02".to_string()];
        let sections = vec!["9 A".to_string(), "10 B".to_string()];
        let plan = parse_seat_plan(
            "# seat plan\nlab-01 = 9 a-23\nLAB-02,10 B,4\n",
            &pcs,
            &sections,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(plan["LAB-01"], "9 A-23");
        assert_eq!(plan["LAB-02"], "10 B-4");
        assert!(parse_seat_plan("LAB-09 = 9 A-1", &pcs, &sections, &BTreeMap::new()).is_err());
        assert!(parse_seat_plan("LAB-01 = 8 C-1", &pcs, &sections, &BTreeMap::new()).is_err());
        assert!(parse_seat_plan("LAB-01 = 9 A-99", &pcs, &sections, &BTreeMap::new()).is_err());
        assert!(parse_seat_plan(
            "LAB-01 = 9 A-1\nLAB-01 = 9 A-2",
            &pcs,
            &sections,
            &BTreeMap::new()
        )
        .is_err());
        let sizes = BTreeMap::from([("9 A".to_string(), 30u8)]);
        assert!(parse_seat_plan("LAB-01 = 9 A-30", &pcs, &sections, &sizes).is_ok());
        assert!(parse_seat_plan("LAB-01 = 9 A-31", &pcs, &sections, &sizes)
            .unwrap_err()
            .contains("1 to 30"));
        def.seat_plan = plan;
        let asha = CheckIn {
            section: "9 A".into(),
            roll: 23,
            name: "ASHA VERMA".into(),
            activity: "x".into(),
        };
        assert_eq!(def.plan_mismatch("LAB-01", Some(&asha)), None);
        assert_eq!(
            def.plan_mismatch("LAB-02", Some(&asha)),
            Some("10 B-4".into())
        );
        assert_eq!(def.plan_mismatch("LAB-02", None), Some("10 B-4".into()));
        assert_eq!(def.plan_mismatch("LAB-03", Some(&asha)), None);
    }

    #[test]
    fn taking_part_and_past_practicals() {
        let def = PracticalDef {
            computers: vec!["LAB-01".into()],
            ..PracticalDef::default()
        };
        assert!(def.takes_part("lab-01"));
        assert!(!def.takes_part("LAB-02"));
        let mut status = PracticalStatus::default();
        status.switch_to("a", 0, "f".into());
        status.seats.insert("LAB-01".into(), Seat::default());
        status.switch_to("b", 0, "g".into());
        assert_eq!(status.past, vec!["a".to_string()]);
        assert!(status.seats.is_empty());
        status.close();
        assert_eq!(status.past, vec!["b".to_string(), "a".to_string()]);
        assert!(status.id.is_empty());
        // Resuming "a" takes it off the past list, so the PCs keep its folder.
        status.switch_to("a", 1, "f".into());
        assert_eq!(status.past, vec!["b".to_string()]);
        assert_eq!((status.id.as_str(), status.round), ("a", 1));
    }

    #[test]
    fn a_resumed_practical_is_a_new_class_in_the_same_folder() {
        let def = PracticalDef {
            id: "x".into(),
            title: "Spreadsheet 3".into(),
            extension: "ods".into(),
            ends_at: "11:30".into(),
            started: Some(at(10, 40)),
            ended: true,
            ..PracticalDef::default()
        };
        let next_day = at(10, 0) + chrono::Duration::days(1);
        let mut resumed = def.resumed(next_day);
        assert_eq!((resumed.round, resumed.resumed), (1, Some(next_day)));
        assert!(!resumed.is_over(next_day + chrono::Duration::hours(5)));
        // A new end time counts from the class it belongs to, not the first day.
        resumed.ends_at = "10:45".into();
        assert!(!resumed.is_over(next_day + chrono::Duration::minutes(44)));
        assert!(resumed.is_over(next_day + chrono::Duration::minutes(45)));
        let cfg = LabConfig::default();
        assert_eq!(work_folder(&cfg, &def), work_folder(&cfg, &resumed));
        assert_eq!(resumed.class_started(), Some(next_day));
    }
}

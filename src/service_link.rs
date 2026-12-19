//! The service's side of Lab Client: it listens on port 8471, keeps each seat's check-in and
//! file state for the running practical, and collects the work over WinRM when a student
//! submits and when the practical ends. In a later class of a practical (Resume) it copies each
//! student's last collected file back to the PC they check in at.

use crate::client_link::{
    self, FileState, ModeReply, Reply, Report, Restore, MAX_BODY, MODE_PATH, PORT, REPORT_PATH,
};
use crate::config::LabConfig;
use crate::history::History;
use crate::practical::{self, PracticalDef, PracticalStatus};
use crate::runner::ps_quote;
use crate::service::{self, note};
use chrono::{Local, NaiveDateTime};
use std::collections::BTreeMap;
use std::io::Read;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// How often the worker looks at the practical.
const WORK_EVERY: Duration = Duration::from_secs(2);
/// How often the lab settings are read again.
const CONFIG_EVERY: Duration = Duration::from_secs(60);
/// A PC that missed the collection at the end is tried again this long after its last try.
const RETRY_MINUTES: i64 = 2;
/// During an exam every checked-in seat is copied to the server this often (safety copies).
const SAFETY_MINUTES: i64 = 10;
/// How long after the end the final collection waits for the PCs: Lab Client saves, closes
/// and submits each open file first (up to about 40 s, plus a report). Not waited for once
/// every checked-in student has submitted.
const END_GRACE_SECONDS: i64 = 90;
/// The prefix of the collection script's result lines.
const COLLECT_PREFIX: &str = "LABCOLLECT:";
/// The prefix of the copy-back script's result lines.
const RETURN_PREFIX: &str = "LABRETURN:";
/// The prefix of the key lock script's result lines (`Set-LabKeyLock.ps1`).
const KEYS_PREFIX: &str = "LABKEYS:";
/// A PC that reported this recently is on: its keys are set over WinRM. PCs that are off get
/// them from the startup script, which asks [`MODE_PATH`].
const KEYS_SEEN_SECONDS: i64 = 30;
/// How long to wait before trying a PC's keys again after a failure.
const KEYS_RETRY_SECONDS: i64 = 60;

/// One collection result (`Get-LabPracticalWork.ps1`).
#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
struct Collected {
    pc: String,
    ok: bool,
    files: u32,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    error: String,
}

/// One copy-back result (`Send-LabPracticalWork.ps1`).
#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
struct Returned {
    pc: String,
    ok: bool,
    #[serde(default)]
    error: String,
}

/// One result of `Set-LabKeyLock.ps1`.
#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
struct KeysResult {
    pc: String,
    ok: bool,
    /// The keys are blocked now.
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    error: String,
}

/// A student's earlier work to copy to the PC they checked in at.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ReturnJob {
    /// The collected file on the server.
    source: String,
    /// The file name Lab Client expects for today's check-in.
    name: String,
}

/// Everything the listener and the worker share.
pub struct Hub {
    cfg: LabConfig,
    /// PC address -> PC name.
    addresses: BTreeMap<IpAddr, String>,
    def: Option<PracticalDef>,
    def_stamp: Option<SystemTime>,
    /// The `CollectAgain` counter of the definition last handled.
    collect_again: u32,
    status: PracticalStatus,
    dirty: bool,
    /// PCs whose work should be fetched, and whether that is the final collection.
    pending: BTreeMap<String, bool>,
    /// When each PC was last tried.
    tried: BTreeMap<String, NaiveDateTime>,
    /// When the last round of exam safety copies was queued.
    last_safety: Option<NaiveDateTime>,
    /// The practical records (`practicals.db`), when they could be opened.
    history: Option<History>,
    /// PCs to copy a student's earlier work to (later classes of a practical).
    returns: BTreeMap<String, ReturnJob>,
    /// When the running practical was first seen over (for [`END_GRACE_SECONDS`]).
    over_since: Option<NaiveDateTime>,
    /// When each PC last reported (whatever runs).
    seen: BTreeMap<String, NaiveDateTime>,
    /// Keyboard Filter keys as last set on each PC: true blocked. Missing: not known (the
    /// service just started), so they are set once.
    keys: BTreeMap<String, bool>,
    /// When setting a PC's keys last failed.
    keys_failed: BTreeMap<String, NaiveDateTime>,
    /// When a copy-back to each PC last failed.
    return_failed: BTreeMap<String, NaiveDateTime>,
}

impl Hub {
    pub fn new(cfg: LabConfig, status: PracticalStatus) -> Self {
        let mut hub = Hub {
            cfg,
            addresses: BTreeMap::new(),
            def: None,
            def_stamp: None,
            collect_again: 0,
            status,
            dirty: false,
            pending: BTreeMap::new(),
            tried: BTreeMap::new(),
            last_safety: None,
            history: None,
            returns: BTreeMap::new(),
            over_since: None,
            seen: BTreeMap::new(),
            keys: BTreeMap::new(),
            keys_failed: BTreeMap::new(),
            return_failed: BTreeMap::new(),
        };
        hub.map_addresses();
        hub
    }

    /// Keeps the practical records in `history` from now on.
    pub fn with_history(mut self, history: History) -> Self {
        self.history = Some(history);
        self
    }

    /// Saves the running practical and its seats in the records, and closes the others.
    fn save_records(&mut self, now: NaiveDateTime) -> Result<(), String> {
        let Some(history) = &mut self.history else {
            return Ok(());
        };
        let running = self.def.as_ref().filter(|d| d.id == self.status.id);
        if let Some(def) = running {
            history.record(def, &self.status, now)?;
        }
        history.close_others(running.map_or("", |d| d.id.as_str()), now)
    }

    fn map_addresses(&mut self) {
        self.addresses = (1..=self.cfg.pc_count)
            .filter_map(|n| {
                let ip = self.cfg.pc_ip(n).parse::<IpAddr>().ok()?;
                Some((ip, format!("{}{:02}", self.cfg.pc_prefix, n)))
            })
            .collect();
    }

    fn set_config(&mut self, cfg: LabConfig) {
        self.cfg = cfg;
        self.map_addresses();
    }

    /// Takes a new practical definition (or none) into use.
    fn set_def(&mut self, def: Option<PracticalDef>, now: NaiveDateTime) {
        match &def {
            Some(d) if d.id != self.status.id || d.round != self.status.round => {
                let folder = practical::work_folder(&self.cfg, d)
                    .to_string_lossy()
                    .into_owned();
                self.status.switch_to(&d.id, d.round, folder);
                self.resume_from_records(d);
                self.pending.clear();
                self.tried.clear();
                self.returns.clear();
                self.return_failed.clear();
                self.last_safety = None;
                self.collect_again = d.collect_again;
                self.dirty = true;
                if d.round == 0 {
                    note(&format!(
                        "{} \"{}\" started.",
                        capital(d.kind.noun()),
                        d.title
                    ));
                } else {
                    note(&format!(
                        "{} \"{}\" resumed: class {}.",
                        capital(d.kind.noun()),
                        d.title,
                        d.round + 1
                    ));
                }
            }
            Some(d) if d.collect_again != self.collect_again => {
                self.collect_again = d.collect_again;
                // "Collect again": every taking-part PC whose work is not in yet.
                for pc in self.taking_part(d) {
                    let done = self
                        .status
                        .seats
                        .get(&pc)
                        .is_some_and(|s| s.collected_at.is_some() && s.problem.is_empty());
                    if !done {
                        self.pending.insert(pc, d.is_over(now));
                    }
                }
            }
            None if !self.status.id.is_empty() => {
                self.status.close();
                self.pending.clear();
                self.dirty = true;
            }
            _ => {}
        }
        self.def = def;
    }

    /// A practical that is already in the records (its status file was lost, or the service
    /// was restarted before it saved one) carries on with the seats saved there, when they
    /// belong to the same class. A new class (Resume) starts with empty seats.
    fn resume_from_records(&mut self, def: &PracticalDef) {
        let title = &def.title;
        let Some(history) = &self.history else {
            return;
        };
        match history.definition(&def.id) {
            Ok(Some(saved)) if saved.round == def.round => {}
            Ok(_) => return,
            Err(e) => {
                note(&format!(
                    "\"{title}\": the practical records were not read: {e}"
                ));
                return;
            }
        }
        match history.open_seats(&self.status.id) {
            Ok(Some(saved)) => {
                note(&format!(
                    "\"{title}\": {} seat(s) taken back from the practical records.",
                    saved.seats.len()
                ));
                self.status.seats = saved.seats;
                self.status.end_collected = saved.end_collected;
                if !saved.folder.is_empty() {
                    self.status.folder = saved.folder;
                }
            }
            Ok(None) => {}
            Err(e) => note(&format!(
                "\"{title}\": the practical records were not read: {e}"
            )),
        }
    }

    fn taking_part(&self, def: &PracticalDef) -> Vec<String> {
        self.cfg
            .pc_names()
            .into_iter()
            .filter(|pc| def.takes_part(pc))
            .collect()
    }

    /// Handles one report from the PC at `from`.
    pub fn report(&mut self, from: IpAddr, report: &Report, now: NaiveDateTime) -> Option<Reply> {
        let pc = self.addresses.get(&from)?.clone();
        self.seen.insert(pc.clone(), now);
        let mut reply = Reply {
            pc: pc.clone(),
            server: self.cfg.server_name.clone(),
            sections: self.cfg.sections.clone(),
            class_sizes: self.cfg.class_sizes.clone(),
            activity: None,
            cleanup: self.status.past.clone(),
        };
        let Some(def) = self.def.clone() else {
            return Some(reply);
        };
        if def.id != self.status.id || !def.takes_part(&pc) {
            return Some(reply);
        }
        let over = def.is_over(now);
        let valid_check_in = report.check_in.as_ref().filter(|c| {
            c.activity == def.id && report.round == def.round && self.check_in_is_valid(c)
        });
        let seat = self.status.seats.entry(pc.clone()).or_default();
        seat.last_seen = Some(now);
        if let Some(check_in) = valid_check_in {
            if seat.check_in.as_ref() != Some(check_in) {
                seat.check_in = Some(check_in.clone());
                seat.restore = Restore::Unknown;
            }
            seat.file_state = report.file_state;
            seat.saved_at = report.saved_at.clone();
            if report.submitted && seat.submitted_at.is_none() && !over {
                seat.submitted_at = Some(now);
                seat.file_state = FileState::Submitted;
                self.pending.insert(pc.clone(), false);
            }
        }
        let collected = seat.collected_at.is_some()
            && seat.problem.is_empty()
            && (seat.submitted_at.is_some() || over);
        // Copying without a job: the service restarted while it copied (the job list is
        // not saved), so decide again.
        let needs_restore = valid_check_in.is_some()
            && (matches!(seat.restore, Restore::Unknown | Restore::Failed)
                || (seat.restore == Restore::Copying && !self.returns.contains_key(&pc)));
        let file_state = report.file_state;
        // A PC that was off at the end is collected when it reports again.
        if over && self.status.end_collected && seat.collected_at.is_none() {
            let recent = self
                .tried
                .get(&pc)
                .is_some_and(|t| now - *t < chrono::Duration::minutes(RETRY_MINUTES));
            if !recent {
                self.pending.insert(pc.clone(), true);
            }
        }
        if needs_restore {
            if let Some(check_in) = valid_check_in {
                self.decide_restore(&def, &pc, check_in, file_state, now);
            }
        }
        let restore = self
            .status
            .seats
            .get(&pc)
            .map_or(Restore::Unknown, |s| s.restore);
        self.dirty = true;
        reply.activity = Some(def.activity(now, collected, restore));
        Some(reply)
    }

    /// The startup script's question for the PC at `from`: sign in as the locked exam
    /// account? Yes while a locked practical or exam that this PC takes part in is running,
    /// also after its end, until the teacher closes it. `None`: not a lab PC address.
    pub fn mode(&self, from: IpAddr, now: NaiveDateTime) -> Option<ModeReply> {
        let pc = self.addresses.get(&from)?;
        let running = self.locking(pc, now);
        Some(ModeReply {
            locked: running.is_some(),
            title: running.map(|d| d.title.clone()).unwrap_or_default(),
        })
    }

    /// The locked practical or exam `pc` takes part in, from Start until it ends.
    fn locking(&self, pc: &str, now: NaiveDateTime) -> Option<&PracticalDef> {
        self.def
            .as_ref()
            .filter(|d| d.locked && d.id == self.status.id && d.takes_part(pc) && !d.is_over(now))
    }

    /// PCs that are on whose keys must change: (to block, to unblock).
    fn key_changes(&self, now: NaiveDateTime) -> (Vec<String>, Vec<String>) {
        let (mut block, mut unblock) = (Vec::new(), Vec::new());
        for (pc, seen) in &self.seen {
            if (now - *seen).num_seconds() > KEYS_SEEN_SECONDS {
                continue;
            }
            if self
                .keys_failed
                .get(pc)
                .is_some_and(|t| (now - *t).num_seconds() < KEYS_RETRY_SECONDS)
            {
                continue;
            }
            let want = self.locking(pc, now).is_some();
            if self.keys.get(pc) != Some(&want) {
                if want {
                    block.push(pc.clone());
                } else {
                    unblock.push(pc.clone());
                }
            }
        }
        (block, unblock)
    }

    fn keys_body(&self, block: &[String], unblock: &[String]) -> Option<String> {
        if block.is_empty() && unblock.is_empty() {
            return None;
        }
        let list = |pcs: &[String]| {
            pcs.iter()
                .map(|p| ps_quote(p))
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut body = format!("& {}", ps_quote(&self.cfg.script("Set-LabKeyLock.ps1")));
        if !block.is_empty() {
            body.push_str(&format!(" -Block {}", list(block)));
        }
        if !unblock.is_empty() {
            body.push_str(&format!(" -Unblock {}", list(unblock)));
        }
        Some(body)
    }

    fn apply_keys(&mut self, results: &[KeysResult], tried: &[String], now: NaiveDateTime) {
        for pc in tried {
            match results.iter().find(|r| &r.pc == pc) {
                Some(r) if r.ok => {
                    self.keys.insert(pc.clone(), r.blocked);
                    self.keys_failed.remove(pc);
                }
                Some(r) => {
                    note(&format!("Keys on {pc} not set: {}", r.error));
                    self.keys_failed.insert(pc.clone(), now);
                }
                None => {
                    self.keys_failed.insert(pc.clone(), now);
                }
            }
        }
    }

    /// For a check-in in a later class: copy the student's last collected file to the PC, or
    /// let Lab Client start from the starting file when there is none. A PC that already has
    /// the file (its check-in from earlier today) is left alone.
    fn decide_restore(
        &mut self,
        def: &PracticalDef,
        pc: &str,
        check_in: &client_link::CheckIn,
        file_state: FileState,
        now: NaiveDateTime,
    ) {
        let retry_due = self
            .return_failed
            .get(pc)
            .is_none_or(|t| now - *t >= chrono::Duration::minutes(RETRY_MINUTES));
        let decided = if def.round == 0 || file_state != FileState::None {
            Restore::Done
        } else if self.returns.get(pc).is_some_and(|job| {
            job.name
                == client_link::work_file_name(
                    &def.activity(now, false, Restore::Unknown),
                    check_in,
                )
        }) {
            Restore::Copying
        } else if !retry_due {
            Restore::Failed
        } else {
            let last = match &self.history {
                Some(history) => history.last_work(&def.id, &check_in.section, check_in.roll),
                None => Ok(None),
            };
            match last {
                Ok(Some(source)) => {
                    let activity = def.activity(now, false, Restore::Unknown);
                    self.returns.insert(
                        pc.to_string(),
                        ReturnJob {
                            source,
                            name: client_link::work_file_name(&activity, check_in),
                        },
                    );
                    Restore::Copying
                }
                Ok(None) => Restore::Fresh,
                Err(e) => {
                    note(&format!(
                        "\"{}\": the practical records were not read: {e}",
                        def.title
                    ));
                    return;
                }
            }
        };
        if let Some(seat) = self.status.seats.get_mut(pc) {
            seat.restore = decided;
        }
    }

    fn check_in_is_valid(&self, c: &client_link::CheckIn) -> bool {
        self.cfg.sections.iter().any(|s| s == &c.section)
            && (1..=self.cfg.roll_count(&c.section)).contains(&c.roll)
            && client_link::tidy_name(&c.name).as_deref() == Some(c.name.as_str())
            && client_link::is_activity_id(&c.activity)
    }

    /// At the end, every taking-part PC is collected once.
    fn queue_end_collection(&mut self, now: NaiveDateTime) {
        let Some(def) = self.def.clone() else {
            return;
        };
        if def.id != self.status.id || self.status.end_collected {
            return;
        }
        if !def.is_over(now) {
            self.over_since = None;
            return;
        }
        let over_since = *self.over_since.get_or_insert(now);
        if !def.is_website()
            && (now - over_since).num_seconds() < END_GRACE_SECONDS
            && !self.all_checked_in_submitted(&def)
        {
            // Give Lab Client time to save, close and submit the open files.
            return;
        }
        if def.is_website() {
            // Nothing to collect: the website keeps the students' answers.
            self.status.end_collected = true;
            self.dirty = true;
            note(&format!(
                "{} \"{}\" ended (website, nothing to collect).",
                capital(def.kind.noun()),
                def.title
            ));
            return;
        }
        for pc in self.taking_part(&def) {
            let submitted_and_in = self
                .status
                .seats
                .get(&pc)
                .is_some_and(|s| s.submitted_at.is_some() && s.collected_at.is_some());
            if !submitted_and_in {
                self.pending.insert(pc, true);
            }
        }
        self.status.end_collected = true;
        self.dirty = true;
        note(&format!(
            "{} \"{}\" ended: collecting the work.",
            capital(def.kind.noun()),
            def.title
        ));
    }

    /// Every taking-part PC with a check-in has submitted.
    fn all_checked_in_submitted(&self, def: &PracticalDef) -> bool {
        self.taking_part(def).iter().all(|pc| {
            self.status
                .seats
                .get(pc)
                .is_none_or(|s| s.check_in.is_none() || s.submitted_at.is_some())
        })
    }

    /// During an exam, every seat with a check-in is copied every [`SAFETY_MINUTES`], so a PC
    /// that fails loses little work. Submitted seats already collected are left alone.
    fn queue_safety_copies(&mut self, now: NaiveDateTime) {
        let Some(def) = self.def.clone() else {
            return;
        };
        if !def.is_exam() || def.is_website() || def.id != self.status.id || def.is_over(now) {
            return;
        }
        let due = self
            .last_safety
            .is_none_or(|t| now - t >= chrono::Duration::minutes(SAFETY_MINUTES));
        if !due {
            return;
        }
        self.last_safety = Some(now);
        for pc in self.taking_part(&def) {
            let wanted = self.status.seats.get(&pc).is_some_and(|s| {
                s.check_in.is_some() && !(s.submitted_at.is_some() && s.collected_at.is_some())
            });
            if wanted {
                self.pending.entry(pc).or_insert(false);
            }
        }
    }

    /// The collection script's arguments for these PCs, or `None` when there is nothing to do.
    fn collect_body(&self, pcs: &BTreeMap<String, bool>) -> Option<String> {
        let def = self.def.as_ref()?;
        if pcs.is_empty() || def.id != self.status.id {
            return None;
        }
        let seats: Vec<String> = pcs
            .keys()
            .map(|pc| {
                let label = self
                    .status
                    .seats
                    .get(pc)
                    .and_then(|s| s.check_in.as_ref())
                    .map(client_link::CheckIn::label)
                    .unwrap_or_default();
                ps_quote(&format!("{pc}={label}"))
            })
            .collect();
        let finals: Vec<String> = pcs
            .iter()
            .filter(|(_, final_round)| **final_round)
            .map(|(pc, _)| ps_quote(pc))
            .collect();
        // After Submit or at the end, the PC's copy is deleted once the server has it, so the
        // next student on the shared account cannot open it. Exam safety copies keep it.
        let remove: Vec<String> = pcs
            .iter()
            .filter(|(pc, final_round)| {
                **final_round
                    || self
                        .status
                        .seats
                        .get(*pc)
                        .is_some_and(|s| s.submitted_at.is_some())
            })
            .map(|(pc, _)| ps_quote(pc))
            .collect();
        Some(format!(
            "& {} -Id {} -Folder {} -Seat {}{}{}{}",
            ps_quote(&self.cfg.script("Get-LabPracticalWork.ps1")),
            ps_quote(&def.id),
            ps_quote(&self.status.folder),
            seats.join(","),
            if finals.is_empty() {
                String::new()
            } else {
                format!(" -Final {}", finals.join(","))
            },
            if remove.is_empty() {
                String::new()
            } else {
                format!(" -Remove {}", remove.join(","))
            },
            if def.is_exam() {
                " -Kind Exam -Manifest"
            } else {
                ""
            }
        ))
    }

    fn apply_collected(&mut self, results: &[Collected], tried: &[String], now: NaiveDateTime) {
        for pc in tried {
            self.tried.insert(pc.clone(), now);
        }
        for result in results {
            let seat = self.status.seats.entry(result.pc.clone()).or_default();
            if result.ok {
                seat.collected_at = Some(now);
                seat.files = result.files;
                seat.open_at_end = result.open;
                seat.problem.clear();
            } else {
                seat.problem = result.error.clone();
            }
        }
        self.dirty = true;
    }
}

impl Hub {
    /// The copy-back script's commands for the queued PCs, or `None` when there is nothing to do.
    fn return_body(&self, jobs: &BTreeMap<String, ReturnJob>) -> Option<String> {
        let def = self.def.as_ref()?;
        if jobs.is_empty() || def.id != self.status.id {
            return None;
        }
        let script = ps_quote(&self.cfg.script("Send-LabPracticalWork.ps1"));
        let lines: Vec<String> = jobs
            .iter()
            .map(|(pc, job)| {
                format!(
                    "& {script} -Id {} -Pc {} -Source {} -Name {}",
                    ps_quote(&def.id),
                    ps_quote(pc),
                    ps_quote(&job.source),
                    ps_quote(&job.name)
                )
            })
            .collect();
        Some(lines.join("\n"))
    }

    /// Takes the copy-back results of `jobs`. A job is done once it has a result; a result for
    /// a student who is no longer checked in at that PC changes nothing.
    fn apply_returned(
        &mut self,
        results: &[Returned],
        jobs: &BTreeMap<String, ReturnJob>,
        now: NaiveDateTime,
    ) {
        for (pc, job) in jobs {
            if self.returns.get(pc) == Some(job) {
                self.returns.remove(pc);
            }
        }
        let activity = self
            .def
            .as_ref()
            .map(|d| d.activity(now, false, Restore::Unknown));
        for result in results {
            let Some(seat) = self.status.seats.get_mut(&result.pc) else {
                continue;
            };
            let current = match (&activity, &seat.check_in) {
                (Some(a), Some(c)) => Some(client_link::work_file_name(a, c)),
                _ => None,
            };
            if jobs.get(&result.pc).map(|j| &j.name) != current.as_ref() {
                continue;
            }
            if result.ok {
                seat.restore = Restore::Done;
                self.return_failed.remove(&result.pc);
            } else {
                seat.restore = Restore::Failed;
                self.return_failed.insert(result.pc.clone(), now);
                note(&format!(
                    "{}: the student's earlier work was not copied back: {}",
                    result.pc, result.error
                ));
            }
        }
        self.dirty = true;
    }
}

/// "Practical" from "practical".
fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn parse_collected(output: &str) -> Vec<Collected> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix(COLLECT_PREFIX))
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect()
}

fn parse_returned(output: &str) -> Vec<Returned> {
    output
        .lines()
        .filter_map(|l| l.trim().strip_prefix(RETURN_PREFIX))
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect()
}

fn lock(hub: &Arc<Mutex<Hub>>) -> MutexGuard<'_, Hub> {
    // A panic while holding the lock leaves the data usable: take it anyway.
    hub.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts the listener and the worker. They stop when `stop` is set.
pub fn start(stop: Arc<AtomicBool>) -> Result<Vec<JoinHandle<()>>, String> {
    let (cfg, _) = LabConfig::load_or_default()?;
    let status = PracticalStatus::load().unwrap_or_else(|e| {
        note(&format!("Practical status not read ({e}); starting empty."));
        PracticalStatus::default()
    });
    if cfg!(windows) {
        if let Err(e) = allow_in_firewall(&cfg) {
            note(&format!("Lab Client: the firewall rule was not set: {e}"));
        }
    }
    let mut hub = Hub::new(cfg, status);
    match History::open_default() {
        Ok(history) => hub = hub.with_history(history),
        Err(e) => note(&format!(
            "The practical records were not opened ({e}); practicals still run, but the list \
             of past ones is not kept."
        )),
    }
    let hub = Arc::new(Mutex::new(hub));
    let server = tiny_http::Server::http(("0.0.0.0", PORT))
        .map_err(|e| format!("cannot listen on port {PORT}: {e}"))?;
    note(&format!("Listening for Lab Client on port {PORT}."));
    let listener = {
        let hub = hub.clone();
        let stop = stop.clone();
        std::thread::spawn(move || listen(&server, &hub, &stop))
    };
    let worker = std::thread::spawn(move || work(&hub, &stop));
    Ok(vec![listener, worker])
}

fn listen(server: &tiny_http::Server, hub: &Arc<Mutex<Hub>>, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        match server.recv_timeout(Duration::from_millis(500)) {
            Ok(Some(request)) => answer(request, hub),
            Ok(None) => {}
            Err(e) => {
                note(&format!("Lab Client listener: {e}"));
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

fn answer(mut request: tiny_http::Request, hub: &Arc<Mutex<Hub>>) {
    let respond = |request: tiny_http::Request, code: u16, body: String| {
        let response = tiny_http::Response::from_string(body).with_status_code(code);
        // The PC may have gone away meanwhile; it reports again in a few seconds.
        let _ = request.respond(response);
    };
    let Some(from) = request.remote_addr().map(|a| a.ip()) else {
        return respond(request, 400, String::new());
    };
    if request.method() == &tiny_http::Method::Get && request.url() == MODE_PATH {
        // None: not a lab PC address.
        let now = Local::now().naive_local();
        let Some(mode) = lock(hub).mode(from, now) else {
            return respond(request, 403, String::new());
        };
        return match serde_json::to_string(&mode) {
            Ok(json) => respond(request, 200, json),
            Err(e) => respond(request, 500, format!("reply not serialised: {e}")),
        };
    }
    if request.method() != &tiny_http::Method::Post || request.url() != REPORT_PATH {
        return respond(request, 404, String::new());
    }
    let mut body = Vec::new();
    let read = request
        .as_reader()
        .take((MAX_BODY + 1) as u64)
        .read_to_end(&mut body);
    if read.is_err() || body.len() > MAX_BODY {
        return respond(request, 413, String::new());
    }
    let Ok(report) = serde_json::from_slice::<Report>(&body) else {
        return respond(request, 400, String::new());
    };
    let now = Local::now().naive_local();
    // None: not a lab PC address.
    let Some(reply) = lock(hub).report(from, &report, now) else {
        return respond(request, 403, String::new());
    };
    match serde_json::to_string(&reply) {
        Ok(json) => respond(request, 200, json),
        Err(e) => respond(request, 500, format!("reply not serialised: {e}")),
    }
}

fn work(hub: &Arc<Mutex<Hub>>, stop: &AtomicBool) {
    let mut config_read = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        if let Err(e) = work_once(hub, &mut config_read) {
            note(&format!("Practical: {e}"));
        }
        std::thread::sleep(WORK_EVERY);
    }
}

fn work_once(hub: &Arc<Mutex<Hub>>, config_read: &mut Instant) -> Result<(), String> {
    let now = Local::now().naive_local();
    if config_read.elapsed() >= CONFIG_EVERY {
        *config_read = Instant::now();
        let (cfg, _) = LabConfig::load_or_default()?;
        lock(hub).set_config(cfg);
    }
    let stamp = std::fs::metadata(practical::def_path())
        .and_then(|m| m.modified())
        .ok();
    if stamp != lock(hub).def_stamp {
        let def = PracticalDef::load()?;
        let mut hub = lock(hub);
        hub.def_stamp = stamp;
        hub.set_def(def, now);
    }
    {
        let mut hub = lock(hub);
        hub.queue_end_collection(now);
        hub.queue_safety_copies(now);
    }
    collect_pending(hub, now)?;
    return_pending(hub, now)?;
    keys_pending(hub, now)?;
    let mut hub = lock(hub);
    if hub.dirty {
        hub.status.updated = Some(now);
        hub.status.save()?;
        hub.dirty = false;
        hub.save_records(now)?;
    }
    Ok(())
}

fn collect_pending(hub: &Arc<Mutex<Hub>>, now: NaiveDateTime) -> Result<(), String> {
    let (pcs, body) = {
        let mut hub = lock(hub);
        let pcs = std::mem::take(&mut hub.pending);
        let body = hub.collect_body(&pcs);
        (pcs, body)
    };
    let Some(body) = body else {
        return Ok(());
    };
    let task_lock = match service::try_lock() {
        Ok(Some(task_lock)) => task_lock,
        Ok(None) => {
            // The window is running a task: try again next time.
            lock(hub).pending.extend(pcs);
            return Ok(());
        }
        Err(e) => {
            // Keep the PCs for the next round; the caller logs the error.
            lock(hub).pending.extend(pcs);
            return Err(e);
        }
    };
    let names: Vec<String> = pcs.keys().cloned().collect();
    let output = service::run_script_capture("Collect practical work", &body);
    drop(task_lock);
    let (mut all, failure) = match output {
        Ok(output) => (
            parse_collected(&output),
            "no answer from the collection script".to_string(),
        ),
        Err(e) => (Vec::new(), e),
    };
    let missing: Vec<String> = names
        .iter()
        .filter(|pc| !all.iter().any(|r| &r.pc == *pc))
        .cloned()
        .collect();
    for pc in missing {
        all.push(Collected {
            pc,
            ok: false,
            files: 0,
            open: false,
            error: failure.clone(),
        });
    }
    lock(hub).apply_collected(&all, &names, now);
    Ok(())
}

/// Blocks the Keyboard Filter keys on the PCs of a locked practical when it starts (and on a
/// PC switched on meanwhile), and unblocks them when it ends or is closed.
fn keys_pending(hub: &Arc<Mutex<Hub>>, now: NaiveDateTime) -> Result<(), String> {
    let (tried, body) = {
        let hub = lock(hub);
        let (block, unblock) = hub.key_changes(now);
        let body = hub.keys_body(&block, &unblock);
        ([block, unblock].concat(), body)
    };
    let Some(body) = body else {
        return Ok(());
    };
    let task_lock = match service::try_lock() {
        Ok(Some(task_lock)) => task_lock,
        // The window is running a task: try again next time.
        Ok(None) => return Ok(()),
        Err(e) => return Err(e),
    };
    let output = service::run_script_capture("Lock or unlock keys", &body);
    drop(task_lock);
    let results = match output {
        Ok(output) => parse_keys(&output),
        Err(e) => {
            note(&format!("Keys not set: {e}"));
            Vec::new()
        }
    };
    lock(hub).apply_keys(&results, &tried, now);
    Ok(())
}

fn parse_keys(output: &str) -> Vec<KeysResult> {
    output
        .lines()
        .filter_map(|l| l.trim().strip_prefix(KEYS_PREFIX))
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect()
}

/// Copies students' earlier work to the PCs they checked in at (later classes).
fn return_pending(hub: &Arc<Mutex<Hub>>, now: NaiveDateTime) -> Result<(), String> {
    // The jobs stay in the list until their result is in, so a report meanwhile sees them.
    let (jobs, body) = {
        let hub = lock(hub);
        let jobs = hub.returns.clone();
        let body = hub.return_body(&jobs);
        (jobs, body)
    };
    let Some(body) = body else {
        return Ok(());
    };
    let task_lock = match service::try_lock() {
        Ok(Some(task_lock)) => task_lock,
        // The window is running a task: try again next time.
        Ok(None) => return Ok(()),
        Err(e) => return Err(e),
    };
    let output = service::run_script_capture("Copy earlier work back", &body);
    drop(task_lock);
    let (mut all, failure) = match output {
        Ok(output) => (
            parse_returned(&output),
            "no answer from the copy script".to_string(),
        ),
        Err(e) => (Vec::new(), e),
    };
    for pc in jobs.keys() {
        if !all.iter().any(|r| &r.pc == pc) {
            all.push(Returned {
                pc: pc.clone(),
                ok: false,
                error: failure.clone(),
            });
        }
    }
    lock(hub).apply_returned(&all, &jobs, now);
    Ok(())
}

/// Lets the lab PCs (only) reach port 8471 on the server.
fn allow_in_firewall(cfg: &LabConfig) -> Result<(), String> {
    let addresses: Vec<String> = (1..=cfg.pc_count)
        .map(|n| ps_quote(&cfg.pc_ip(n)))
        .collect();
    let body = format!(
        "$name = 'Lab Manager - Lab Client'\n\
         $addresses = @({})\n\
         # Get-NetFirewallRule -DisplayName errors when there is none: list all and filter.\n\
         $rule = @(Get-NetFirewallRule | Where-Object {{ $_.DisplayName -eq $name }})\n\
         if ($rule.Count -gt 0) {{ Remove-NetFirewallRule -DisplayName $name }}\n\
         $null = New-NetFirewallRule -DisplayName $name -Direction Inbound -Protocol TCP \
         -LocalPort {PORT} -RemoteAddress $addresses -Action Allow -Profile Any\n\
         Write-Output 'Firewall rule for Lab Client set.'",
        addresses.join(",")
    );
    service::run_script_capture("Firewall rule for Lab Client", &body).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_link::CheckIn;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    fn hub() -> Hub {
        let cfg = LabConfig {
            pc_count: 3,
            sections: vec!["9 A".into()],
            ..LabConfig::default()
        };
        let mut hub = Hub::new(cfg, PracticalStatus::default());
        let def = PracticalDef {
            id: "p1".into(),
            title: "Spreadsheet 3".into(),
            extension: "ods".into(),
            computers: vec!["LAB-01".into(), "LAB-02".into()],
            ends_at: "11:30".into(),
            started: Some(at(10, 40)),
            ..PracticalDef::default()
        };
        hub.set_def(Some(def), at(10, 40));
        hub
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([192, 168, 10, last])
    }

    fn report(name: &str, submitted: bool) -> Report {
        Report {
            check_in: Some(CheckIn {
                section: "9 A".into(),
                roll: 23,
                name: name.into(),
                activity: "p1".into(),
            }),
            file_state: FileState::Saved,
            saved_at: "10:50".into(),
            submitted,
            ..Report::default()
        }
    }

    #[test]
    fn knows_pcs_by_address_and_hands_out_the_practical() {
        let mut hub = hub();
        assert!(hub.report(ip(5), &Report::default(), at(10, 41)).is_none());
        let reply = hub.report(ip(101), &Report::default(), at(10, 41)).unwrap();
        assert_eq!(reply.pc, "LAB-01");
        assert_eq!(reply.sections, vec!["9 A".to_string()]);
        let activity = reply.activity.unwrap();
        assert_eq!(activity.id, "p1");
        assert!(!activity.ended);
        // LAB-03 does not take part.
        assert!(hub
            .report(ip(103), &Report::default(), at(10, 41))
            .unwrap()
            .activity
            .is_none());
    }

    #[test]
    fn locked_mode_is_asked_by_address_until_the_practical_ends() {
        let mut hub = hub();
        let now = at(10, 45);
        assert!(hub.mode(ip(5), now).is_none(), "not a lab PC");
        assert!(
            !hub.mode(ip(101), now).unwrap().locked,
            "not a locked practical"
        );
        let mut def = hub.def.clone().unwrap();
        def.locked = true;
        hub.set_def(Some(def), at(10, 41));
        let mode = hub.mode(ip(101), now).unwrap();
        assert!(mode.locked);
        assert_eq!(mode.title, "Spreadsheet 3");
        assert!(
            !hub.mode(ip(103), now).unwrap().locked,
            "LAB-03 does not take part"
        );
        // Unlocked once it ends (the end time here is 11:30).
        assert!(!hub.mode(ip(101), at(11, 31)).unwrap().locked);
    }

    #[test]
    fn keys_are_blocked_on_pcs_that_are_on_and_unblocked_at_the_end() {
        let mut hub = hub();
        let mut def = hub.def.clone().unwrap();
        def.locked = true;
        hub.set_def(Some(def), at(10, 41));
        // LAB-01 and LAB-03 are on; LAB-02 (taking part) is off.
        hub.report(ip(101), &Report::default(), at(10, 42));
        hub.report(ip(103), &Report::default(), at(10, 42));
        let (block, unblock) = hub.key_changes(at(10, 42));
        assert_eq!(block, vec!["LAB-01".to_string()]);
        assert_eq!(
            unblock,
            vec!["LAB-03".to_string()],
            "not known yet: set once"
        );
        let body = hub.keys_body(&block, &unblock).unwrap();
        assert!(body.contains("-Block 'LAB-01' -Unblock 'LAB-03'"), "{body}");
        let results = parse_keys(
            "x\nLABKEYS:{\"Pc\":\"LAB-01\",\"Ok\":true,\"Blocked\":true}\n\
             LABKEYS:{\"Pc\":\"LAB-03\",\"Ok\":false,\"Error\":\"off\"}\n",
        );
        hub.apply_keys(&results, &["LAB-01".into(), "LAB-03".into()], at(10, 42));
        let (block, unblock) = hub.key_changes(at(10, 42));
        assert!(
            block.is_empty() && unblock.is_empty(),
            "LAB-03 waits before a retry"
        );
        // After the end, LAB-01 (still reporting) is unblocked.
        hub.report(ip(101), &Report::default(), at(11, 31));
        let (block, unblock) = hub.key_changes(at(11, 31));
        assert!(block.is_empty());
        assert_eq!(unblock, vec!["LAB-01".to_string()]);
    }

    #[test]
    fn a_website_practical_has_nothing_to_collect() {
        let mut hub = hub();
        let mut def = hub.def.clone().unwrap();
        def.url = "https://forms.example.org/quiz".into();
        def.extension = String::new();
        hub.set_def(Some(def), at(10, 41));
        let activity = hub
            .report(ip(101), &Report::default(), at(10, 42))
            .unwrap()
            .activity
            .unwrap();
        assert!(activity.is_website());
        assert_eq!(activity.url, "https://forms.example.org/quiz");
        hub.queue_end_collection(at(11, 31));
        assert!(hub.status.end_collected);
        assert!(hub.pending.is_empty(), "no collection for a website");
    }

    #[test]
    fn check_ins_are_checked_and_submit_queues_a_collection() {
        let mut hub = hub();
        hub.report(ip(101), &report("asha verma", false), at(10, 45));
        assert!(
            hub.status.seats["LAB-01"].check_in.is_none(),
            "untidy name refused"
        );
        hub.report(ip(101), &report("ASHA VERMA", false), at(10, 45));
        assert_eq!(
            hub.status.seats["LAB-01"]
                .check_in
                .as_ref()
                .unwrap()
                .label(),
            "9 A-23 ASHA VERMA"
        );
        hub.report(ip(101), &report("ASHA VERMA", true), at(10, 50));
        assert_eq!(hub.pending.get("LAB-01"), Some(&false));
        let body = hub.collect_body(&hub.pending.clone()).unwrap();
        assert!(body.contains("-Seat 'LAB-01=9 A-23 ASHA VERMA'"), "{body}");
        assert!(!body.contains("-Final"));
        let results = parse_collected(
            "noise\nLABCOLLECT:{\"Pc\":\"LAB-01\",\"Ok\":true,\"Files\":1,\"Open\":false,\"Error\":\"\"}\n",
        );
        hub.pending.clear();
        hub.apply_collected(&results, &["LAB-01".into()], at(10, 51));
        let reply = hub
            .report(ip(101), &report("ASHA VERMA", true), at(10, 52))
            .unwrap();
        assert!(reply.activity.unwrap().collected);
    }

    #[test]
    fn the_end_waits_for_lab_client_to_save_open_files() {
        let mut hub = hub();
        hub.report(ip(101), &report("ASHA VERMA", false), at(10, 45));
        hub.queue_end_collection(at(11, 30));
        assert!(hub.pending.is_empty(), "LAB-01 has not submitted yet");
        hub.queue_end_collection(at(11, 31));
        assert!(hub.pending.is_empty(), "still within the grace time");
        hub.queue_end_collection(at(11, 32));
        assert_eq!(hub.pending.len(), 2, "collected after the grace time");

        // Everyone who checked in submitted before the end: nothing to wait for.
        let mut hub = super::tests::hub();
        hub.report(ip(101), &report("ASHA VERMA", true), at(10, 50));
        hub.pending.clear();
        hub.queue_end_collection(at(11, 30));
        assert_eq!(
            hub.pending.len(),
            2,
            "at once: both PCs, LAB-01 not collected yet"
        );
    }

    #[test]
    fn the_end_collects_every_taking_part_pc_once() {
        let mut hub = hub();
        hub.queue_end_collection(at(11, 0));
        assert!(hub.pending.is_empty());
        hub.queue_end_collection(at(11, 30));
        assert_eq!(hub.pending.len(), 2);
        assert!(hub.pending.values().all(|f| *f));
        let body = hub.collect_body(&hub.pending.clone()).unwrap();
        assert!(body.contains("-Final 'LAB-01','LAB-02'"), "{body}");
        hub.pending.clear();
        hub.queue_end_collection(at(11, 31));
        assert!(hub.pending.is_empty());
        // LAB-02 was off: it is collected when it reports again.
        hub.apply_collected(
            &[Collected {
                pc: "LAB-02".into(),
                ok: false,
                files: 0,
                open: false,
                error: "off".into(),
            }],
            &["LAB-02".into()],
            at(11, 31),
        );
        hub.report(ip(102), &Report::default(), at(11, 32));
        assert!(hub.pending.is_empty(), "tried a minute ago");
        hub.report(ip(102), &Report::default(), at(11, 40));
        assert_eq!(hub.pending.get("LAB-02"), Some(&true));
    }

    #[test]
    fn exams_take_safety_copies_every_ten_minutes() {
        let mut hub = hub();
        let mut def = hub.def.clone().unwrap();
        // A practical takes no safety copies.
        hub.report(ip(101), &report("ASHA VERMA", false), at(10, 45));
        hub.queue_safety_copies(at(10, 45));
        assert!(hub.pending.is_empty());
        def.id = "e1".into();
        def.kind = client_link::ActivityKind::Exam;
        def.session = "2026-27".into();
        hub.set_def(Some(def), at(10, 46));
        let mut exam_report = report("ASHA VERMA", false);
        if let Some(c) = exam_report.check_in.as_mut() {
            c.activity = "e1".into();
        }
        hub.report(ip(101), &exam_report, at(10, 47));
        hub.report(ip(102), &Report::default(), at(10, 47));
        hub.queue_safety_copies(at(10, 47));
        assert_eq!(hub.pending.get("LAB-01"), Some(&false), "checked in");
        assert!(!hub.pending.contains_key("LAB-02"), "nobody checked in");
        let body = hub.collect_body(&hub.pending.clone()).unwrap();
        assert!(body.ends_with(" -Kind Exam -Manifest"), "{body}");
        hub.pending.clear();
        hub.queue_safety_copies(at(10, 56));
        assert!(hub.pending.is_empty(), "not 10 minutes yet");
        hub.queue_safety_copies(at(10, 57));
        assert_eq!(hub.pending.len(), 1);
        hub.pending.clear();
        hub.queue_safety_copies(at(11, 40));
        assert!(
            hub.pending.is_empty(),
            "over: the end collection takes over"
        );
    }

    #[test]
    fn a_new_or_closed_practical_moves_the_old_one_to_the_past() {
        let mut hub = hub();
        hub.set_def(None, at(12, 0));
        assert_eq!(hub.status.past, vec!["p1".to_string()]);
        let reply = hub.report(ip(101), &Report::default(), at(12, 1)).unwrap();
        assert_eq!(reply.cleanup, vec!["p1".to_string()]);
        assert!(reply.activity.is_none());
    }

    #[test]
    fn roll_numbers_follow_the_class_size() {
        let mut hub = hub();
        hub.cfg.class_sizes.insert("9 A".into(), 20);
        hub.report(ip(101), &report("ASHA VERMA", false), at(10, 45));
        assert!(
            hub.status.seats["LAB-01"].check_in.is_none(),
            "roll 23 of 20"
        );
        hub.cfg.class_sizes.insert("9 A".into(), 23);
        let reply = hub
            .report(ip(101), &report("ASHA VERMA", false), at(10, 45))
            .unwrap();
        assert!(hub.status.seats["LAB-01"].check_in.is_some());
        assert_eq!(reply.class_sizes["9 A"], 23);
    }

    #[test]
    fn a_lost_status_file_is_resumed_from_the_records() {
        let dir = std::env::temp_dir().join(format!("labmanager-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = dir.join("practicals.db");
        let mut first = hub().with_history(History::open(&db).unwrap());
        // with_history after set_def: take the practical again, as the service does at start.
        let def = first.def.clone();
        first.status = PracticalStatus::default();
        first.set_def(def.clone(), at(10, 40));
        first.report(ip(101), &report("ASHA VERMA", false), at(10, 45));
        first.save_records(at(10, 45)).unwrap();

        // The service starts again without practical-status.json.
        let cfg = first.cfg.clone();
        let mut second =
            Hub::new(cfg, PracticalStatus::default()).with_history(History::open(&db).unwrap());
        second.set_def(def, at(10, 46));
        assert_eq!(
            second.status.seats["LAB-01"]
                .check_in
                .as_ref()
                .unwrap()
                .name,
            "ASHA VERMA"
        );

        // Closing it moves it to the past list.
        second.set_def(None, at(12, 0));
        second.save_records(at(12, 0)).unwrap();
        let history = History::open(&db).unwrap();
        let past = history
            .past(crate::client_link::ActivityKind::Practical, 10)
            .unwrap();
        assert_eq!(past.len(), 1);
        assert_eq!(past[0].checked_in, 1);
        drop((first, second, history));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_later_class_copies_each_students_work_back_and_deletes_collected_copies() {
        let dir = std::env::temp_dir().join(format!("labmanager-classes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = dir.join("practicals.db");
        let mut hub = hub().with_history(History::open(&db).unwrap());
        let def = hub.def.clone().unwrap();
        hub.status = PracticalStatus::default();
        hub.set_def(Some(def.clone()), at(10, 40));
        // Class 1: Asha submits at LAB-01; collected, and the PC's copy is deleted.
        hub.report(ip(101), &report("ASHA VERMA", true), at(10, 50));
        let body = hub.collect_body(&hub.pending.clone()).unwrap();
        assert!(body.contains("-Remove 'LAB-01'"), "{body}");
        hub.pending.clear();
        let results = parse_collected(
            "LABCOLLECT:{\"Pc\":\"LAB-01\",\"Ok\":true,\"Files\":1,\"Open\":false,\"Error\":\"\"}",
        );
        hub.apply_collected(&results, &["LAB-01".into()], at(10, 51));
        hub.save_records(at(10, 51)).unwrap();
        hub.set_def(None, at(11, 0));
        hub.save_records(at(11, 0)).unwrap();
        assert_eq!(hub.status.past, vec!["p1".to_string()]);

        // Class 2, the next day: Resume.
        let day2 = at(10, 0) + chrono::Duration::days(1);
        let resumed = def.resumed(day2);
        hub.set_def(Some(resumed.clone()), day2);
        assert!(hub.status.past.is_empty(), "the PCs keep its folder");
        assert!(
            hub.status.seats.is_empty(),
            "a new class starts with empty seats"
        );
        assert_eq!(hub.status.round, 1);
        // LAB-02 still reports Asha's check-in from class 1: not taken.
        let stale = report("ASHA VERMA", true);
        hub.report(ip(102), &stale, day2);
        assert!(hub.status.seats["LAB-02"].check_in.is_none());
        // Asha checks in at LAB-02 for class 2 and has no file yet: her work is copied back.
        let mut fresh = report("ASHA VERMA", false);
        fresh.round = 1;
        fresh.file_state = FileState::None;
        let reply = hub.report(ip(102), &fresh, day2).unwrap();
        let activity = reply.activity.unwrap();
        assert_eq!((activity.round, activity.restore), (1, Restore::Copying));
        let job = hub.returns["LAB-02"].clone();
        assert!(job
            .source
            .ends_with(r"9 A-23 ASHA VERMA (LAB-01)\Spreadsheet 3_9 A_23_ASHA VERMA.ods"));
        assert_eq!(job.name, "Spreadsheet 3_9 A_23_ASHA VERMA.ods");
        let jobs = hub.returns.clone();
        let body = hub.return_body(&jobs).unwrap();
        assert!(
            body.contains("-Pc 'LAB-02'")
                && body.contains("-Name 'Spreadsheet 3_9 A_23_ASHA VERMA.ods'"),
            "{body}"
        );
        // While it copies, a report does not queue it again.
        hub.report(ip(102), &fresh, day2);
        assert_eq!(hub.returns.len(), 1);
        // The copy fails: Failed, and tried again only after the wait.
        hub.apply_returned(
            &parse_returned("LABRETURN:{\"Pc\":\"LAB-02\",\"Ok\":false,\"Error\":\"off\"}"),
            &jobs,
            day2,
        );
        assert!(hub.returns.is_empty(), "the job is done");
        let reply = hub
            .report(ip(102), &fresh, day2 + chrono::Duration::minutes(1))
            .unwrap();
        assert_eq!(reply.activity.unwrap().restore, Restore::Failed);
        assert!(hub.returns.is_empty());
        let later = day2 + chrono::Duration::minutes(RETRY_MINUTES);
        assert_eq!(
            hub.report(ip(102), &fresh, later)
                .unwrap()
                .activity
                .unwrap()
                .restore,
            Restore::Copying
        );
        // The service restarted while it copied: the job list is gone, so it is queued again.
        hub.returns.clear();
        hub.report(ip(102), &fresh, later);
        assert_eq!(hub.returns.len(), 1);
        let jobs = hub.returns.clone();
        // A result for a student who has since left this PC changes nothing.
        let mut other = jobs.clone();
        if let Some(job) = other.get_mut("LAB-02") {
            job.name = "someone else.ods".into();
        }
        let ok = parse_returned("LABRETURN:{\"Pc\":\"LAB-02\",\"Ok\":true,\"Error\":\"\"}");
        hub.apply_returned(&ok, &other, later);
        assert_eq!(hub.status.seats["LAB-02"].restore, Restore::Copying);
        hub.apply_returned(&ok, &jobs, later);
        assert_eq!(
            hub.report(ip(102), &fresh, later)
                .unwrap()
                .activity
                .unwrap()
                .restore,
            Restore::Done
        );
        // A student with nothing collected starts from the starting file.
        let mut ravi = fresh.clone();
        if let Some(c) = ravi.check_in.as_mut() {
            c.roll = 4;
            c.name = "RAVI".into();
        }
        let reply = hub.report(ip(101), &ravi, later).unwrap();
        assert_eq!(reply.activity.unwrap().restore, Restore::Fresh);
        drop(hub);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

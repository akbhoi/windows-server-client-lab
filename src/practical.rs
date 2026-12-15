//! The daily practical: what the teacher started (`practical.json`, written by the window)
//! and how each seat is doing (`practical-status.json`, written by the service). Each file
//! has one writer, so the window and the service never overwrite each other.

use crate::client_link::{self, Activity, CheckIn, FileState};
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
}

impl PracticalDef {
    /// True when it was ended by hand or its end time has passed.
    pub fn is_over(&self, now: NaiveDateTime) -> bool {
        if self.ended {
            return true;
        }
        let (Some(started), Ok(end)) = (
            self.started,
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

    pub fn activity(&self, now: NaiveDateTime, collected: bool) -> Activity {
        Activity {
            id: self.id.clone(),
            title: self.title.clone(),
            start_file: self.start_file.clone(),
            extension: self.extension.clone(),
            ends_at: self.ends_at.clone(),
            ended: self.is_over(now),
            collected,
        }
    }

    /// Why it cannot start, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        if self.title.trim().is_empty() {
            return Some("Give the practical a name.");
        }
        if !client_link::is_extension(&self.extension) {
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

    /// Starts on a new practical: the current one joins the past ones.
    pub fn switch_to(&mut self, id: &str, folder: String) {
        if !self.id.is_empty() && self.id != id {
            self.past.retain(|p| p != &self.id);
            self.past.insert(0, std::mem::take(&mut self.id));
            self.past.truncate(KEEP_PAST);
        }
        self.id = id.to_string();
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

/// `<drive of SoftwareRoot>\LabWork\Practicals`: the collected work, administrators only.
pub fn work_root(cfg: &LabConfig) -> PathBuf {
    // The drive from the path itself (Windows), else its first two characters, else D:.
    let prefix = Path::new(&cfg.software_root)
        .components()
        .next()
        .and_then(|c| match c {
            std::path::Component::Prefix(p) => Some(p.as_os_str().to_string_lossy().into_owned()),
            _ => None,
        });
    let drive = prefix
        .or_else(|| {
            let start: String = cfg.software_root.chars().take(2).collect();
            (start.len() == 2 && start.ends_with(':')).then_some(start)
        })
        .unwrap_or_else(|| "D:".to_string());
    PathBuf::from(format!(r"{drive}\LabWork\Practicals"))
}

/// The folder for one practical's collected work: "2026-12-15 Spreadsheet 3".
pub fn work_folder(cfg: &LabConfig, def: &PracticalDef) -> PathBuf {
    let date = def
        .started
        .map(|s| s.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let title: String = def
        .title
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
        .join(" ");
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
    fn taking_part_and_past_practicals() {
        let def = PracticalDef {
            computers: vec!["LAB-01".into()],
            ..PracticalDef::default()
        };
        assert!(def.takes_part("lab-01"));
        assert!(!def.takes_part("LAB-02"));
        let mut status = PracticalStatus::default();
        status.switch_to("a", "f".into());
        status.seats.insert("LAB-01".into(), Seat::default());
        status.switch_to("b", "g".into());
        assert_eq!(status.past, vec!["a".to_string()]);
        assert!(status.seats.is_empty());
        status.close();
        assert_eq!(status.past, vec!["b".to_string(), "a".to_string()]);
        assert!(status.id.is_empty());
    }
}

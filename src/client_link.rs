//! What Lab Client (on each lab PC) and the Lab Manager service (on the server) say to each
//! other, over plain HTTP on port [`PORT`] inside the lab network.
//!
//! Lab Client reports every few seconds (`POST /lab-client/report`): who checked in, the state
//! of their practical file, and Submit. The service answers with the sections to choose from
//! and the practical that is running for that PC. The service knows the PC by its fixed
//! address, which students cannot change. Files never travel this way: the server fetches
//! them itself over WinRM, so students get no write access to any server folder.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The port the service listens on (lab network only).
pub const PORT: u16 = 8471;
/// The one path Lab Client posts to.
pub const REPORT_PATH: &str = "/lab-client/report";
/// Asked by each PC's startup script before anyone signs in (`GET`): whether a locked
/// practical or exam is running for it, so the PC signs in as the locked exam account.
pub const MODE_PATH: &str = "/lab-client/mode";
/// Largest request body the service reads.
pub const MAX_BODY: usize = 16 * 1024;
/// Seconds between two reports of a PC.
pub const REPORT_SECONDS: u64 = 5;
/// Roll numbers to choose from.
pub const MAX_ROLL: u8 = 60;
/// The roll numbers offered for `section`: 1 to its size, or to [`MAX_ROLL`] when it has none.
pub fn roll_count(class_sizes: &BTreeMap<String, u8>, section: &str) -> u8 {
    class_sizes
        .get(section)
        .copied()
        .filter(|n| (1..=MAX_ROLL).contains(n))
        .unwrap_or(MAX_ROLL)
}

/// Longest student name.
pub const MAX_NAME: usize = 60;

/// Who says they sit at the PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct CheckIn {
    /// For example "9 A": one of the sections set in Settings.
    pub section: String,
    pub roll: u8,
    /// Capital letters, tidied by [`tidy_name`].
    pub name: String,
    /// The practical this check-in belongs to.
    pub activity: String,
}

impl CheckIn {
    /// "9 A-23 ASHA VERMA": how the seat is shown and the folder the work is collected into.
    pub fn label(&self) -> String {
        format!("{}-{} {}", self.section, self.roll, self.name)
    }
}

/// The state of the student's file on the PC.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FileState {
    /// Not checked in, or the file was not made yet.
    #[default]
    None,
    /// Open in its program (a lock is held on it).
    Open,
    /// Saved and closed.
    Saved,
    /// The student pressed Submit.
    Submitted,
}

/// What Lab Client sends.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Report {
    pub version: String,
    pub check_in: Option<CheckIn>,
    pub file_state: FileState,
    /// When the file was last saved, "HH:MM" on the PC's clock.
    pub saved_at: String,
    /// True once the student pressed Submit for `check_in.activity`.
    pub submitted: bool,
    /// The class `check_in` belongs to ([`Activity::round`]); a check-in from another class of
    /// the same practical is not taken.
    pub round: u32,
    /// The PC is signed in as the exam account (it was started during a locked practical), so
    /// it needs a restart to get the student's normal desktop back.
    pub exam_account: bool,
}

/// A daily practical or an exam: the same steps, different folders and words.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ActivityKind {
    #[default]
    Practical,
    Exam,
}

impl ActivityKind {
    /// "practical" or "exam", for sentences.
    pub fn noun(self) -> &'static str {
        match self {
            ActivityKind::Practical => "practical",
            ActivityKind::Exam => "exam",
        }
    }

    /// "Practical" or "Exam": the folder on the PC (`<StudentFiles>\<folder>\<id>`).
    pub fn folder(self) -> &'static str {
        match self {
            ActivityKind::Practical => "Practical",
            ActivityKind::Exam => "Exam",
        }
    }
}

/// A practical as Lab Client needs to know it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Activity {
    pub id: String,
    pub kind: ActivityKind,
    pub title: String,
    /// The file to copy from `\\<server>\Software\Practicals\<id>\`, or empty for a blank file.
    pub start_file: String,
    /// The extension of the student's file, without the dot ("docx", "ods", ...).
    pub extension: String,
    /// "HH:MM" on the server's clock, or empty for no set end.
    pub ends_at: String,
    /// The teacher ended it (or its time passed): save, close, and wait for collection.
    pub ended: bool,
    /// The server has this PC's work: Lab Client may delete its copy.
    pub collected: bool,
    /// 0 for the first class; each Resume (a later class of the same practical) adds 1. A
    /// check-in kept on the PC from an earlier class does not count for this one.
    pub round: u32,
    /// For this PC's check-in in a later class: whether the student's work from an earlier
    /// class is being copied back to the PC.
    pub restore: Restore,
    /// A website practical: Lab Client opens this address in Edge's kiosk mode (one tab, no
    /// address bar) instead of a file, without a check-in. Empty for a file practical.
    pub url: String,
    /// Full screen: Lab Client and the student's program cover the whole screen until the
    /// practical has ended and the work is collected. A PC started while it runs signs in as the exam account.
    pub locked: bool,
}

impl Activity {
    pub fn is_website(&self) -> bool {
        !self.url.is_empty()
    }
}

/// The answer to [`MODE_PATH`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ModeReply {
    /// Sign in as the locked exam account.
    pub locked: bool,
    /// The running practical or exam, for the PC's log.
    pub title: String,
}

/// Where a student's file comes from in a later class of a practical ([`Activity::round`] > 0).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Restore {
    /// Not decided yet (no check-in here, or a server older than 2.2.0).
    #[default]
    Unknown,
    /// Nothing collected from this student yet: start from the starting file (or a blank one).
    Fresh,
    /// The server is copying the student's last collected file to this PC.
    Copying,
    /// The file is on the PC.
    Done,
    /// The copy failed; the server tries again in a few minutes.
    Failed,
}

/// What the service answers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Reply {
    /// This PC's name as the server knows it.
    pub pc: String,
    pub server: String,
    pub sections: Vec<String>,
    /// How many students each section has: the roll numbers offered are 1 to this. A section
    /// that is missing here (or a server older than 2.1.0) offers 1 to [`MAX_ROLL`].
    pub class_sizes: BTreeMap<String, u8>,
    /// The practical this PC takes part in, if any.
    pub activity: Option<Activity>,
    /// Practicals whose folders this PC may delete (collected, or ended long ago).
    pub cleanup: Vec<String>,
}

/// Turns what the student typed into the stored name: capital letters, single spaces, only
/// letters, spaces, dots and hyphens. `None` when nothing usable is left or it is too long.
pub fn tidy_name(typed: &str) -> Option<String> {
    let words: Vec<String> = typed.split_whitespace().map(|w| w.to_uppercase()).collect();
    let name = words.join(" ");
    let allowed = |c: char| c.is_alphabetic() || c == ' ' || c == '.' || c == '-';
    if name.is_empty()
        || name.chars().count() > MAX_NAME
        || !name.chars().all(allowed)
        || !name.chars().any(char::is_alphabetic)
    {
        return None;
    }
    Some(name)
}

/// A section as set in Settings: letters, digits, spaces and hyphens, at most 12 characters.
pub fn is_section(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 12
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
}

/// A practical id: the date, time and a short tidy title, safe as a folder name on both sides.
pub fn is_activity_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// File extensions a practical file may have.
pub const EXTENSIONS: [&str; 11] = [
    "docx", "xlsx", "pptx", "accdb", "odt", "ods", "odp", "odb", "txt", "java", "py",
];

pub fn is_extension(text: &str) -> bool {
    EXTENSIONS.contains(&text)
}

/// Longest web address a website practical may have.
pub const MAX_URL: usize = 2000;

/// A web address for a website practical: `http://` or `https://`, a host name, and only
/// printable ASCII without spaces, quotes or angle brackets (it goes on Edge's command line).
pub fn is_web_address(text: &str) -> bool {
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let Some(rest) = rest else {
        return false;
    };
    // No user name before the host ("user@host"): only a host name or address and a port.
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    text.len() <= MAX_URL
        && !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        && host.chars().any(|c| c.is_ascii_alphabetic() || c == '.')
        && text
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`'))
}

/// The host name of a web address (no port), lower case: `www.example.org`.
pub fn web_host(url: &str) -> Option<String> {
    if !is_web_address(url) {
        return None;
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let name = host.split(':').next()?;
    Some(name.to_ascii_lowercase())
}

/// The student's file name: "Spreadsheet 3_9 A_23_ASHA VERMA.ods". Only characters that are
/// valid in Windows file names: the title is tidied the same way as a name.
pub fn work_file_name(activity: &Activity, check_in: &CheckIn) -> String {
    let title: String = activity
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
    format!(
        "{}_{}_{}_{}.{}",
        if title.is_empty() {
            activity.kind.folder()
        } else {
            &title
        },
        check_in.section.trim(),
        check_in.roll,
        check_in.name,
        activity.extension
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_tidied_into_capitals() {
        assert_eq!(tidy_name("  asha   verma "), Some("ASHA VERMA".into()));
        assert_eq!(tidy_name("d'souza"), None);
        assert_eq!(tidy_name("Mary-Ann J. Rao"), Some("MARY-ANN J. RAO".into()));
        assert_eq!(tidy_name(" . - "), None);
        assert_eq!(tidy_name(""), None);
        assert_eq!(tidy_name(&"a".repeat(61)), None);
        // Names in other scripts are kept (they have no capitals).
        assert_eq!(tidy_name("राम  कुमार"), Some("राम कुमार".into()));
        assert_eq!(tidy_name("x/../y"), None);
    }

    #[test]
    fn web_addresses_are_checked() {
        assert!(is_web_address("https://forms.example.org/quiz?id=7#top"));
        assert!(is_web_address("http://192.168.10.10:8080/test"));
        assert!(!is_web_address("ftp://example.org"));
        assert!(!is_web_address("https://"));
        assert!(!is_web_address("https://exa mple.org"));
        assert!(!is_web_address("https://example.org/\"x"));
        assert!(!is_web_address("https://user@example.org/"));
        assert!(!is_web_address("https://example.org/ --kiosk"));
        assert!(!is_web_address("example.org"));
        assert_eq!(
            web_host("https://Forms.Example.org:443/q").as_deref(),
            Some("forms.example.org")
        );
        assert_eq!(web_host("nothing"), None);
    }

    #[test]
    fn sections_ids_and_extensions() {
        assert!(is_section("9 A"));
        assert!(is_section("10-B"));
        assert!(!is_section(""));
        assert!(!is_section("9/A"));
        assert!(is_activity_id("2026-12-15_1040_Spreadsheet-3"));
        assert!(!is_activity_id("..\\x"));
        assert!(is_extension("ods"));
        assert!(!is_extension("exe"));
    }

    #[test]
    fn work_file_names_identify_the_student() {
        let activity = Activity {
            id: "x".into(),
            title: "Spreadsheet: 3/4".into(),
            extension: "ods".into(),
            ..Activity::default()
        };
        let who = CheckIn {
            section: "9 A".into(),
            roll: 23,
            name: "ASHA VERMA".into(),
            activity: "x".into(),
        };
        assert_eq!(
            work_file_name(&activity, &who),
            "Spreadsheet 3 4_9 A_23_ASHA VERMA.ods"
        );
        assert_eq!(who.label(), "9 A-23 ASHA VERMA");
    }

    #[test]
    fn json_keys_are_pascal_case() {
        let report = serde_json::to_value(Report {
            check_in: Some(CheckIn {
                section: "9 A".into(),
                roll: 1,
                name: "A".into(),
                activity: "x".into(),
            }),
            ..Report::default()
        })
        .unwrap();
        for key in ["Version", "CheckIn", "FileState", "SavedAt", "Submitted"] {
            assert!(report.get(key).is_some(), "{key}");
        }
        assert_eq!(report["FileState"], "None");
        assert_eq!(report["CheckIn"]["Roll"], 1);
        let reply = serde_json::to_value(Reply::default()).unwrap();
        for key in ["Pc", "Server", "Sections", "Activity", "Cleanup"] {
            assert!(reply.get(key).is_some(), "{key}");
        }
        let activity = serde_json::to_value(Activity {
            round: 2,
            restore: Restore::Copying,
            ..Activity::default()
        })
        .unwrap();
        assert_eq!(activity["Round"], 2);
        assert_eq!(activity["Restore"], "Copying");
    }
}

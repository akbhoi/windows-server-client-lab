//! What the school screen and the home screen show, and what Lab Client remembers so that a
//! restart does not end a practical.
//!
//! `home.json`, the school's logo and the program icons next to `lab-client.exe` are written by the startup script
//! (`Update-LabHome`), where students cannot change them.

use crate::Shared;
use chrono::{DateTime, Local};
use lab_manager::client_link::Reply;
use lab_manager::config;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const HOME_FILE: &str = "home.json";
/// The school's logo next to it, when one is set.
pub const LOGO_FILE: &str = "logo.png";
/// The folder next to it with a shortcut and a picture for each program.
const ICONS_DIR: &str = "Icons";
/// The running full-screen practical, kept in the student files folder.
const RUNNING_FILE: &str = ".lab-client.json";
/// A practical kept longer than this is not taken up again: its class is over.
const KEEP_HOURS: i64 = 12;

/// One program button.
#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Program {
    pub name: String,
    /// File names in [`ICONS_DIR`]; the picture may be empty.
    pub shortcut: String,
    pub icon: String,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct HomeInfo {
    pub school_name: String,
    #[serde(deserialize_with = "config::one_or_many")]
    pub programs: Vec<Program>,
    #[serde(deserialize_with = "config::one_or_many")]
    pub websites: Vec<config::HomeWebsite>,
}

impl HomeInfo {
    /// The folder of `lab-client.exe`.
    pub fn folder() -> Result<PathBuf, String> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot find Lab Client: {e}"))?;
        exe.parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "cannot find Lab Client's folder".into())
    }

    pub fn load(folder: &Path) -> Result<Self, String> {
        config::load_json(&folder.join(HOME_FILE))
    }
}

/// A shortcut or picture of the home screen: only a plain file name, never a path elsewhere.
pub fn icons_file(folder: &Path, name: &str) -> Option<PathBuf> {
    let plain = !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.contains("..");
    plain.then(|| folder.join(ICONS_DIR).join(name))
}

/// An entry of the student files page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
}

/// The files and folders in `dir`, folders first, without hidden files and Office's and
/// LibreOffice's lock files.
pub fn list_folder(dir: &Path) -> Result<Vec<Entry>, String> {
    let problem = |e: std::io::Error| format!("Cannot open {}: {e}", dir.display());
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(problem)? {
        let entry = entry.map_err(problem)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(['.', '~']) || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let kind = entry.file_type().map_err(problem)?;
        entries.push(Entry {
            name,
            path: entry.path(),
            folder: kind.is_dir(),
        });
    }
    entries.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    Ok(entries)
}

/// Shuts the PC down or restarts it. Programs with unsaved work get to ask about it.
pub fn power(restart: bool) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("only on Windows".into());
    }
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot is not set")?;
    let mut command = Command::new(PathBuf::from(system).join(r"System32\shutdown.exe"));
    command.args([if restart { "/r" } else { "/s" }, "/t", "0"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let status = command
        .status()
        .map_err(|e| format!("Windows did not start shutdown.exe: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Windows refused ({status}). Tell your teacher."))
    }
}

/// The server's last answer while a full-screen practical runs.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Running {
    saved_at: DateTime<Local>,
    reply: Reply,
}

/// Keeps the running full-screen practical on the PC, or forgets it when it is over, so a
/// restart without the server does not open the home screen in the middle of it.
pub fn remember(shared: &mut Shared, files: &Path) -> Result<(), String> {
    let path = files.join(RUNNING_FILE);
    let running = shared
        .locked_activity()
        .is_some()
        .then(|| shared.reply.clone())
        .flatten();
    if running == shared.remembered && (running.is_some() || !path.exists()) {
        return Ok(());
    }
    match &running {
        Some(reply) => config::save_json(
            &path,
            &Running {
                saved_at: Local::now(),
                reply: reply.clone(),
            },
        )?,
        None => match fs::remove_file(&path) {
            Ok(()) => {}
            // The student deleted it: gone is what we want.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot delete {}: {e}", path.display())),
        },
    }
    shared.remembered = running;
    Ok(())
}

/// The practical that was running when the PC went off, if it was not long ago.
pub fn recall(files: &Path) -> Option<Reply> {
    let path = files.join(RUNNING_FILE);
    if !path.exists() {
        return None;
    }
    match config::load_json::<Running>(&path) {
        Ok(running) => {
            let age = Local::now().signed_duration_since(running.saved_at);
            (age.num_hours() < KEEP_HOURS).then_some(running.reply)
        }
        Err(e) => {
            // The server says soon enough what is running.
            eprintln!("Lab Client: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_manager::client_link::Activity;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lab-home-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_startup_scripts_list_is_read() {
        let dir = temp("info");
        // PowerShell 5.1 writes a byte order mark.
        fs::write(
            dir.join(HOME_FILE),
            "\u{feff}{\"SchoolName\":\"Test School\",\"Programs\":[{\"Name\":\"Writer\",\"Shortcut\":\"01.lnk\",\"Icon\":\"\"}],\"Websites\":{\"Name\":\"Khan Academy\",\"Url\":\"https://www.khanacademy.org\"}}",
        )
        .unwrap();
        let info = HomeInfo::load(&dir).unwrap();
        assert_eq!(info.school_name, "Test School");
        assert_eq!(info.programs[0].shortcut, "01.lnk");
        assert_eq!(info.websites[0].url, "https://www.khanacademy.org");
        assert!(icons_file(&dir, "01.lnk").is_some());
        for bad in ["", "..", r"..\x.lnk", r"C:\x.lnk", "a/b"] {
            assert!(icons_file(&dir, bad).is_none(), "{bad}");
        }
        let script = config::SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabStartup.ps1")
            .unwrap()
            .1;
        for text in [
            "SchoolName =",
            "Programs =",
            "Websites =",
            "Url =",
            "Name =",
            "Shortcut =",
            "Icon =",
            "'home.json'",
            "'Icons'",
        ] {
            assert!(script.contains(text), "{text}");
        }
    }

    #[test]
    fn folders_come_first_and_hidden_files_are_left_out() {
        let dir = temp("list");
        fs::create_dir(dir.join("Practical")).unwrap();
        for name in ["b.odt", "A.docx", ".lab-client.json", "~$A.docx"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        let names: Vec<String> = list_folder(&dir)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["Practical", "A.docx", "b.odt"]);
        assert!(list_folder(&dir.join("missing")).is_err());
    }

    #[test]
    fn a_running_practical_is_kept_until_it_is_over() {
        let dir = temp("running");
        let reply = |locked, ended| Reply {
            pc: "LAB-01".into(),
            activity: Some(Activity {
                id: "p".into(),
                locked,
                ended,
                ..Activity::default()
            }),
            ..Reply::default()
        };
        let mut shared = Shared::default();
        remember(&mut shared, &dir).unwrap();
        assert!(recall(&dir).is_none(), "nothing running");
        shared.reply = Some(reply(true, false));
        remember(&mut shared, &dir).unwrap();
        assert_eq!(recall(&dir), shared.reply);
        shared.reply = Some(reply(true, true));
        remember(&mut shared, &dir).unwrap();
        assert!(recall(&dir).is_none(), "over");
        shared.reply = Some(reply(false, false));
        remember(&mut shared, &dir).unwrap();
        assert!(recall(&dir).is_none(), "not a full-screen one");
        shared.reply = Some(reply(true, false));
        remember(&mut shared, &dir).unwrap();
        fs::remove_file(dir.join(RUNNING_FILE)).unwrap();
        shared.reply = Some(reply(true, true));
        remember(&mut shared, &dir).unwrap();
        assert!(shared.remembered.is_none(), "deleted by the student");
        let old = Running {
            saved_at: Local::now() - chrono::Duration::hours(KEEP_HOURS + 1),
            reply: reply(true, false),
        };
        config::save_json(&dir.join(RUNNING_FILE), &old).unwrap();
        assert!(recall(&dir).is_none(), "yesterday's");
    }
}

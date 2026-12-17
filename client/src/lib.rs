//! Lab Client: runs on every lab PC as the signed-in student, only as an icon in the
//! notification area. When the teacher starts a practical, it asks who is sitting there
//! (section, roll number, name), gives the student their own copy of the practical file in
//! `<StudentFiles>\Practical\<id>`, and tells the Lab Manager service on the server how the
//! work is going. The server collects the files itself; Lab Client never sends files.
//!
//! It has no Close, Quit or Exit: closing the window only hides it.

mod ui;

use chrono::{DateTime, Local};
use lab_manager::client_link::{
    self, Activity, ActivityKind, CheckIn, FileState, Reply, Report, PORT, REPORT_PATH,
    REPORT_SECONDS,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The name used for the single-instance mutex and the show event.
pub const APP: &str = "LabClient";
/// The file next to the student's work that remembers the check-in.
const LOCAL_FILE: &str = "checkin.json";

/// Command line: `lab-client.exe --server SERVER01 --files C:\StudentFiles [--port 8471]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub server: String,
    pub files: PathBuf,
    pub port: u16,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut server = None;
    let mut files = None;
    let mut port = PORT;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--server" => server = Some(value()?),
            "--files" => files = Some(PathBuf::from(value()?)),
            "--port" => {
                port = value()?
                    .parse()
                    .map_err(|_| "--port needs a number".to_string())?;
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let server = server.ok_or("--server is missing")?;
    if server.is_empty()
        || !server
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(format!("\"{server}\" is not a server name"));
    }
    Ok(Args {
        server,
        files: files.unwrap_or_else(|| PathBuf::from(r"C:\StudentFiles")),
        port,
    })
}

/// What Lab Client remembers on the PC for one practical (survives a restart).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct LocalWork {
    pub check_in: CheckIn,
    /// Practical or exam: which folder the work is in.
    #[serde(default)]
    pub kind: ActivityKind,
    /// The student's file name in the practical folder.
    pub file: String,
    pub submitted: bool,
    /// "HH:MM" when Submit was pressed.
    #[serde(default)]
    pub submitted_at: String,
}

/// `<StudentFiles>\Practical\<id>` or `<StudentFiles>\Exam\<id>`.
pub fn work_dir(files: &Path, kind: ActivityKind, id: &str) -> PathBuf {
    files.join(kind.folder()).join(id)
}

impl LocalWork {
    pub fn dir(&self, files: &Path) -> PathBuf {
        work_dir(files, self.kind, &self.check_in.activity)
    }
}

fn load_local(files: &Path, activity: &Activity) -> Option<LocalWork> {
    let path = work_dir(files, activity.kind, &activity.id).join(LOCAL_FILE);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_local(files: &Path, work: &LocalWork) -> Result<(), String> {
    let path = work.dir(files).join(LOCAL_FILE);
    let json = serde_json::to_string_pretty(work).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Which page the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Main,
    /// "What is running now": connection, practical, file.
    Status,
    Help,
    About,
}

/// Everything the network thread and the window share.
#[derive(Default)]
pub struct Shared {
    pub reply: Option<Reply>,
    /// Why the last report failed; empty when it worked.
    pub problem: String,
    pub reported_once: bool,
    pub work: Option<LocalWork>,
    pub file_state: FileState,
    pub saved_at: String,
    pub page: Page,
    /// The window should come to the front (the network thread asks, the window does it).
    pub show: bool,
    /// The practical whose check-in was already shown, so it pops up once.
    shown_for: Option<String>,
    /// The practical whose "time is up" was already shown.
    told_time_up: Option<String>,
}

impl Shared {
    pub fn activity(&self) -> Option<&Activity> {
        self.reply.as_ref().and_then(|r| r.activity.as_ref())
    }
}

pub type SharedState = Arc<Mutex<Shared>>;

pub fn lock(shared: &SharedState) -> MutexGuard<'_, Shared> {
    // A panic elsewhere leaves the data usable: take it anyway.
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The state of the student's file: open in its program, saved, or not there yet.
fn file_state(dir: &Path, name: &str) -> (FileState, String) {
    let path = dir.join(name);
    let Ok(meta) = fs::metadata(&path) else {
        return (FileState::None, String::new());
    };
    let saved_at = meta
        .modified()
        .ok()
        .map(|t| DateTime::<Local>::from(t).format("%H:%M").to_string())
        .unwrap_or_default();
    // LibreOffice keeps a lock file next to an open document; Office keeps an owner file.
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lock_files = [
        format!(".~lock.{name}#"),
        // Office replaces the first two characters (not bytes) of the name.
        format!("~${}", name.chars().skip(2).collect::<String>()),
        // Access keeps "<name>.laccdb" next to an open database.
        format!("{stem}.laccdb"),
    ];
    let open = lock_files.iter().any(|f| dir.join(f).exists()) || is_locked(&path);
    let state = if open {
        FileState::Open
    } else {
        FileState::Saved
    };
    (state, saved_at)
}

/// True when another program holds the file without sharing it (Office, Notepad++ ...).
#[cfg(windows)]
fn is_locked(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    match fs::OpenOptions::new().read(true).share_mode(0).open(path) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
    }
}

#[cfg(not(windows))]
fn is_locked(_path: &Path) -> bool {
    false
}

/// The report for the server from what is known now.
fn build_report(shared: &mut Shared, files: &Path) -> Report {
    let current = shared.activity().map(|a| a.id.clone());
    if let (Some(work), Some(id)) = (&shared.work, &current) {
        if &work.check_in.activity != id {
            shared.work = None;
        }
    }
    let (state, saved_at) = match &shared.work {
        Some(work) => file_state(&work.dir(files), &work.file),
        None => (FileState::None, String::new()),
    };
    shared.file_state = state;
    shared.saved_at = saved_at.clone();
    let submitted = shared.work.as_ref().is_some_and(|w| w.submitted);
    Report {
        version: env!("CARGO_PKG_VERSION").to_string(),
        check_in: shared.work.as_ref().map(|w| w.check_in.clone()),
        file_state: if submitted {
            FileState::Submitted
        } else {
            state
        },
        saved_at,
        submitted,
    }
}

/// Takes the server's answer: picks up an earlier check-in (after a restart), asks the
/// window to show the check-in or "time is up" once, and deletes old practical folders.
fn take_reply(shared: &mut Shared, files: &Path, reply: Reply) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(activity) = &reply.activity {
        if shared.work.is_none() && client_link::is_activity_id(&activity.id) {
            shared.work = load_local(files, activity);
        }
        let checked_in = shared.work.is_some();
        if !activity.ended && !checked_in && shared.shown_for.as_deref() != Some(&activity.id) {
            shared.shown_for = Some(activity.id.clone());
            shared.page = Page::Main;
            shared.show = true;
        }
        let submitted = shared.work.as_ref().is_some_and(|w| w.submitted);
        if activity.ended
            && checked_in
            && !submitted
            && shared.told_time_up.as_deref() != Some(&activity.id)
        {
            shared.told_time_up = Some(activity.id.clone());
            shared.page = Page::Main;
            shared.show = true;
        }
    }
    let current = reply.activity.as_ref().map(|a| a.id.as_str());
    for id in &reply.cleanup {
        if Some(id.as_str()) == current || !client_link::is_activity_id(id) {
            continue;
        }
        // The server keeps no kind for past ids: look in both folders.
        for kind in [ActivityKind::Practical, ActivityKind::Exam] {
            let dir = work_dir(files, kind, id);
            if dir.is_dir() {
                if let Err(e) = fs::remove_dir_all(&dir) {
                    problems.push(format!("cannot delete {}: {e}", dir.display()));
                }
            }
        }
        if shared
            .work
            .as_ref()
            .is_some_and(|w| &w.check_in.activity == id)
        {
            shared.work = None;
        }
    }
    shared.reply = Some(reply);
    problems
}

/// Sends one report and takes the answer.
fn report_once(agent: &ureq::Agent, args: &Args, shared: &SharedState) -> Result<(), String> {
    let report = build_report(&mut lock(shared), &args.files);
    let body = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    let url = format!("http://{}:{}{REPORT_PATH}", args.server, args.port);
    let mut response = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .send(body.as_str())
        .map_err(|e| format!("cannot reach {}: {e}", args.server))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("no answer from {}: {e}", args.server))?;
    let reply: Reply =
        serde_json::from_str(&text).map_err(|e| format!("unexpected answer: {e}"))?;
    let problems = take_reply(&mut lock(shared), &args.files, reply);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

/// Reports to the server every few seconds, for as long as the program runs. After each
/// report `wake(show)` is called; `show` is true when the window should come to the front.
pub fn spawn_reporter(args: Args, shared: SharedState, wake: impl Fn(bool) + Send + 'static) {
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .build()
            .into();
        loop {
            let outcome = report_once(&agent, &args, &shared);
            let show = {
                let mut state = lock(&shared);
                state.reported_once = true;
                state.problem = outcome.err().unwrap_or_default();
                state.show
            };
            wake(show);
            std::thread::sleep(Duration::from_secs(REPORT_SECONDS));
        }
    });
}

/// Check-in: makes the student's file (a copy of the starting file, or an empty one), keeps
/// the check-in next to it, and opens it. Returns the file's path.
pub fn check_in(
    args: &Args,
    activity: &Activity,
    section: &str,
    roll: u8,
    typed_name: &str,
) -> Result<LocalWork, String> {
    let name = client_link::tidy_name(typed_name)
        .ok_or("Write your full name with letters only (dots and hyphens are allowed).")?;
    if !client_link::is_activity_id(&activity.id) || !client_link::is_extension(&activity.extension)
    {
        return Err(format!(
            "The {} from the server is not valid. Tell your teacher.",
            activity.kind.noun()
        ));
    }
    let check_in = CheckIn {
        section: section.to_string(),
        roll,
        name,
        activity: activity.id.clone(),
    };
    let dir = work_dir(&args.files, activity.kind, &activity.id);
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let file = client_link::work_file_name(activity, &check_in);
    let target = dir.join(&file);
    if !target.exists() {
        if activity.start_file.is_empty() {
            fs::write(&target, blank_file(&activity.extension))
                .map_err(|e| format!("cannot create {}: {e}", target.display()))?;
        } else {
            let source = start_file_path(args, activity)?;
            fs::copy(&source, &target).map_err(|e| {
                format!(
                    "cannot copy the starting file from {}: {e}",
                    source.display()
                )
            })?;
        }
    }
    let work = LocalWork {
        check_in,
        kind: activity.kind,
        file,
        submitted: false,
        submitted_at: String::new(),
    };
    save_local(&args.files, &work)?;
    Ok(work)
}

/// An empty Access database (Access 2016 format), made with Jackcess's blank template.
const BLANK_ACCDB: &[u8] = include_bytes!("../assets/blank.accdb");
/// An empty LibreOffice Base database (embedded Firebird), saved by LibreOffice 24.2.
const BLANK_ODB: &[u8] = include_bytes!("../assets/blank.odb");

/// The contents of a new blank file. Documents, sheets and slides start as an empty file, which
/// Office and LibreOffice open as a new document of their kind; a database cannot, so Access
/// and Base get an empty database.
pub fn blank_file(extension: &str) -> &'static [u8] {
    match extension {
        "accdb" => BLANK_ACCDB,
        "odb" => BLANK_ODB,
        _ => b"",
    }
}

/// The program that opens a practical file, by its App Paths name, so Windows does not ask
/// which program to use when both Office and LibreOffice are installed. `None`: the file's
/// usual program.
pub fn program_for(extension: &str) -> Option<&'static str> {
    match extension {
        "docx" => Some("WINWORD.EXE"),
        "xlsx" => Some("EXCEL.EXE"),
        "pptx" => Some("POWERPNT.EXE"),
        "accdb" => Some("MSACCESS.EXE"),
        "odt" | "ods" | "odp" | "odb" => Some("soffice.exe"),
        _ => None,
    }
}

/// `\\SERVER01\Software\Practicals\<id>\<file>`, after checking the file name.
fn start_file_path(args: &Args, activity: &Activity) -> Result<PathBuf, String> {
    let name = &activity.start_file;
    let plain = !name.is_empty() && !name.contains(['\\', '/', ':']) && name != "." && name != "..";
    if !plain {
        return Err("The practical's starting file name is not valid. Tell your teacher.".into());
    }
    Ok(PathBuf::from(format!(
        r"\\{}\Software\Practicals\{}\{}",
        args.server, activity.id, name
    )))
}

/// Marks the work as submitted (the next report tells the server, which collects it).
pub fn submit(args: &Args, work: &mut LocalWork) -> Result<(), String> {
    work.submitted = true;
    work.submitted_at = Local::now().format("%H:%M").to_string();
    save_local(&args.files, work)
}

/// Opens the student's file in its program.
pub fn open_work(args: &Args, work: &LocalWork) -> Result<(), String> {
    let path = work.dir(&args.files).join(&work.file);
    if !path.exists() {
        return Err(format!("{} is missing.", path.display()));
    }
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some(program) = program_for(&extension) {
        match open_with(program, &path) {
            Ok(()) => return Ok(()),
            // Not installed (or not registered): fall back to the file's usual program.
            Err(e) => eprintln!("{program} did not start ({e}); opening with the usual program"),
        }
    }
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open {}: {e}", path.display()))
}

/// Starts `program` (found through App Paths, as the Run box does) with the file.
#[cfg(windows)]
fn open_with(program: &str, path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let verb = wide("open".as_ref());
    let file = wide(program.as_ref());
    // The file names never contain quotes (`tidy_name`, `is_activity_id`), so quoting is enough.
    // Built as an OsString, so the path reaches ShellExecuteW without a lossy conversion.
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(path.as_os_str());
    quoted.push("\"");
    let parameters = wide(&quoted);
    // SAFETY: every pointer is a NUL-terminated UTF-16 string that lives until the call returns.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value above 32 when it worked.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!("error {}", result as isize))
    }
}

#[cfg(not(windows))]
fn open_with(program: &str, _path: &Path) -> Result<(), String> {
    Err(format!("{program}: only on Windows"))
}

/// Starts Lab Client: one per signed-in user, window hidden until it is needed.
pub fn run() -> Result<(), String> {
    let args = parse_args(std::env::args().skip(1))?;
    let _instance = match lab_manager::tray::claim(APP) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return Ok(()),
        Err(e) => {
            eprintln!("single-instance check failed: {e}");
            None
        }
    };
    ui::run(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lab-client-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn activity(id: &str) -> Activity {
        Activity {
            id: id.into(),
            title: "Sheet 3".into(),
            extension: "ods".into(),
            ..Activity::default()
        }
    }

    #[test]
    fn arguments() {
        let args =
            parse_args(["--server", "SERVER01", "--files", "D:\\x"].map(String::from)).unwrap();
        assert_eq!(args.server, "SERVER01");
        assert_eq!(args.port, PORT);
        assert!(parse_args(["--server", "a b"].map(String::from)).is_err());
        assert!(parse_args(["--files", "x"].map(String::from)).is_err());
        assert!(parse_args(["--bogus"].map(String::from)).is_err());
    }

    #[test]
    fn check_in_makes_the_file_and_survives_a_restart() {
        let files = temp("checkin");
        let args = Args {
            server: "SERVER01".into(),
            files: files.clone(),
            port: PORT,
        };
        let a = activity("2026-12-15_104000_Sheet-3");
        assert!(check_in(&args, &a, "9 A", 23, "d'souza").is_err());
        let mut work = check_in(&args, &a, "9 A", 23, " asha  verma").unwrap();
        assert_eq!(work.file, "Sheet 3_9 A_23_ASHA VERMA.ods");
        let dir = work_dir(&files, a.kind, &a.id);
        assert!(dir.join(&work.file).is_file());
        // After a restart the check-in is read back when the server names the practical.
        let mut shared = Shared::default();
        let reply = Reply {
            activity: Some(a.clone()),
            ..Reply::default()
        };
        take_reply(&mut shared, &files, reply.clone());
        assert_eq!(shared.work.as_ref().unwrap().check_in.name, "ASHA VERMA");
        assert!(!shared.show, "already checked in: no pop-up");
        let report = build_report(&mut shared, &files);
        assert_eq!(report.file_state, FileState::Saved);
        assert!(!report.submitted);
        submit(&args, &mut work).unwrap();
        shared.work = load_local(&files, &a);
        let report = build_report(&mut shared, &files);
        assert!(report.submitted);
        assert_eq!(report.file_state, FileState::Submitted);
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn databases_start_as_empty_databases_and_open_in_their_program() {
        let files = temp("blank");
        let args = Args {
            server: "SERVER01".into(),
            files: files.clone(),
            port: PORT,
        };
        for (ext, magic) in [
            ("accdb", &b"\0\x01\0\0Standard ACE DB"[..]),
            ("odb", &b"PK\x03\x04"[..]),
            ("docx", &b""[..]),
        ] {
            let mut a = activity(&format!("2026-12-16_090000_Data-{ext}"));
            a.extension = ext.into();
            let work = check_in(&args, &a, "9 A", 1, "ravi").unwrap();
            let path = work.dir(&files).join(&work.file);
            let data = fs::read(&path).unwrap();
            assert!(data.starts_with(magic), "{ext}");
            assert_eq!(data.is_empty(), magic.is_empty(), "{ext}");
            // Access's lock file means the database is open.
            if ext == "accdb" {
                assert_eq!(
                    file_state(&work.dir(&files), &work.file).0,
                    FileState::Saved
                );
                let stem = work.file.trim_end_matches(".accdb");
                fs::write(work.dir(&files).join(format!("{stem}.laccdb")), b"").unwrap();
                assert_eq!(file_state(&work.dir(&files), &work.file).0, FileState::Open);
            }
        }
        let odb = String::from_utf8_lossy(blank_file("odb"));
        assert!(odb.contains("application/vnd.oasis.opendocument.base"));
        // The embedded database's folder: without it the first open fails ("No storage").
        assert!(odb.contains("database/"));
        assert_eq!(program_for("docx"), Some("WINWORD.EXE"));
        assert_eq!(program_for("accdb"), Some("MSACCESS.EXE"));
        assert_eq!(program_for("odb"), Some("soffice.exe"));
        assert_eq!(program_for("py"), None);
        for ext in client_link::EXTENSIONS {
            assert!(blank_file(ext).is_empty() == !matches!(ext, "accdb" | "odb"));
        }
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn exam_work_goes_into_the_exam_folder() {
        let files = temp("exam");
        let args = Args {
            server: "SERVER01".into(),
            files: files.clone(),
            port: PORT,
        };
        let mut a = activity("2026-12-15_090000_Practical-Exam");
        a.kind = ActivityKind::Exam;
        let work = check_in(&args, &a, "10 A", 4, "ravi").unwrap();
        assert!(work_dir(&files, ActivityKind::Exam, &a.id)
            .join(&work.file)
            .is_file());
        assert!(!work_dir(&files, ActivityKind::Practical, &a.id).exists());
        let mut shared = Shared::default();
        take_reply(
            &mut shared,
            &files,
            Reply {
                activity: Some(a),
                ..Reply::default()
            },
        );
        assert_eq!(shared.work.unwrap().kind, ActivityKind::Exam);
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn pops_up_once_and_cleans_up_old_practicals() {
        let files = temp("popup");
        let mut shared = Shared::default();
        let a = activity("2026-12-15_104000_Sheet-3");
        let reply = Reply {
            activity: Some(a.clone()),
            cleanup: vec!["old_1".into(), "..".into()],
            ..Reply::default()
        };
        fs::create_dir_all(work_dir(&files, ActivityKind::Practical, "old_1")).unwrap();
        fs::create_dir_all(work_dir(&files, ActivityKind::Exam, "old_1")).unwrap();
        take_reply(&mut shared, &files, reply.clone());
        assert!(shared.show);
        assert!(!work_dir(&files, ActivityKind::Practical, "old_1").exists());
        assert!(!work_dir(&files, ActivityKind::Exam, "old_1").exists());
        shared.show = false;
        take_reply(&mut shared, &files, reply);
        assert!(!shared.show, "shown once per practical");
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn start_file_names_are_checked() {
        let args = Args {
            server: "SERVER01".into(),
            files: PathBuf::from("x"),
            port: PORT,
        };
        let mut a = activity("p");
        a.start_file = r"..\secret".into();
        assert!(start_file_path(&args, &a).is_err());
        a.start_file = "Task.ods".into();
        assert_eq!(
            start_file_path(&args, &a).unwrap(),
            PathBuf::from(r"\\SERVER01\Software\Practicals\p\Task.ods")
        );
    }
}

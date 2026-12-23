//! Lab Client: runs on every lab PC as the signed-in student, only as an icon in the
//! notification area. When the teacher starts a practical, it asks who is sitting there
//! (section, roll number, name), gives the student their own copy of the practical file in
//! `<StudentFiles>\Practical\<id>`, and tells the Lab Manager service on the server how the
//! work is going. The server collects the files itself; Lab Client never sends files.
//! In a later class of the same practical (Resume) the server copies the student's last
//! collected file to the PC they check in at; Lab Client waits for it instead of making a new one.
//!
//! It has no Close, Quit or Exit: closing the window only hides it.
//!
//! At time up it saves and closes the student's file itself and submits it. A website practical
//! opens in Edge's kiosk mode instead of a file, without a check-in.
//!
//! A locked practical fills the screen in the student's normal session, without a restart
//! (guard.rs).
//!
//! With `--shell` Lab Client is what Windows starts instead of the desktop (the policy "Lab -
//! Start in Lab Client", Set-LabClientStart.ps1): it covers the screen from the first moment.
//!
//! While no practical runs, the server says what the PC shows ([`Screen`], the Class page in Lab
//! Manager): the school's name and logo, the home screen (home.rs), or the Windows desktop. PCs
//! where an administrator is signed in keep the desktop.

mod guard;
mod home;
mod ui;
mod win;

use chrono::{DateTime, Local};
use lab_manager::client_link::{
    self, Activity, ActivityKind, CheckIn, FileState, Reply, Report, Restore, Screen, PORT,
    REPORT_PATH, REPORT_SECONDS,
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
/// Where files left from an earlier class go at a new check-in (the server collects them).
const EARLIER_DIR: &str = "Earlier";

/// Command line: `lab-client.exe --server SERVER01 --files C:\StudentFiles [--port 8471]
/// [--shell]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub server: String,
    pub files: PathBuf,
    pub port: u16,
    /// Started instead of the desktop: only keeps the window's process running.
    pub shell: bool,
    /// The process with the window, started by the one above (`--shell-window`).
    pub shell_window: bool,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut server = None;
    let mut files = None;
    let mut port = PORT;
    let (mut shell, mut shell_window) = (false, false);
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
            "--shell" => shell = true,
            "--shell-window" => shell_window = true,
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
        shell,
        shell_window,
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
    /// The class of the practical this check-in belongs to ([`Activity::round`]).
    #[serde(default)]
    pub round: u32,
    /// Waiting for the server: it copies the student's earlier work here, or says to start
    /// from the starting file.
    #[serde(default)]
    pub waiting: bool,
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

/// The check-in kept on the PC, when it belongs to the class that is running now (all PCs sign
/// in as the same student account, so a check-in from an earlier class is someone else's).
fn load_local(files: &Path, activity: &Activity) -> Option<LocalWork> {
    let path = work_dir(files, activity.kind, &activity.id).join(LOCAL_FILE);
    let text = fs::read_to_string(path).ok()?;
    let work: LocalWork = serde_json::from_str(&text).ok()?;
    (work.round == activity.round).then_some(work)
}

/// At a check-in for a later class: files still in the practical folder (an earlier class
/// whose copy could not be deleted) go to the Earlier subfolder, so they are not mixed with
/// this student's work. The server collects and deletes them.
fn set_aside_earlier_files(dir: &Path) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let earlier = dir.join(EARLIER_DIR);
    let mut created = false;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        let path = entry.path();
        if !path.is_file() || entry.file_name() == LOCAL_FILE {
            continue;
        }
        if !created {
            fs::create_dir_all(&earlier)
                .map_err(|e| format!("cannot create {}: {e}", earlier.display()))?;
            created = true;
        }
        let target = earlier.join(entry.file_name());
        fs::rename(&path, &target).map_err(|e| {
            format!(
                "cannot move {} out of the way (is it still open?): {e}",
                path.display()
            )
        })?;
    }
    Ok(())
}

/// Makes the student's file from the starting file, or an empty one.
fn make_start_file(args: &Args, activity: &Activity, target: &Path) -> Result<(), String> {
    if activity.start_file.is_empty() {
        fs::write(target, blank_file(&activity.extension))
            .map_err(|e| format!("cannot create {}: {e}", target.display()))
    } else {
        let source = start_file_path(args, activity)?;
        fs::copy(&source, target).map(|_| ()).map_err(|e| {
            format!(
                "cannot copy the starting file from {}: {e}",
                source.display()
            )
        })
    }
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
    /// The class whose file was already saved, closed and submitted at time up.
    time_up_done: Option<String>,
    /// Saving and closing the student's file at time up is under way.
    pub closing: bool,
    /// What happened at time up, for the student.
    pub time_up_note: String,
    /// Edge in kiosk mode for a website practical, while it runs.
    pub website: Option<std::process::Child>,
    /// The class whose website was already opened once by itself.
    site_opened: Option<String>,
    /// When the server last answered.
    pub last_contact: Option<std::time::Instant>,
    /// When "Open my file" (or Start) last started the program, until the file shows as open.
    pub opening_since: Option<std::time::Instant>,
    /// Why the screen could not be held during a locked practical; empty when it is.
    pub lock_problem: String,
    /// This PC starts in Lab Client instead of the desktop.
    pub shell: bool,
    /// The server's choice of what the screen shows counts here: not for an administrator who
    /// signed in on a PC with the desktop.
    pub follows_class: bool,
    /// The answer kept on the PC for a restart ([`home::remember`]).
    remembered: Option<Reply>,
    /// Home screen: what the guard sees open.
    pub open: guard::Open,
    /// The website opened from the home screen.
    pub site: Option<Site>,
}

/// A website (or a page or PDF of the student) opened from the home screen.
pub struct Site {
    pub name: String,
    edge: std::process::Child,
    since: std::time::Instant,
    /// Its window was there: when it is gone, the student closed it.
    seen: bool,
}

/// How long a website's window may take to come before the home screen is free again.
const SITE_WAIT: Duration = Duration::from_secs(30);

/// How long "Open my file" stays greyed out after a press while the program starts. LibreOffice
/// and Access can take this long on a cold start; once the file shows as open, the open state
/// keeps the button greyed out instead.
const OPENING_SECONDS: u64 = 60;

/// What the screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The Windows desktop and the small window.
    Off,
    /// The school's name and logo over everything: no class has started, or the server was not
    /// reached yet.
    School,
    /// Lab Client covers everything: check-in, file closed, time up, submitted.
    Attend,
    /// The student's program covers everything, with Lab Client underneath.
    Work,
    /// The home screen over the desktop, behind the student's programs.
    Home,
}

impl Shared {
    pub fn activity(&self) -> Option<&Activity> {
        self.reply.as_ref().and_then(|r| r.activity.as_ref())
    }

    /// True for a minute after "Open my file" (or Start) was pressed.
    pub fn is_opening(&self) -> bool {
        self.opening_since
            .is_some_and(|t| t.elapsed() < Duration::from_secs(OPENING_SECONDS))
    }

    /// Nothing is left to do at this PC: the practical has ended and the server has the work
    /// (or there is none to collect: a website, or nobody checked in).
    fn finished(&self, activity: &Activity) -> bool {
        activity.ended
            && !self.closing
            && (activity.collected || activity.is_website() || self.work.is_none())
    }

    /// The full-screen practical that holds the screen: from its start until it has ended and
    /// the work is collected.
    fn locked_activity(&self) -> Option<&Activity> {
        self.activity().filter(|a| a.locked && !self.finished(a))
    }

    /// Whether programs that open late are minimised: behind the school screen, and while Lab
    /// Client waits for the check-in (nobody has a file open yet, so they are not part of the
    /// practical).
    fn sweeps(&self) -> bool {
        match self.phase() {
            Phase::School => true,
            Phase::Attend => self.work.is_none() && self.website.is_none(),
            _ => false,
        }
    }

    /// What the screen shows without a full-screen practical: the choice on the Class page.
    fn free_phase(&self) -> Phase {
        if !self.follows_class {
            return Phase::Off;
        }
        let Some(reply) = &self.reply else {
            return Phase::School;
        };
        let without_choice = if self.shell { Phase::Home } else { Phase::Off };
        let practical = reply.activity.as_ref().is_some_and(|a| !self.finished(a));
        match reply.screen {
            // A practical that is not in full screen needs the student's programs.
            Some(Screen::School) if practical => without_choice,
            Some(Screen::School) => Phase::School,
            Some(Screen::Class) => Phase::Home,
            Some(Screen::Desktop) => Phase::Off,
            None => without_choice,
        }
    }

    pub fn phase(&self) -> Phase {
        let Some(activity) = self.locked_activity() else {
            return self.free_phase();
        };
        let working = if activity.ended || self.closing {
            false
        } else if activity.is_website() {
            self.website.is_some()
        } else {
            self.work.as_ref().is_some_and(|w| {
                !w.submitted
                    && !w.waiting
                    && (self.file_state == FileState::Open || self.is_opening())
            })
        };
        if working {
            Phase::Work
        } else {
            Phase::Attend
        }
    }

    /// The student's own window, for the guard.
    fn keep(&self) -> guard::Keep {
        guard::Keep {
            title: self.work.as_ref().and_then(|w| {
                Path::new(&w.file)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            }),
            pid: self.website.as_ref().map(std::process::Child::id),
        }
    }

    /// The Edge processes that show a website on the home screen: the one opened there, and a
    /// website practical that is not in full screen.
    fn site_pids(&self) -> Vec<u32> {
        let practical = self.website.as_ref().map(std::process::Child::id);
        let site = self.site.as_ref().map(|s| s.edge.id());
        // During a full-screen practical its own website is not part of the home screen.
        let practical = practical.filter(|_| self.phase() == Phase::Home);
        site.into_iter().chain(practical).collect()
    }

    /// The name of the website that is open on the home screen.
    fn site_name(&self) -> Option<String> {
        if self.phase() != Phase::Home {
            return None;
        }
        let practical = self.activity().filter(|_| self.website.is_some());
        (self.site.as_ref().map(|s| s.name.clone()))
            .or_else(|| practical.map(|a| a.title.clone()))
            // Edge that Lab Client did not start, or that handed its page to another process.
            .or_else(|| self.open.site.map(|_| "Website".to_string()))
    }

    /// Takes what the guard sees open on the home screen; true when it changed. A website whose
    /// window was closed is forgotten.
    fn see_open(&mut self, open: guard::Open) -> bool {
        if let Some(site) = &mut self.site {
            if open.site.is_some() {
                site.seen = true;
            } else if site.seen || site.since.elapsed() > SITE_WAIT {
                if let Err(e) = end_edge(&mut site.edge) {
                    eprintln!("Lab Client: {e}");
                }
                self.site = None;
            }
        }
        let changed = self.open != open;
        self.open = open;
        changed
    }

    /// The guard saw the student's program close: shows it without waiting for the next report.
    fn program_closed(&mut self, files: &Path) {
        self.opening_since = None;
        if let Some(work) = &self.work {
            (self.file_state, self.saved_at) = file_state(&work.dir(files), &work.file);
        }
        if let Some(child) = self.website.as_mut() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                self.website = None;
            }
        }
    }
}

pub type SharedState = Arc<Mutex<Shared>>;

pub fn lock(shared: &SharedState) -> MutexGuard<'_, Shared> {
    // A panic elsewhere leaves the data usable: take it anyway.
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Names one class of one practical.
pub fn class_key(activity: &Activity) -> String {
    format!("{}#{}", activity.id, activity.round)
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
    // Neither is there for a blank LibreOffice file before its first save, nor for Notepad:
    // there the program's window, with the file's name in its title, tells.
    let open = lock_files(dir, name).iter().any(|f| f.exists())
        || is_locked(&path)
        || path
            .file_stem()
            .is_some_and(|stem| win::has_window(&stem.to_string_lossy()));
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
    let current_round = shared.activity().map(|a| a.round);
    if let (Some(work), Some(id)) = (&shared.work, &current) {
        if &work.check_in.activity != id || Some(work.round) != current_round {
            shared.work = None;
        }
    }
    let (state, saved_at) = match &shared.work {
        Some(work) => file_state(&work.dir(files), &work.file),
        None => (FileState::None, String::new()),
    };
    shared.file_state = state;
    if state == FileState::Open {
        // It opened: closing it later makes the button available again at once.
        shared.opening_since = None;
    }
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
        round: shared.work.as_ref().map_or(0, |w| w.round),
    }
}

/// Takes the server's answer: picks up an earlier check-in (after a restart), asks the
/// window to show the check-in or "time is up" once, and deletes old practical folders.
fn take_reply(shared: &mut Shared, args: &Args, reply: Reply) -> Vec<String> {
    let files = &args.files;
    let mut problems = Vec::new();
    if let Some(activity) = &reply.activity {
        if shared
            .work
            .as_ref()
            .is_some_and(|w| w.check_in.activity != activity.id || w.round != activity.round)
        {
            // Another practical, or a new class of the same one: the earlier check-in is over.
            shared.work = None;
        }
        if shared.activity().map(class_key) != Some(class_key(activity)) {
            // What happened at the end of the last one is not for this student.
            shared.time_up_note.clear();
        }
        if shared.work.is_none() && client_link::is_activity_id(&activity.id) {
            shared.work = load_local(files, activity);
        }
        if let Some(work) = shared.work.as_mut().filter(|w| w.waiting) {
            if let Err(e) = finish_waiting(args, activity, work) {
                problems.push(e);
            }
        }
        let checked_in = shared.work.is_some();
        // Each class of a practical pops up once.
        let class = class_key(activity);
        if !activity.ended && !checked_in && shared.shown_for.as_deref() != Some(&class) {
            shared.shown_for = Some(class.clone());
            shared.page = Page::Main;
            shared.show = true;
        }
        let submitted = shared.work.as_ref().is_some_and(|w| w.submitted);
        if activity.ended
            && checked_in
            && !submitted
            && shared.told_time_up.as_deref() != Some(&class)
        {
            shared.told_time_up = Some(class);
            shared.page = Page::Main;
            shared.show = true;
        }
        if activity.is_website() && !activity.ended && shared.website.is_none() {
            // Edge closed by the student: the window offers to open it again.
            if shared.site_opened.is_some() && !shared.show {
                shared.page = Page::Main;
            }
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

/// A check-in in a later class waits until the server has copied the student's earlier work
/// (`Done`) or says there is none (`Fresh`: start from the starting file).
fn finish_waiting(args: &Args, activity: &Activity, work: &mut LocalWork) -> Result<(), String> {
    let target = work.dir(&args.files).join(&work.file);
    match activity.restore {
        Restore::Fresh => {
            if !target.exists() {
                make_start_file(args, activity, &target)?;
            }
        }
        Restore::Done if target.exists() => {}
        Restore::Done => {
            return Err("Your work from the last class did not arrive. Tell your teacher.".into());
        }
        Restore::Unknown | Restore::Copying | Restore::Failed => return Ok(()),
    }
    work.waiting = false;
    save_local(&args.files, work)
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
    let mut state = lock(shared);
    let mut problems = take_reply(&mut state, args, reply);
    if args.shell_window {
        problems.extend(home::remember(&mut state, &args.files).err());
    }
    drop(state);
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
                if outcome.is_ok() {
                    state.last_contact = Some(std::time::Instant::now());
                }
                state.problem = outcome.err().unwrap_or_default();
                state.show
            };
            let mut problems = Vec::new();
            if let Err(e) = follow_website(&shared) {
                problems.push(e);
            }
            if finish_at_time_up(&args, &shared, &wake) {
                // It took a while: report the submit at once.
                continue;
            }
            if !problems.is_empty() {
                let mut state = lock(&shared);
                if state.problem.is_empty() {
                    state.problem = problems.join("; ");
                }
            }
            wake(show);
            std::thread::sleep(Duration::from_secs(REPORT_SECONDS));
        }
    });
}

/// A website practical: opens Edge once when it starts, and closes it when it ends (or when
/// another practical, or none, is running).
fn follow_website(shared: &SharedState) -> Result<(), String> {
    let mut state = lock(shared);
    let activity = state.activity().cloned();
    let running = activity.as_ref().filter(|a| a.is_website() && !a.ended);
    // Edge closed by the student (or crashed): forget it, so the window offers it again.
    if let Some(child) = state.website.as_mut() {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            state.website = None;
        }
    }
    match running {
        Some(a) => {
            let class = format!("{}#{}", a.id, a.round);
            if state.website.is_none() && state.site_opened.as_deref() != Some(&class) {
                state.site_opened = Some(class);
                state.website = Some(open_website(&a.url)?);
            }
            Ok(())
        }
        None => close_website(&mut state),
    }
}

/// Ends Edge if Lab Client started it.
fn close_website(state: &mut Shared) -> Result<(), String> {
    match state.website.take() {
        Some(mut child) => end_edge(&mut child),
        None => Ok(()),
    }
}

fn end_edge(edge: &mut std::process::Child) -> Result<(), String> {
    if edge.try_wait().map_err(|e| e.to_string())?.is_none() {
        edge.kill()
            .map_err(|e| format!("cannot close the website: {e}"))?;
        // Collect the exit status so no zombie entry is left.
        let _ = edge.wait();
    }
    Ok(())
}

/// Where Edge is installed.
fn edge_path() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

/// Edge's arguments for a website practical: kiosk mode, full screen (one tab, no address
/// bar), no first-run pages, and its own profile folder so it starts as a new Edge (an Edge
/// already open would otherwise take the page into a normal window).
pub fn edge_arguments(url: &str, profile: &Path) -> Result<Vec<std::ffi::OsString>, String> {
    if !client_link::is_web_address(url) {
        return Err(
            "The website's address from the server is not valid. Tell your teacher.".into(),
        );
    }
    Ok(kiosk_arguments(url.as_ref(), profile))
}

fn kiosk_arguments(page: &std::ffi::OsStr, profile: &Path) -> Vec<std::ffi::OsString> {
    let mut profile_arg = std::ffi::OsString::from("--user-data-dir=");
    profile_arg.push(profile.as_os_str());
    vec![
        "--kiosk".into(),
        page.into(),
        "--edge-kiosk-type=fullscreen".into(),
        "--no-first-run".into(),
        profile_arg,
    ]
}

/// Opens the website in Edge's kiosk mode.
pub fn open_website(url: &str) -> Result<std::process::Child, String> {
    start_edge(edge_arguments(url, &profile_folder("Edge"))?)
}

/// A folder of Lab Client's own Edge.
fn profile_folder(name: &str) -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Lab Client")
        .join(name)
}

fn start_edge(arguments: Vec<std::ffi::OsString>) -> Result<std::process::Child, String> {
    let edge = edge_path().ok_or("Microsoft Edge is not installed on this computer.")?;
    std::process::Command::new(&edge)
        .args(arguments)
        .spawn()
        .map_err(|e| format!("cannot start Edge: {e}"))
}

/// Files of the student that Edge shows: opened like a website, or they would come in an Edge
/// window with tabs.
pub fn is_edge_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["html", "htm", "pdf"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// Opens a website from the home screen, in the place of the one before.
pub fn open_site(shared: &SharedState, name: &str, url: &str) -> Result<(), String> {
    show_site(shared, name, edge_arguments(url, &profile_folder("Home"))?)
}

/// Opens the student's page or PDF as [`open_site`] does.
pub fn open_edge_file(shared: &SharedState, path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let arguments = kiosk_arguments(path.as_os_str(), &profile_folder("Home"));
    show_site(shared, &name, arguments)
}

fn show_site(
    shared: &SharedState,
    name: &str,
    arguments: Vec<std::ffi::OsString>,
) -> Result<(), String> {
    let mut state = lock(shared);
    if let Some(mut site) = state.site.take() {
        // An Edge that still runs would take the page over and the new process would end.
        end_edge(&mut site.edge)?;
    }
    state.site = Some(Site {
        name: name.to_string(),
        edge: start_edge(arguments)?,
        since: std::time::Instant::now(),
        seen: false,
    });
    Ok(())
}

/// The Close button of a website: ends its Edge.
pub fn close_site(shared: &SharedState) -> Result<(), String> {
    let mut state = lock(shared);
    if let Some(window) = state.open.site {
        return win::end_program(window);
    }
    match state.site.take() {
        Some(mut site) => end_edge(&mut site.edge),
        None => Ok(()),
    }
}

/// Opens the website again after the student closed Edge.
pub fn reopen_website(shared: &SharedState) -> Result<(), String> {
    let mut state = lock(shared);
    let url = state
        .activity()
        .filter(|a| a.is_website() && !a.ended)
        .map(|a| a.url.clone())
        .ok_or("No website practical is running.")?;
    if state.website.is_none() {
        state.website = Some(open_website(&url)?);
    }
    Ok(())
}

/// Office's owner file and LibreOffice's lock file of `name` in `dir`.
fn lock_files(dir: &Path, name: &str) -> Vec<PathBuf> {
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    [
        format!(".~lock.{name}#"),
        // Office replaces the first two characters (not bytes) of the name.
        format!("~${}", name.chars().skip(2).collect::<String>()),
        // Access keeps "<name>.laccdb" next to an open database.
        format!("{stem}.laccdb"),
    ]
    .into_iter()
    .map(|f| dir.join(f))
    .collect()
}

/// At time up (once per class): saves and closes the student's file if it is open, then
/// submits it, so the server's collection at the end gets the last work. Returns true when it
/// did something.
fn finish_at_time_up(args: &Args, shared: &SharedState, wake: &impl Fn(bool)) -> bool {
    let (work, class, open) = {
        let mut state = lock(shared);
        let Some(activity) = state.activity().cloned() else {
            return false;
        };
        let class = format!("{}#{}", activity.id, activity.round);
        let due = activity.ended
            && !activity.is_website()
            && !state.closing
            && state.time_up_done.as_deref() != Some(&class)
            && state
                .work
                .as_ref()
                .is_some_and(|w| !w.submitted && !w.waiting);
        if !due {
            return false;
        }
        let Some(work) = state.work.clone() else {
            return false;
        };
        state.time_up_done = Some(class.clone());
        state.closing = true;
        let open = state.file_state == FileState::Open;
        (work, class, open)
    };
    wake(true);
    let note = close_and_submit(args, shared, work, &class, open, true);
    let mut state = lock(shared);
    state.time_up_note = note;
    state.show = true;
    drop(state);
    wake(true);
    true
}

/// The student pressed Submit: saves and closes the file first if it is open (in a thread of
/// its own, as it can take half a minute). The outcome lands in `time_up_note`.
pub fn submit_now(args: &Args, shared: &SharedState) -> Result<(), String> {
    let (work, class) = {
        let mut state = lock(shared);
        if state.closing {
            return Err("Lab Client is already closing your file. Please wait.".into());
        }
        let work = state
            .work
            .clone()
            .filter(|w| !w.submitted && !w.waiting)
            .ok_or("There is nothing to submit.")?;
        state.closing = true;
        let class = format!("{}#{}", work.check_in.activity, work.round);
        (work, class)
    };
    // Looked at now: the last report can be a few seconds old.
    let open = file_state(&work.dir(&args.files), &work.file).0 == FileState::Open;
    let (args, shared) = (args.clone(), shared.clone());
    std::thread::spawn(move || {
        let note = close_and_submit(&args, &shared, work, &class, open, false);
        lock(&shared).time_up_note = note;
    });
    Ok(())
}

/// Saves and closes the student's file if it is open, then submits it. Clears `closing` and
/// returns what to tell the student.
fn close_and_submit(
    args: &Args,
    shared: &SharedState,
    work: LocalWork,
    class: &str,
    open: bool,
    time_up: bool,
) -> String {
    let dir = work.dir(&args.files);
    let path = dir.join(&work.file);
    let lead = if time_up { "Time is up: " } else { "" };
    let mut note = String::new();
    if open {
        let outcome =
            win::save_and_close(&path, || file_state(&dir, &work.file).0 == FileState::Open);
        note = match outcome {
            Ok(win::Closed::Saved) => format!("{lead}your file was saved, closed and submitted."),
            Ok(win::Closed::Unchanged) => format!("{lead}your file was closed and submitted."),
            Ok(win::Closed::Ended) => {
                // The program was ended: its lock files would make the file look open forever.
                for f in lock_files(&dir, &work.file) {
                    if f.exists() {
                        if let Err(e) = fs::remove_file(&f) {
                            eprintln!("cannot delete {}: {e}", f.display());
                        }
                    }
                }
                format!(
                    "{lead}the program did not close by itself and was ended. Your teacher \
                     gets the last saved version."
                )
            }
            Ok(win::Closed::NoWindow) | Err(_) => {
                if let Err(e) = &outcome {
                    eprintln!("saving before submitting: {e}");
                }
                format!(
                    "{lead}Lab Client could not save your file for you. Your teacher gets \
                     the last saved version."
                )
            }
        };
    }
    let mut work = work;
    let submitted = submit(args, &mut work);
    let mut state = lock(shared);
    state.closing = false;
    match submitted {
        Ok(()) => {
            if state
                .work
                .as_ref()
                .is_some_and(|w| format!("{}#{}", w.check_in.activity, w.round) == class)
            {
                state.work = Some(work);
            }
            if note.is_empty() {
                note = format!("{lead}your work was submitted.");
            }
        }
        Err(e) => note = format!("{lead}your work could not be submitted: {e}"),
    }
    capitalise(&note)
}

/// The note with its first letter in capitals ("Your file was ...").
fn capitalise(note: &str) -> String {
    let mut chars = note.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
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
    // A later class: the server brings the student's earlier work (or says there is none).
    let waiting = activity.round > 0;
    if waiting {
        set_aside_earlier_files(&dir)?;
    } else if !target.exists() {
        make_start_file(args, activity, &target)?;
    }
    let work = LocalWork {
        check_in,
        kind: activity.kind,
        file,
        submitted: false,
        submitted_at: String::new(),
        round: activity.round,
        waiting,
    };
    save_local(&args.files, &work)?;
    Ok(work)
}

/// An empty Access database (Access 2016 format), made with Jackcess's blank template.
const BLANK_ACCDB: &[u8] = include_bytes!("../assets/blank.accdb");
/// An empty LibreOffice Base database (embedded Firebird), saved by LibreOffice 24.2.
const BLANK_ODB: &[u8] = include_bytes!("../assets/blank.odb");
/// An empty Excel workbook with one sheet, made with openpyxl.
const BLANK_XLSX: &[u8] = include_bytes!("../assets/blank.xlsx");

/// The contents of a new blank file. Documents, slides and LibreOffice sheets start as an empty
/// file, which Office and LibreOffice open as a new document of their kind. Excel refuses an
/// empty .xlsx ("the file format or extension is not valid"), and a database cannot be empty,
/// so Excel, Access and Base get a real blank file.
pub fn blank_file(extension: &str) -> &'static [u8] {
    match extension {
        "accdb" => BLANK_ACCDB,
        "odb" => BLANK_ODB,
        "xlsx" => BLANK_XLSX,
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
    win::open_path(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))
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

/// On a PC that starts in Lab Client there is no desktop behind it: if its window ever closed, the
/// student would face an empty screen. This process only starts the window's process and
/// starts it again when it exits.
fn keep_running() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find myself: {e}"))?;
    let mut child_args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--shell")
        .collect();
    child_args.push("--shell-window".into());
    let mut quick_exits = 0u32;
    loop {
        let started = std::time::Instant::now();
        match std::process::Command::new(&exe).args(&child_args).status() {
            Ok(status) => eprintln!("Lab Client's window ended ({status}); starting it again"),
            Err(e) => eprintln!("cannot start Lab Client's window: {e}"),
        }
        // A window that keeps closing at once (a broken graphics driver): wait longer between
        // tries instead of spinning.
        if started.elapsed() < Duration::from_secs(10) {
            quick_exits += 1;
        } else {
            quick_exits = 0;
        }
        std::thread::sleep(Duration::from_secs(if quick_exits > 3 { 10 } else { 1 }));
    }
}

/// Starts Lab Client: one per signed-in user, window hidden until it is needed.
pub fn run() -> Result<(), String> {
    let args = parse_args(std::env::args().skip(1))?;
    if args.shell && !args.shell_window {
        return keep_running();
    }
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
        assert!(!args.shell && !args.shell_window);
        let shell = parse_args(["--shell", "--server", "S"].map(String::from)).unwrap();
        assert!(shell.shell && !shell.shell_window);
        let policy = lab_manager::config::SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Set-LabClientStart.ps1")
            .unwrap()
            .1;
        assert!(policy.contains("--shell --server"), "the policy's command");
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
            shell: false,
            shell_window: false,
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
        take_reply(&mut shared, &args, reply.clone());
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
            shell: false,
            shell_window: false,
        };
        for (ext, magic) in [
            ("accdb", &b"\0\x01\0\0Standard ACE DB"[..]),
            ("odb", &b"PK\x03\x04"[..]),
            ("xlsx", &b"PK\x03\x04"[..]),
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
        let xlsx = String::from_utf8_lossy(blank_file("xlsx"));
        assert!(xlsx.contains("xl/workbook.xml") && xlsx.contains("xl/worksheets/sheet1.xml"));
        assert_eq!(program_for("docx"), Some("WINWORD.EXE"));
        assert_eq!(program_for("accdb"), Some("MSACCESS.EXE"));
        assert_eq!(program_for("odb"), Some("soffice.exe"));
        assert_eq!(program_for("py"), None);
        for ext in client_link::EXTENSIONS {
            assert!(blank_file(ext).is_empty() == !matches!(ext, "accdb" | "odb" | "xlsx"));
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
            shell: false,
            shell_window: false,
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
            &args,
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
        let args = Args {
            server: "SERVER01".into(),
            files: files.clone(),
            port: PORT,
            shell: false,
            shell_window: false,
        };
        let mut shared = Shared::default();
        let a = activity("2026-12-15_104000_Sheet-3");
        let reply = Reply {
            activity: Some(a.clone()),
            cleanup: vec!["old_1".into(), "..".into()],
            ..Reply::default()
        };
        fs::create_dir_all(work_dir(&files, ActivityKind::Practical, "old_1")).unwrap();
        fs::create_dir_all(work_dir(&files, ActivityKind::Exam, "old_1")).unwrap();
        take_reply(&mut shared, &args, reply.clone());
        assert!(shared.show);
        assert!(!work_dir(&files, ActivityKind::Practical, "old_1").exists());
        assert!(!work_dir(&files, ActivityKind::Exam, "old_1").exists());
        shared.show = false;
        take_reply(&mut shared, &args, reply.clone());
        assert!(!shared.show, "shown once per practical");
        // A later class of the same practical pops up again.
        let mut next = reply;
        if let Some(a) = next.activity.as_mut() {
            a.round = 1;
        }
        take_reply(&mut shared, &args, next);
        assert!(shared.show, "shown again for the next class");
        // Another practical starts while this one's work is still shown: it pops up at once.
        shared.show = false;
        shared.work = Some(check_in(&args, &a, "9 A", 1, "ravi").unwrap());
        shared.time_up_note = "Time is up".into();
        let other = Reply {
            activity: Some(activity("2026-12-15_120000_Sheet-4")),
            ..Reply::default()
        };
        take_reply(&mut shared, &args, other);
        assert!(shared.show, "the next practical");
        assert!(shared.work.is_none());
        assert!(shared.time_up_note.is_empty());
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn a_later_class_waits_for_the_earlier_work_and_sets_old_files_aside() {
        let files = temp("later");
        let args = Args {
            server: "SERVER01".into(),
            files: files.clone(),
            port: PORT,
            shell: false,
            shell_window: false,
        };
        let first = activity("2026-12-15_104000_Sheet-3");
        let day1 = check_in(&args, &first, "9 A", 23, "asha verma").unwrap();
        let dir = work_dir(&files, first.kind, &first.id);
        assert!(dir.join(&day1.file).is_file());
        // The next class: Asha's check-in from the first class is not taken for this one.
        let mut second = first.clone();
        second.round = 1;
        assert!(load_local(&files, &second).is_none());
        let mut shared = Shared {
            reply: Some(Reply {
                activity: Some(second.clone()),
                ..Reply::default()
            }),
            work: Some(day1.clone()),
            ..Shared::default()
        };
        let report = build_report(&mut shared, &files);
        assert!(
            report.check_in.is_none(),
            "the earlier class's check-in is not reported"
        );
        // Ravi checks in here: the leftover file goes to Earlier, and nothing is made yet.
        let work = check_in(&args, &second, "9 A", 4, "ravi").unwrap();
        assert!(work.waiting);
        assert_eq!(work.round, 1);
        assert!(!dir.join(&work.file).exists());
        assert!(dir.join(EARLIER_DIR).join(&day1.file).is_file());
        assert!(!dir.join(&day1.file).exists());
        shared.work = Some(work.clone());
        assert_eq!(build_report(&mut shared, &files).round, 1);
        // The server is still copying: keep waiting.
        second.restore = Restore::Copying;
        let reply = Reply {
            activity: Some(second.clone()),
            ..Reply::default()
        };
        assert!(take_reply(&mut shared, &args, reply).is_empty());
        assert!(shared.work.as_ref().unwrap().waiting);
        // Done but the file is not there: a problem, still waiting.
        second.restore = Restore::Done;
        let reply = Reply {
            activity: Some(second.clone()),
            ..Reply::default()
        };
        assert_eq!(take_reply(&mut shared, &args, reply.clone()).len(), 1);
        // The server copied it: ready.
        fs::write(dir.join(&work.file), b"ravi's work").unwrap();
        assert!(take_reply(&mut shared, &args, reply).is_empty());
        assert!(!shared.work.as_ref().unwrap().waiting);
        assert!(!load_local(&files, &second).unwrap().waiting, "saved");
        // Nothing collected from a new student: a blank file (no starting file here).
        let mut fresh = check_in(&args, &second, "9 A", 5, "meera").unwrap();
        second.restore = Restore::Fresh;
        finish_waiting(&args, &second, &mut fresh).unwrap();
        assert!(!fresh.waiting);
        assert!(dir.join(&fresh.file).is_file());
        fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn start_file_names_are_checked() {
        let args = Args {
            server: "SERVER01".into(),
            files: PathBuf::from("x"),
            port: PORT,
            shell: false,
            shell_window: false,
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

//! The Lab Manager background service: runs scheduled jobs while nobody is signed in.
//!
//! It is the same `lab-manager.exe`, started by Windows as the service "LabManager" with
//! `--service` (installed by the .msi or by "Install Lab Manager"). It runs as SYSTEM, so it
//! reaches the lab PCs as the server's computer account, which the Group Policy step puts in
//! the "Lab Manager Servers" group (a member of each PC's Administrators).
//!
//! `--service-console` runs the same loop in the foreground, for testing.
//!
//! The service and the window never run a changing task at the same time: both take the
//! lock file `%ProgramData%\LabManager\task.lock` first ([`try_lock`]).

use crate::config::{self, app_data_dir, LabConfig};
use crate::runner::{encode_command, ps_quote, wrap_script};
use crate::schedule::{
    self, describe_time, Due, ScheduleState, Schedules, UpdateSchedule, SECOND_ROUND_MINUTES,
    WAKE_WAIT_MINUTES,
};
use chrono::{Local, NaiveDateTime};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

pub const SERVICE_NAME: &str = "LabManager";
pub const SERVICE_DISPLAY_NAME: &str = "Lab Manager";

/// How often the service looks at the schedule and writes its heartbeat.
const TICK: Duration = Duration::from_secs(30);
/// The window counts the service as running when its heartbeat is at most this old.
const HEARTBEAT_MAX_AGE_SECS: i64 = 150;
/// How long a job waits for the window to finish its own task.
const LOCK_WAIT: Duration = Duration::from_secs(30 * 60);
/// A run log longer than this is cut (oldest half dropped).
const ACTIVITY_MAX_BYTES: u64 = 256 * 1024;
/// Script output files kept in `Logs`.
const KEEP_RUN_LOGS: usize = 24;

pub fn activity_log_path() -> PathBuf {
    app_data_dir().join("activity.log")
}

fn heartbeat_path() -> PathBuf {
    app_data_dir().join("service.heartbeat")
}

pub fn lock_path() -> PathBuf {
    app_data_dir().join("task.lock")
}

fn run_logs_dir() -> PathBuf {
    app_data_dir().join("Logs")
}

/// Held while a task that changes something runs; dropping it lets the other side run.
#[derive(Debug)]
pub struct TaskLock {
    _file: File,
}

/// Takes the machine-wide task lock. `Ok(None)` when the other side holds it.
pub fn try_lock() -> Result<Option<TaskLock>, String> {
    try_lock_at(&lock_path())
}

pub fn try_lock_at(path: &Path) -> Result<Option<TaskLock>, String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(TaskLock { _file: file })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(format!("cannot lock {}: {e}", path.display())),
    }
}

/// Adds a line to the activity log that the Updates page shows.
pub fn log_activity(text: &str) -> Result<(), String> {
    append_activity(&activity_log_path(), Local::now().naive_local(), text)
}

fn append_activity(path: &Path, now: NaiveDateTime, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > ACTIVITY_MAX_BYTES) {
        let old =
            fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let lines: Vec<&str> = old.lines().collect();
        let kept = lines[lines.len() / 2..].join("\n") + "\n";
        config::write_text(path, &kept)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    writeln!(file, "{}  {}", now.format("%Y-%m-%d %H:%M"), text.trim())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The last `count` lines of the activity log, newest first.
pub fn recent_activity(count: usize) -> Result<Vec<String>, String> {
    let path = activity_log_path();
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text.lines().rev().take(count).map(str::to_string).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// True when the service wrote its heartbeat in the last few minutes.
pub fn is_running() -> bool {
    fs::read_to_string(heartbeat_path())
        .ok()
        .and_then(|text| heartbeat_time(&text))
        .is_some_and(|at| heartbeat_is_fresh(at, Local::now().naive_local()))
}

fn heartbeat_time(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.split_whitespace().next()?, "%Y-%m-%dT%H:%M:%S").ok()
}

fn heartbeat_is_fresh(at: NaiveDateTime, now: NaiveDateTime) -> bool {
    let age = (now - at).num_seconds();
    (-HEARTBEAT_MAX_AGE_SECS..=HEARTBEAT_MAX_AGE_SECS).contains(&age)
}

fn write_heartbeat(now: NaiveDateTime) -> Result<(), String> {
    config::write_text(
        &heartbeat_path(),
        &format!(
            "{} {}",
            now.format("%Y-%m-%dT%H:%M:%S"),
            env!("CARGO_PKG_VERSION")
        ),
    )
}

/// Why the loop stopped waiting.
enum Wait {
    Elapsed,
    Stop,
}

fn wait(stop: &Receiver<()>, for_how_long: Duration) -> Wait {
    match stop.recv_timeout(for_how_long) {
        Ok(()) | Err(RecvTimeoutError::Disconnected) => Wait::Stop,
        Err(RecvTimeoutError::Timeout) => Wait::Elapsed,
    }
}

/// The service's main loop; returns when `stop` receives a message or is dropped.
pub fn run_loop(stop: &Receiver<()>) {
    note(&format!(
        "Background service started (version {}).",
        env!("CARGO_PKG_VERSION")
    ));
    let link_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut link = match crate::service_link::start(link_stop.clone()) {
        Ok(threads) => threads,
        Err(e) => {
            note(&format!("Lab Client link not started: {e}"));
            Vec::new()
        }
    };
    match crate::phone_web::start(link_stop.clone()) {
        Ok(threads) => link.extend(threads),
        Err(e) => note(&format!("Phone access not started: {e}")),
    }
    loop {
        if let Err(e) = tick(stop) {
            note(&format!("Problem: {e}"));
        }
        if let Wait::Stop = wait(stop, TICK) {
            break;
        }
    }
    link_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    for thread in link {
        if thread.join().is_err() {
            note("A Lab Client or phone access thread stopped with an internal error.");
        }
    }
    note("Background service stopped.");
}

/// Runs a script body (the caller holds the task lock), keeps its output in `Logs`, and
/// returns that output. Fails when the script could not run or exited with an error.
pub(crate) fn run_script_capture(title: &str, body: &str) -> Result<String, String> {
    // Never sent: these scripts are short and are not stopped half-way.
    let (_keep, never) = std::sync::mpsc::channel::<()>();
    let log = run_log_path(title);
    let code = run_powershell(body, &log, &never)?;
    let output =
        fs::read_to_string(&log).map_err(|e| format!("cannot read {}: {e}", log.display()))?;
    if let Err(e) = prune_run_logs(&run_logs_dir(), KEEP_RUN_LOGS) {
        note(&format!("Old output files not removed: {e}"));
    }
    match code {
        Some(0) => Ok(output),
        Some(code) => Err(format!(
            "{title} failed (exit code {code}). Output in {}",
            log.display()
        )),
        None => Err(format!("{title} was stopped.")),
    }
}

/// Writes to the activity log; if even that fails, to stderr (seen in console mode only).
pub(crate) fn note(text: &str) {
    // Unit tests must not write into an activity log.
    if cfg!(test) {
        return;
    }
    if let Err(e) = log_activity(text) {
        eprintln!("{text} (activity log: {e})");
    }
}

fn tick(stop: &Receiver<()>) -> Result<(), String> {
    let now = Local::now().naive_local();
    write_heartbeat(now)?;
    let schedules = Schedules::load()?;
    let mut state = ScheduleState::load()?;
    let Some(handled) = state.updates_handled else {
        // First look at the schedule: count from now, so nothing that was due earlier runs.
        state.updates_handled = Some(now);
        return state.save();
    };
    match schedule::updates_due(&schedules.updates, handled, now) {
        Due::Wait(_) => Ok(()),
        Due::Missed(at) => {
            state.updates_handled = Some(at);
            state.save()?;
            note(&format!(
                "Updates: the run of {} was skipped because the server was off or busy then.",
                describe_time(at)
            ));
            Ok(())
        }
        Due::Run(at) => {
            // Marked first, so a crash during the run never starts it again.
            state.updates_handled = Some(at);
            state.save()?;
            if crate::exam::is_on() {
                note(&format!(
                    "Updates: the run of {} was skipped because the lab is in exam mode.",
                    describe_time(at)
                ));
                return Ok(());
            }
            run_updates(&schedules.updates, stop)
        }
    }
}

fn run_updates(schedule: &UpdateSchedule, stop: &Receiver<()>) -> Result<(), String> {
    let (cfg, saved) = LabConfig::load_or_default()?;
    if !saved {
        return Err(
            "Updates: Lab Manager has no saved settings yet, so nothing was started.".into(),
        );
    }
    let all = cfg.pc_names();
    if schedule.wake_first {
        let wake = schedule.wake_list(&all);
        let body = format!(
            "& {} -ComputerName {}",
            ps_quote(&cfg.script("Start-LabPCs.ps1")),
            quoted_list(&wake)
        );
        if !run_job("Switch on the PCs", &body, stop)? {
            return Ok(());
        }
        if let Wait::Stop = wait(stop, minutes(WAKE_WAIT_MINUTES)) {
            note("Updates: stopped before they started (the service was stopped).");
            return Ok(());
        }
    }
    let body = format!(
        "& {} {}",
        ps_quote(&cfg.script("Start-LabWindowsUpdate.ps1")),
        schedule.script_args(&all, &cfg.server_name)
    );
    if !run_job("Windows updates", &body, stop)? || !schedule.second_round {
        return Ok(());
    }
    if let Wait::Stop = wait(stop, minutes(SECOND_ROUND_MINUTES)) {
        note("Updates: the second round was not started (the service was stopped).");
        return Ok(());
    }
    run_job("Windows updates, second round", &body, stop)?;
    Ok(())
}

fn minutes(count: i64) -> Duration {
    Duration::from_secs(u64::try_from(count.max(0)).unwrap_or(0) * 60)
}

fn quoted_list(names: &[String]) -> String {
    names
        .iter()
        .map(|n| ps_quote(n))
        .collect::<Vec<_>>()
        .join(",")
}

/// Runs one script under the task lock. Returns false when the service was stopped meanwhile.
fn run_job(title: &str, body: &str, stop: &Receiver<()>) -> Result<bool, String> {
    let started = std::time::Instant::now();
    let lock = loop {
        if let Some(lock) = try_lock()? {
            break lock;
        }
        if started.elapsed() >= LOCK_WAIT {
            note(&format!(
                "{title}: not started, because Lab Manager was busy with another task for 30 minutes."
            ));
            return Ok(true);
        }
        if let Wait::Stop = wait(stop, Duration::from_secs(30)) {
            return Ok(false);
        }
    };
    note(&format!("{title}: started."));
    let log = run_log_path(title);
    let outcome = run_powershell(body, &log, stop);
    drop(lock);
    match outcome {
        Ok(Some(0)) => note(&format!("{title}: done. Output in {}", log.display())),
        Ok(Some(code)) => note(&format!(
            "{title}: failed (exit code {code}). Output in {}",
            log.display()
        )),
        Ok(None) => {
            note(&format!("{title}: stopped (the service was stopped)."));
            return Ok(false);
        }
        Err(e) => note(&format!("{title}: could not run: {e}")),
    }
    if let Err(e) = prune_run_logs(&run_logs_dir(), KEEP_RUN_LOGS) {
        note(&format!("Old output files not removed: {e}"));
    }
    Ok(true)
}

fn run_log_path(title: &str) -> PathBuf {
    let safe: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    run_logs_dir().join(format!(
        "{} {safe}.log",
        Local::now().format("%Y-%m-%d %H%M%S")
    ))
}

/// Runs the script body like the window does (same prelude) and writes all output to `log`.
/// `Ok(None)` when it was stopped.
fn run_powershell(body: &str, log: &Path, stop: &Receiver<()>) -> Result<Option<i32>, String> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let out = File::create(log).map_err(|e| format!("cannot create {}: {e}", log.display()))?;
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encode_command(&wrap_script(body)),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start powershell.exe: {e}"))?;
    let copy_out = child.stdout.take().map(|s| copy_lines(s, &out));
    let copy_err = child.stderr.take().map(|s| copy_lines(s, &out));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(e) => return Err(format!("waiting for powershell.exe failed: {e}")),
        }
        if let Wait::Stop = wait(stop, Duration::from_millis(500)) {
            if let Err(e) = child.kill() {
                note(&format!("Could not stop powershell.exe: {e}"));
            }
            // Reaps the killed process; its exit status is not needed.
            let _ = child.wait();
            break None;
        }
    };
    for handle in [copy_out, copy_err].into_iter().flatten() {
        if handle.join().is_err() {
            note("A thread copying script output stopped unexpectedly.");
        }
    }
    Ok(status.map(|s| s.code().unwrap_or(-1)))
}

fn copy_lines<R: Read + Send + 'static>(reader: R, out: &File) -> std::thread::JoinHandle<()> {
    let out = out.try_clone();
    std::thread::spawn(move || {
        let Ok(mut out) = out else {
            return;
        };
        for line in BufReader::new(reader).lines() {
            let Ok(line) = line else {
                break;
            };
            if writeln!(out, "{line}").is_err() {
                break;
            }
        }
    })
}

fn prune_run_logs(dir: &Path, keep: usize) -> Result<(), String> {
    let mut logs: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.extension().is_some_and(|e| e == "log"))
        .collect();
    // The names start with the date and time, so sorting by name sorts by age.
    logs.sort();
    let excess = logs.len().saturating_sub(keep);
    for path in &logs[..excess] {
        fs::remove_file(path).map_err(|e| format!("cannot delete {}: {e}", path.display()))?;
    }
    Ok(())
}

/// `lab-manager.exe --service-console`: the service loop in the foreground until Enter.
pub fn run_console() -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || run_loop(&rx));
    println!(
        "Lab Manager service loop running. Activity: {}",
        activity_log_path().display()
    );
    println!("Press Enter to stop.");
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("cannot read the console: {e}"))?;
    // The loop may already have ended; then nobody receives this.
    let _ = tx.send(());
    worker
        .join()
        .map_err(|_| "the service loop stopped with an internal error".to_string())
}

#[cfg(windows)]
mod windows_glue {
    use super::{run_loop, SERVICE_NAME};
    use std::sync::mpsc;
    use std::time::Duration;
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::{define_windows_service, service_dispatcher};

    define_windows_service!(ffi_service_main, service_main);

    pub fn run_service() -> Result<(), String> {
        service_dispatcher::start(SERVICE_NAME, ffi_service_main)
            .map_err(|e| format!("cannot start as a service: {e}"))
    }

    fn service_main(_arguments: Vec<std::ffi::OsString>) {
        if let Err(e) = serve() {
            super::note(&format!("Background service failed: {e}"));
        }
    }

    fn status(state: ServiceState, accept: ServiceControlAccept) -> ServiceStatus {
        ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        }
    }

    fn serve() -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        let handler = move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                // The loop may already have ended; then nobody receives this.
                let _ = tx.send(());
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        };
        let handle = service_control_handler::register(SERVICE_NAME, handler)
            .map_err(|e| format!("cannot register the service handler: {e}"))?;
        handle
            .set_service_status(status(
                ServiceState::Running,
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            ))
            .map_err(|e| format!("cannot report the service as running: {e}"))?;
        run_loop(&rx);
        handle
            .set_service_status(status(ServiceState::Stopped, ServiceControlAccept::empty()))
            .map_err(|e| format!("cannot report the service as stopped: {e}"))
    }
}

/// `lab-manager.exe --service`: hands over to the Windows service manager.
#[cfg(windows)]
pub fn run_service() -> Result<(), String> {
    windows_glue::run_service()
}

/// Stops the installed service (if there is one) so its exe can be replaced. Returns true
/// when it was running and has stopped.
#[cfg(windows)]
pub fn stop_installed() -> Result<bool, String> {
    use windows_service::service::{ServiceAccess, ServiceState};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("cannot open the service manager: {e}"))?;
    let service = match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::QUERY_STATUS | ServiceAccess::STOP,
    ) {
        Ok(service) => service,
        // Not installed yet: nothing to stop.
        Err(windows_service::Error::Winapi(e)) if e.raw_os_error() == Some(1060) => {
            return Ok(false)
        }
        Err(e) => return Err(format!("cannot open the service {SERVICE_NAME}: {e}")),
    };
    let status = service
        .query_status()
        .map_err(|e| format!("cannot read the state of {SERVICE_NAME}: {e}"))?;
    if status.current_state == ServiceState::Stopped {
        return Ok(false);
    }
    service
        .stop()
        .map_err(|e| format!("cannot stop {SERVICE_NAME}: {e}"))?;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(500));
        let status = service
            .query_status()
            .map_err(|e| format!("cannot read the state of {SERVICE_NAME}: {e}"))?;
        if status.current_state == ServiceState::Stopped {
            return Ok(true);
        }
    }
    Err(format!("{SERVICE_NAME} did not stop within 20 seconds"))
}

#[cfg(not(windows))]
pub fn stop_installed() -> Result<bool, String> {
    Ok(false)
}

#[cfg(not(windows))]
pub fn run_service() -> Result<(), String> {
    Err("The background service runs only on Windows. Use --service-console to test.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("labmanager-service-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = temp_dir("lock");
        let path = dir.join("task.lock");
        let first = try_lock_at(&path).unwrap();
        assert!(first.is_some());
        assert!(try_lock_at(&path).unwrap().is_none());
        drop(first);
        assert!(try_lock_at(&path).unwrap().is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn activity_log_appends_and_trims() {
        let dir = temp_dir("activity");
        let path = dir.join("activity.log");
        let now = NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(16, 5, 0)
            .unwrap();
        append_activity(&path, now, "Updates: started.").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "2026-12-15 16:05  Updates: started.\n"
        );
        let filler = "x".repeat(1024);
        for _ in 0..300 {
            append_activity(&path, now, &filler).unwrap();
        }
        assert!(fs::metadata(&path).unwrap().len() < ACTIVITY_MAX_BYTES + 2048);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn heartbeat_age() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(16, 5, 0)
            .unwrap();
        let at = heartbeat_time("2026-12-15T16:04:00 1.13.0").unwrap();
        assert!(heartbeat_is_fresh(at, now));
        let old = heartbeat_time("2026-12-15T15:00:00 1.13.0").unwrap();
        assert!(!heartbeat_is_fresh(old, now));
        assert!(heartbeat_time("garbage").is_none());
    }

    #[test]
    fn prune_keeps_the_newest_logs() {
        let dir = temp_dir("prune");
        for name in [
            "2026-12-01 a.log",
            "2026-12-02 b.log",
            "2026-12-03 c.log",
            "notes.txt",
        ] {
            fs::write(dir.join(name), "x").unwrap();
        }
        prune_run_logs(&dir, 2).unwrap();
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["2026-12-02 b.log", "2026-12-03 c.log", "notes.txt"]);
        fs::remove_dir_all(&dir).unwrap();
    }
}

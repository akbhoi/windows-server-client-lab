//! Runs PowerShell in the background and streams its output to the UI.
//!
//! Every task is started with `powershell.exe -EncodedCommand`, so no quoting of the
//! script text is needed. Secrets (passwords, keys) are passed as environment variables of
//! the child process only — never on the command line, where other users could see them.

use base64::Engine;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// What the app should do with a task's output when it finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Generic,
    /// Output contains a `LABSTATUS:` JSON line for the PCs tab.
    Status,
    /// Output contains a `LABDETECT:` JSON line for the setup wizard.
    Detect,
    /// Output contains a `LABINSTALLER:` JSON line (Import-LabInstaller.ps1).
    Installer,
    /// Output contains a `LABCHECK:` JSON line (Get-LabSetupState.ps1).
    Check,
    /// Output contains a `LABFILTER:` JSON line (Set-LabWebFilter.ps1 -Mode Show).
    Filter,
    /// Output contains a `LABPRINTERS:` JSON line (Set-LabPrinter.ps1).
    Printers,
    /// Output contains a `LABTUNNEL:` JSON line (Install-LabTunnel.ps1).
    Tunnel,
    /// Another task that only reads (AdGuard status, Windows update progress).
    Query,
}

impl TaskKind {
    /// Kinds that may be read-only. The app still checks the task's script before it runs
    /// one next to a task that changes something (`LabApp::start`).
    pub fn may_be_read_only(self) -> bool {
        matches!(
            self,
            TaskKind::Status
                | TaskKind::Detect
                | TaskKind::Check
                | TaskKind::Filter
                | TaskKind::Printers
                | TaskKind::Tunnel
                | TaskKind::Query
        )
    }
}

/// Lines starting with these carry JSON for the app, not text for people.
const MACHINE_PREFIXES: [&str; 7] = [
    "LABSTATUS:",
    "LABDETECT:",
    "LABINSTALLER:",
    "LABCHECK:",
    "LABFILTER:",
    "LABPRINTERS:",
    "LABTUNNEL:",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    Info,
    Warning,
    Error,
    Success,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub kind: LineKind,
    pub text: String,
}

enum Msg {
    Line(LineKind, String),
    Done(Result<i32, String>),
}

pub struct FinishedTask {
    pub kind: TaskKind,
    pub title: String,
    pub success: bool,
    pub output: Vec<String>,
    /// True for a task from the read-only slot (it ran next to, or instead of, a changing one).
    pub read_only: bool,
    /// The last error line of the task, for the message on the page that started it.
    pub last_error: Option<String>,
    /// A background refresh the user did not start.
    pub quiet: bool,
}

struct RunningTask {
    kind: TaskKind,
    title: String,
    started: Instant,
    /// Time from the start to the first line of output (PowerShell start-up + module loading).
    first_output: Option<Duration>,
    rx: Receiver<Msg>,
    output: Vec<String>,
    last_error: Option<String>,
    /// A background refresh: only its errors go to the console.
    quiet: bool,
    /// The machine-wide task lock, held by a changing task so that the background service
    /// does not start a scheduled job at the same time. Released when the task is dropped.
    _lock: Option<crate::service::TaskLock>,
}

/// Runs at most one task that changes something, plus at most one read-only task next to it
/// (PC status, filter status, …), so a status refresh never blocks a restart or a save.
#[derive(Default)]
pub struct Runner {
    current: Option<RunningTask>,
    query: Option<RunningTask>,
    pub log: Vec<LogLine>,
    /// The machine-wide task lock file ([`crate::service::lock_path`]) that changing tasks
    /// take; `None` in tests, which must not touch `%ProgramData%`.
    pub task_lock: Option<std::path::PathBuf>,
}

/// How a task is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Changes something: one at a time.
    Exclusive,
    /// Only reads: may run while a changing task runs.
    ReadOnly { quiet: bool },
}

/// Lines run before every task: stop on the first error, UTF-8 output, no progress bars,
/// and turn any uncaught error into a single "ERROR:" line (followed by where it happened in the
/// script files, so a failure on Windows can be traced to a line) plus exit code 1. Frames are
/// picked by their `.ps1:` path, not by the word "line", which Windows translates.
const PRELUDE: &str = "$ErrorActionPreference = 'Stop'\n\
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n\
$ProgressPreference = 'SilentlyContinue'\n\
try {\n";
const EPILOGUE: &str = "\n}\ncatch {\n    Write-Output ('ERROR: ' + $_.Exception.Message)\n\
    @([string]$_.ScriptStackTrace -split \"`r?`n\" | Where-Object { $_ -match '\\.ps1:' }) |\n\
        Select-Object -First 8 | ForEach-Object { Write-Output ('  ' + $_) }\n    exit 1\n}\nexit 0\n";

/// Quotes a value for PowerShell as a single-quoted literal (nothing inside is expanded).
pub fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Builds the full script text that is sent to powershell.exe.
pub fn wrap_script(body: &str) -> String {
    format!("{PRELUDE}{body}{EPILOGUE}")
}

/// `-EncodedCommand` expects Base64 of the UTF-16LE script text.
pub fn encode_command(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn classify(line: &str) -> LineKind {
    let trimmed = line.trim_start();
    if trimmed.starts_with("ERROR") || trimmed.starts_with("FATAL") {
        LineKind::Error
    } else if trimmed.starts_with("WARNING") {
        LineKind::Warning
    } else {
        LineKind::Info
    }
}

/// Streams stdout line by line.
fn pump_stdout<R: Read + Send + 'static>(reader: R, tx: Sender<Msg>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&buffer)
                        .trim_end_matches(['\r', '\n'])
                        .to_string();
                    if text.trim().is_empty() {
                        continue;
                    }
                    if tx.send(Msg::Line(classify(&text), text)).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.send(Msg::Line(
                        LineKind::Error,
                        format!("(could not read output: {err})"),
                    ));
                    break;
                }
            }
        }
    })
}

/// Streams stderr in chunks through [`StderrDecoder`]: the CLIXML that Windows PowerShell
/// writes there has no line breaks until the process ends, so reading lines would hold
/// every warning back until the task is over.
fn pump_stderr<R: Read + Send + 'static>(mut reader: R, tx: Sender<Msg>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut decoder = StderrDecoder::default();
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let read = match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    let _ = tx.send(Msg::Line(
                        LineKind::Error,
                        format!("(could not read error output: {err})"),
                    ));
                    break;
                }
            };
            bytes.extend_from_slice(&chunk[..read]);
            let text = take_utf8(&mut bytes);
            let mut lines = Vec::new();
            decoder.push(&text, &mut lines);
            if send_lines(&tx, lines).is_err() {
                return;
            }
        }
        let mut lines = Vec::new();
        decoder.push(&String::from_utf8_lossy(&bytes), &mut lines);
        decoder.finish(&mut lines);
        let _ = send_lines(&tx, lines);
    })
}

fn send_lines(tx: &Sender<Msg>, lines: Vec<(LineKind, String)>) -> Result<(), ()> {
    for (kind, text) in lines {
        tx.send(Msg::Line(kind, text)).map_err(|_| ())?;
    }
    Ok(())
}

/// Takes the complete UTF-8 text from the front of `bytes`, leaving a character that is
/// split across two reads for the next call.
fn take_utf8(bytes: &mut Vec<u8>) -> String {
    let complete = match std::str::from_utf8(bytes) {
        Ok(_) => bytes.len(),
        Err(err) if err.error_len().is_none() => err.valid_up_to(),
        Err(_) => bytes.len(),
    };
    let text = String::from_utf8_lossy(&bytes[..complete]).into_owned();
    bytes.drain(..complete);
    text
}

/// Turns the stderr of `powershell.exe -EncodedCommand` back into readable lines.
///
/// When its output is redirected, Windows PowerShell 5.1 writes the error, warning, verbose
/// and information streams and progress records to stderr as CLIXML: a `#< CLIXML` line and
/// one long `<Objs>` element, e.g. `<S S="warning">LAB-07: not reachable</S>`. Plain text
/// that native programs write to stderr is mixed in between. Warnings become `WARNING:`
/// lines, error records become error lines, progress and Write-Host copies are dropped.
#[derive(Default)]
pub struct StderrDecoder {
    buffer: String,
    /// The unfinished last line of an error record (its parts arrive in several elements).
    error_line: String,
}

impl StderrDecoder {
    const TOKENS: [&'static str; 5] = ["#< CLIXML", "<Objs", "</Objs>", "<Obj", "<S S=\""];

    pub fn push(&mut self, text: &str, out: &mut Vec<(LineKind, String)>) {
        let mut buffer = std::mem::take(&mut self.buffer);
        buffer.push_str(text);
        while let Some(used) = self.next_item(&buffer, out) {
            buffer.drain(..used);
        }
        self.buffer = buffer;
    }

    pub fn finish(&mut self, out: &mut Vec<(LineKind, String)>) {
        self.flush_error(out);
        let rest = std::mem::take(&mut self.buffer);
        for line in rest.lines().filter(|l| !l.trim().is_empty()) {
            out.push((LineKind::Error, line.trim_end().to_string()));
        }
    }

    /// Decodes one item from the front of the buffer and returns how many bytes it used,
    /// or `None` when more input is needed.
    fn next_item(&mut self, buf: &str, out: &mut Vec<(LineKind, String)>) -> Option<usize> {
        if buf.is_empty() {
            return None;
        }
        // A chunk may end in the middle of a tag: wait until it can be recognised.
        if Self::TOKENS
            .iter()
            .any(|t| t.len() > buf.len() && t.starts_with(buf))
        {
            return None;
        }
        if buf.starts_with("#< CLIXML") {
            return buf.find('\n').map(|i| i + 1);
        }
        if buf.starts_with("<Objs") {
            return buf.find('>').map(|i| i + 1);
        }
        if buf.starts_with("</Objs>") {
            self.flush_error(out);
            return Some("</Objs>".len());
        }
        if buf.starts_with("<Obj") {
            // Progress records and copies of Write-Host output: nothing to show.
            return skip_element(buf);
        }
        if let Some(rest) = buf.strip_prefix("<S S=\"") {
            let end = rest.find("</S>")?;
            if let Some((kind, text)) = rest[..end].split_once("\">") {
                let text = unescape_clixml(text);
                self.stream_text(kind, &text, out);
            }
            return Some("<S S=\"".len() + end + "</S>".len());
        }
        // Plain text from a native program.
        let end = buf.find('\n')?;
        let line = buf[..end].trim_end();
        if !line.trim().is_empty() {
            self.flush_error(out);
            out.push((LineKind::Error, line.to_string()));
        }
        Some(end + 1)
    }

    fn stream_text(&mut self, kind: &str, text: &str, out: &mut Vec<(LineKind, String)>) {
        if kind != "Error" {
            self.flush_error(out);
            let (line_kind, prefix) = match kind {
                "warning" => (LineKind::Warning, "WARNING: "),
                _ => (LineKind::Info, ""),
            };
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                out.push((line_kind.clone(), format!("{prefix}{}", line.trim_end())));
            }
            return;
        }
        self.error_line.push_str(text);
        while let Some(end) = self.error_line.find('\n') {
            let line: String = self.error_line.drain(..=end).collect();
            push_error_line(&line, out);
        }
    }

    fn flush_error(&mut self, out: &mut Vec<(LineKind, String)>) {
        let line = std::mem::take(&mut self.error_line);
        push_error_line(&line, out);
    }
}

fn push_error_line(line: &str, out: &mut Vec<(LineKind, String)>) {
    let line = line.trim_end();
    let trimmed = line.trim_start();
    // PowerShell's position details mean nothing to the teacher reading the output.
    if trimmed.is_empty()
        || trimmed.starts_with("+ CategoryInfo")
        || trimmed.starts_with("+ FullyQualifiedErrorId")
    {
        return;
    }
    out.push((LineKind::Error, line.to_string()));
}

/// Length of the `<Obj ...>...</Obj>` element at the start of `text` (elements nest),
/// or `None` if it is not complete yet.
fn skip_element(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut pos = 0usize;
    while let Some(offset) = text[pos..].find('<') {
        let at = pos + offset;
        let rest = &text[at..];
        if rest.starts_with("</Obj>") {
            depth = depth.saturating_sub(1);
            pos = at + "</Obj>".len();
            if depth == 0 {
                return Some(pos);
            }
        } else if rest.starts_with("<Obj ") || rest.starts_with("<Obj>") {
            let close = rest.find('>')?;
            if !rest[..close].ends_with('/') {
                depth += 1;
            } else if depth == 0 {
                return Some(at + close + 1);
            }
            pos = at + close + 1;
        } else {
            pos = at + 1;
        }
    }
    None
}

/// Undoes the XML entities and the `_xHHHH_` escapes (e.g. `_x000D__x000A_` = line break)
/// of a CLIXML string.
fn unescape_clixml(text: &str) -> String {
    let xml = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("_x") {
        out.push_str(&rest[..start]);
        let candidate = &rest[start..];
        let decoded = candidate
            .get(2..6)
            .filter(|hex| hex.chars().all(|c| c.is_ascii_hexdigit()))
            .filter(|_| candidate.get(6..7) == Some("_"))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        match decoded {
            Some(c) => {
                if c != '\r' {
                    out.push(c);
                }
                rest = &candidate[7..];
            }
            None => {
                out.push_str("_x");
                rest = &candidate[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn spawn_powershell(script: &str, env: &[(String, String)], tx: Sender<Msg>) {
    let encoded = encode_command(&wrap_script(script));
    let env: Vec<(String, String)> = env.to_vec();
    thread::spawn(move || {
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in &env {
            command.env(key, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                let _ = tx.send(Msg::Done(Err(format!(
                    "could not start powershell.exe: {err}"
                ))));
                return;
            }
        };
        let readers = [
            child.stdout.take().map(|out| pump_stdout(out, tx.clone())),
            child.stderr.take().map(|err| pump_stderr(err, tx.clone())),
        ];
        let status = child.wait();
        for handle in readers.into_iter().flatten() {
            let _ = handle.join();
        }
        let result = match status {
            Ok(status) => Ok(status.code().unwrap_or(-1)),
            Err(err) => Err(format!("waiting for powershell.exe failed: {err}")),
        };
        let _ = tx.send(Msg::Done(result));
    });
}

impl Runner {
    /// True while a task that changes something is running.
    pub fn is_busy(&self) -> bool {
        self.current.is_some()
    }

    /// True while a read-only task is running.
    pub fn query_busy(&self) -> bool {
        self.query.is_some()
    }

    /// True while a read-only task of this kind is running.
    pub fn query_kind_is(&self, kind: TaskKind) -> bool {
        self.query.as_ref().is_some_and(|t| t.kind == kind)
    }

    /// The running tasks (changing first) with their seconds so far; quiet ones are left out.
    pub fn running(&self) -> Vec<(String, u64)> {
        [&self.current, &self.query]
            .into_iter()
            .flatten()
            .filter(|t| !t.quiet)
            .map(|t| (t.title.clone(), t.started.elapsed().as_secs()))
            .collect()
    }

    pub fn note(&mut self, kind: LineKind, text: impl Into<String>) {
        const MAX_LINES: usize = 5000;
        self.log.push(LogLine {
            kind,
            text: text.into(),
        });
        if self.log.len() > MAX_LINES {
            let excess = self.log.len() - MAX_LINES;
            self.log.drain(..excess);
        }
    }

    /// Starts a task. Returns false (and logs why) if that slot is taken.
    pub fn start(
        &mut self,
        kind: TaskKind,
        title: &str,
        script: &str,
        env: &[(String, String)],
        slot: Slot,
    ) -> bool {
        let quiet = matches!(slot, Slot::ReadOnly { quiet: true });
        let taken = match slot {
            Slot::Exclusive => self.current.is_some(),
            Slot::ReadOnly { .. } => self.query.is_some(),
        };
        if taken {
            if !quiet {
                self.note(
                    LineKind::Warning,
                    "Please wait until the current task has finished.",
                );
            }
            return false;
        }
        let lock = match slot {
            Slot::ReadOnly { .. } => None,
            Slot::Exclusive => match self
                .task_lock
                .as_deref()
                .map_or(Ok(None::<Option<_>>), |path| {
                    crate::service::try_lock_at(path).map(Some)
                }) {
                Ok(None) => None,
                Ok(Some(Some(lock))) => Some(lock),
                Ok(Some(None)) => {
                    self.note(
                        LineKind::Warning,
                        "The background service is running a scheduled job (see the Updates \
                         page). Try again when it has finished.",
                    );
                    return false;
                }
                Err(e) => {
                    // Without the lock file the task still runs: a broken lock must not stop
                    // all work. The service could then start a job at the same time.
                    self.note(LineKind::Warning, format!("Task lock not taken: {e}"));
                    None
                }
            },
        };
        let (tx, rx) = mpsc::channel();
        if !quiet {
            self.note(LineKind::Success, format!(">> {title}"));
        }
        spawn_powershell(script, env, tx);
        let task = RunningTask {
            kind,
            title: title.to_string(),
            started: Instant::now(),
            first_output: None,
            rx,
            output: Vec::new(),
            last_error: None,
            quiet,
            _lock: lock,
        };
        match slot {
            Slot::Exclusive => self.current = Some(task),
            Slot::ReadOnly { .. } => self.query = Some(task),
        }
        true
    }

    /// Collects new output of both slots. Returns the tasks that have finished.
    pub fn poll(&mut self) -> Vec<FinishedTask> {
        let mut done = Vec::new();
        for read_only in [false, true] {
            if let Some(task) = self.poll_slot(read_only) {
                done.push(task);
            }
        }
        done
    }

    fn poll_slot(&mut self, read_only: bool) -> Option<FinishedTask> {
        let slot = if read_only {
            &mut self.query
        } else {
            &mut self.current
        };
        let mut finished: Option<Result<i32, String>> = None;
        let mut lines = Vec::new();
        let mut quiet = false;
        if let Some(task) = slot.as_mut() {
            quiet = task.quiet;
            while let Ok(msg) = task.rx.try_recv() {
                match msg {
                    Msg::Line(kind, text) => {
                        if task.first_output.is_none() {
                            task.first_output = Some(task.started.elapsed());
                        }
                        if kind == LineKind::Error {
                            task.last_error = Some(text.clone());
                        }
                        task.output.push(text.clone());
                        lines.push((kind, text));
                    }
                    Msg::Done(result) => finished = Some(result),
                }
            }
        }
        for (kind, text) in lines {
            // The machine-readable lines are for the app, not for people; a quiet task
            // shows only its errors.
            if MACHINE_PREFIXES.iter().any(|p| text.starts_with(p))
                || (quiet && kind != LineKind::Error)
            {
                continue;
            }
            self.note(kind, text);
        }
        let result = finished?;
        let slot = if read_only {
            &mut self.query
        } else {
            &mut self.current
        };
        let task = slot.take()?;
        let success = matches!(result, Ok(0));
        let timing = timing_text(task.started.elapsed(), task.first_output);
        match &result {
            Ok(0) if task.quiet => {}
            Ok(0) => self.note(
                LineKind::Success,
                format!("OK  {} — finished ({timing})", task.title),
            ),
            Ok(code) => self.note(
                LineKind::Error,
                format!(
                    "FAILED  {} — failed (exit code {code}; {timing})",
                    task.title
                ),
            ),
            Err(err) => self.note(LineKind::Error, format!("FAILED  {} — {err}", task.title)),
        }
        let last_error = match result {
            Err(err) => Some(err),
            Ok(_) => task.last_error,
        };
        Some(FinishedTask {
            kind: task.kind,
            title: task.title,
            success,
            output: task.output,
            read_only,
            last_error,
            quiet: task.quiet,
        })
    }
}

/// "12 s, first output after 2.3 s": how long a task took, and how much of that was
/// PowerShell starting and loading modules before the script printed anything.
fn timing_text(total: Duration, first_output: Option<Duration>) -> String {
    let total = format!("{} s", total.as_secs());
    first_output.map_or_else(
        || format!("{total}, no output"),
        |first| format!("{total}, first output after {:.1} s", first.as_secs_f32()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_task_lock_refuses_a_changing_task_only() {
        let dir =
            std::env::temp_dir().join(format!("labmanager-runner-lock-{}", std::process::id()));
        let path = dir.join("task.lock");
        let held = crate::service::try_lock_at(&path).unwrap().unwrap();
        let mut runner = Runner {
            task_lock: Some(path.clone()),
            ..Runner::default()
        };
        assert!(!runner.start(
            TaskKind::Generic,
            "Change",
            "Write-Output 1",
            &[],
            Slot::Exclusive
        ));
        assert!(runner
            .log
            .last()
            .unwrap()
            .text
            .contains("background service"));
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(ps_quote("D:\\Software"), "'D:\\Software'");
        assert_eq!(ps_quote("it's"), "'it''s'");
        assert_eq!(ps_quote("$env:X; Remove-Item"), "'$env:X; Remove-Item'");
    }

    #[test]
    fn encodes_utf16le_base64() {
        // "a" in UTF-16LE is 61 00 -> base64 "YQA="
        assert_eq!(encode_command("a"), "YQA=");
        let script = wrap_script("Write-Host 'hi'");
        assert!(script.starts_with("$ErrorActionPreference = 'Stop'"));
        assert!(script.contains("Write-Host 'hi'"));
        assert!(script.contains("ScriptStackTrace"));
        assert!(script.trim_end().ends_with("exit 0"));
    }

    /// Shortened from real `powershell.exe -EncodedCommand` stderr (Windows PowerShell 5.1).
    const CLIXML_SAMPLE: &str = "#< CLIXML\r\nraw-err\r\n<Objs Version=\"1.1.0.1\" xmlns=\"http://schemas.microsoft.com/powershell/2004/04\">\
<Obj S=\"progress\" RefId=\"0\"><TN RefId=\"0\"><T>System.Management.Automation.PSCustomObject</T></TN><MS><PR N=\"Record\"><AV>Preparing modules for first use.</AV></PR></MS></Obj>\
<Obj S=\"information\" RefId=\"1\"><ToString>host1</ToString><Props><Obj N=\"MessageData\" RefId=\"2\"><ToString>host1</ToString></Obj><Obj N=\"Tags\" RefId=\"3\"><LST><S>PSHOST</S></LST></Obj></Props></Obj>\
<S S=\"warning\">LAB-07: WinRM cannot complete the operation &amp; more</S><S S=\"verbose\">v1</S>\
<S S=\"Error\">At line:1 char:5 : first part _x000D__x000A_</S><S S=\"Error\">second_x005F_x part : e1_x000D__x000A_</S>\
<S S=\"Error\">    + CategoryInfo          : NotSpecified: (:) [Write-Error]_x000D__x000A_</S>\
<S S=\"Error\">    + FullyQualifiedErrorId : Microsoft.PowerShell.Commands.WriteErrorException_x000D__x000A_</S>\
<S S=\"Error\"> _x000D__x000A_</S></Objs>";

    fn decode_in_chunks(text: &str, size: usize) -> Vec<(LineKind, String)> {
        let mut decoder = StderrDecoder::default();
        let mut out = Vec::new();
        let chars: Vec<char> = text.chars().collect();
        for chunk in chars.chunks(size) {
            decoder.push(&chunk.iter().collect::<String>(), &mut out);
        }
        decoder.finish(&mut out);
        out
    }

    #[test]
    fn decodes_clixml_stderr() {
        let expected = vec![
            (LineKind::Error, "raw-err".to_string()),
            (
                LineKind::Warning,
                "WARNING: LAB-07: WinRM cannot complete the operation & more".to_string(),
            ),
            (LineKind::Info, "v1".to_string()),
            (
                LineKind::Error,
                "At line:1 char:5 : first part ".trim_end().to_string(),
            ),
            (LineKind::Error, "second_x part : e1".to_string()),
        ];
        // Whole, and split at every possible point (pipes deliver arbitrary chunks).
        assert_eq!(decode_in_chunks(CLIXML_SAMPLE, usize::MAX), expected);
        for size in [1, 2, 3, 7, 64] {
            assert_eq!(
                decode_in_chunks(CLIXML_SAMPLE, size),
                expected,
                "chunk {size}"
            );
        }
    }

    #[test]
    fn plain_stderr_text_is_kept() {
        let out = decode_in_chunks("Access is denied.\r\nsecond line", 5);
        assert_eq!(
            out,
            vec![
                (LineKind::Error, "Access is denied.".to_string()),
                (LineKind::Error, "second line".to_string()),
            ]
        );
    }

    #[test]
    fn keeps_split_utf8_for_the_next_read() {
        let mut bytes = "ab€".as_bytes().to_vec();
        bytes.pop();
        assert_eq!(take_utf8(&mut bytes), "ab");
        assert_eq!(bytes.len(), 2);
        bytes.push(0xAC);
        assert_eq!(take_utf8(&mut bytes), "€");
    }

    #[test]
    fn timing_names_the_start_up_delay() {
        assert_eq!(
            timing_text(
                Duration::from_millis(12_400),
                Some(Duration::from_millis(2_340))
            ),
            "12 s, first output after 2.3 s"
        );
        assert_eq!(timing_text(Duration::from_secs(3), None), "3 s, no output");
    }

    #[test]
    fn classifies_lines() {
        assert_eq!(classify("ERROR: x"), LineKind::Error);
        assert_eq!(classify("WARNING: y"), LineKind::Warning);
        assert_eq!(classify("hello"), LineKind::Info);
    }
}

//! The Custom scripts page: the teacher's own PowerShell (.ps1) or command (.cmd, .bat) scripts,
//! with the files they need, run once on the lab PCs that are on.
//!
//! Each script has its own folder, `<drive>\LabScripts\<Name>` (`LabConfig::custom_scripts_dir`),
//! holding `<Name>.ps1|.cmd|.bat` and its other files. The folder is not shared and only
//! Administrators and SYSTEM may read it, since a script may hold settings students should not
//! see. The app copies files in with the Windows Open dialog; `Invoke-LabCustomScript.ps1`
//! copies the folder to each PC, runs the script (as administrator or as the signed-in user)
//! and deletes the copy again.

use crate::runner::{ps_quote, LineKind};
use crate::theme::{self, Tone};
use crate::{After, LabApp, Tab};
use eframe::egui::{self, Ui};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// The kinds of script the page accepts, in the order Invoke-LabCustomScript.ps1 looks for them.
pub const SCRIPT_KINDS: [&str; 3] = ["ps1", "cmd", "bat"];
const MAX_NAME: usize = 60;
/// How long the PCs wait for a script (Invoke-LabCustomScript.ps1 -TimeoutMinutes).
const TIMEOUT_MINUTES: u32 = 10;
/// The environment variable that carries a typed command to Invoke-LabCustomScript.ps1.
const COMMAND_ENV: &str = "LAB_CUSTOM_COMMAND";
/// Longest typed command; an environment variable holds at most 32767 characters.
const MAX_COMMAND: usize = 16_000;

/// One script on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomScript {
    /// The folder name, which is also the script's file name without its extension.
    pub name: String,
    /// `<name>.ps1`, `.cmd` or `.bat`; None when the folder has none (or more than one).
    pub main: Option<String>,
    /// The other files, relative to the script's folder, with their size in bytes.
    pub files: Vec<(String, u64)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunAs {
    #[default]
    Admin,
    User,
}

impl RunAs {
    /// The value of Invoke-LabCustomScript.ps1 -As.
    fn arg(self) -> &'static str {
        match self {
            RunAs::Admin => "Admin",
            RunAs::User => "User",
        }
    }
}

/// The language of a typed command (Invoke-LabCustomScript.ps1 -Shell).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shell {
    #[default]
    PowerShell,
    Cmd,
}

impl Shell {
    fn arg(self) -> &'static str {
        match self {
            Shell::PowerShell => "PowerShell",
            Shell::Cmd => "Cmd",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Shell::PowerShell => "PowerShell",
            Shell::Cmd => "cmd",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    All,
    Selected,
}

/// Copying files can take a while (drivers, installers): it runs on its own thread.
struct Job {
    what: String,
    rx: Receiver<Result<String, String>>,
}

#[derive(Default)]
pub struct CustomScriptsPage {
    /// Read from the folder when the page opens and after every change; None = read again.
    list: Option<Result<Vec<CustomScript>, String>>,
    selected: Option<String>,
    script_run: RunChoice,
    command_run: RunChoice,
    shell: Shell,
    command: String,
    job: Option<Job>,
}

impl CustomScriptsPage {
    /// Reads the scripts folder again the next time the page is drawn.
    pub fn reload(&mut self) {
        self.list = None;
    }
}

/// A script name the PCs and the server script accept: 1 to 60 letters, digits, spaces, dots,
/// dashes and underscores, starting with a letter or digit, not ending in a dot or space.
/// Same rule as Invoke-LabCustomScript.ps1.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok_char = |c: char| c.is_ascii_alphanumeric() || " ._-".contains(c);
    let first_ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    if name.len() > MAX_NAME
        || !first_ok
        || !name.chars().all(ok_char)
        || name.ends_with('.')
        || name.ends_with(' ')
    {
        return Err(format!(
            "\"{name}\" cannot be used as a script name: rename the file to use only letters, \
             digits, spaces, dots, dashes and underscores (at most {MAX_NAME}), starting with a \
             letter or digit."
        ));
    }
    Ok(())
}

/// The extension of a script file (`ps1`, `cmd` or `bat`, lower case), or an error.
fn script_kind(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if SCRIPT_KINDS.contains(&ext.as_str()) {
        Ok(ext)
    } else {
        Err(format!(
            "{} is not a .ps1, .cmd or .bat script.",
            path.display()
        ))
    }
}

/// True when `file` (a name in the script's folder) would be taken for the script itself.
fn is_main_name(name: &str, file: &str) -> bool {
    SCRIPT_KINDS
        .iter()
        .any(|ext| file.eq_ignore_ascii_case(&format!("{name}.{ext}")))
}

/// Lists the scripts in `root`, sorted by name. A missing folder means no scripts yet.
pub fn list(root: &Path) -> Result<Vec<CustomScript>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let entries =
        fs::read_dir(root).map_err(|e| format!("Could not read {}: {e}", root.display()))?;
    let mut scripts = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("Could not read {}: {e}", root.display()))?;
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut files = Vec::new();
        walk(&entry.path(), "", &mut files)?;
        let mains: Vec<&String> = files
            .iter()
            .map(|(f, _)| f)
            .filter(|f| is_main_name(&name, f))
            .collect();
        let main = match mains.as_slice() {
            [one] => Some((*one).clone()),
            _ => None,
        };
        if let Some(main) = &main {
            files.retain(|(f, _)| f != main);
        }
        scripts.push(CustomScript { name, main, files });
    }
    scripts.sort_by_key(|s| s.name.to_lowercase());
    Ok(scripts)
}

/// Collects the files under `dir` (paths relative to the script folder, `\`-separated on
/// Windows), sorted.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, u64)>) -> Result<(), String> {
    let read = |e: std::io::Error| format!("Could not read {}: {e}", dir.display());
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(read)?
        .collect::<Result<_, _>>()
        .map_err(read)?;
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}{}{name}", std::path::MAIN_SEPARATOR)
        };
        let meta = entry.metadata().map_err(read)?;
        if meta.is_dir() {
            walk(&entry.path(), &relative, out)?;
        } else {
            out.push((relative, meta.len()));
        }
    }
    Ok(())
}

/// Creates the scripts folder; on Windows it is then closed to everyone but Administrators
/// and SYSTEM (students may sign in on the server seat).
fn ensure_root(root: &Path) -> Result<(), String> {
    if root.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(root).map_err(|e| format!("Could not create {}: {e}", root.display()))?;
    if let Err(e) = lock_down(root) {
        // An empty folder that is still open to others: take it away, so the next try locks it.
        let _ = fs::remove_dir(root);
        return Err(e);
    }
    Ok(())
}

// Not under `cargo test`: an unelevated test process (Administrators is deny-only in its token)
// could not read the folder once it is locked. The app always runs elevated (its manifest).
#[cfg(all(windows, not(test)))]
fn lock_down(root: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let icacls = Path::new(&system).join("System32").join("icacls.exe");
    // Administrators (S-1-5-32-544) and SYSTEM (S-1-5-18) only, by SID: names depend on the
    // Windows language.
    let output = std::process::Command::new(icacls)
        .arg(root)
        .args([
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-18:(OI)(CI)F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not run icacls: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not restrict {} to administrators: {}",
            root.display(),
            String::from_utf8_lossy(&output.stdout).trim()
        ))
    }
}

#[cfg(any(not(windows), test))]
fn lock_down(_root: &Path) -> Result<(), String> {
    Ok(())
}

/// Copies a file next to its target first and then renames it, so a half-copied file is never
/// used. Replaces a file that is already there.
fn copy_file(source: &Path, target: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| {
        format!(
            "Could not copy {} to {}: {e}",
            source.display(),
            target.display()
        )
    };
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut temp = target.as_os_str().to_owned();
    temp.push(".copying");
    let temp = PathBuf::from(temp);
    if let Err(e) = fs::copy(source, &temp) {
        // The temporary file may not exist; nothing else to clean up.
        let _ = fs::remove_file(&temp);
        return Err(fail(e));
    }
    fs::rename(&temp, target).map_err(fail)
}

fn script_dir(root: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let dir = root.join(name);
    if dir.is_dir() {
        Ok(dir)
    } else {
        Err(format!("{} does not exist any more.", dir.display()))
    }
}

/// Adds a new script from `source`; its file name (without extension) becomes the script's
/// name. Returns the name.
pub fn add_script(root: &Path, source: &Path) -> Result<String, String> {
    let ext = script_kind(source)?;
    let name = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    check_name(&name)?;
    ensure_root(root)?;
    let dir = root.join(&name);
    let taken = fs::read_dir(root)
        .map_err(|e| format!("Could not read {}: {e}", root.display()))?
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&name));
    if taken {
        return Err(format!(
            "There is already a script called {name}. Select it and use \"Replace the script\" \
             to change it, or rename the file."
        ));
    }
    fs::create_dir(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    if let Err(e) = copy_file(source, &dir.join(format!("{name}.{ext}"))) {
        // Leave no empty script behind; the folder holds nothing else.
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(name)
}

/// Replaces the script file of `name` with `source` (which may be another kind of script).
pub fn replace_main(root: &Path, name: &str, source: &Path) -> Result<(), String> {
    let ext = script_kind(source)?;
    let dir = script_dir(root, name)?;
    let target = dir.join(format!("{name}.{ext}"));
    copy_file(source, &target)?;
    for other in SCRIPT_KINDS.iter().filter(|k| **k != ext) {
        let old = dir.join(format!("{name}.{other}"));
        if old.is_file() {
            fs::remove_file(&old)
                .map_err(|e| format!("Could not delete {}: {e}", old.display()))?;
        }
    }
    Ok(())
}

/// Copies files into the script's folder, replacing files of the same name. Returns how many.
pub fn add_files(root: &Path, name: &str, sources: &[PathBuf]) -> Result<usize, String> {
    let dir = script_dir(root, name)?;
    for source in sources {
        let file = source
            .file_name()
            .ok_or_else(|| format!("{} is not a file.", source.display()))?;
        if is_main_name(name, &file.to_string_lossy()) {
            return Err(format!(
                "{} has the script's own name: use \"Replace the script\" for it.",
                source.display()
            ));
        }
        copy_file(source, &dir.join(file))?;
    }
    Ok(sources.len())
}

/// Copies a folder with everything in it into the script's folder (as a subfolder of the same
/// name), replacing files of the same name. Returns how many files were copied.
pub fn add_folder(root: &Path, name: &str, source: &Path) -> Result<usize, String> {
    let dir = script_dir(root, name)?;
    let folder = source
        .file_name()
        .ok_or_else(|| format!("{} cannot be copied as a folder.", source.display()))?;
    let source_full = fs::canonicalize(source)
        .map_err(|e| format!("Could not read {}: {e}", source.display()))?;
    let root_full =
        fs::canonicalize(root).map_err(|e| format!("Could not read {}: {e}", root.display()))?;
    if source_full.starts_with(&root_full) || root_full.starts_with(&source_full) {
        return Err(format!(
            "{} is (or holds) the scripts folder itself.",
            source.display()
        ));
    }
    copy_tree(source, &dir.join(folder))
}

fn copy_tree(source: &Path, target: &Path) -> Result<usize, String> {
    let read = |e: std::io::Error| format!("Could not read {}: {e}", source.display());
    fs::create_dir_all(target)
        .map_err(|e| format!("Could not create {}: {e}", target.display()))?;
    let mut count = 0;
    for entry in fs::read_dir(source).map_err(read)? {
        let entry = entry.map_err(read)?;
        let to = target.join(entry.file_name());
        if entry.file_type().map_err(read)?.is_dir() {
            count += copy_tree(&entry.path(), &to)?;
        } else {
            copy_file(&entry.path(), &to)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Deletes one of the script's other files (a path from `CustomScript::files`), and folders
/// left empty by it.
pub fn remove_file(root: &Path, name: &str, relative: &str) -> Result<(), String> {
    let dir = script_dir(root, name)?;
    let rel = Path::new(relative);
    let inside = rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if !inside || relative.is_empty() {
        return Err(format!("{relative} is not a file of {name}."));
    }
    let path = dir.join(rel);
    fs::remove_file(&path).map_err(|e| format!("Could not delete {}: {e}", path.display()))?;
    let mut parent = path.parent();
    while let Some(folder) = parent {
        if folder == dir {
            break;
        }
        let empty = fs::read_dir(folder).is_ok_and(|mut e| e.next().is_none());
        if !empty || fs::remove_dir(folder).is_err() {
            break;
        }
        parent = folder.parent();
    }
    Ok(())
}

/// The arguments of Invoke-LabCustomScript.ps1: `what` (`-Name '...'` or `-Shell ...`), how,
/// and on which PCs (empty = all lab PCs).
pub fn run_args(what: &str, run_as: RunAs, names: &[String]) -> String {
    let mut args = format!(
        "{what} -As {} -TimeoutMinutes {TIMEOUT_MINUTES}",
        run_as.arg()
    );
    if !names.is_empty() {
        let quoted: Vec<String> = names.iter().map(|n| ps_quote(n)).collect();
        args.push_str(&format!(" -ComputerName {}", quoted.join(",")));
    }
    args
}

fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{b} bytes"),
    }
}

/// Starts a file job; `work` gets the scripts folder.
fn spawn_job(
    app: &mut LabApp,
    what: String,
    work: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
) {
    let root = app.cfg.custom_scripts_dir();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The window may have been closed; then nobody needs the result.
        let _ = tx.send(work(&root));
    });
    app.custom_scripts.job = Some(Job { what, rx });
}

/// Collects the result of a finished file job. Called every frame.
pub fn poll(app: &mut LabApp, ctx: &egui::Context) {
    let Some(job) = &app.custom_scripts.job else {
        return;
    };
    let result = match job.rx.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Err(TryRecvError::Disconnected) => Err("Copying the files stopped unexpectedly.".into()),
    };
    app.custom_scripts.job = None;
    app.custom_scripts.reload();
    match result {
        Ok(text) => app.note(LineKind::Success, text),
        Err(e) => app.note(LineKind::Error, e),
    }
}

#[cfg(windows)]
mod dialog {
    use std::path::PathBuf;

    pub fn script() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose the script")
            .add_filter("Script (.ps1, .cmd, .bat)", &["ps1", "cmd", "bat"])
            .pick_file()
    }
    pub fn files() -> Option<Vec<PathBuf>> {
        rfd::FileDialog::new()
            .set_title("Choose the files the script needs")
            .pick_files()
    }
    pub fn folder() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a folder the script needs")
            .pick_folder()
    }
}

#[cfg(not(windows))]
mod dialog {
    use std::path::PathBuf;

    pub fn script() -> Option<PathBuf> {
        None
    }
    pub fn files() -> Option<Vec<PathBuf>> {
        None
    }
    pub fn folder() -> Option<PathBuf> {
        None
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Custom scripts",
        "Your own PowerShell or cmd commands, and scripts (.ps1, .cmd, .bat) with the files \
         they use, for things only your school needs. They run once, when you click Run, on \
         the PCs that are switched on.",
    );
    command_card(app, ui);
    let root = app.cfg.custom_scripts_dir();
    if app.custom_scripts.list.is_none() {
        app.custom_scripts.list = Some(list(&root));
    }
    let scripts = match app.custom_scripts.list.clone() {
        Some(Ok(scripts)) => scripts,
        Some(Err(e)) => {
            theme::callout(ui, Tone::Error, &e);
            if theme::button(ui, true, "Read again") {
                app.custom_scripts.reload();
            }
            return;
        }
        None => Vec::new(),
    };
    if app
        .custom_scripts
        .selected
        .as_ref()
        .is_none_or(|s| !scripts.iter().any(|c| &c.name == s))
    {
        app.custom_scripts.selected = scripts.first().map(|s| s.name.clone());
    }
    let idle = app.custom_scripts.job.is_none();

    theme::card(
        ui,
        None,
        "Your scripts",
        &format!(
            "Click Add a script and choose the .ps1, .cmd or .bat file: the app keeps a copy in \
             {} on this server, where only administrators can read it. The file name becomes \
             the script's name.",
            root.display()
        ),
        |ui| {
            if scripts.is_empty() {
                theme::empty_state(ui, theme::icon::CUSTOM_SCRIPTS, "No scripts yet.");
            }
            for script in &scripts {
                let note = match &script.main {
                    Some(main) => match script.files.len() {
                        0 => main.clone(),
                        1 => format!("{main}  + 1 file"),
                        n => format!("{main}  + {n} files"),
                    },
                    None => String::new(),
                };
                let row = theme::TickRow {
                    name: &script.name,
                    note: &note,
                    selectable: true,
                    selected: app.custom_scripts.selected.as_deref() == Some(&script.name),
                    problem: script
                        .main
                        .is_none()
                        .then_some("no single .ps1, .cmd or .bat"),
                    no_tick: true,
                    ..Default::default()
                }
                .show(ui, &mut true);
                if row.clicked {
                    app.custom_scripts.selected = Some(script.name.clone());
                }
            }
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                let label = format!("{} Add a script...", theme::icon::ADD);
                if theme::button(ui, idle, &label) {
                    if let Some(source) = dialog::script() {
                        let what = format!("Copying {}", source.display());
                        spawn_job(app, what, move |root| {
                            add_script(root, &source)
                                .map(|name| format!("Script {name} added. Select it to run it."))
                        });
                    }
                }
                if theme::button(ui, root.is_dir(), "Open the folder") {
                    if let Err(e) = std::process::Command::new("explorer.exe")
                        .arg(&root)
                        .spawn()
                    {
                        app.note(
                            LineKind::Error,
                            format!("Could not open {}: {e}", root.display()),
                        );
                    }
                }
            });
            if let Some(job) = &app.custom_scripts.job {
                ui.add_space(theme::space::S);
                ui.horizontal(|ui| {
                    theme::busy_mark(ui, theme::ACCENT);
                    ui.label(egui::RichText::new(format!("{}…", job.what)).color(theme::ACCENT));
                });
            }
        },
    );

    let selected = app
        .custom_scripts
        .selected
        .as_ref()
        .and_then(|s| scripts.iter().find(|c| &c.name == s))
        .cloned();
    if let Some(script) = selected {
        files_card(app, ui, &script, idle);
        run_card(app, ui, &script);
    }
}

fn files_card(app: &mut LabApp, ui: &mut Ui, script: &CustomScript, idle: bool) {
    let name = script.name.clone();
    theme::card(
        ui,
        None,
        &format!("Files of {name}"),
        "Everything here is copied to each PC, and the script runs from this folder: use \
         paths relative to the script (in PowerShell, $PSScriptRoot; in a .cmd, %~dp0). The \
         PCs cannot read network shares while it runs, so add every file it needs.",
        |ui| {
            match &script.main {
                Some(main) => {
                    theme::TickRow {
                        name: main,
                        note: "the script",
                        mono: true,
                        no_tick: true,
                        ..Default::default()
                    }
                    .show(ui, &mut true);
                }
                None => theme::callout(
                    ui,
                    Tone::Warning,
                    &format!(
                        "The folder needs exactly one {name}.ps1, {name}.cmd or {name}.bat: use \
                         Replace the script."
                    ),
                ),
            }
            let mut remove = None;
            for (file, bytes) in &script.files {
                let size = size_text(*bytes);
                let row = theme::TickRow {
                    name: file,
                    note: &size,
                    mono: true,
                    no_tick: true,
                    remove: Some("Delete this file from the server copy (your original stays)"),
                    ..Default::default()
                }
                .show(ui, &mut true);
                if row.removed {
                    remove = Some(file.clone());
                }
            }
            if let Some(file) = remove {
                let root = app.cfg.custom_scripts_dir();
                match remove_file(&root, &name, &file) {
                    Ok(()) => app.note(LineKind::Info, format!("{file} deleted from {name}.")),
                    Err(e) => app.note(LineKind::Error, e),
                }
                app.custom_scripts.reload();
            }
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, idle, "Add files...") {
                    if let Some(sources) = dialog::files() {
                        let what = format!("Copying {} file(s) to {name}", sources.len());
                        let name = name.clone();
                        spawn_job(app, what, move |root| {
                            add_files(root, &name, &sources)
                                .map(|n| format!("{n} file(s) added to {name}."))
                        });
                    }
                }
                if theme::button(ui, idle, "Add a folder...") {
                    if let Some(source) = dialog::folder() {
                        let what = format!("Copying {} to {name}", source.display());
                        let name = name.clone();
                        spawn_job(app, what, move |root| {
                            add_folder(root, &name, &source).map(|n| {
                                format!("{} added to {name} ({n} file(s)).", source.display())
                            })
                        });
                    }
                }
                if theme::button(ui, idle, "Replace the script...") {
                    if let Some(source) = dialog::script() {
                        let what = format!("Copying {}", source.display());
                        let name = name.clone();
                        spawn_job(app, what, move |root| {
                            replace_main(root, &name, &source)
                                .map(|()| format!("Script {name} replaced."))
                        });
                    }
                }
                if theme::danger_button(ui, idle && !app.runner.is_busy(), "Remove the script") {
                    let dir = app.cfg.custom_scripts_dir().join(&name);
                    let quoted = ps_quote(&dir.to_string_lossy());
                    let mut task = crate::tabs::plain_task(
                        &format!("Remove script {name}"),
                        format!(
                            "Remove-Item -LiteralPath {quoted} -Recurse -Force\n\
                             Write-Host ('Removed {{0}}' -f {quoted})"
                        ),
                    );
                    task.after = Some(After::ReloadCustomScripts);
                    app.ask(
                        &format!("Remove the script {name}?"),
                        "Remove the script",
                        &format!(
                            "{} and every file in it are deleted from this server. The files \
                             you chose it from are not touched.",
                            dir.display()
                        ),
                        None,
                        task,
                    );
                }
            });
        },
    );
}

/// Where and how a script or command runs; the script and the command keep their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunChoice {
    pub run_as: RunAs,
    pub target: Target,
}

/// What the Run button of a card was pressed for: the PCs (empty = all) and the label.
struct RunPressed {
    names: Vec<String>,
    label: String,
}

/// The "Run as" and "On" choices and the Run button. Returns what to run when it was clicked.
fn run_controls(
    app: &mut LabApp,
    ui: &mut Ui,
    choice: fn(&mut LabApp) -> &mut RunChoice,
    ready: bool,
) -> Option<RunPressed> {
    let selected: Vec<String> = app.pc_selected.iter().cloned().collect();
    if selected.is_empty() && choice(app).target == Target::Selected {
        choice(app).target = Target::All;
    }
    ui.horizontal_wrapped(|ui| {
        crate::tabs::field_label(ui, "Run as:");
        theme::choice(
            ui,
            &mut choice(app).run_as,
            &[
                (RunAs::Admin, "Administrator"),
                (RunAs::User, "Signed-in user (no admin rights)"),
            ],
        );
    });
    let run_as = choice(app).run_as;
    theme::hint(
        ui,
        match run_as {
            RunAs::Admin => {
                "Full rights on the PC, for installing and changing settings. PowerShell and cmd \
                 work here whatever the allowed-programs rules say. Nobody sees it: no window \
                 opens and it cannot ask questions."
            }
            RunAs::User => {
                "Runs as whoever is signed in (normally the student), with that account's rights, \
                 for their own settings. PCs where nobody is signed in are skipped. The student \
                 account is reset at the next restart."
            }
        },
    );
    if run_as == RunAs::User && app.progress.app_locker_mode == "Enforce" {
        theme::callout(
            ui,
            Tone::Warning,
            "The allowed-programs rules are enforced: students may not start cmd.exe or \
             PowerShell, so this is blocked when it runs as a student. Run it as Administrator, \
             or set the rules to Audit on the Allowed programs page first.",
        );
    }
    ui.add_space(theme::space::S);
    let all = app.cfg.pc_count;
    let some = format!("The {} PC(s) selected on the PCs page", selected.len());
    let every = format!("All {all} lab PCs");
    ui.horizontal_wrapped(|ui| {
        crate::tabs::field_label(ui, "On:");
        if selected.is_empty() {
            theme::choice(ui, &mut choice(app).target, &[(Target::All, &every)]);
            if theme::button(ui, true, "Select PCs...") {
                app.tab = Tab::Pcs;
            }
        } else {
            theme::choice(
                ui,
                &mut choice(app).target,
                &[(Target::All, &every), (Target::Selected, &some)],
            );
        }
    });
    ui.add_space(theme::space::S);
    let names = match choice(app).target {
        Target::All => Vec::new(),
        Target::Selected => selected,
    };
    let count = if names.is_empty() {
        all as usize
    } else {
        names.len()
    };
    let label = format!("Run on {count} PC(s)");
    let ready = ready && app.custom_scripts.job.is_none() && !app.runner.is_busy();
    theme::primary_button(ui, ready, &label).then_some(RunPressed { names, label })
}

/// The confirmation text: what runs, how and where.
fn run_question(what: &str, run_as: RunAs, names: &[String]) -> String {
    let who = match run_as {
        RunAs::Admin => "as administrator",
        RunAs::User => "as the signed-in user",
    };
    let on = if names.is_empty() {
        "every lab PC that is switched on".to_string()
    } else {
        format!("{} (those that are switched on)", names.join(", "))
    };
    format!("{what} runs {who} on {on}. Whatever it changes cannot be undone by Lab Manager.")
}

fn run_card(app: &mut LabApp, ui: &mut Ui, script: &CustomScript) {
    let name = script.name.clone();
    theme::card(
        ui,
        None,
        &format!("Run {name}"),
        &format!(
            "Runs once, now, on the PCs that are switched on; PCs that are off are skipped and \
             do not run it later. The output of each PC shows in Activity. A script still \
             running after {TIMEOUT_MINUTES} minutes is stopped. It never runs on the server."
        ),
        |ui| {
            let pressed = run_controls(
                app,
                ui,
                |a| &mut a.custom_scripts.script_run,
                script.main.is_some(),
            );
            if let Some(RunPressed { names, label }) = pressed {
                let run_as = app.custom_scripts.script_run.run_as;
                let args = run_args(&format!("-Name {}", ps_quote(&name)), run_as, &names);
                let task = app.script_task(
                    &format!("Custom script: {name}"),
                    "Invoke-LabCustomScript.ps1",
                    &args,
                );
                let what = script.main.as_deref().unwrap_or(&name);
                app.ask(
                    &format!("Run {name} now?"),
                    &label,
                    &run_question(what, run_as, &names),
                    None,
                    task,
                );
            }
        },
    );
}

/// A command typed on the page must not be empty or too long for an environment variable.
pub fn check_command(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Type a command first.".into());
    }
    if text.chars().count() > MAX_COMMAND {
        return Err(format!(
            "The command is longer than {MAX_COMMAND} characters: save it as a script instead."
        ));
    }
    if text.contains('\0') {
        return Err("The command contains a character that cannot be sent.".into());
    }
    Ok(())
}

fn command_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Run a command",
        &format!(
            "Type one or more lines of PowerShell or cmd and run them once, now, on the PCs that \
             are switched on. The output of each PC shows in Activity. A command still running \
             after {TIMEOUT_MINUTES} minutes is stopped. For something you use again, or that \
             needs files, add a script below."
        ),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::tabs::field_label(ui, "Language:");
                theme::choice(
                    ui,
                    &mut app.custom_scripts.shell,
                    &[
                        (Shell::PowerShell, "PowerShell"),
                        (Shell::Cmd, "Command prompt (cmd)"),
                    ],
                );
            });
            ui.add_space(theme::space::S);
            let hint = match app.custom_scripts.shell {
                Shell::PowerShell => "Get-Volume C | Select-Object SizeRemaining",
                Shell::Cmd => "ipconfig /all",
            };
            ui.add(
                egui::TextEdit::multiline(&mut app.custom_scripts.command)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint),
            );
            let check = check_command(&app.custom_scripts.command);
            if let Err(e) = &check {
                if !app.custom_scripts.command.trim().is_empty() {
                    theme::hint(ui, e);
                }
            }
            ui.add_space(theme::space::S);
            let pressed = run_controls(
                app,
                ui,
                |a| &mut a.custom_scripts.command_run,
                check.is_ok(),
            );
            if let Some(RunPressed { names, label }) = pressed {
                let run_as = app.custom_scripts.command_run.run_as;
                let shell = app.custom_scripts.shell;
                let args = run_args(&format!("-Shell {}", shell.arg()), run_as, &names);
                let mut task = app.script_task(
                    &format!("{} command", shell.label()),
                    "Invoke-LabCustomScript.ps1",
                    &args,
                );
                // As an environment variable: a command may hold a password, which must not
                // appear on a command line.
                task.env = vec![(COMMAND_ENV.to_string(), app.custom_scripts.command.clone())];
                let what = format!("This {} command", shell.label());
                app.ask(
                    "Run this command now?",
                    &label,
                    &format!(
                        "{}\n\n{}",
                        command_preview(&app.custom_scripts.command),
                        run_question(&what, run_as, &names)
                    ),
                    None,
                    task,
                );
            }
        },
    );
}

/// The first lines of a command, for the confirmation.
fn command_preview(text: &str) -> String {
    const LINES: usize = 8;
    let lines: Vec<&str> = text.trim().lines().collect();
    let mut shown: Vec<String> = lines
        .iter()
        .take(LINES)
        .map(|l| {
            let l = l.trim_end();
            if l.chars().count() > 120 {
                format!("{}…", l.chars().take(120).collect::<String>())
            } else {
                l.to_string()
            }
        })
        .collect();
    if lines.len() > LINES {
        shown.push(format!("… and {} more line(s)", lines.len() - LINES));
    }
    shown.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lab-custom-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_follow_the_script_rule() {
        for ok in ["Printers", "Map drive", "setup_v2.1", "7zip-config"] {
            assert!(check_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            " lead",
            ".hidden",
            "trail.",
            "trail ",
            "a/b",
            "a\\b",
            "quote'",
            "naïve",
            &"x".repeat(61),
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_name_rule_matches_the_powershell_script() {
        let script = crate::config::SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabCustomScript.ps1")
            .unwrap()
            .1;
        assert!(script.contains("'^[A-Za-z0-9][A-Za-z0-9 ._-]{0,59}$'"));
        assert!(script.contains("@('.ps1', '.cmd', '.bat'"));
        assert!(script.contains("[ValidateSet('Admin', 'User')]"));
        let common = crate::config::SCRIPTS
            .iter()
            .find(|(n, _)| *n == "LabCommon.ps1")
            .unwrap()
            .1;
        assert!(common.contains("'\\LabScripts'"));
    }

    #[test]
    fn add_list_replace_and_remove() {
        let work = scratch("flow");
        let root = work.join("LabScripts");
        let source = work.join("src");
        fs::create_dir_all(source.join("Driver").join("x64")).unwrap();
        fs::write(source.join("Install printer.ps1"), "Write-Host hi").unwrap();
        fs::write(source.join("other.cmd"), "@echo off").unwrap();
        fs::write(source.join("settings.ini"), "a=1").unwrap();
        fs::write(source.join("Driver").join("x64").join("drv.inf"), "inf").unwrap();

        let name = add_script(&root, &source.join("Install printer.ps1")).unwrap();
        assert_eq!(name, "Install printer");
        assert!(add_script(&root, &source.join("Install printer.ps1")).is_err());
        assert_eq!(
            add_files(&root, &name, &[source.join("settings.ini")]),
            Ok(1)
        );
        assert_eq!(add_folder(&root, &name, &source.join("Driver")), Ok(1));
        // A file with the script's own name would make two scripts.
        fs::write(source.join("Install printer.CMD"), "x").unwrap();
        assert!(add_files(&root, &name, &[source.join("Install printer.CMD")]).is_err());

        let scripts = list(&root).unwrap();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].main.as_deref(), Some("Install printer.ps1"));
        let sep = std::path::MAIN_SEPARATOR;
        let files: Vec<&str> = scripts[0].files.iter().map(|(f, _)| f.as_str()).collect();
        let driver = format!("Driver{sep}x64{sep}drv.inf");
        assert_eq!(files, vec![driver.as_str(), "settings.ini"]);

        // Replacing with another kind of script leaves only the new one.
        replace_main(&root, &name, &source.join("other.cmd")).unwrap();
        let scripts = list(&root).unwrap();
        assert_eq!(scripts[0].main.as_deref(), Some("Install printer.cmd"));
        assert!(!root.join(&name).join("Install printer.ps1").exists());
        assert!(!root
            .join(&name)
            .join("Install printer.cmd.copying")
            .exists());

        remove_file(&root, &name, &driver).unwrap();
        assert!(!root.join(&name).join("Driver").exists());
        assert!(remove_file(&root, &name, "../outside").is_err());
        fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn only_scripts_with_good_names_are_added() {
        let work = scratch("bad");
        let root = work.join("LabScripts");
        fs::write(work.join("notes.txt"), "x").unwrap();
        fs::write(work.join("bad'name.ps1"), "x").unwrap();
        assert!(add_script(&root, &work.join("notes.txt")).is_err());
        assert!(add_script(&root, &work.join("bad'name.ps1")).is_err());
        assert_eq!(list(&root), Ok(Vec::new()));
        // A folder cannot be copied into itself.
        fs::write(work.join("Setup.bat"), "x").unwrap();
        let name = add_script(&root, &work.join("Setup.bat")).unwrap();
        assert!(add_folder(&root, &name, &root).is_err());
        assert!(add_folder(&root, &name, &work).is_err());
        fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn a_folder_without_one_script_is_flagged() {
        let work = scratch("flag");
        let dir = work.join("Two");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Two.ps1"), "x").unwrap();
        fs::write(dir.join("Two.bat"), "x").unwrap();
        let scripts = list(&work).unwrap();
        assert_eq!(scripts[0].main, None);
        assert_eq!(scripts[0].files.len(), 2);
        fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn typed_commands_are_checked() {
        assert!(check_command("  \n ").is_err());
        assert!(check_command("ipconfig /all").is_ok());
        assert!(check_command(&"x".repeat(MAX_COMMAND + 1)).is_err());
        assert!(check_command("a\0b").is_err());
        let long: String = (1..=10).map(|n| format!("line {n}\n")).collect();
        let preview = command_preview(&long);
        assert!(preview.starts_with("line 1\nline 2"));
        assert!(preview.ends_with("… and 2 more line(s)"));
        let script = crate::config::SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabCustomScript.ps1")
            .unwrap()
            .1;
        assert!(script.contains(&format!("$env:{COMMAND_ENV}")));
        assert!(script.contains("[ValidateSet('PowerShell', 'Cmd')][string]$Shell"));
    }

    #[test]
    fn run_arguments() {
        assert_eq!(
            run_args("-Name 'Map drive'", RunAs::User, &[]),
            "-Name 'Map drive' -As User -TimeoutMinutes 10"
        );
        assert_eq!(
            run_args(
                "-Shell Cmd",
                RunAs::Admin,
                &["LAB-01".into(), "LAB-02".into()]
            ),
            "-Shell Cmd -As Admin -TimeoutMinutes 10 -ComputerName 'LAB-01','LAB-02'"
        );
    }
}

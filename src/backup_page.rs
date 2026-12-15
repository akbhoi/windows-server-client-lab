//! The Backup page: make an encrypted backup file, see the backups on the server, restore one.
//!
//! Making a backup: `Backup-LabSettings.ps1` gathers the server parts into a new folder in the
//! backup folder, then a background thread adds the app's files, packs and encrypts everything
//! (`backup::pack`), writes the .labbackup file and deletes the folder. Restoring: a background
//! thread decrypts the file into a new folder there; `Restore-LabSettings.ps1` puts the files
//! back, the setup steps re-apply them, and the folder is deleted.
//! Passwords stay in memory in the app and are cleared as soon as they are used.

use crate::backup::{self, Manifest};
use crate::config::LabConfig;
use crate::runner::{ps_quote, LineKind};
use crate::theme::{self, Tone};
use crate::{After, LabApp, PendingTask};
use eframe::egui::{self, RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// An opened backup, waiting for "Restore" or "Use only its settings".
pub struct Opened {
    file: PathBuf,
    manifest: Manifest,
    settings: LabConfig,
    has_wallpaper: bool,
    /// The unpacked files, when the backup folder exists (needed for a full restore).
    dir: Option<PathBuf>,
}

enum JobResult {
    Saved(Result<(PathBuf, usize), String>),
    Opened(Result<Box<Opened>, String>),
}

struct Job {
    what: &'static str,
    rx: Receiver<JobResult>,
}

#[derive(Default)]
pub struct BackupPage {
    password: String,
    again: String,
    /// Between gathering the server parts and packing: the folder and the password.
    pending: Option<(PathBuf, String)>,
    job: Option<Job>,
    restore_file: String,
    restore_password: String,
    opened: Option<Opened>,
    reapply: bool,
    student_password: String,
}

impl BackupPage {
    /// True while a backup is being made or opened.
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.job.is_some()
    }
}

fn spawn_job(
    app: &mut LabApp,
    what: &'static str,
    work: impl FnOnce() -> JobResult + Send + 'static,
) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The app may have been closed; then nobody needs the result.
        let _ = tx.send(work());
    });
    app.backup.job = Some(Job { what, rx });
}

/// A new folder name inside the backup folder, e.g. `.staging-1765790000123` (milliseconds).
fn work_dir(cfg: &LabConfig, kind: &str) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    backup::backups_dir(cfg).join(format!(".{kind}-{millis}"))
}

/// Deletes a working folder; a failure is reported, because it may hold the Veyon key.
fn remove_work_dir(app: &mut LabApp, dir: &Path) {
    if dir.exists() {
        if let Err(e) = std::fs::remove_dir_all(dir) {
            app.note(
                LineKind::Warning,
                format!(
                    "Could not delete {} ({e}). Delete it by hand: it holds unencrypted settings.",
                    dir.display()
                ),
            );
        }
    }
}

/// Collects the result of a finished backup job. Called every frame.
pub fn poll(app: &mut LabApp, ctx: &egui::Context) {
    let Some(job) = &app.backup.job else {
        return;
    };
    let result = match job.rx.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        Err(TryRecvError::Disconnected) => {
            let what = job.what;
            app.backup.job = None;
            app.note(LineKind::Error, format!("{what} stopped unexpectedly."));
            return;
        }
    };
    app.backup.job = None;
    match result {
        JobResult::Saved(Ok((file, pruned))) => {
            let mut text = format!("Backup saved: {}", file.display());
            if pruned > 0 {
                text.push_str(&format!(
                    " ({pruned} older backup(s) deleted, the newest {} are kept)",
                    backup::KEEP
                ));
            }
            app.note(LineKind::Success, text);
        }
        JobResult::Opened(Ok(opened)) => {
            app.backup.reapply = opened.dir.is_some() && app.progress.steps_done.contains(&8);
            app.backup.opened = Some(*opened);
        }
        JobResult::Saved(Err(e)) | JobResult::Opened(Err(e)) => app.note(LineKind::Error, e),
    }
}

/// Called when `Backup-LabSettings.ps1` or the restore task has finished (lib.rs `finished`).
pub fn task_finished(app: &mut LabApp, after: After, success: bool) {
    match after {
        After::BackupGathered => {
            let Some((staging, password)) = app.backup.pending.take() else {
                return;
            };
            if !success {
                remove_work_dir(app, &staging);
                return;
            }
            let cfg = app.cfg.clone();
            let settings = crate::config::app_settings_path();
            let progress = app
                .progress_path
                .clone()
                .map(|path| (path, app.progress.clone()));
            spawn_job(app, "Saving the backup", move || {
                let result = (|| {
                    let (entries, name) = backup::collect(
                        &cfg,
                        &settings,
                        progress.as_ref().map(|(p, s)| (p.as_path(), s)),
                        &staging,
                    )?;
                    let packed = backup::pack(&entries, &password, None)?;
                    let dir = backup::backups_dir(&cfg);
                    let file = dir.join(name);
                    let tmp = file.with_extension("tmp-labmanager");
                    std::fs::write(&tmp, &packed)
                        .and_then(|()| std::fs::rename(&tmp, &file))
                        .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
                    let pruned = backup::prune(&dir, backup::KEEP)?.len();
                    Ok((file, pruned))
                })();
                // The gathered parts are in the file now (or the backup failed): either way the
                // unencrypted folder goes.
                let cleanup = std::fs::remove_dir_all(&staging).map_err(|e| {
                    format!(
                        "Could not delete {} ({e}). Delete it by hand: it holds unencrypted settings.",
                        staging.display()
                    )
                });
                JobResult::Saved(result.and_then(|saved| cleanup.map(|()| saved)))
            });
        }
        After::Restored => {
            if let Some(opened) = app.backup.opened.take() {
                if let Some(dir) = &opened.dir {
                    remove_work_dir(app, dir);
                }
            }
            if success {
                app.reload_from_disk();
            }
        }
        _ => {}
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Backup",
        "Keep every Lab Manager setting in one file, locked with a password, and bring it back \
         on this server or a new one.",
    );
    make_card(app, ui);
    list_card(app, ui);
    restore_card(app, ui);
}

fn make_card(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy() || app.backup.busy();
    let share_ready = app.cfg.config_dir().is_dir();
    theme::card(
        ui,
        None,
        "Make a backup",
        "One file with the settings, the lists of programs and websites, your custom scripts, \
         the wallpaper, the lab policies, the Veyon key and the web filter's settings. Keep it \
         on your phone, a laptop or cloud storage.",
        |ui| {
            if !share_ready {
                theme::callout(
                    ui,
                    Tone::Info,
                    "Backups are possible once setup step 5 (Folders, shares and scripts) has run.",
                );
                return;
            }
            password_row(ui, "Backup password:", &mut app.backup.password);
            password_row(ui, "Type it again:", &mut app.backup.again);
            let problem = backup::password_problem(&app.backup.password, &app.backup.again);
            if let (Some(problem), false) = (problem, app.backup.again.is_empty()) {
                theme::callout(ui, Tone::Warning, problem);
            }
            ui.add_space(theme::space::S);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, !busy && problem.is_none(), "Make a backup") {
                    start_backup(app);
                }
                if let Some(job) = &app.backup.job {
                    theme::busy_mark(ui, theme::ACCENT);
                    ui.label(RichText::new(format!("{}…", job.what)).color(theme::MUTED));
                }
            });
            theme::hint(
                ui,
                "Without this password nobody can open the file, Lab Manager included. Write it \
                 down somewhere safe. Installers, exam results, passwords and student files are \
                 not in the backup.",
            );
        },
    );
}

fn start_backup(app: &mut LabApp) {
    let dir = backup::backups_dir(&app.cfg);
    if let Err(e) = crate::custom_scripts::ensure_root(&dir) {
        app.note(LineKind::Error, e);
        return;
    }
    let staging = work_dir(&app.cfg, "staging");
    let args = format!("-Destination {}", ps_quote(&staging.to_string_lossy()));
    let mut task = app.script_task(
        "Backup: gather server parts",
        "Backup-LabSettings.ps1",
        &args,
    );
    task.after = Some(After::BackupGathered);
    let password = std::mem::take(&mut app.backup.password);
    app.backup.again.clear();
    app.backup.pending = Some((staging, password));
    app.start(task);
}

fn list_card(app: &mut LabApp, ui: &mut Ui) {
    let dir = backup::backups_dir(&app.cfg);
    let files = backup::list(&dir);
    theme::card(
        ui,
        None,
        "Backups on this server",
        &format!(
            "In {}, which only administrators can open. The newest {} are kept.",
            dir.display(),
            backup::KEEP
        ),
        |ui| {
            if files.is_empty() {
                theme::hint(ui, "No backups yet.");
            } else {
                egui::Grid::new("backup-files")
                    .striped(true)
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for (path, size, _) in &files {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            ui.label(&name);
                            ui.label(RichText::new(size_text(*size)).color(theme::MUTED));
                            if theme::button(ui, app.backup.opened.is_none(), "Restore…") {
                                app.backup.restore_file = path.to_string_lossy().into_owned();
                            }
                            ui.end_row();
                        }
                    });
            }
            if dir.is_dir() && theme::button(ui, true, "Open the backup folder") {
                crate::tabs::open_in_explorer(app, &dir.to_string_lossy());
            }
        },
    );
}

fn restore_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Restore from a backup",
        "Brings back the settings, lists, custom scripts, wallpaper, Veyon key and web filter \
         settings, then applies them to the lab again.",
        |ui| {
            if app.backup.opened.is_some() {
                opened_view(app, ui);
            } else {
                open_form(app, ui);
            }
        },
    );
}

fn open_form(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.backup.busy();
    ui.horizontal(|ui| {
        crate::tabs::field_label(ui, "Backup file:");
        ui.add(theme::field(&mut app.backup.restore_file, theme::FIELD));
        if cfg!(windows) && theme::button(ui, !busy, "Choose…") {
            if let Some(path) = pick_backup(&backup::backups_dir(&app.cfg)) {
                app.backup.restore_file = path.to_string_lossy().into_owned();
            }
        }
    });
    password_row(ui, "Backup password:", &mut app.backup.restore_password);
    ui.add_space(theme::space::S);
    let ready = !busy
        && !app.backup.restore_file.trim().is_empty()
        && !app.backup.restore_password.is_empty();
    if theme::primary_button(ui, ready, "Open the backup") {
        open_backup(app);
    }
    theme::hint(
        ui,
        "Opening only shows what the file holds; nothing changes until you press Restore.",
    );
}

fn open_backup(app: &mut LabApp) {
    let file = PathBuf::from(app.backup.restore_file.trim());
    let password = std::mem::take(&mut app.backup.restore_password);
    // Unpack only where the full restore can use it: in the backup folder, once the share exists.
    let dir = (app.cfg.config_dir().is_dir()
        && crate::custom_scripts::ensure_root(&backup::backups_dir(&app.cfg)).is_ok())
    .then(|| work_dir(&app.cfg, "restore"));
    spawn_job(app, "Opening the backup", move || {
        JobResult::Opened((|| {
            let bytes = backup::read_file(&file)?;
            let entries = backup::unpack(&bytes, &password)?;
            let manifest = backup::manifest_of(&entries)?;
            let settings = backup::settings_of(&entries)?;
            let has_wallpaper = entries.iter().any(|e| e.name == "Wallpaper/wallpaper.jpg");
            if let Some(dir) = &dir {
                backup::write_entries(&entries, dir)?;
            }
            Ok(Box::new(Opened {
                file,
                manifest,
                settings,
                has_wallpaper,
                dir,
            }))
        })())
    });
}

/// Plain names of the server parts in a backup.
fn part_names(manifest: &Manifest) -> String {
    let names: Vec<&str> = manifest
        .parts
        .iter()
        .filter_map(|p| match p.as_str() {
            "GroupPolicy" => Some("lab policies"),
            "VeyonKey" => Some("Veyon key"),
            "VeyonConfig" => Some("Veyon settings"),
            "AdGuard" => Some("AdGuard Home settings"),
            _ => None,
        })
        .collect();
    let mut all = vec!["settings and lists", "custom scripts"];
    all.extend(names);
    all.join(", ")
}

fn opened_view(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy() || app.backup.busy();
    let Some(opened) = &app.backup.opened else {
        return;
    };
    let m = &opened.manifest;
    egui::Grid::new("backup-opened")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for (label, value) in [
                ("File", opened.file.display().to_string()),
                ("From server", m.server_name.clone()),
                ("Made on", m.created.clone()),
                ("Lab Manager version", m.app_version.clone()),
                ("Holds", part_names(m)),
            ] {
                ui.label(RichText::new(label).color(theme::MUTED));
                ui.label(value);
                ui.end_row();
            }
        });
    if !m.server_name.eq_ignore_ascii_case(&app.cfg.server_name) {
        theme::callout(
            ui,
            Tone::Warning,
            &format!(
                "This backup comes from {}, this server is set up as {}. Restoring replaces this \
                 server's settings with those of {}.",
                m.server_name, app.cfg.server_name, m.server_name
            ),
        );
    }
    let full_restore = opened.dir.is_some();
    let can_reapply = full_restore && app.progress.steps_done.contains(&8);
    ui.add_space(theme::space::S);
    if !full_restore {
        theme::callout(
            ui,
            Tone::Info,
            "This server is not set up yet. \"Use its settings\" fills in every setting from the \
             backup; run the setup wizard with them, then restore the whole backup here after \
             step 5 to bring back the lists, scripts and Veyon key.",
        );
    } else {
        ui.add_enabled_ui(can_reapply, |ui| {
            ui.checkbox(
                &mut app.backup.reapply,
                "Apply everything to the lab again (Group Policy, websites, allowed programs, \
                 Veyon, wallpaper)",
            );
        });
        if !can_reapply {
            theme::hint(
                ui,
                "Applying needs the setup steps up to 8 (Group Policy) on this server. Until \
                 then only the files are put back.",
            );
        }
        if app.backup.reapply {
            let label = format!("Password of {}:", app.cfg.student_user);
            password_row(ui, &label, &mut app.backup.student_password);
        }
    }
    ui.add_space(theme::space::S);
    let reapply = app.backup.reapply && can_reapply;
    let restore_ready =
        !busy && full_restore && (!reapply || !app.backup.student_password.is_empty());
    let mut use_settings = false;
    let mut restore = false;
    let mut close = false;
    ui.horizontal(|ui| {
        if full_restore && theme::danger_button(ui, restore_ready, "Restore") {
            restore = true;
        }
        if theme::button(ui, !busy, "Use only its settings") {
            use_settings = true;
        }
        if theme::button(ui, !busy, "Close") {
            close = true;
        }
    });
    if restore {
        ask_restore(app, reapply);
    } else if use_settings {
        use_only_settings(app);
    } else if close {
        if let Some(opened) = app.backup.opened.take() {
            if let Some(dir) = &opened.dir {
                remove_work_dir(app, dir);
            }
        }
        app.backup.student_password.clear();
    }
}

/// The restore task: the files back in place, then (on a set-up server) the steps that apply
/// them, in the modes the backup was made with. Only fixed words go into the command.
fn restore_task(app: &LabApp, opened: &Opened, dir: &Path, reapply: bool) -> PendingTask {
    let script = |name: &str| ps_quote(&app.script_path(name));
    let setup = script("Invoke-LabSetup.ps1");
    let mut lines = vec![format!(
        "& {} -From {}{}",
        script("Restore-LabSettings.ps1"),
        ps_quote(&dir.to_string_lossy()),
        if reapply { " -WithProgress" } else { "" }
    )];
    if reapply {
        let m = &opened.manifest;
        lines.push(format!("& {setup} -Step GroupPolicy"));
        match m.web_filter_mode.as_str() {
            "AllowList" => {
                lines.push(format!(
                    "& {} -Mode AllowList",
                    script("Set-LabWebFilter.ps1")
                ));
                lines.push(format!("& {setup} -Step EdgeAllowList"));
            }
            "BlockList" => {
                lines.push(format!(
                    "& {} -Mode BlockList",
                    script("Set-LabWebFilter.ps1")
                ));
                lines.push(format!("& {setup} -Step EdgeOpen"));
            }
            _ => {}
        }
        if let Some(mode) = ["Audit", "Enforce"]
            .into_iter()
            .find(|mode| *mode == m.app_locker_mode)
        {
            lines.push(format!(
                "& {} -Mode {mode}",
                script("New-LabAppLockerPolicy.ps1")
            ));
        }
        if m.parts.iter().any(|p| p == "VeyonKey") {
            lines.push(format!("& {setup} -Step Veyon"));
        }
        if let Some(style) = ["Fill", "Fit", "Stretch", "Center"]
            .into_iter()
            .find(|style| *style == m.wallpaper_style)
            .filter(|_| opened.has_wallpaper)
        {
            lines.push(format!(
                "& {} -Style {style}",
                script("Set-LabWallpaper.ps1")
            ));
        }
    }
    let mut task = crate::tabs::plain_task("Restore from backup", lines.join("\n"));
    task.after = Some(After::Restored);
    if reapply {
        task.env = vec![(
            "LAB_STUDENT_PASSWORD".to_string(),
            app.backup.student_password.clone(),
        )];
    }
    task
}

fn ask_restore(app: &mut LabApp, reapply: bool) {
    let Some(opened) = &app.backup.opened else {
        return;
    };
    let Some(dir) = opened.dir.clone() else {
        return;
    };
    let task = restore_task(app, opened, &dir, reapply);
    app.backup.student_password.clear();
    let body = if reapply {
        "The settings, lists, custom scripts and wallpaper on this server are replaced by those \
         in the backup, then the lab policies, websites, allowed programs, Veyon and wallpaper \
         are applied again. Files that are not in the backup stay."
    } else {
        "The settings, lists, custom scripts and wallpaper on this server are replaced by those \
         in the backup. Files that are not in the backup stay."
    };
    app.ask("Restore from this backup?", "Restore", body, None, task);
}

/// Fills in every setting from the backup (for a new server, before the setup wizard).
fn use_only_settings(app: &mut LabApp) {
    let Some(opened) = app.backup.opened.take() else {
        return;
    };
    if let Some(dir) = &opened.dir {
        remove_work_dir(app, dir);
    }
    let previous = std::mem::replace(&mut app.cfg, opened.settings);
    app.refresh_settings_text();
    if crate::tabs::save_settings(app) {
        app.note(
            LineKind::Success,
            format!(
                "Settings from the backup of {} are in place. Check them on the Settings page.",
                opened.manifest.server_name
            ),
        );
    } else {
        app.cfg = previous;
        app.refresh_settings_text();
    }
}

/// "6 KB", "3.2 MB".
fn size_text(bytes: u64) -> String {
    if bytes < 1_048_576 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    }
}

fn password_row(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        crate::tabs::field_label(ui, label);
        ui.add(theme::field(value, theme::FIELD_SHORT).password(true));
    });
}

/// The Windows Open dialog for a .labbackup file.
fn pick_backup(start: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Choose the backup file")
            .add_filter("Lab Manager backup (.labbackup)", &[backup::EXTENSION]);
        if start.is_dir() {
            dialog = dialog.set_directory(start);
        }
        dialog.pick_file()
    }
    #[cfg(not(windows))]
    {
        let _ = start;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wizard::SetupProgress;

    fn opened(manifest: Manifest, has_wallpaper: bool) -> Opened {
        Opened {
            file: PathBuf::from("b.labbackup"),
            manifest,
            settings: LabConfig::default(),
            has_wallpaper,
            dir: Some(PathBuf::from(r"D:\Backups\.restore-1")),
        }
    }

    #[test]
    fn restore_task_reapplies_the_saved_modes() {
        let ctx = egui::Context::default();
        let app = LabApp::new_headless(&ctx, LabConfig::default(), true, SetupProgress::default());
        let manifest = Manifest {
            parts: vec!["VeyonKey".into()],
            web_filter_mode: "BlockList".into(),
            app_locker_mode: "Enforce".into(),
            wallpaper_style: "Fit".into(),
            ..Manifest::default()
        };
        let o = opened(manifest, true);
        let dir = o.dir.clone().unwrap();
        let task = restore_task(&app, &o, &dir, true);
        let body = &task.body;
        for expected in [
            "Restore-LabSettings.ps1",
            "-WithProgress",
            "-Step GroupPolicy",
            "-Mode BlockList",
            "-Step EdgeOpen",
            "New-LabAppLockerPolicy.ps1' -Mode Enforce",
            "-Step Veyon",
            "Set-LabWallpaper.ps1' -Style Fit",
        ] {
            assert!(body.contains(expected), "{expected} missing in {body}");
        }
        assert_eq!(task.after, Some(After::Restored));
        assert_eq!(task.env[0].0, "LAB_STUDENT_PASSWORD");

        let files_only = restore_task(&app, &o, &dir, false);
        assert!(!files_only.body.contains("GroupPolicy"));
        assert!(!files_only.body.contains("-WithProgress"));
        assert!(files_only.env.is_empty());

        // Unknown words from the file never reach the command.
        let odd = Manifest {
            web_filter_mode: "AllowList; Remove-Item C:\\".into(),
            app_locker_mode: "x".into(),
            wallpaper_style: "Fill".into(),
            ..Manifest::default()
        };
        let o = opened(odd, false);
        let task = restore_task(&app, &o, &dir, true);
        assert!(!task.body.contains("Remove-Item"));
        assert!(!task.body.contains("Set-LabWebFilter"));
        assert!(!task.body.contains("New-LabAppLockerPolicy"));
        assert!(!task.body.contains("Set-LabWallpaper"));
    }
}

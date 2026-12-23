//! Lab Manager — runs the school lab's setup and day-to-day management from one window,
//! without the terminal or the Group Policy Management console.
//!
//! The real work is done by the PowerShell scripts in `scripts/` (embedded in the exe and
//! copied to the server). This app edits the settings and lists those scripts read, and runs
//! the scripts with the right arguments.

pub mod backup;
pub mod backup_page;
pub mod class_mode;
pub mod client_link;
pub mod config;
pub mod custom_scripts;
pub mod exam;
pub mod exam_page;
pub mod help;
pub mod history;
mod install;
pub mod installers;
pub mod kit;
pub mod logo;
pub mod office;
pub mod phone;
pub mod phone_auth;
pub mod phone_page;
pub mod phone_web;
pub mod practical;
pub mod practical_page;
pub mod printers;
pub mod runner;
pub mod schedule;
pub mod service;
pub mod service_link;
pub mod students;
pub mod tabs;
pub mod theme;
pub mod tray;
pub mod validate;
pub mod wallpaper;
pub mod websites;
pub mod wizard;

use config::{AllowedPrograms, LabConfig, SoftwareList};
use eframe::egui;
use runner::{ps_quote, LineKind, Runner, Slot, TaskKind};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use wizard::{SetupProgress, Wizard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Pcs,
    Practical,
    Software,
    Programs,
    Websites,
    Wallpaper,
    Printers,
    CustomScripts,
    Updates,
    Maintenance,
    Backup,
    Settings,
    Phone,
    Help,
}

impl Tab {
    /// Sidebar groups: what a teacher uses every day, then what is set up once.
    const GROUPS: [(&'static str, &'static [Tab]); 2] = [
        (
            "Every day",
            &[
                Tab::Pcs,
                Tab::Practical,
                Tab::Software,
                Tab::Programs,
                Tab::Websites,
                Tab::Wallpaper,
                Tab::Printers,
                Tab::CustomScripts,
                Tab::Updates,
                Tab::Maintenance,
                Tab::Backup,
            ],
        ),
        ("Setting up", &[Tab::Settings, Tab::Phone, Tab::Help]),
    ];
    fn icon(self) -> &'static str {
        match self {
            Tab::Pcs => theme::icon::PCS,
            Tab::Practical => theme::icon::PRACTICAL,
            Tab::Software => theme::icon::SOFTWARE,
            Tab::Programs => theme::icon::PROGRAMS,
            Tab::Websites => theme::icon::WEBSITES,
            Tab::Wallpaper => theme::icon::WALLPAPER,
            Tab::Printers => theme::icon::PRINTERS,
            Tab::CustomScripts => theme::icon::CUSTOM_SCRIPTS,
            Tab::Updates => theme::icon::UPDATES,
            Tab::Maintenance => theme::icon::MAINTENANCE,
            Tab::Backup => theme::icon::BACKUP,
            Tab::Settings => theme::icon::SETTINGS,
            Tab::Phone => theme::icon::PHONE,
            Tab::Help => theme::icon::HELP,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Tab::Pcs => "PCs",
            Tab::Practical => "Class",
            Tab::Software => "Software",
            Tab::Programs => "Allowed programs",
            Tab::Websites => "Websites",
            Tab::Wallpaper => "Wallpaper",
            Tab::Printers => "Printers",
            Tab::CustomScripts => "Custom scripts",
            Tab::Updates => "Updates",
            Tab::Maintenance => "Maintenance",
            Tab::Backup => "Backup",
            Tab::Settings => "Settings",
            Tab::Phone => "Phone access",
            Tab::Help => "Help",
        }
    }
}

/// A PowerShell task waiting to be started (possibly after the user confirms).
#[derive(Clone)]
pub struct PendingTask {
    pub kind: TaskKind,
    pub title: String,
    pub body: String,
    pub env: Vec<(String, String)>,
    pub after: Option<After>,
    /// The setup step (1 to 11) this task completes when it succeeds.
    pub setup_step: Option<u8>,
}

/// Something the app does itself after a task succeeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    DeployToShare,
    ReloadLists,
    ShortcutsCreated,
    /// The allowed-programs rules were written in this mode ("Audit" or "Enforce").
    AppLocker(&'static str),
    /// The web filter was set to this mode ("AllowList", "BlockList" or "Off").
    WebFilter(&'static str),
    /// The RapidTyping step ran (Invoke-LabSetup.ps1 -Step RapidTyping).
    RapidTyping,
    /// A custom script was removed: read the scripts folder again.
    ReloadCustomScripts,
    /// Maintenance turned the web filter off for Windows updates (recorded even when the
    /// task failed afterwards, since the filter may be off by then).
    FilterOffForUpdates,
    /// Backup-LabSettings.ps1 gathered the server parts: pack and encrypt the backup (also
    /// reported when it failed, so the gathered folder is deleted).
    BackupGathered,
    /// A backup was restored: read the settings again (the folder is deleted either way).
    Restored,
    /// The sign-in task was made (true) or removed (false).
    SignInTask(bool),
    /// PCs were switched to start in Lab Client, or back: read the PC status again.
    ClientStart,
    /// Exam mode was switched on (true) or off (false).
    ExamMode(bool),
    /// The phone tunnel was installed (true: phone access on) or removed (false, recorded
    /// even when the task failed, so the phone site stops answering either way).
    PhoneAccess(bool),
}

/// A short result shown in the corner of the window: errors until closed, other results
/// for `FLASH_SECONDS`.
pub struct Flash {
    pub tone: theme::Tone,
    pub text: String,
    pub at: Instant,
}

const FLASH_SECONDS: u64 = 12;
/// Toasts shown at once; the oldest goes when a new one arrives.
const MAX_FLASHES: usize = 3;

/// Scripts, with their exact arguments, that only read. Only these may run while a task
/// that changes something is running (`Slot::ReadOnly`); everything else waits its turn.
const READ_ONLY_SCRIPTS: [(&str, &str); 6] = [
    (printers::SCRIPT, printers::LIST_ARGS),
    ("Get-LabStatus.ps1", ""),
    ("Set-LabWebFilter.ps1", "-Mode Show"),
    ("Install-LabAdGuard.ps1", "-Step Status"),
    ("Get-LabSetupState.ps1", ""),
    (phone_page::SCRIPT, phone_page::STATUS_ARGS),
];

/// The body of a task that runs one script.
fn script_body(path: &str, args: &str) -> String {
    format!("& {} {}", ps_quote(path), args)
}

/// True when a task only reads: a read-only kind, no secrets, nothing to do afterwards, and
/// a body that is exactly one of the read-only scripts or one of `inline_bodies`.
pub(crate) fn is_read_only_task(
    task: &PendingTask,
    script_path: impl Fn(&str) -> String,
    inline_bodies: &[String],
) -> bool {
    task.kind.may_be_read_only()
        && task.env.is_empty()
        && task.after.is_none()
        && task.setup_step.is_none()
        && (READ_ONLY_SCRIPTS
            .iter()
            .any(|(script, args)| task.body == script_body(&script_path(script), args))
            || inline_bodies.contains(&task.body))
}

/// How often the PCs page refreshes the status by itself while it is open.
pub(crate) const PCS_REFRESH: Duration = Duration::from_secs(60);

pub struct Confirm {
    pub title: String,
    /// The confirm button names the action ("Restart 5 PCs"), not just "Yes".
    pub action: String,
    pub body: String,
    /// If set, the user must type this word before the button is enabled.
    pub require_word: Option<&'static str>,
    pub typed: String,
    pub task: PendingTask,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PcStatus {
    pub name: String,
    pub online: bool,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub last_log: String,
    /// ERROR, FATAL and WARNING lines of the PC's last startup.
    #[serde(default, deserialize_with = "config::one_or_many")]
    pub problems: Vec<String>,
    /// Last line of the PC's Windows Update log, if it has one.
    #[serde(default)]
    pub update_log: String,
    /// The PC starts in Lab Client instead of the Windows desktop (`Set-LabClientStart.ps1`).
    #[serde(default)]
    pub client_start: bool,
}

#[derive(Default)]
pub struct Secrets {
    pub dsrm: String,
    pub dsrm_again: String,
    pub admin: String,
    pub admin_again: String,
    pub student: String,
    pub student_again: String,
    pub mysql_root: String,
    pub office_key: String,
    pub office_kms: bool,
    pub adguard: String,
    pub adguard_again: String,
}

/// Text versions of the settings that are edited as free text.
#[derive(Default)]
pub struct SettingsText {
    pub dns_forwarders: String,
    pub filter_subnets: String,
    pub class_folders: String,
    /// Settings, Students: the class and first section being added.
    pub new_class: String,
    pub new_class_section: String,
    /// Settings, Students: the section being added to each class.
    pub new_sections: std::collections::BTreeMap<String, String>,
    /// Settings, Students: why the last Add did not work.
    pub students_error: Option<String>,
    /// Settings, Lab Client's home screen: the website being added.
    pub new_website: config::HomeWebsite,
    /// "First PC address" as typed; sets `PcIpOffset` when it is in the server's network.
    pub first_pc_ip: String,
}

pub struct LabApp {
    pub tab: Tab,
    pub cfg: LabConfig,
    /// The settings as last saved (what the scripts read), or None before the first save.
    pub saved_cfg: Option<LabConfig>,
    pub settings_text: SettingsText,
    pub runner: Runner,
    pub confirm: Option<Confirm>,
    pub after: Option<After>,
    /// The setup step of the task that is running, if it is one.
    pub running_step: Option<u8>,
    /// The running task changes Group Policy (see `changes_group_policy`).
    running_changes_policy: bool,
    /// Group Policy changed since the last "Apply now on PCs": the banner offers it.
    pub policy_refresh_due: bool,
    pub progress: SetupProgress,
    pub wizard: Wizard,

    pub software: Option<SoftwareList>,
    /// The software list as last read or saved.
    pub software_saved: Option<SoftwareList>,
    /// The allowed-programs lists as last read or saved.
    pub programs_saved: Option<AllowedPrograms>,
    /// The allowed-programs mode chosen on the page ("Audit" or "Enforce").
    pub programs_mode: &'static str,
    pub software_selected: usize,
    pub software_remove_selected: usize,
    /// The tab chosen on the Software page (0 install, 1 remove, 2 Windows apps) and the add
    /// boxes of the two remove lists.
    pub software_tab: usize,
    pub software_remove_input: String,
    pub software_winapp_selected: usize,
    pub software_winapp_input: String,
    pub programs: Option<AllowedPrograms>,
    /// The tab chosen on the Allowed programs page, and its add box and search.
    pub programs_tab: usize,
    pub programs_input: String,
    pub programs_search: String,
    /// Built-in entries the lists from an older Lab Manager did not have (software removals,
    /// program folders); shown as unsaved additions until saved.
    pub new_builtins: (usize, usize),
    pub allowed_sites: String,
    pub blocked_sites: String,
    pub websites: websites::WebsitesPage,
    /// The web filter mode the server reported (`LABFILTER:`), once it was read.
    pub filter_live: Option<String>,
    pub lists_error: Option<String>,

    pub pcs: Vec<PcStatus>,
    pub pc_selected: BTreeSet<String>,
    pub pcs_page: tabs::PcsPage,
    pub updates: tabs::UpdatesPage,
    pub practical: practical_page::PracticalPage,
    pub backup: backup_page::BackupPage,
    pub phone: phone_page::PhonePage,
    /// The notification-area icon (Windows; `None` elsewhere or when it could not be added).
    background: Option<tray::Background>,
    pub window_prefs: tray::WindowPrefs,
    /// Started by the sign-in task: hide the window once it has drawn its first frames.
    hide_after_start: bool,
    pub log_view: Option<(String, String)>,

    pub secrets: Secrets,
    pub adapter: String,
    pub mysql_installer: String,
    /// The software-list entry whose installer is being copied to the share.
    pub importing: Option<installers::ImportTarget>,
    pub veyon_installer: String,
    pub mysql_seat: u32,
    pub wallpaper: wallpaper::WallpaperPage,
    pub printers: printers::PrintersPage,
    pub custom_scripts: custom_scripts::CustomScriptsPage,
    /// Last RapidTyping stage read from the disk, and when (see `tabs::rapid_typing_stage`).
    pub(crate) rapid_typing_cache: Option<(std::time::Instant, tabs::RapidTypingStage)>,
    /// Last check of the teacher's own Office configuration file, and when
    /// (see `tabs::office_status`); `None` inside means the built-in one.
    pub(crate) office_cache: Option<(std::time::Instant, Option<Result<office::Summary, String>>)>,

    /// Latest results, newest last; at most `MAX_FLASHES` are kept.
    pub flashes: Vec<Flash>,
    /// The activity console is open (it opens by itself when a task fails).
    pub console_open: bool,
    /// Copying the scripts and reading the lists waits until the window has been drawn once.
    startup_pending: bool,
    frames: u64,
    /// When the PC status was last asked for (by hand or by the PCs page itself).
    pub pcs_refreshed: Option<Instant>,
    /// A background refresh failed: no more until the user presses Refresh status.
    pub pcs_auto_paused: bool,
    /// LAB_MANAGER_DEBUG=1: frame time and graphics adapter in the corner of the window.
    debug: Option<String>,
    /// Where wizard progress is saved (`%ProgramData%\LabManager\setup-progress.json` in normal
    /// runs; `None` or a temp path in headless tests).
    progress_path: Option<PathBuf>,
    /// The progress file as this window last read or wrote it, and when that was checked:
    /// the service changes it too (a web filter change from the phone).
    progress_stamp: Option<WriteStamp>,
    progress_checked: Option<Instant>,
    /// The two site lists as this window last read or wrote them: the phone changes them too.
    pub(crate) sites_stamp: Option<(Option<WriteStamp>, Option<WriteStamp>)>,
}

/// Length and change time of a file, to notice that another program wrote it.
type WriteStamp = (u64, std::time::SystemTime);

fn write_stamp(path: &Path) -> Option<WriteStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

impl LabApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let mut runner = Runner::default();
        runner.task_lock = Some(service::lock_path());
        let (cfg, existed) = match LabConfig::load_or_default() {
            Ok(result) => result,
            Err(err) => {
                runner.note(
                    LineKind::Error,
                    format!("{err} — using the built-in defaults."),
                );
                (LabConfig::default(), false)
            }
        };
        let progress = match SetupProgress::load_from(&SetupProgress::path()) {
            Ok(progress) => progress,
            Err(err) => {
                runner.note(
                    LineKind::Error,
                    format!("{err} — the setup wizard starts from the beginning."),
                );
                None
            }
        };
        // The wizard opens on the first start and until it is finished. A lab set up before
        // the wizard existed (settings, but no progress file) counts as finished.
        let mut progress = progress.unwrap_or(SetupProgress {
            finished: existed,
            ..SetupProgress::default()
        });
        // Step 2 restarts the server by itself before it can report back: being signed in
        // to the new domain shows that it worked.
        if std::env::var("USERDNSDOMAIN").is_ok_and(|d| d.eq_ignore_ascii_case(&cfg.domain)) {
            progress.steps_done.insert(2);
        }
        let mut app = Self::build_state(
            cfg,
            existed,
            progress,
            runner,
            true,
            Some(SetupProgress::path()),
        );
        app.runner.note(
            LineKind::Info,
            "Lab Manager started. Output of every task appears here.",
        );
        match tray::WindowPrefs::load() {
            Ok(prefs) => app.window_prefs = prefs,
            Err(err) => app.runner.note(
                LineKind::Warning,
                format!("Window settings not read ({err}); using the defaults."),
            ),
        }
        let hidden = tray::started_hidden();
        if cfg!(windows) && (app.window_prefs.keep_in_tray || hidden) {
            match tray::Background::new(cc) {
                Ok(background) => {
                    app.background = Some(background);
                    app.hide_after_start = hidden;
                }
                Err(err) => app.runner.note(
                    LineKind::Warning,
                    format!("No Lab Manager icon in the notification area: {err}"),
                ),
            }
        }
        if let Some(render) = &cc.wgpu_render_state {
            let info = render.adapter.get_info();
            let graphics = format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type);
            app.runner
                .note(LineKind::Info, format!("Graphics: {graphics}"));
            if std::env::var("LAB_MANAGER_DEBUG").is_ok_and(|v| v == "1") {
                app.debug = Some(graphics);
            }
        }
        app
    }

    /// Creates an isolated app instance for headless UI and end-to-end tests without reading
    /// `%ProgramData%\LabManager` or spawning shortcut tasks on startup.
    pub fn new_headless(
        ctx: &egui::Context,
        cfg: LabConfig,
        saved: bool,
        progress: SetupProgress,
    ) -> Self {
        theme::install(ctx);
        Self::build_state(cfg, saved, progress, Runner::default(), false, None)
    }

    /// Sets an isolated progress file path (used by end-to-end tests).
    pub fn set_progress_path(&mut self, path: PathBuf) {
        self.progress_path = Some(path);
    }

    fn build_state(
        cfg: LabConfig,
        existed: bool,
        progress: SetupProgress,
        runner: Runner,
        startup_pending: bool,
        progress_path: Option<PathBuf>,
    ) -> Self {
        let programs_mode = if progress.app_locker_mode == "Enforce" {
            "Enforce"
        } else {
            "Audit"
        };
        let mysql_installer = format!("{}\\MySQL\\", cfg.software_root);
        let veyon_installer = format!("{}\\Veyon\\veyon-setup.exe", cfg.software_root);
        let mut app = Self {
            tab: Tab::Pcs,
            settings_text: SettingsText::default(),
            saved_cfg: existed.then(|| cfg.clone()),
            cfg,
            runner,
            confirm: None,
            after: None,
            running_step: None,
            running_changes_policy: false,
            policy_refresh_due: false,
            wizard: Wizard {
                open: !progress.finished,
                ..Wizard::default()
            },
            adapter: progress.adapter.clone(),
            progress,
            software: None,
            software_saved: None,
            programs_saved: None,
            programs_mode,
            software_selected: 0,
            software_remove_selected: 0,
            software_tab: 0,
            software_remove_input: String::new(),
            software_winapp_selected: 0,
            software_winapp_input: String::new(),
            programs: None,
            programs_tab: 0,
            programs_input: String::new(),
            programs_search: String::new(),
            new_builtins: (0, 0),
            allowed_sites: String::new(),
            blocked_sites: String::new(),
            websites: websites::WebsitesPage::default(),
            filter_live: None,
            lists_error: None,
            pcs: Vec::new(),
            pc_selected: BTreeSet::new(),
            pcs_page: tabs::PcsPage::default(),
            updates: tabs::UpdatesPage::default(),
            practical: practical_page::PracticalPage::default(),
            backup: backup_page::BackupPage::default(),
            phone: phone_page::PhonePage::default(),
            background: None,
            window_prefs: tray::WindowPrefs::default(),
            hide_after_start: false,
            log_view: None,
            secrets: Secrets::default(),
            mysql_installer,
            veyon_installer,
            importing: None,
            mysql_seat: 1,
            wallpaper: wallpaper::WallpaperPage::default(),
            printers: printers::PrintersPage::default(),
            custom_scripts: custom_scripts::CustomScriptsPage::default(),
            rapid_typing_cache: None,
            office_cache: None,
            flashes: Vec::new(),
            console_open: false,
            startup_pending,
            frames: 0,
            pcs_refreshed: None,
            pcs_auto_paused: false,
            debug: None,
            progress_path,
            progress_stamp: None,
            sites_stamp: None,
            progress_checked: None,
        };
        app.refresh_settings_text();
        app
    }

    /// Work that used to delay the first window: copying the scripts, reading the lists.
    /// Runs once the window has been drawn; unchanged files are not written again.
    fn finish_startup(&mut self) {
        self.startup_pending = false;
        let started = Instant::now();
        self.sync_local_scripts();
        if Path::new(&self.cfg.software_root).is_dir() {
            self.deploy_to_share();
            self.reload_lists();
        }
        self.note(
            LineKind::Info,
            format!(
                "Scripts and lists checked in {} ms.",
                started.elapsed().as_millis()
            ),
        );
        // Each admin who opens the installed app gets the desktop shortcut.
        if install::desktop_shortcut_missing() {
            self.start(install::shortcut_task(false));
        } else if cfg!(windows)
            && install::is_installed()
            && self
                .window_prefs
                .sign_in_task_outdated(&install::target_exe())
        {
            // Only for the installed copy: a copy in Downloads should not start at sign-in.
            self.apply_sign_in_choice();
        }
    }

    /// Makes or removes the sign-in task to match `window_prefs.start_at_sign_in`.
    pub fn apply_sign_in_choice(&mut self) {
        let on = self.window_prefs.start_at_sign_in;
        let mut task = tray::sign_in_task(&install::target_exe(), on);
        task.after = Some(After::SignInTask(on));
        self.start(task);
    }

    pub fn save_window_prefs(&mut self) {
        if let Err(err) = self.window_prefs.save() {
            self.note(
                LineKind::Error,
                format!("Could not save the window settings: {err}"),
            );
        }
    }

    /// Closing the window hides it while the notification-area icon is there, unless the
    /// icon's "Quit" was chosen. Started at sign-in, the window hides after its first frames.
    fn handle_window_close(&mut self, ctx: &egui::Context) {
        let Some(background) = &self.background else {
            return;
        };
        if self.hide_after_start && self.frames > 2 {
            self.hide_after_start = false;
            background.hide();
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.window_prefs.keep_in_tray
            && !background.quitting()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            background.hide();
        }
    }

    /// Keeps the wizard's progress so it continues after a restart. Holds no secrets.
    pub fn save_progress(&mut self) {
        let Some(path) = self.progress_path.clone() else {
            return;
        };
        if let Err(err) = config::save_json(&path, &self.progress) {
            self.note(
                LineKind::Error,
                format!("Could not save the setup progress: {err}"),
            );
        }
        self.progress_stamp = write_stamp(&path);
    }

    /// Reads the setup progress again when another program (the service) changed the file,
    /// at most every two seconds, so this window does not save an old web filter mode over it.
    fn reload_progress_if_changed(&mut self) {
        if self
            .progress_checked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.progress_checked = Some(Instant::now());
        self.reload_sites_if_changed();
        let Some(path) = self.progress_path.clone() else {
            return;
        };
        let stamp = write_stamp(&path);
        if stamp.is_none() || stamp == self.progress_stamp {
            return;
        }
        let first_look = self.progress_stamp.is_none();
        self.progress_stamp = stamp;
        if first_look {
            return;
        }
        match SetupProgress::load_from(&path) {
            Ok(Some(progress)) => {
                self.progress = progress;
                self.filter_live = None;
            }
            Ok(None) => {}
            Err(err) => self.note(LineKind::Error, err),
        }
    }

    /// Length and change time of the two site lists on the share.
    pub(crate) fn sites_stamp_now(&self) -> (Option<WriteStamp>, Option<WriteStamp>) {
        let dir = self.cfg.config_dir();
        (
            write_stamp(&dir.join("AllowedSites.txt")),
            write_stamp(&dir.join("BlockedSites.txt")),
        )
    }

    /// Reads the site lists again when the phone changed them, unless the Websites page has
    /// changes of its own that are not applied yet (those are kept, with a warning).
    fn reload_sites_if_changed(&mut self) {
        let now = self.sites_stamp_now();
        let Some(last) = self.sites_stamp.replace(now) else {
            return;
        };
        if last == now {
            return;
        }
        if self.tab_unsaved(Tab::Websites) {
            self.note(
                LineKind::Warning,
                "The site lists were changed from the phone. Your changes on the Websites page \
                 are not applied yet: applying them replaces the phone's change.",
            );
            return;
        }
        let dir = self.cfg.config_dir();
        match (
            config::read_text(&dir.join("AllowedSites.txt")),
            config::read_text(&dir.join("BlockedSites.txt")),
        ) {
            (Ok(allowed), Ok(blocked)) => {
                self.websites.saved = (allowed.clone(), blocked.clone());
                self.allowed_sites = allowed;
                self.blocked_sites = blocked;
            }
            (Err(e), _) | (_, Err(e)) => self.note(LineKind::Error, e),
        }
    }

    pub fn open_wizard(&mut self) {
        self.wizard.open = true;
    }

    pub fn close_wizard(&mut self) {
        self.wizard.open = false;
        self.note(
            LineKind::Info,
            "Setup wizard closed. Reopen it from \"Setup wizard\" in the sidebar.",
        );
    }

    /// Shows a page of the app (and leaves the wizard if it is open).
    pub fn show_tab(&mut self, tab: Tab) {
        self.switch_tab(tab);
        self.wizard.open = false;
    }

    /// Opens a page. The list pages read their files again when nothing on them is
    /// unsaved, so a change made on the share (or by another admin) shows up.
    pub fn switch_tab(&mut self, tab: Tab) {
        let list_page = matches!(tab, Tab::Software | Tab::Programs | Tab::Websites);
        if list_page && tab != self.tab && !self.lists_unsaved() {
            self.reload_lists();
        }
        self.tab = tab;
    }

    /// True when a specific sidebar tab has changes that are not saved yet.
    pub fn tab_unsaved(&self, tab: Tab) -> bool {
        match tab {
            Tab::Software => self.software != self.software_saved,
            Tab::Programs => tabs::programs_changes(self) > 0,
            Tab::Websites => {
                self.allowed_sites != self.websites.saved.0
                    || self.blocked_sites != self.websites.saved.1
            }
            Tab::Settings => self.settings_unsaved(),
            _ => false,
        }
    }

    /// True when a list page has changes that are not saved yet.
    pub fn lists_unsaved(&self) -> bool {
        self.tab_unsaved(Tab::Software)
            || self.tab_unsaved(Tab::Programs)
            || self.tab_unsaved(Tab::Websites)
    }

    /// True when the settings on screen differ from the saved ones, which the scripts use.
    pub fn settings_unsaved(&self) -> bool {
        let Some(saved) = &self.saved_cfg else {
            return true;
        };
        let mut shown = self.cfg.clone();
        shown.dns_forwarders = validate::split_list(&self.settings_text.dns_forwarders);
        shown.filter_subnets = validate::split_list(&self.settings_text.filter_subnets);
        shown.class_folders = validate::split_list(&self.settings_text.class_folders);
        shown.tidy_class_sizes();
        shown.tidy_pc_addresses();
        shown != *saved || self.settings_text.first_pc_ip.trim() != saved.default_pc_ip(1)
    }

    /// Puts the saved settings back on screen.
    pub fn undo_settings(&mut self) {
        if let Some(saved) = self.saved_cfg.clone() {
            self.cfg = saved;
            self.refresh_settings_text();
        }
    }

    pub fn refresh_settings_text(&mut self) {
        self.settings_text.dns_forwarders = self.cfg.dns_forwarders.join(", ");
        self.settings_text.filter_subnets = self.cfg.filter_subnets.join(", ");
        self.settings_text.class_folders = self.cfg.class_folders.join(", ");
        self.settings_text.first_pc_ip = self.cfg.default_pc_ip(1);
    }

    /// The app keeps a private copy of the scripts in %ProgramData%\LabManager so the first
    /// setup steps work before the server's shares exist.
    fn local_root() -> PathBuf {
        config::app_settings_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn sync_local_scripts(&mut self) {
        let root = Self::local_root();
        let result = (|| -> Result<(), String> {
            for (name, text) in config::SCRIPTS {
                config::write_text(&root.join("Scripts").join(name), &format!("\u{feff}{text}"))?;
            }
            let json = serde_json::to_string_pretty(&self.cfg).map_err(|e| e.to_string())?;
            config::write_text(&root.join("Config").join("lab.json"), &json)?;
            for (name, text) in [
                ("AllowedSites.txt", config::DEFAULT_ALLOWED_SITES),
                ("allowed-programs.json", config::DEFAULT_PROGRAMS_JSON),
            ] {
                let path = root.join("Config").join(name);
                if !path.exists() {
                    config::write_text(&path, text)?;
                }
            }
            Ok(())
        })();
        if let Err(err) = result {
            self.runner.note(
                LineKind::Error,
                format!("Could not prepare the local script copy: {err}"),
            );
        }
    }

    /// Path of a script: on the share once it exists, otherwise the app's local copy.
    pub fn script_path(&self, name: &str) -> String {
        let shared = self.cfg.scripts_dir().join(name);
        if shared.is_file() {
            shared.to_string_lossy().into_owned()
        } else {
            Self::local_root()
                .join("Scripts")
                .join(name)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// Copies the scripts to the share and saves the settings there: the saved settings, not
    /// edits on the Settings page that were not saved (and checked) yet.
    pub fn deploy_to_share(&mut self) {
        let cfg = self.saved_cfg.clone().unwrap_or_else(|| self.cfg.clone());
        match config::deploy(&cfg) {
            Ok(report) => {
                self.saved_cfg = Some(cfg);
                for line in report {
                    self.runner.note(LineKind::Info, line);
                }
            }
            Err(err) => self.runner.note(LineKind::Error, err),
        }
    }

    /// Reads the settings, setup progress, lists and custom scripts from disk again (after a
    /// restore replaced them) and writes the scripts and settings to the share.
    pub fn reload_from_disk(&mut self) {
        match LabConfig::load_or_default() {
            Ok((cfg, existed)) => {
                self.saved_cfg = existed.then(|| cfg.clone());
                self.cfg = cfg;
                self.refresh_settings_text();
            }
            Err(err) => self.note(LineKind::Error, err),
        }
        if let Some(path) = self.progress_path.clone() {
            match SetupProgress::load_from(&path) {
                Ok(Some(progress)) => self.progress = progress,
                Ok(None) => {}
                Err(err) => self.note(LineKind::Error, err),
            }
            self.progress_stamp = write_stamp(&path);
        }
        self.filter_live = None;
        self.deploy_to_share();
        self.reload_lists();
        self.custom_scripts.reload();
    }

    pub fn reload_lists(&mut self) {
        self.lists_error = None;
        let dir = self.cfg.config_dir();
        if !dir.is_dir() {
            self.lists_error = Some(format!(
                "{} does not exist yet — run setup step 5 (Folders and shares) first.",
                dir.display()
            ));
            return;
        }
        let mut errors = Vec::new();
        self.new_builtins = (0, 0);
        match config::load_json::<SoftwareList>(&dir.join("software.json")) {
            Ok(list) => {
                // Built-in removals that this list (from an older Lab Manager) lacks are
                // shown as unsaved additions: nothing on the share changes until Save.
                let mut shown = list.clone();
                let missing = config::missing_removals(&list);
                let windows = config::missing_windows_apps(&list);
                self.new_builtins.0 = missing.len() + windows.len();
                shown.remove.extend(missing);
                shown.windows_apps.extend(windows);
                self.software_saved = Some(list);
                self.software = Some(shown);
            }
            Err(e) => errors.push(e),
        }
        match config::load_json::<AllowedPrograms>(&dir.join("allowed-programs.json")) {
            Ok(p) => {
                let mut shown = p.clone();
                let missing = config::missing_folder_suggestions(&p);
                self.new_builtins.1 = missing.len();
                shown.disabled_program_folders.extend(missing);
                self.programs_saved = Some(p);
                self.programs = Some(shown);
            }
            Err(e) => errors.push(e),
        }

        match config::read_text(&dir.join("AllowedSites.txt")) {
            Ok(t) => {
                self.websites.saved.0.clone_from(&t);
                self.allowed_sites = t;
            }
            Err(e) => errors.push(e),
        }
        match config::read_text(&dir.join("BlockedSites.txt")) {
            Ok(t) => {
                self.websites.saved.1.clone_from(&t);
                self.blocked_sites = t;
            }
            Err(e) => errors.push(e),
        }
        self.sites_stamp = Some(self.sites_stamp_now());
        if !errors.is_empty() {
            self.lists_error = Some(errors.join("\n"));
        }
    }

    /// Writes a line to the activity console. Errors, warnings and successes also show in
    /// the corner of the window, so a mistake is seen right away.
    pub fn note(&mut self, kind: LineKind, text: impl Into<String>) {
        let text = text.into();
        let tone = match kind {
            LineKind::Error => Some(theme::Tone::Error),
            LineKind::Warning => Some(theme::Tone::Warning),
            LineKind::Success => Some(theme::Tone::Success),
            LineKind::Info => None,
        };
        if let Some(tone) = tone {
            self.push_flash(tone, text.clone());
        }
        self.runner.note(kind, text);
    }

    /// Builds a task that runs one of the lab scripts with the given (already quoted) arguments.
    pub fn script_task(&self, title: &str, script: &str, args: &str) -> PendingTask {
        PendingTask {
            kind: TaskKind::Generic,
            title: title.to_string(),
            body: script_body(&self.script_path(script), args),
            env: Vec::new(),
            after: None,
            setup_step: None,
        }
    }

    /// True when the task may run next to a task that changes something.
    fn read_only(&self, task: &PendingTask) -> bool {
        let inline = [
            wizard::DETECT_SCRIPT.to_string(),
            tabs::update_progress_body(&self.cfg),
        ];
        is_read_only_task(task, |s| self.script_path(s), &inline)
    }

    /// True when a task like this one could start now (its slot is free).
    pub fn can_start(&self, task: &PendingTask) -> bool {
        if self.read_only(task) {
            !self.runner.query_busy()
        } else {
            !self.runner.is_busy()
        }
    }

    pub fn start(&mut self, task: PendingTask) {
        self.start_task(task, false);
    }

    /// Starts a read-only refresh the user did not ask for: only its errors are logged.
    /// A task that is not read-only is never started this way.
    pub fn start_quiet(&mut self, task: PendingTask) -> bool {
        self.start_task(task, true)
    }

    fn start_task(&mut self, task: PendingTask, quiet: bool) -> bool {
        let slot = if self.read_only(&task) {
            Slot::ReadOnly { quiet }
        } else if quiet {
            return false;
        } else {
            Slot::Exclusive
        };
        if !self
            .runner
            .start(task.kind, &task.title, &task.body, &task.env, slot)
        {
            return false;
        }
        if task.kind == TaskKind::Status {
            self.pcs_refreshed = Some(Instant::now());
            if !quiet {
                self.pcs_auto_paused = false;
            }
        }
        if slot == Slot::Exclusive {
            self.after = task.after;
            self.running_step = task.setup_step;
            self.running_changes_policy = changes_group_policy(&task.body);
            if task.body.contains(POLICY_REFRESH_SCRIPT) {
                self.policy_refresh_due = false;
            }
        }
        true
    }

    pub fn ask(
        &mut self,
        title: &str,
        action: &str,
        body: &str,
        require_word: Option<&'static str>,
        task: PendingTask,
    ) {
        self.confirm = Some(Confirm {
            title: title.to_string(),
            action: action.to_string(),
            body: body.to_string(),
            require_word,
            typed: String::new(),
            task,
        });
    }

    fn handle_finished(&mut self) {
        for done in self.runner.poll() {
            self.finished(done);
        }
    }

    pub fn finished(&mut self, done: runner::FinishedTask) {
        let (after, step) = if done.read_only {
            (None, None)
        } else {
            (self.after.take(), self.running_step.take())
        };
        // Even a failed task may have changed part of a policy.
        if !done.read_only && std::mem::take(&mut self.running_changes_policy) {
            self.policy_refresh_due = true;
        }
        // A task may have installed, protected or allowed RapidTyping: read it again.
        self.rapid_typing_cache = None;
        // A restore may have put back (or replaced) the teacher's Office configuration file.
        self.office_cache = None;
        if done.kind == TaskKind::Status && done.quiet && !done.success {
            self.pcs_auto_paused = true;
            self.note(
                LineKind::Info,
                "The PCs page stops refreshing by itself until you press Refresh status.",
            );
        }
        self.handle_task_payload(&done);
        if after == Some(After::FilterOffForUpdates) {
            self.progress.filter_off_for_updates = true;
            self.filter_live = None;
            self.save_progress();
        }
        if let Some(after @ (After::BackupGathered | After::Restored)) = after {
            backup_page::task_finished(self, after, done.success);
        }
        if after == Some(After::PhoneAccess(false)) {
            phone_page::set_enabled(self, false);
        }
        if after == Some(After::ReloadCustomScripts) {
            // Also after a failure: part of the folder may be gone.
            self.custom_scripts.reload();
        }
        if done.success {
            self.apply_after_success(after, step);
        } else if step.is_some() {
            self.wizard.failed_step = step;
        }
        self.result_flash(&done, after);
    }

    fn handle_task_payload(&mut self, done: &runner::FinishedTask) {
        match done.kind {
            TaskKind::Detect => match wizard::parse_detect(&done.output) {
                Ok(detected) => wizard::apply_detected(self, detected),
                Err(err) => self.note(
                    LineKind::Error,
                    format!("Could not read the network settings: {err}"),
                ),
            },
            TaskKind::Check => match wizard::parse_check(&done.output) {
                Ok(state) => wizard::apply_check(self, state),
                Err(err) => self.note(
                    LineKind::Error,
                    format!("Could not read what is set up: {err}"),
                ),
            },
            TaskKind::Filter => match websites::parse_filter_mode(&done.output) {
                Ok(mode) => self.filter_live = mode,
                // A quiet check that failed already logged its error.
                Err(_) if !done.success => {}
                Err(err) => self.note(
                    LineKind::Warning,
                    format!("Could not read the web filter mode: {err}"),
                ),
            },
            TaskKind::Printers => printers::finished(self, done),
            TaskKind::Tunnel => phone_page::finished(self, done),
            TaskKind::Installer => {
                if let Some(target) = self.importing.take() {
                    if done.success {
                        installers::finished(self, &target, &done.output);
                    }
                }
            }
            TaskKind::Status => {
                if let Some(line) = done
                    .output
                    .iter()
                    .rev()
                    .find(|l| l.starts_with("LABSTATUS:"))
                {
                    match serde_json::from_str::<Vec<PcStatus>>(&line["LABSTATUS:".len()..]) {
                        Ok(list) => self.pcs = list,
                        Err(err) => self.note(
                            LineKind::Error,
                            format!("Could not read the PC status: {err}"),
                        ),
                    }
                }
            }
            TaskKind::Generic | TaskKind::Query => {}
        }
    }

    fn apply_after_success(&mut self, after: Option<After>, step: Option<u8>) {
        if let Some(number) = step {
            self.progress.steps_done.insert(number);
            self.wizard.failed_step = None;
            self.save_progress();
        }
        match after {
            Some(After::DeployToShare) => {
                self.deploy_to_share();
                self.reload_lists();
            }
            Some(After::ReloadLists) => self.reload_lists(),
            Some(After::ShortcutsCreated) => {
                self.progress.shortcuts = true;
                self.save_progress();
            }
            Some(After::AppLocker(mode)) => {
                self.progress.app_locker_mode = mode.to_string();
                // The rules allow RapidTyping only when it was installed at this moment.
                self.progress.app_locker_has_rapid_typing = self.cfg.rapid_typing_exe().is_file();
                self.save_progress();
            }
            Some(After::WebFilter(mode)) => {
                self.progress.web_filter_mode = mode.to_string();
                self.progress.filter_off_for_updates = false;
                // The mode just set is now the one to go by, not an older reading.
                self.filter_live = None;
                self.save_progress();
            }
            Some(After::RapidTyping) => {
                self.progress.rapid_typing_protected = file_stamp(&self.cfg.rapid_typing_exe());
                self.save_progress();
            }
            Some(After::SignInTask(on)) => {
                self.window_prefs.sign_in_task_for = if on {
                    install::target_exe().to_string_lossy().into_owned()
                } else {
                    String::new()
                };
                self.save_window_prefs();
            }
            Some(After::ExamMode(on)) => exam_page::switched(self, on),
            Some(After::ClientStart) => self.pcs_refreshed = None,
            Some(After::PhoneAccess(true)) => phone_page::set_enabled(self, true),
            Some(
                After::FilterOffForUpdates
                | After::PhoneAccess(false)
                | After::ReloadCustomScripts
                | After::BackupGathered
                | After::Restored,
            )
            | None => {}
        }
    }

    /// The result of a task, shown on the page that started it. A failure also opens the
    /// activity console, where the full output is.
    fn result_flash(&mut self, done: &runner::FinishedTask, after: Option<After>) {
        // Detect, Check and Installer report what they found through their own handlers.
        if done.quiet
            || (done.success
                && matches!(
                    done.kind,
                    TaskKind::Detect | TaskKind::Check | TaskKind::Installer
                ))
        {
            return;
        }
        let (tone, text) = if done.success {
            // A read-only task's answer is its last line for people ("Web filter is ON …").
            let answer = done
                .output
                .iter()
                .rev()
                .find(|l| !l.starts_with("LAB") && !l.trim().is_empty())
                .filter(|_| done.read_only);
            match (answer, after) {
                (Some(line), _) => (
                    theme::Tone::Info,
                    format!("{}: {}", done.title, line.trim()),
                ),
                (None, Some(After::WebFilter("Off"))) => (
                    theme::Tone::Warning,
                    "The web filter is off: the lab PCs reach every website.".to_string(),
                ),
                (None, Some(After::WebFilter(_))) => (
                    theme::Tone::Success,
                    format!(
                        "{}: done. Lab PCs use it within a few minutes; Edge on a PC that is \
                         already signed in follows after the next sign-in.",
                        done.title
                    ),
                ),
                (None, _) => (theme::Tone::Success, format!("{}: done.", done.title)),
            }
        } else {
            self.console_open = true;
            let reason = done
                .last_error
                .as_deref()
                .map(|e| e.trim().trim_start_matches("ERROR:").trim().to_string())
                .unwrap_or_else(|| "see the activity log below".to_string());
            (
                theme::Tone::Error,
                format!("{} did not finish: {reason}", done.title),
            )
        };
        self.push_flash(tone, text);
    }

    /// Adds a result toast on top of the stack, dropping the oldest beyond `MAX_FLASHES`.
    fn push_flash(&mut self, tone: theme::Tone, text: String) {
        self.flashes.push(Flash {
            tone,
            text,
            at: Instant::now(),
        });
        let extra = self.flashes.len().saturating_sub(MAX_FLASHES);
        self.flashes.drain(..extra);
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("nav-footer")
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 12)))
            .show(ui, |ui| self.sidebar_footer(ui));
        ui.add_space(theme::space::L);
        theme::app_mark(
            ui,
            "Lab Manager",
            &format!("{} on {}", self.cfg.server_name, self.cfg.domain),
        );
        ui.add_space(theme::space::S);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (group, tabs)) in Tab::GROUPS.iter().enumerate() {
                    ui.add_space(if i == 0 {
                        theme::space::S
                    } else {
                        theme::space::M
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(theme::space::S + 2.0);
                        theme::group_label(ui, group);
                    });
                    ui.add_space(theme::space::XS);
                    if tabs.contains(&Tab::Settings)
                        && nav_item(ui, theme::icon::WIZARD, "Setup wizard", false, false)
                    {
                        self.open_wizard();
                    }
                    for &tab in *tabs {
                        let dot = self.tab_unsaved(tab);
                        if nav_item(ui, tab.icon(), tab.label(), self.tab == tab, dot) {
                            self.switch_tab(tab);
                        }
                    }
                }
                ui.add_space(theme::space::S);
            });
    }

    fn sidebar_footer(&mut self, ui: &mut egui::Ui) {
        ui.add_space(theme::space::S);
        if self.phone.settings.enabled {
            let clicked = ui
                .horizontal(|ui| {
                    ui.add_space(theme::space::XS);
                    egui::Frame::new()
                        .fill(theme::AMBER_SOFT)
                        .corner_radius(egui::CornerRadius::same(theme::radius::PILL))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}  Phone access is ON",
                                    theme::icon::PHONE
                                ))
                                .font(theme::semibold(theme::text::SMALL))
                                .color(theme::AMBER),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Open the Phone access page")
                        .clicked()
                })
                .inner;
            if clicked {
                self.switch_tab(Tab::Phone);
            }
            ui.add_space(theme::space::XS);
        }
        let mode = websites::current_mode(self);
        let (label, fg, bg) = if self.filter_is_off() {
            ("Filter: Off", theme::RED, theme::RED_SOFT)
        } else {
            match mode.as_str() {
                "AllowList" => ("Filter: Allow-list", theme::GREEN, theme::GREEN_SOFT),
                "BlockList" => ("Filter: Block-list", theme::AMBER, theme::AMBER_SOFT),
                _ => ("Filter: Check status", theme::MUTED, theme::LINE),
            }
        };
        let clicked = ui
            .horizontal(|ui| {
                ui.add_space(theme::space::XS);
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(egui::CornerRadius::same(theme::radius::PILL))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!("{}  {label}", theme::icon::WEBSITES))
                                .font(theme::semibold(theme::text::SMALL))
                                .color(fg),
                        );
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Open the Websites page")
                    .clicked()
            })
            .inner;
        if clicked {
            self.switch_tab(Tab::Websites);
        }
        ui.add_space(theme::space::XS);
        let service_running = self.updates.service_running();
        let service_clicked = ui
            .horizontal(|ui| {
                ui.add_space(theme::space::S);
                let (dot, text) = if service_running {
                    (theme::GREEN, "Service: running")
                } else {
                    (theme::MUTED, "Service: not running")
                };
                let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, dot);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .size(theme::text::SMALL)
                            .color(theme::MUTED),
                    )
                    .sense(egui::Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(
                    "The Lab Manager service runs the monthly updates on its own. Open the \
                     Updates page",
                )
                .clicked()
            })
            .inner;
        if service_clicked {
            self.switch_tab(Tab::Updates);
        }
        ui.horizontal(|ui| {
            ui.add_space(theme::space::S);
            ui.label(
                egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .size(theme::text::SMALL)
                    .color(theme::MUTED),
            );
        });
    }

    /// The activity console: one line with what is running when closed, the whole log when
    /// open. It opens by itself when a task fails.
    fn output_panel(&mut self, ui: &mut egui::Ui) {
        // The output reads like a console: dark background, monospace, coloured by kind.
        ui.style_mut().visuals = egui::Visuals::dark();
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = theme::CONSOLE_RAISED;
        widgets.hovered.weak_bg_fill = theme::CONSOLE_RAISED_HOVER;
        for state in [&mut widgets.inactive, &mut widgets.hovered] {
            state.corner_radius = egui::CornerRadius::same(theme::radius::CONTROL);
        }
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Activity")
                    .font(theme::semibold(theme::text::BODY))
                    .color(egui::Color32::WHITE),
            );
            ui.add_space(theme::space::S);
            let running = self.runner.running();
            if running.is_empty() {
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 3.5, theme::CONSOLE_SUCCESS);
                ui.label(
                    egui::RichText::new("Ready")
                        .font(theme::semibold(theme::text::BODY))
                        .color(theme::CONSOLE_SUCCESS),
                );
            } else {
                theme::busy_mark(ui, theme::CONSOLE_WARNING);
                let text: Vec<String> = running
                    .iter()
                    .map(|(title, secs)| format!("{title}, {secs} s"))
                    .collect();
                ui.label(egui::RichText::new(text.join("  ·  ")).color(theme::CONSOLE_WARNING));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle = if self.console_open {
                    "Hide"
                } else {
                    "Show all"
                };
                if theme::console_button(ui, toggle) {
                    self.console_open = !self.console_open;
                }
                if !self.console_open {
                    let errors = self
                        .runner
                        .log
                        .iter()
                        .filter(|l| matches!(l.kind, LineKind::Error))
                        .count();
                    if errors > 0 {
                        let badge = if errors == 1 {
                            "1 error".to_string()
                        } else {
                            format!("{errors} errors")
                        };
                        ui.label(
                            egui::RichText::new(badge)
                                .font(theme::semibold(theme::text::SMALL))
                                .color(theme::CONSOLE_ERROR),
                        );
                    }
                    // The newest line, so a running task can be followed without opening.
                    if let Some(line) = self.runner.log.last() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&line.text)
                                    .monospace()
                                    .color(console_color(&line.kind)),
                            )
                            .truncate(),
                        );
                    }
                    return;
                }
                let clear_label = format!("{} Clear", theme::icon::REMOVE);
                if theme::console_button(ui, &clear_label) {
                    self.runner.log.clear();
                }
                let copy_label = format!("{} Copy all", theme::icon::COPY);
                if theme::console_button(ui, &copy_label) {
                    let text: Vec<&str> = self.runner.log.iter().map(|l| l.text.as_str()).collect();
                    ui.ctx().copy_text(text.join("\n"));
                }
            });
        });
        if !self.console_open {
            return;
        }
        ui.add_space(theme::space::XS);
        // Only the lines in view are laid out: the log keeps up to 5,000 lines, and laying
        // them all out on every frame was noticeable on a server without a graphics driver.
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        ui.spacing_mut().item_spacing.y = 2.0;
        let log = &self.runner.log;
        egui::ScrollArea::both()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show_rows(ui, row_height, log.len(), |ui, rows| {
                for line in &log[rows] {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&line.text)
                                .monospace()
                                .color(console_color(&line.kind)),
                        )
                        .extend(),
                    );
                }
            });
    }

    /// The corner of the window above the activity bar: what is running and the latest
    /// result. An overlay, so the page does not jump when it appears.
    fn toasts(&mut self, ctx: &egui::Context, page: egui::Rect) {
        // Successes fade after FLASH_SECONDS; errors and warnings stay until closed.
        let mut next_expiry: Option<Duration> = None;
        self.flashes.retain(|flash| {
            if matches!(flash.tone, theme::Tone::Error | theme::Tone::Warning) {
                return true;
            }
            let left = Duration::from_secs(FLASH_SECONDS).saturating_sub(flash.at.elapsed());
            if left.is_zero() {
                return false;
            }
            next_expiry = Some(next_expiry.map_or(left, |n| n.min(left)));
            true
        });
        if let Some(left) = next_expiry {
            ctx.request_repaint_after(left);
        }
        let running = self.runner.running();
        if running.is_empty() && self.flashes.is_empty() {
            return;
        }
        let mut close = None;
        egui::Area::new(egui::Id::unique("lab-manager-toasts"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(page.right_bottom() - egui::Vec2::new(28.0, 16.0))
            .show(ctx, |ui| {
                for (title, secs) in &running {
                    theme::toast_frame(ui, theme::Tone::Info, |ui| {
                        ui.set_width(kit::TOAST_WIDTH);
                        ui.horizontal(|ui| {
                            theme::busy_mark(ui, theme::ACCENT);
                            ui.label(
                                egui::RichText::new(format!("{title}… {secs} s"))
                                    .color(theme::ACCENT),
                            );
                        });
                    });
                    ui.add_space(theme::space::S);
                }
                // Newest on top, a small gap between them.
                for (i, flash) in self.flashes.iter().enumerate().rev() {
                    if kit::toast(ui, flash.tone, &flash.text) {
                        close = Some(i);
                    }
                    if i > 0 {
                        ui.add_space(theme::space::S);
                    }
                }
            });
        if let Some(i) = close {
            self.flashes.remove(i);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.as_mut() else {
            return;
        };
        let mut dialog = kit::Dialog::new(
            "lab-manager-confirm",
            &confirm.title,
            kit::DialogKind::Danger,
            &confirm.action,
        );
        let word = confirm.require_word;
        if let Some(word) = word {
            dialog.require_word = Some((word, &mut confirm.typed));
        }
        let body = &confirm.body;
        let decision = dialog
            .show(ctx, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(body).color(theme::INK)).wrap());
                if word.is_some() {
                    ui.add_space(theme::space::S);
                    theme::callout(ui, theme::Tone::Error, "This cannot be undone.");
                }
            })
            .map(|result| result == kit::DialogResult::Confirm);
        match decision {
            Some(true) => {
                if let Some(confirm) = self.confirm.take() {
                    self.start(confirm.task);
                }
            }
            Some(false) => {
                self.confirm = None;
                self.note(LineKind::Info, "Cancelled.");
            }
            None => {}
        }
    }

    /// True when the web filter is (or may be) off: turned off on the Websites page, for
    /// Windows updates, or reported off by the server.
    pub fn filter_is_off(&self) -> bool {
        match self.filter_live.as_deref() {
            Some(mode) => mode == "Off",
            None => self.progress.web_filter_mode == "Off" || self.progress.filter_off_for_updates,
        }
    }

    /// A red bar on every page while the web filter is off, so it is not forgotten.
    fn filter_off_bar(&mut self, ui: &mut egui::Ui) {
        if !self.filter_is_off() {
            return;
        }
        let text = if self.progress.filter_off_for_updates && self.filter_live.is_none() {
            "The web filter was turned off for Windows updates: the lab PCs reach every website."
        } else {
            "The web filter is off: the lab PCs reach every website."
        };
        theme::callout(ui, theme::Tone::Error, text);
        ui.add_space(theme::space::XS);
        let restore = if self.progress.web_filter_mode == "BlockList" {
            "Turn the block-list back on"
        } else {
            "Turn the allow-list back on"
        };
        if theme::primary_button(ui, !self.runner.is_busy(), restore) {
            let task = tabs::filter_back_on_task(self);
            self.start(task);
        }
        ui.add_space(theme::space::M);
    }

    /// After a Group Policy change: PCs pick it up within two hours, or now with this button.
    fn policy_refresh_bar(&mut self, ui: &mut egui::Ui) {
        if !self.policy_refresh_due {
            return;
        }
        theme::callout(
            ui,
            theme::Tone::Info,
            "The lab rules changed. PCs pick them up by themselves within two hours, or now if \
             you apply them.",
        );
        ui.add_space(theme::space::XS);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, !self.runner.is_busy(), "Apply now on PCs") {
                let task = self.policy_refresh_task(None);
                self.start(task);
            }
            if theme::button(ui, true, "Later") {
                self.policy_refresh_due = false;
            }
        });
        ui.add_space(theme::space::M);
    }

    /// "Apply now on PCs": a policy refresh on the given PCs, or on every lab PC.
    pub fn policy_refresh_task(&self, pcs: Option<&[String]>) -> PendingTask {
        let args = match pcs {
            Some(names) if !names.is_empty() => format!(
                "-ComputerName {}",
                names
                    .iter()
                    .map(|n| ps_quote(n))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            _ => String::new(),
        };
        self.script_task("Apply now on PCs", POLICY_REFRESH_SCRIPT, &args)
    }

    /// Warns that the settings on screen are not the ones the scripts use.
    fn unsaved_banner(&mut self, ui: &mut egui::Ui) {
        if !self.settings_unsaved() {
            return;
        }
        let text = if self.saved_cfg.is_some() {
            "Settings changed but not saved. The setup steps and the PCs still use the saved \
             settings until you save."
        } else {
            "The settings are not saved yet. Save them before you run a setup step."
        };
        theme::callout(ui, theme::Tone::Warning, text);
        ui.add_space(theme::space::XS);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, true, "Save settings") {
                tabs::save_settings(self);
            }
            if self.saved_cfg.is_some() && theme::button(ui, true, "Undo the changes") {
                self.undo_settings();
                self.note(LineKind::Info, "Settings put back as they were saved.");
            }
            if self.tab != Tab::Settings
                && !self.wizard.open
                && theme::button(ui, true, "Show the settings")
            {
                self.switch_tab(Tab::Settings);
            }
        });
        ui.add_space(theme::space::M);
    }

    fn log_window(&mut self, ctx: &egui::Context) {
        let Some((title, text)) = self.log_view.clone() else {
            return;
        };
        let mut open = !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new(title.as_str())
            .open(&mut open)
            .default_size([720.0, 460.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let lines = text.lines().count();
                    theme::hint(ui, &format!("{lines} line(s)"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let copy_label = format!("{} Copy log", theme::icon::COPY);
                        if theme::button(ui, true, &copy_label) {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(text.as_str()).monospace());
                    });
            });
        if !open {
            self.log_view = None;
        }
    }

    /// Renders a full Lab Manager frame into `ui`. Extracted so headless tests can drive the
    /// complete window layout (`egui::Context::run_ui`) without a GPU surface.
    pub fn render_ui(&mut self, ui: &mut egui::Ui, cpu_usage: Option<f32>) {
        if self.startup_pending {
            if self.frames > 0 {
                self.finish_startup();
            } else {
                // Draw the window first, then do the start-up work in the next frame.
                ui.ctx().request_repaint();
            }
        }
        self.frames += 1;
        self.handle_finished();
        wallpaper::poll(self, ui.ctx());
        backup_page::poll(self, ui.ctx());
        phone_page::poll(self);
        self.reload_progress_if_changed();
        // The service changes those files too: look again now and then while nothing moves
        // (not more often than every 5 s, so an idle window stays idle).
        ui.ctx().request_repaint_after(Duration::from_secs(5));
        custom_scripts::poll(self, ui.ctx());
        if self.runner.is_busy() || self.runner.query_busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let wizard = self.wizard.open;
        let side = egui::Frame::new()
            .fill(theme::SIDE)
            .inner_margin(egui::Margin::symmetric(16, 0));
        let side_rect = if wizard {
            egui::Panel::left("wizard-rail")
                .exact_size(264.0)
                .resizable(false)
                .frame(side)
                .show(ui, |ui| wizard::rail(self, ui))
                .response
                .rect
        } else {
            egui::Panel::left("nav")
                .exact_size(232.0)
                .resizable(false)
                .frame(side)
                .show(ui, |ui| self.sidebar(ui))
                .response
                .rect
        };
        ui.painter().vline(
            side_rect.right() - 0.5,
            side_rect.y_range(),
            egui::Stroke::new(1.0, theme::LINE),
        );
        let out_rect = egui::Panel::bottom("output")
            .resizable(self.console_open)
            .default_size(210.0)
            .min_size(if self.console_open { 90.0 } else { 0.0 })
            .frame(
                egui::Frame::new()
                    .fill(theme::CONSOLE)
                    .inner_margin(egui::Margin::symmetric(20, 9)),
            )
            .show(ui, |ui| self.output_panel(ui))
            .response
            .rect;
        ui.painter().hline(
            out_rect.x_range(),
            out_rect.top() + 0.5,
            egui::Stroke::new(1.0, theme::CONSOLE_RAISED),
        );
        if wizard {
            let nav_rect = egui::Panel::bottom("wizard-nav")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme::CARD)
                        .inner_margin(egui::Margin::symmetric(32, 14)),
                )
                .show(ui, |ui| wizard::nav_bar(self, ui))
                .response
                .rect;
            ui.painter().hline(
                nav_rect.x_range(),
                nav_rect.top() + 0.5,
                egui::Stroke::new(1.0, theme::LINE),
            );
        }
        let page = self.central_page(ui, wizard);
        let ctx = ui.ctx().clone();
        self.toasts(&ctx, page);
        self.confirm_dialog(&ctx);
        self.log_window(&ctx);
        if let Some(graphics) = &self.debug {
            debug_overlay(&ctx, graphics, cpu_usage);
        }
    }

    fn central_page(&mut self, ui: &mut egui::Ui, wizard: bool) -> egui::Rect {
        // Each wizard page starts scrolled to the top.
        let scroll_id = if wizard {
            self.progress.page
        } else {
            usize::MAX
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PAPER))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("page", scroll_id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 40,
                                right: 40,
                                top: 32,
                                bottom: 24,
                            })
                            .show(ui, |ui| {
                                // Long lines are hard to read: keep pages to a comfortable width.
                                ui.set_max_width(ui.available_width().min(MAX_PAGE_WIDTH));
                                // The wizard's first pages edit the settings; Install saves them.
                                if !wizard {
                                    self.filter_off_bar(ui);
                                    self.policy_refresh_bar(ui);
                                }
                                // Settings has its own top save bar; warn inside the wizard after Install.
                                if wizard && wizard::page_after_install(&self.progress) {
                                    self.unsaved_banner(ui);
                                }
                                if wizard {
                                    wizard::page(self, ui);
                                } else {
                                    self.page(ui);
                                }
                                // After the page, so a running task started there goes first.
                                practical_page::shutdown_check(self);
                            });
                    });
            })
            .response
            .rect
    }
}

impl eframe::App for LabApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_window_close(&ctx);
        self.render_ui(ui, frame.info().cpu_usage);
    }
}

/// LAB_MANAGER_DEBUG=1: how long the last frame took to build, and which adapter draws it.
fn debug_overlay(ctx: &egui::Context, graphics: &str, cpu: Option<f32>) {
    let text = match cpu {
        Some(seconds) => format!("frame {:.1} ms · {graphics}", seconds * 1000.0),
        None => format!("frame ? ms · {graphics}"),
    };
    egui::Area::new(egui::Id::unique("debug-overlay"))
        .anchor(egui::Align2::RIGHT_TOP, egui::Vec2::new(-8.0, 8.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_black_alpha(190))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .monospace()
                            .color(egui::Color32::WHITE),
                    );
                });
        });
}

fn console_color(kind: &LineKind) -> egui::Color32 {
    match kind {
        LineKind::Error => theme::CONSOLE_ERROR,
        LineKind::Warning => theme::CONSOLE_WARNING,
        LineKind::Success => theme::CONSOLE_SUCCESS,
        LineKind::Info => theme::CONSOLE_TEXT,
    }
}

const MAX_PAGE_WIDTH: f32 = 1040.0;

/// Pushes a Group Policy refresh to the lab PCs ("Apply now on PCs").
pub const POLICY_REFRESH_SCRIPT: &str = "Invoke-LabPolicyRefresh.ps1";

/// True when a task body runs a script that changes Group Policy that lab PCs read: the lab
/// policies (GroupPolicy step), Edge's site lists, the allowed programs, the wallpaper.
/// A task that restarts the PCs or refreshes their policy itself (exam mode) needs no reminder.
pub fn changes_group_policy(body: &str) -> bool {
    if body.contains(POLICY_REFRESH_SCRIPT) || body.contains("-Action Restart") {
        return false;
    }
    [
        "-Step GroupPolicy",
        "-Step EdgeAllowList",
        "-Step EdgeOpen",
        "-Step EdgeExam",
        "New-LabAppLockerPolicy.ps1",
        "Set-LabWallpaper.ps1",
    ]
    .iter()
    .any(|marker| body.contains(marker))
}

impl LabApp {
    fn page(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Pcs => tabs::pcs(self, ui),
            Tab::Software => tabs::software(self, ui),
            Tab::Programs => tabs::programs(self, ui),
            Tab::Websites => websites::page(self, ui),
            Tab::Wallpaper => wallpaper::page(self, ui),
            Tab::Printers => printers::page(self, ui),
            Tab::CustomScripts => custom_scripts::page(self, ui),
            Tab::Practical => practical_page::page(self, ui),
            Tab::Updates => tabs::updates(self, ui),
            Tab::Maintenance => tabs::maintenance(self, ui),
            Tab::Backup => backup_page::page(self, ui),
            Tab::Settings => tabs::settings(self, ui),
            Tab::Phone => phone_page::page(self, ui),
            Tab::Help => help::page(self, ui),
        }
    }
}

/// Size and change time of a file, to notice later that it was replaced; empty when missing.
pub fn file_stamp(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    format!("{}-{modified}", meta.len())
}

/// One row of the sidebar navigation, with an optional dot (unsaved changes). Returns true
/// when clicked.
fn nav_item(ui: &mut egui::Ui, icon: &str, text: &str, selected: bool, dot: bool) -> bool {
    let size = egui::Vec2::new(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter();
    theme::paint_nav_row(painter, rect, selected, response.hovered());
    let font = if selected {
        theme::semibold(theme::text::BODY)
    } else {
        egui::FontId::proportional(theme::text::BODY)
    };
    let (icon_color, color) = if selected {
        (theme::ACCENT, theme::ACCENT)
    } else if response.hovered() {
        (theme::INK, theme::INK)
    } else {
        (theme::SIDE_MUTED, theme::SIDE_TEXT)
    };
    painter.text(
        rect.left_center() + egui::Vec2::new(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(theme::text::ICON),
        icon_color,
    );
    painter.text(
        rect.left_center() + egui::Vec2::new(42.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
    if dot {
        painter.circle_filled(
            rect.right_center() - egui::Vec2::new(14.0, 0.0),
            4.0,
            theme::AMBER,
        );
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text));
    let response = if dot {
        response.on_hover_text("Unsaved changes on this page")
    } else {
        response
    };
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Starts the app window. A panic or a failed start is shown in a message box and written to
/// `%ProgramData%\LabManager\startup-error.log`: the release exe has no console to print to.
pub fn run() -> eframe::Result {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report_error(&format!(
            "Lab Manager stopped because of an internal error:\n\n{info}"
        ));
        default_hook(info);
    }));
    // One window per user: a second start brings the first window back and ends.
    let _instance = match tray::claim(tray::MANAGER_APP) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return Ok(()),
        Err(err) => {
            // Without the check Lab Manager still works; two windows could then run.
            eprintln!("single-instance check failed: {err}");
            None
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lab Manager")
            .with_inner_size([1260.0, 880.0])
            .with_min_inner_size([960.0, 640.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Lab Manager",
        options,
        Box::new(|cc| Ok(Box::new(LabApp::new(cc)))),
    );
    if let Err(err) = &result {
        report_error(&format!(
            "Lab Manager could not open its window:\n\n{err}\n\nThis Windows needs the Desktop \
             Experience (not Server Core)."
        ));
    }
    result
}

/// Draws with DirectX 12 on Windows. A fresh server often has only the basic display driver
/// (no OpenGL 2), so when there is no real graphics adapter, Windows' software renderer
/// (WARP, reported as a CPU adapter) is used.
pub fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;
    // eframe fills in the display handle itself.
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    if cfg!(windows) {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
    }
    // LAB_MANAGER_RENDERER=software forces the software renderer (for a faulty graphics
    // driver, and to test the path a server without a graphics driver takes).
    let software = std::env::var("LAB_MANAGER_RENDERER").is_ok_and(|v| v == "software");
    setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, surface| {
        let rank = |kind: wgpu::DeviceType| match kind {
            wgpu::DeviceType::Cpu if software => 0,
            wgpu::DeviceType::DiscreteGpu => 1,
            wgpu::DeviceType::IntegratedGpu => 2,
            wgpu::DeviceType::VirtualGpu => 3,
            wgpu::DeviceType::Other => 4,
            wgpu::DeviceType::Cpu => 5,
        };
        adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .min_by_key(|a| rank(a.get_info().device_type))
            .cloned()
            .ok_or_else(|| {
                let found: Vec<String> = adapters.iter().map(|a| a.get_info().name).collect();
                format!(
                    "no graphics adapter can draw the window (found: {})",
                    if found.is_empty() {
                        "none".to_string()
                    } else {
                        found.join(", ")
                    }
                )
            })
    }));
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

/// Shows a start-up error to the user and keeps a copy next to the app's settings.
fn report_error(text: &str) {
    let log = config::app_data_dir().join("startup-error.log");
    let saved = match config::write_text(&log, text) {
        Ok(()) => format!("\n\n(Saved in {})", log.display()),
        Err(err) => format!("\n\n(Could not save this message: {err})"),
    };
    eprintln!("{text}{saved}");
    message_box(&format!("{text}{saved}"));
}

#[cfg(windows)]
fn message_box(text: &str) {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    const MB_ICONERROR: u32 = 0x10;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, caption) = (wide(text), wide("Lab Manager"));
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call, and a
    // null owner window is allowed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn message_box(_text: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(script: &str) -> String {
        format!("D:\\Software\\Scripts\\{script}")
    }

    fn task(kind: TaskKind, script: &str, args: &str) -> PendingTask {
        PendingTask {
            kind,
            title: "t".into(),
            body: script_body(&path(script), args),
            env: Vec::new(),
            after: None,
            setup_step: None,
        }
    }

    #[test]
    fn group_policy_changes_are_recognised() {
        assert!(changes_group_policy(&script_body(
            &path("Invoke-LabSetup.ps1"),
            "-Step GroupPolicy"
        )));
        assert!(changes_group_policy(&script_body(
            &path("New-LabAppLockerPolicy.ps1"),
            "-Mode Enforce"
        )));
        assert!(changes_group_policy(&script_body(
            &path("Set-LabWallpaper.ps1"),
            ""
        )));
        assert!(!changes_group_policy(&script_body(
            &path("Invoke-LabSetup.ps1"),
            "-Step Veyon"
        )));
        assert!(!changes_group_policy(&script_body(
            &path(POLICY_REFRESH_SCRIPT),
            ""
        )));
        let on = crate::exam::on_body(path, &["%PROGRAMFILES%\\LibreOffice\\*".to_string()])
            .expect("exam mode body");
        assert!(!changes_group_policy(&on));
        let off = crate::exam::off_body(path, &crate::exam::ExamMode::default());
        assert!(!changes_group_policy(&off));
    }

    #[test]
    fn toasts_stack_newest_last_and_keep_at_most_three() {
        let ctx = egui::Context::default();
        let mut app =
            LabApp::new_headless(&ctx, LabConfig::default(), true, SetupProgress::default());
        for n in 1..=5 {
            app.push_flash(theme::Tone::Success, format!("result {n}"));
        }
        let texts: Vec<&str> = app.flashes.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(texts, ["result 3", "result 4", "result 5"]);
    }

    #[test]
    fn only_listed_scripts_with_their_arguments_are_read_only() {
        let read_only = |t: &PendingTask| is_read_only_task(t, path, &[]);
        assert!(read_only(&task(TaskKind::Status, "Get-LabStatus.ps1", "")));
        assert!(read_only(&task(
            TaskKind::Query,
            "Set-LabWebFilter.ps1",
            "-Mode Show"
        )));
        assert!(read_only(&task(
            TaskKind::Check,
            "Get-LabSetupState.ps1",
            ""
        )));
        assert!(read_only(&task(
            TaskKind::Printers,
            "Set-LabPrinter.ps1",
            "-Action List"
        )));
        // The same script with arguments that change something.
        assert!(!read_only(&task(
            TaskKind::Query,
            "Set-LabWebFilter.ps1",
            "-Mode Off"
        )));
        assert!(!read_only(&task(
            TaskKind::Printers,
            "Set-LabPrinter.ps1",
            "-Action CancelAll -Name 'Lab Printer'"
        )));
        assert!(!read_only(&task(
            TaskKind::Query,
            "Install-LabAdGuard.ps1",
            "-Step Remove"
        )));
        // A changing kind, even with a read-only script.
        assert!(!read_only(&task(
            TaskKind::Generic,
            "Get-LabStatus.ps1",
            ""
        )));
        // A read-only kind with any other script.
        assert!(!read_only(&task(
            TaskKind::Query,
            "Invoke-LabPcAction.ps1",
            ""
        )));
        // Two commands in one body.
        let mut two = task(TaskKind::Status, "Get-LabStatus.ps1", "");
        two.body
            .push_str("\n& 'D:\\Software\\Scripts\\Invoke-LabPcAction.ps1'");
        assert!(!read_only(&two));
        // Secrets or follow-up work mean it is not a plain read.
        let mut secret = task(TaskKind::Query, "Install-LabAdGuard.ps1", "-Step Status");
        secret.env.push(("LAB_ADGUARD_PASSWORD".into(), "x".into()));
        assert!(!read_only(&secret));
        let mut after = task(TaskKind::Status, "Get-LabStatus.ps1", "");
        after.after = Some(After::ReloadLists);
        assert!(!read_only(&after));
    }

    #[test]
    fn inline_bodies_must_match_exactly() {
        let mut detect = task(TaskKind::Detect, "x", "");
        detect.body = wizard::DETECT_SCRIPT.to_string();
        let inline = [wizard::DETECT_SCRIPT.to_string()];
        assert!(is_read_only_task(&detect, path, &inline));
        detect.body.push_str("\nRestart-Computer");
        assert!(!is_read_only_task(&detect, path, &inline));
    }
}

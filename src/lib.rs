//! Lab Manager — runs the school lab's setup and day-to-day management from one window,
//! without the terminal or the Group Policy Management console.
//!
//! The real work is done by the PowerShell scripts in `scripts/` (embedded in the exe and
//! copied to the server). This app edits the settings and lists those scripts read, and runs
//! the scripts with the right arguments.

pub mod config;
mod help;
mod install;
mod installers;
pub mod runner;
mod tabs;
mod theme;
pub mod validate;
mod wallpaper;
mod wizard;

use config::{AllowedPrograms, LabConfig, SoftwareList};
use eframe::egui;
use runner::{ps_quote, LineKind, Runner, TaskKind};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use wizard::{SetupProgress, Wizard};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Setup,
    Pcs,
    Software,
    Programs,
    Websites,
    Wallpaper,
    Maintenance,
    Settings,
    Help,
}

impl Tab {
    /// Sidebar groups: what a teacher uses every day, then what is set up once.
    const GROUPS: [(&'static str, &'static [Tab]); 2] = [
        (
            "Every day",
            &[
                Tab::Pcs,
                Tab::Software,
                Tab::Programs,
                Tab::Websites,
                Tab::Wallpaper,
                Tab::Maintenance,
            ],
        ),
        ("Setting up", &[Tab::Setup, Tab::Settings, Tab::Help]),
    ];
    fn label(self) -> &'static str {
        match self {
            Tab::Setup => "First-time setup",
            Tab::Pcs => "PCs",
            Tab::Software => "Software",
            Tab::Programs => "Allowed programs",
            Tab::Websites => "Websites",
            Tab::Wallpaper => "Wallpaper",
            Tab::Maintenance => "Maintenance",
            Tab::Settings => "Settings",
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
}

pub struct Confirm {
    pub title: String,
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
    #[serde(default, deserialize_with = "string_or_list")]
    pub problems: Vec<String>,
    /// Last line of the PC's Windows Update log, if it has one.
    #[serde(default)]
    pub update_log: String,
}

/// PowerShell's ConvertTo-Json can write a one-item list as a plain string and an empty one
/// as null: accept all three.
pub(crate) fn string_or_list<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<OneOrMany>::deserialize(de)? {
        None => Vec::new(),
        Some(OneOrMany::One(text)) => vec![text],
        Some(OneOrMany::Many(list)) => list,
    })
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
    pub progress: SetupProgress,
    pub wizard: Wizard,

    pub software: Option<SoftwareList>,
    pub software_selected: usize,
    pub software_remove_selected: usize,
    pub programs: Option<AllowedPrograms>,
    pub programs_allowed_text: String,
    pub programs_blocked_text: String,
    pub allowed_sites: String,
    pub blocked_sites: String,
    pub lists_error: Option<String>,

    pub pcs: Vec<PcStatus>,
    pub pc_selected: BTreeSet<String>,
    pub log_view: Option<(String, String)>,

    pub secrets: Secrets,
    pub adapter: String,
    pub mysql_installer: String,
    /// The software-list entry whose installer is being copied to the share.
    pub importing: Option<installers::ImportTarget>,
    pub veyon_installer: String,
    pub clear_targets: String,
    pub mysql_seat: u32,
    pub restart_targets: String,
    pub wallpaper: wallpaper::WallpaperPage,
    /// Last RapidTyping stage read from the disk, and when (see `tabs::rapid_typing_stage`).
    pub(crate) rapid_typing_cache: Option<(std::time::Instant, tabs::RapidTypingStage)>,
}

impl LabApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let mut runner = Runner::default();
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
        let mut app = LabApp {
            tab: if existed { Tab::Pcs } else { Tab::Setup },
            settings_text: SettingsText::default(),
            saved_cfg: existed.then(|| cfg.clone()),
            cfg,
            runner,
            confirm: None,
            after: None,
            running_step: None,
            wizard: Wizard {
                open: !progress.finished,
                ..Wizard::default()
            },
            adapter: progress.adapter.clone(),
            progress,
            software: None,
            software_selected: 0,
            software_remove_selected: 0,
            programs: None,
            programs_allowed_text: String::new(),
            programs_blocked_text: String::new(),
            allowed_sites: String::new(),
            blocked_sites: String::new(),
            lists_error: None,
            pcs: Vec::new(),
            pc_selected: BTreeSet::new(),
            log_view: None,
            secrets: Secrets::default(),
            mysql_installer: String::new(),
            veyon_installer: String::new(),
            importing: None,
            clear_targets: String::new(),
            mysql_seat: 1,
            restart_targets: String::new(),
            wallpaper: wallpaper::WallpaperPage::default(),
            rapid_typing_cache: None,
        };
        app.refresh_settings_text();
        app.mysql_installer = format!("{}\\MySQL\\", app.cfg.software_root);
        app.veyon_installer = format!("{}\\Veyon\\veyon-setup.exe", app.cfg.software_root);
        app.runner.note(
            LineKind::Info,
            "Lab Manager started. Output of every task appears here.",
        );
        if let Some(render) = &cc.wgpu_render_state {
            let info = render.adapter.get_info();
            app.runner.note(
                LineKind::Info,
                format!("Graphics: {} ({:?})", info.name, info.backend),
            );
        }
        app.sync_local_scripts();
        if Path::new(&app.cfg.software_root).is_dir() {
            app.deploy_to_share();
            app.reload_lists();
        }
        // Each admin who opens the installed app gets the desktop shortcut.
        if install::desktop_shortcut_missing() {
            app.start(install::shortcut_task(false));
        }
        app
    }

    /// Keeps the wizard's progress so it continues after a restart. Holds no secrets.
    pub fn save_progress(&mut self) {
        if let Err(err) = config::save_json(&SetupProgress::path(), &self.progress) {
            self.note(
                LineKind::Error,
                format!("Could not save the setup progress: {err}"),
            );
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
        self.tab = tab;
        self.wizard.open = false;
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
        match config::load_json::<SoftwareList>(&dir.join("software.json")) {
            Ok(list) => self.software = Some(list),
            Err(e) => errors.push(e),
        }
        match config::load_json::<AllowedPrograms>(&dir.join("allowed-programs.json")) {
            Ok(p) => {
                self.programs_allowed_text = p.allowed_program_folders.join("\n");
                self.programs_blocked_text = p.blocked_windows_tools.join("\n");
                self.programs = Some(p);
            }
            Err(e) => errors.push(e),
        }
        match config::read_text(&dir.join("AllowedSites.txt")) {
            Ok(t) => self.allowed_sites = t,
            Err(e) => errors.push(e),
        }
        match config::read_text(&dir.join("BlockedSites.txt")) {
            Ok(t) => self.blocked_sites = t,
            Err(e) => errors.push(e),
        }
        if !errors.is_empty() {
            self.lists_error = Some(errors.join("\n"));
        }
    }

    pub fn note(&mut self, kind: LineKind, text: impl Into<String>) {
        self.runner.note(kind, text);
    }

    /// Builds a task that runs one of the lab scripts with the given (already quoted) arguments.
    pub fn script_task(&self, title: &str, script: &str, args: &str) -> PendingTask {
        PendingTask {
            kind: TaskKind::Generic,
            title: title.to_string(),
            body: format!("& {} {}", ps_quote(&self.script_path(script)), args),
            env: Vec::new(),
            after: None,
            setup_step: None,
        }
    }

    pub fn start(&mut self, task: PendingTask) {
        if self
            .runner
            .start(task.kind, &task.title, &task.body, &task.env)
        {
            self.after = task.after;
            self.running_step = task.setup_step;
        }
    }

    pub fn ask(
        &mut self,
        title: &str,
        body: &str,
        require_word: Option<&'static str>,
        task: PendingTask,
    ) {
        self.confirm = Some(Confirm {
            title: title.to_string(),
            body: body.to_string(),
            require_word,
            typed: String::new(),
            task,
        });
    }

    fn handle_finished(&mut self) {
        let Some(done) = self.runner.poll() else {
            return;
        };
        let after = self.after.take();
        let step = self.running_step.take();
        // A task may have installed, protected or allowed RapidTyping: read it again.
        self.rapid_typing_cache = None;
        if done.kind == TaskKind::Detect {
            match wizard::parse_detect(&done.output) {
                Ok(detected) => wizard::apply_detected(self, detected),
                Err(err) => self.note(
                    LineKind::Error,
                    format!("Could not read the network settings: {err}"),
                ),
            }
        }
        if done.kind == TaskKind::Check {
            match wizard::parse_check(&done.output) {
                Ok(state) => wizard::apply_check(self, state),
                Err(err) => self.note(
                    LineKind::Error,
                    format!("Could not read what is set up: {err}"),
                ),
            }
        }
        if done.kind == TaskKind::Installer {
            if let Some(target) = self.importing.take() {
                if done.success {
                    installers::finished(self, target, &done.output);
                }
            }
        }
        if done.kind == TaskKind::Status {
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
        if done.success {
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
                    self.progress.app_locker_has_rapid_typing =
                        self.cfg.rapid_typing_exe().is_file();
                    self.save_progress();
                }
                Some(After::WebFilter(mode)) => {
                    self.progress.web_filter_mode = mode.to_string();
                    self.save_progress();
                }
                Some(After::RapidTyping) => {
                    self.progress.rapid_typing_protected = file_stamp(&self.cfg.rapid_typing_exe());
                    self.save_progress();
                }
                None => {}
            }
        } else {
            if step.is_some() {
                self.wizard.failed_step = step;
            }
            self.note(
                LineKind::Warning,
                format!(
                    "\"{}\" did not finish successfully — read the red lines above.",
                    done.title
                ),
            );
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        ui.label(
            egui::RichText::new("Lab Manager")
                .font(theme::semibold(21.0))
                .color(egui::Color32::WHITE),
        );
        ui.label(
            egui::RichText::new(format!("{} on {}", self.cfg.server_name, self.cfg.domain))
                .color(theme::NAVY_MUTED)
                .size(13.0),
        );
        for (group, tabs) in Tab::GROUPS {
            ui.add_space(22.0);
            ui.label(
                egui::RichText::new(group)
                    .color(theme::NAVY_MUTED)
                    .size(12.5),
            );
            ui.add_space(2.0);
            for &tab in tabs {
                if nav_item(ui, tab.label(), self.tab == tab) {
                    self.tab = tab;
                }
            }
        }
        if nav_item(ui, "Setup wizard", false) {
            self.open_wizard();
        }
    }

    fn output_panel(&mut self, ui: &mut egui::Ui) {
        // The output reads like a console: dark background, monospace, coloured by kind.
        ui.style_mut().visuals = egui::Visuals::dark();
        ui.style_mut().visuals.widgets.inactive.weak_bg_fill =
            egui::Color32::from_rgb(0x24, 0x31, 0x42);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Output")
                    .font(theme::semibold(15.0))
                    .color(theme::CONSOLE_TEXT),
            );
            ui.add_space(8.0);
            if let Some((title, secs)) = self.runner.current_title() {
                ui.spinner();
                ui.label(
                    egui::RichText::new(format!("{title}, running for {secs} s"))
                        .color(theme::CONSOLE_WARNING),
                );
            } else {
                ui.label(egui::RichText::new("Ready").color(theme::CONSOLE_SUCCESS));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear").clicked() {
                    self.runner.log.clear();
                }
                if ui.small_button("Copy all").clicked() {
                    let text: Vec<&str> = self.runner.log.iter().map(|l| l.text.as_str()).collect();
                    ui.ctx().copy_text(text.join("\n"));
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for line in &self.runner.log {
                    let color = match line.kind {
                        LineKind::Error => theme::CONSOLE_ERROR,
                        LineKind::Warning => theme::CONSOLE_WARNING,
                        LineKind::Success => theme::CONSOLE_SUCCESS,
                        LineKind::Info => theme::CONSOLE_TEXT,
                    };
                    ui.label(egui::RichText::new(&line.text).monospace().color(color));
                }
            });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.as_mut() else {
            return;
        };
        let mut decision: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("lab-manager-confirm")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(
                egui::RichText::new(&confirm.title)
                    .font(theme::semibold(19.0))
                    .color(theme::INK),
            );
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&confirm.body).color(theme::MUTED));
            if let Some(word) = confirm.require_word {
                ui.add_space(8.0);
                theme::callout(
                    ui,
                    theme::Tone::Error,
                    &format!("This cannot be undone. Type {word} to confirm."),
                );
                ui.add(egui::TextEdit::singleline(&mut confirm.typed).desired_width(200.0));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let allowed = confirm
                    .require_word
                    .is_none_or(|w| confirm.typed.trim() == w);
                if theme::danger_button(ui, allowed, "Yes, go ahead") {
                    decision = Some(true);
                }
                if theme::button(ui, true, "Cancel") {
                    decision = Some(false);
                }
            });
        });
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
        ui.add_space(4.0);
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
                self.tab = Tab::Settings;
            }
        });
        ui.add_space(12.0);
    }

    fn log_window(&mut self, ctx: &egui::Context) {
        let Some((title, text)) = self.log_view.as_ref() else {
            return;
        };
        let mut open = true;
        egui::Window::new(title.as_str())
            .open(&mut open)
            .default_size([700.0, 450.0])
            .show(ctx, |ui| {
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(text.as_str()).monospace());
                    });
            });
        if !open {
            self.log_view = None;
        }
    }
}

impl eframe::App for LabApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_finished();
        if self.runner.is_busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        let wizard = self.wizard.open;
        let navy = egui::Frame::new()
            .fill(theme::NAVY)
            .inner_margin(egui::Margin::symmetric(14, 0));
        if wizard {
            egui::Panel::left("wizard-rail")
                .exact_size(250.0)
                .resizable(false)
                .frame(navy)
                .show(ui, |ui| wizard::rail(self, ui));
        } else {
            egui::Panel::left("nav")
                .exact_size(214.0)
                .resizable(false)
                .frame(navy)
                .show(ui, |ui| self.sidebar(ui));
        }
        egui::Panel::bottom("output")
            .resizable(true)
            .default_size(210.0)
            .min_size(90.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::CONSOLE)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| self.output_panel(ui));
        if wizard {
            egui::Panel::bottom("wizard-nav")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme::CARD)
                        .stroke(egui::Stroke::new(1.0, theme::LINE))
                        .inner_margin(egui::Margin::symmetric(32, 12)),
                )
                .show(ui, |ui| wizard::nav_bar(self, ui));
        }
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
                                left: 32,
                                right: 32,
                                top: 26,
                                bottom: 20,
                            })
                            .show(ui, |ui| {
                                // Long lines are hard to read: keep pages to a comfortable width.
                                ui.set_max_width(ui.available_width().min(MAX_PAGE_WIDTH));
                                // The wizard's first pages edit the settings; Install saves them.
                                if !wizard || wizard::page_after_install(&self.progress) {
                                    self.unsaved_banner(ui);
                                }
                                if wizard {
                                    wizard::page(self, ui);
                                } else {
                                    self.page(ui);
                                }
                            });
                    });
            });
        let ctx = ui.ctx().clone();
        self.confirm_dialog(&ctx);
        self.log_window(&ctx);
    }
}

const MAX_PAGE_WIDTH: f32 = 1040.0;

impl LabApp {
    fn page(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Setup => tabs::setup(self, ui),
            Tab::Pcs => tabs::pcs(self, ui),
            Tab::Software => tabs::software(self, ui),
            Tab::Programs => tabs::programs(self, ui),
            Tab::Websites => tabs::websites(self, ui),
            Tab::Wallpaper => wallpaper::page(self, ui),
            Tab::Maintenance => tabs::maintenance(self, ui),
            Tab::Settings => tabs::settings(self, ui),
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

/// One row of the sidebar navigation. Returns true when clicked.
fn nav_item(ui: &mut egui::Ui, text: &str, selected: bool) -> bool {
    let size = egui::Vec2::new(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if selected {
        theme::NAVY_SELECTED
    } else if response.hovered() {
        theme::NAVY_HOVER
    } else {
        theme::NAVY
    };
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(6), fill);
    if selected {
        let bar = egui::Rect::from_min_size(rect.min, egui::Vec2::new(3.0, rect.height()));
        painter.rect_filled(
            bar,
            egui::CornerRadius::same(2),
            egui::Color32::from_rgb(0x9C, 0xC0, 0xF2),
        );
    }
    let font = if selected {
        theme::semibold(14.5)
    } else {
        egui::FontId::proportional(14.5)
    };
    painter.text(
        rect.left_center() + egui::Vec2::new(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        if selected {
            egui::Color32::WHITE
        } else {
            theme::NAVY_TEXT
        },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text));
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
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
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

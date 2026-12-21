//! The setup wizard: an installer-style walk through the first-time setup, one page at a
//! time with Back and Next. The setup step pages reuse the cards of the Setup page.
//!
//! Progress (page, ticked checklist items, steps that finished) is kept in
//! `%ProgramData%\LabManager\setup-progress.json` so the wizard continues after the server
//! restarts. Passwords are never written there.

use crate::config::{self, LabConfig};
use crate::runner::{LineKind, TaskKind};
use crate::tabs::{self, STEP_COUNT};
use crate::theme::{self, Tone};
use crate::{install, validate, LabApp, PendingTask, SettingsText, Tab};
use eframe::egui::{self, Color32, RichText, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------------------- Pages

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Server,
    Lab,
    Install,
    /// Setup step 1 to 11.
    Step(u8),
    /// Office and RapidTyping, which not every lab needs.
    Extras,
    Finished,
}

/// Welcome, server, lab, install, the setup steps, extras, finished.
pub const PAGE_COUNT: usize = 4 + STEP_COUNT as usize + 2;
const FIRST_STEP_INDEX: usize = 4;
const EXTRAS_INDEX: usize = FIRST_STEP_INDEX + STEP_COUNT as usize;

impl Page {
    #[allow(clippy::cast_possible_truncation)]
    pub fn from_index(index: usize) -> Page {
        match index {
            0 => Page::Welcome,
            1 => Page::Server,
            2 => Page::Lab,
            3 => Page::Install,
            i if i < EXTRAS_INDEX => Page::Step((i - FIRST_STEP_INDEX + 1) as u8),
            EXTRAS_INDEX => Page::Extras,
            _ => Page::Finished,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Page::Welcome => 0,
            Page::Server => 1,
            Page::Lab => 2,
            Page::Install => 3,
            Page::Step(n) => FIRST_STEP_INDEX + n as usize - 1,
            Page::Extras => EXTRAS_INDEX,
            Page::Finished => PAGE_COUNT - 1,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Page::Welcome => "Welcome",
            Page::Server => "This server",
            Page::Lab => "The lab",
            Page::Install => "Install Lab Manager",
            Page::Step(n) => tabs::step_title(n),
            Page::Extras => "Office and RapidTyping",
            Page::Finished => "Finished",
        }
    }
}

// ---------------------------------------------------------------------------- Progress

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct SetupProgress {
    pub page: usize,
    pub finished: bool,
    pub adapter: String,
    pub shortcuts: bool,
    pub checks: BTreeSet<String>,
    pub steps_done: BTreeSet<u8>,
    /// Mode of the allowed-programs rules last written by the app: "Audit", "Enforce" or "".
    pub app_locker_mode: String,
    /// The rules last written allow RapidTyping (it was installed at that moment).
    pub app_locker_has_rapid_typing: bool,
    /// Web filter mode last set by the app: "AllowList", "BlockList", "Off" or "".
    pub web_filter_mode: String,
    /// `file_stamp` of RapidTyping.exe when the RapidTyping step last protected it.
    pub rapid_typing_protected: String,
    /// Maintenance turned the web filter off for Windows updates and it is not back on yet.
    pub filter_off_for_updates: bool,
}

impl SetupProgress {
    pub fn path() -> PathBuf {
        config::app_data_dir().join("setup-progress.json")
    }

    /// The saved progress, or None when the wizard has never been started on this PC.
    pub fn load_from(path: &Path) -> Result<Option<Self>, String> {
        if path.exists() {
            config::load_json(path).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn page(&self) -> Page {
        Page::from_index(self.page.min(PAGE_COUNT - 1))
    }
}

/// True on the pages after Install, where the settings are expected to be saved.
pub fn page_after_install(progress: &SetupProgress) -> bool {
    progress.page().index() > Page::Install.index()
}

/// What the wizard keeps only while the app is open.
#[derive(Default)]
pub struct Wizard {
    pub open: bool,
    pub detected: Option<Detected>,
    pub install_error: Option<String>,
    /// The setup step whose last run failed, shown as "did not finish".
    pub failed_step: Option<u8>,
    /// Result of the last "Check what is set up", if it ran since the app started.
    pub checked: Option<SetupState>,
}

// --------------------------------------------------------------------------- Checklists

pub struct Check {
    pub id: &'static str,
    pub text: String,
}

fn check(id: &'static str, text: impl Into<String>) -> Check {
    Check {
        id,
        text: text.into(),
    }
}

/// What must be true before the setup can start (all required for Next).
pub fn welcome_checks(cfg: &LabConfig) -> Vec<Check> {
    let drive = cfg.software_root.get(..2).unwrap_or("D:");
    vec![
        check(
            "welcome.windows",
            "Windows Server 2025 is installed on this PC and Windows Update has finished.",
        ),
        check(
            "welcome.admin",
            "You are signed in as the local Administrator and opened Lab Manager as administrator.",
        ),
        check(
            "welcome.drive",
            format!("This PC has a data drive ({drive}) for the lab software and student work."),
        ),
        check(
            "welcome.cable",
            "This PC's network cable goes to the lab switch, and the router is switched on.",
        ),
        check(
            "welcome.dhcprange",
            "You can sign in to the router's admin page and see which addresses its DHCP hands \
             out (the lab PCs get fixed addresses outside that range).",
        ),
    ]
}

/// Manual work to do before a step's button is used.
fn before_checks(step: u8, cfg: &LabConfig) -> Vec<Check> {
    match step {
        2 => vec![check(
            "step2.restarted",
            format!(
                "The server restarted after step 1 and is now called {}.",
                cfg.server_name
            ),
        )],
        9 => vec![check(
            "step9.bios",
            "On each PC: a BIOS password is set, it starts from the internal disk only, and Wake \
             on LAN is on.",
        )],
        11 => vec![check(
            "step11.audit",
            "Allowed programs ran in test mode for a few days, and nothing the students need was \
             reported as blocked.",
        )],
        _ => Vec::new(),
    }
}

/// Manual work to do after a step, before going on.
fn after_checks(step: u8, cfg: &LabConfig) -> Vec<Check> {
    match step {
        1 => vec![check(
            "step1.restart",
            "The server was restarted (red button above). Open Lab Manager again from the \
             desktop shortcut: the wizard continues on this page.",
        )],
        2 => vec![check(
            "step2.signin",
            format!(
                "After the automatic restart you signed in as {}\\Administrator (same password as \
                 before) and opened Lab Manager again.",
                cfg.net_bios
            ),
        )],
        3 => vec![check(
            "step3.dhcprange",
            format!(
                "The router's DHCP range does not include the server ({}) or the PC addresses \
                 {}.",
                cfg.server_ip,
                cfg.pc_ip_summary()
            ),
        )],
        4 => vec![
            check(
                "step4.passwords",
                "Both passwords are written down and kept somewhere safe.",
            ),
            check(
                "step4.signin",
                format!(
                    "From now on you sign in to the server as {}\\{}.",
                    cfg.net_bios, cfg.admin_user
                ),
            ),
        ],
        5 => vec![check(
            "step5.installers",
            format!(
                "Every installer in the list above has a tick (Choose... copies it into {}).",
                cfg.software_root
            ),
        )],
        6 => vec![check(
            "step6.installer",
            "MySQL Server is installed as a Development Computer on port 3306, with \"Open \
             Windows Firewall ports\" ticked and the root password written down.",
        )],
        7 => vec![
            check(
                "step7.master",
                "Veyon is installed with all its parts, including Veyon Master.",
            ),
            check(
                "step7.keyauth",
                "In Veyon Configurator: General, Authentication method, Key file \
                 authentication, Apply.",
            ),
        ],
        9 => vec![check(
            "step9.joined",
            "\"Join this PC\" ran on every PC, and every PC finished its first start (20 to 40 \
             minutes while the software installs).",
        )],
        10 => vec![check(
            "step10.veyon",
            "Veyon Master shows every PC in the location \"Computer Lab\".",
        )],
        11 => vec![check(
            "step11.filter",
            "The website filter is on and the allowed sites open on a student PC.",
        )],
        _ => Vec::new(),
    }
}

/// Steps without a button: they are done when their checklist is ticked.
const MANUAL_STEPS: [u8; 2] = [9, 11];

fn all_ticked(checks: &[Check], ticked: &BTreeSet<String>) -> bool {
    checks.iter().all(|c| ticked.contains(c.id))
}

pub fn welcome_complete(progress: &SetupProgress, cfg: &LabConfig) -> bool {
    all_ticked(&welcome_checks(cfg), &progress.checks)
}

pub fn step_done(progress: &SetupProgress, cfg: &LabConfig, step: u8) -> bool {
    progress.steps_done.contains(&step)
        || (MANUAL_STEPS.contains(&step)
            && all_ticked(&before_checks(step, cfg), &progress.checks)
            && all_ticked(&after_checks(step, cfg), &progress.checks))
}

// ------------------------------------------------------------------------------ Detect

pub const DETECT_PREFIX: &str = "LABDETECT:";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Detected {
    pub computer_name: String,
    pub time_zone: String,
    pub adapters: Vec<DetectedAdapter>,
    pub time_zones: Vec<TimeZoneEntry>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct DetectedAdapter {
    pub name: String,
    pub status: String,
    pub ip: String,
    pub prefix_length: u8,
    pub gateway: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct TimeZoneEntry {
    pub id: String,
    pub name: String,
}

/// Reads this PC's network adapters, their IPv4 settings and the time zones. Changes nothing.
pub(crate) const DETECT_SCRIPT: &str = r"$ips = @(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '169.254.*' })
$routes = @(Get-NetRoute -AddressFamily IPv4 | Where-Object { $_.DestinationPrefix -eq '0.0.0.0/0' })
$adapters = @(Get-NetAdapter -Physical | Sort-Object Name | ForEach-Object {
    $index = $_.ifIndex
    $ip = @($ips | Where-Object { $_.InterfaceIndex -eq $index }) | Select-Object -First 1
    $route = @($routes | Where-Object { $_.InterfaceIndex -eq $index }) | Select-Object -First 1
    $address = ''
    $length = 0
    $gateway = ''
    if ($null -ne $ip) { $address = [string]$ip.IPAddress; $length = [int]$ip.PrefixLength }
    if ($null -ne $route) { $gateway = [string]$route.NextHop }
    [pscustomobject]@{ Name = [string]$_.Name; Status = [string]$_.Status; Ip = $address; PrefixLength = $length; Gateway = $gateway }
})
$zones = @([System.TimeZoneInfo]::GetSystemTimeZones() | ForEach-Object { [pscustomobject]@{ Id = [string]$_.Id; Name = [string]$_.DisplayName } })
$result = [pscustomobject]@{ ComputerName = [string]$env:COMPUTERNAME; TimeZone = [string][System.TimeZoneInfo]::Local.Id; Adapters = $adapters; TimeZones = $zones }
Write-Output ('LABDETECT:' + (ConvertTo-Json -InputObject $result -Compress -Depth 4))
Write-Output ('This PC is {0}, time zone {1}. Network adapters found: {2}.' -f $env:COMPUTERNAME, [System.TimeZoneInfo]::Local.Id, $adapters.Count)
foreach ($a in $adapters) {
    $where = 'no IPv4 address'
    if ($a.Ip -ne '') { $where = '{0}/{1}' -f $a.Ip, $a.PrefixLength }
    if ($a.Gateway -ne '') { $where = '{0}, router {1}' -f $where, $a.Gateway }
    Write-Output ('  {0} ({1}): {2}' -f $a.Name, $a.Status, $where)
}";

pub fn detect_task() -> PendingTask {
    PendingTask {
        kind: TaskKind::Detect,
        title: "Read this PC's network settings".into(),
        body: DETECT_SCRIPT.into(),
        env: Vec::new(),
        after: None,
        setup_step: None,
    }
}

pub fn parse_detect(output: &[String]) -> Result<Detected, String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.starts_with(DETECT_PREFIX))
        .ok_or("the result line is missing")?;
    serde_json::from_str(&line[DETECT_PREFIX.len()..]).map_err(|e| e.to_string())
}

/// Uses what Detect found: picks the connected adapter if none is chosen yet, and takes the
/// server's own time zone while the setting is still the shipped default.
pub fn apply_detected(app: &mut LabApp, detected: Detected) {
    let zone = detected.time_zone.trim();
    if !zone.is_empty()
        && app
            .cfg
            .time_zone
            .trim()
            .eq_ignore_ascii_case(&LabConfig::default().time_zone)
    {
        app.cfg.time_zone = zone.to_string();
    }
    if app.adapter.trim().is_empty() {
        let connected = detected
            .adapters
            .iter()
            .find(|a| a.status == "Up")
            .or(detected.adapters.first());
        if let Some(adapter) = connected {
            app.adapter.clone_from(&adapter.name);
            app.progress.adapter.clone_from(&adapter.name);
            app.save_progress();
        }
    }
    app.wizard.detected = Some(detected);
}

// --------------------------------------------------------------- Check what is set up

pub const CHECK_PREFIX: &str = "LABCHECK:";

/// What Get-LabSetupState.ps1 found on the server.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct SetupState {
    pub steps: Vec<StepState>,
    /// Lab PCs in the domain that are not in the Lab-Computers OU.
    #[serde(deserialize_with = "crate::config::one_or_many")]
    pub outside_ou: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct StepState {
    pub step: u8,
    pub done: bool,
    pub detail: String,
}

/// Looks on the server which setup steps are done (also those run by hand). Changes nothing.
pub fn check_task(app: &LabApp) -> PendingTask {
    let mut task = app.script_task("Check what is already set up", "Get-LabSetupState.ps1", "");
    task.kind = TaskKind::Check;
    task
}

pub fn parse_check(output: &[String]) -> Result<SetupState, String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.starts_with(CHECK_PREFIX))
        .ok_or("the result line is missing")?;
    serde_json::from_str(&line[CHECK_PREFIX.len()..]).map_err(|e| e.to_string())
}

/// Ticks the steps that the check found done. A step it did not find is left as it was:
/// the check cannot see everything (for example the MySQL databases).
pub fn apply_check(app: &mut LabApp, state: SetupState) {
    let found: Vec<u8> = state
        .steps
        .iter()
        .filter(|s| s.done && (1..=STEP_COUNT).contains(&s.step))
        .map(|s| s.step)
        .filter(|n| !app.progress.steps_done.contains(n))
        .collect();
    if found.is_empty() {
        app.note(LineKind::Info, "No more steps found done.");
    } else {
        app.progress.steps_done.extend(found.iter().copied());
        app.save_progress();
        let list: Vec<String> = found.iter().map(u8::to_string).collect();
        app.note(
            LineKind::Success,
            format!("Ticked as done: step {}.", list.join(", ")),
        );
    }
    if !state.outside_ou.is_empty() {
        app.note(
            LineKind::Warning,
            format!(
                "WARNING: {} joined outside the Lab-Computers folder: the lab policies and the \
                 automatic student sign-in do not apply to them. Use \"Move them to \
                 Lab-Computers\" in step 9.",
                state.outside_ou.join(", ")
            ),
        );
    }
    app.wizard.checked = Some(state);
}

/// Marks a step done (or not done) by hand, for a step that was done outside Lab Manager.
pub fn set_step_done(app: &mut LabApp, step: u8, done: bool) {
    if done {
        app.progress.steps_done.insert(step);
        app.note(
            LineKind::Info,
            format!("Step {step} marked as done by hand."),
        );
    } else {
        app.progress.steps_done.remove(&step);
        app.note(LineKind::Info, format!("Step {step} marked as not done."));
    }
    if app.wizard.failed_step == Some(step) {
        app.wizard.failed_step = None;
    }
    app.save_progress();
}

/// The setup steps with their ticks, and the button that looks on the server which are done.
/// Shown at the end of the wizard.
pub fn progress_card(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let done = (1..=STEP_COUNT)
        .filter(|&n| step_done(&app.progress, &app.cfg, n))
        .count();
    theme::card(
        ui,
        None,
        &format!("Setup steps: {done} of {STEP_COUNT} done"),
        "A step gets its tick when Lab Manager ran it. Steps you did another way (by hand, or \
         before this version) are found by \"Check what is already set up\", which changes \
         nothing.",
        |ui| {
            let details = app.wizard.checked.clone();
            ui.columns(2, |cols| {
                for n in 1..=STEP_COUNT {
                    let col = &mut cols[usize::from(n > 6)];
                    let text = format!("{n}. {}", tabs::step_title(n));
                    theme::status_line(col, step_done(&app.progress, &app.cfg, n), &text);
                    if let Some(detail) = details
                        .as_ref()
                        .and_then(|d| d.steps.iter().find(|s| s.step == n))
                    {
                        col.indent(("check-detail", n), |ui| theme::hint(ui, &detail.detail));
                    }
                }
            });
            ui.add_space(theme::space::S);
            if theme::button_with_tip(
                ui,
                !busy,
                "Check what is already set up",
                "Looks on this server which steps are done. Changes nothing.",
            ) {
                let task = check_task(app);
                app.start(task);
            }
        },
    );
}

// ---------------------------------------------------------------------- Network prefix

/// "192.168.10." for 192.168.10.10, or None if the text is not an IPv4 address.
pub fn network_prefix_of(ip: &str) -> Option<String> {
    if !validate::is_ipv4(ip) {
        return None;
    }
    ip.rsplit_once('.').map(|(prefix, _)| format!("{prefix}."))
}

/// After the server address changed: when it moved to another network, the router and the
/// filter addresses move with it (keeping their last number).
pub fn rebase_network(cfg: &mut LabConfig, text: &mut SettingsText) {
    let Some(new) = network_prefix_of(cfg.server_ip.trim()) else {
        return;
    };
    let old = std::mem::replace(&mut cfg.network_prefix, new.clone());
    if old == new {
        return;
    }
    let move_address = |address: &str| match address.strip_prefix(old.as_str()) {
        Some(rest) => format!("{new}{rest}"),
        None => address.to_string(),
    };
    cfg.gateway = move_address(&cfg.gateway);
    cfg.adguard_ip = move_address(&cfg.adguard_ip);
    for address in cfg.pc_addresses.values_mut() {
        *address = move_address(address.trim());
    }
    text.first_pc_ip = move_address(text.first_pc_ip.trim());
    text.filter_subnets = validate::split_list(&text.filter_subnets)
        .iter()
        .map(|s| move_address(s))
        .collect::<Vec<_>>()
        .join(", ");
}

// --------------------------------------------------------------------------- Navigation

fn go_to(app: &mut LabApp, index: usize) {
    app.progress.page = index.min(PAGE_COUNT - 1);
    app.save_progress();
}

/// The left column: every page, done ones ticked, the current one highlighted.
pub fn rail(app: &mut LabApp, ui: &mut Ui) {
    let current = app.progress.page().index();
    let done = (1..=STEP_COUNT)
        .filter(|&n| step_done(&app.progress, &app.cfg, n))
        .count();
    ui.add_space(theme::space::L);
    theme::app_mark(
        ui,
        "Lab Manager setup",
        &format!("{done} of {STEP_COUNT} steps done"),
    );
    ui.add_space(theme::space::M);
    let unlocked = welcome_complete(&app.progress, &app.cfg);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for index in 0..PAGE_COUNT {
                let page = Page::from_index(index);
                if index == FIRST_STEP_INDEX || page == Page::Finished {
                    ui.add_space(theme::space::S);
                }
                if index == FIRST_STEP_INDEX {
                    ui.horizontal(|ui| {
                        ui.add_space(theme::space::S + 2.0);
                        theme::group_label(ui, "Setup steps");
                    });
                    ui.add_space(theme::space::XS);
                }
                let mark = rail_mark(app, page, current);
                let enabled = unlocked || index == 0;
                if rail_item(ui, page, mark, index == current, enabled) {
                    go_to(app, index);
                }
            }
            ui.add_space(theme::space::M);
        });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Done,
    Running,
    /// A step before the current page that is not done yet.
    Missing,
    Plain,
}

fn rail_mark(app: &LabApp, page: Page, current: usize) -> Mark {
    let passed = page.index() < current;
    match page {
        Page::Welcome if welcome_complete(&app.progress, &app.cfg) => Mark::Done,
        Page::Server | Page::Lab | Page::Extras if passed => Mark::Done,
        Page::Install if install::is_installed() && app.progress.shortcuts => Mark::Done,
        Page::Install if passed => Mark::Missing,
        Page::Step(n) if app.runner.is_busy() && app.running_step == Some(n) => Mark::Running,
        Page::Step(n) if step_done(&app.progress, &app.cfg, n) => Mark::Done,
        Page::Step(_) if passed => Mark::Missing,
        Page::Finished if app.progress.finished => Mark::Done,
        _ => Mark::Plain,
    }
}

fn rail_item(ui: &mut Ui, page: Page, mark: Mark, current: bool, enabled: bool) -> bool {
    let size = Vec2::new(ui.available_width(), 34.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let painter = ui.painter();
    let hovered = enabled && response.hovered();
    theme::paint_nav_row(painter, rect, current, hovered);

    let center = rect.left_center() + Vec2::new(20.0, 0.0);
    let ring = if enabled {
        theme::LINE_STRONG
    } else {
        theme::LINE
    };
    let number_color = if enabled {
        theme::SIDE_MUTED
    } else {
        theme::LINE_STRONG
    };
    match mark {
        Mark::Done => theme::paint_tick(painter, center, 10.0, true, theme::GREEN, ring),
        Mark::Missing => {
            painter.circle_filled(center, 10.0, theme::AMBER);
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "!",
                theme::semibold(theme::text::SMALL),
                Color32::WHITE,
            );
        }
        Mark::Running => {
            painter.circle_stroke(center, 9.25, egui::Stroke::new(2.0, theme::ACCENT));
            painter.circle_filled(center, 4.0, theme::ACCENT);
        }
        Mark::Plain if current => {
            painter.circle_filled(center, 10.0, theme::ACCENT);
            if let Page::Step(n) = page {
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    theme::semibold(theme::text::SMALL),
                    Color32::WHITE,
                );
            }
        }
        Mark::Plain => {
            painter.circle_stroke(center, 9.25, egui::Stroke::new(1.5, ring));
            if let Page::Step(n) = page {
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    egui::FontId::proportional(theme::text::SMALL),
                    number_color,
                );
            }
        }
    }
    let text_color = if current {
        theme::ACCENT
    } else if hovered {
        theme::INK
    } else if enabled {
        theme::SIDE_TEXT
    } else {
        theme::SIDE_MUTED
    };
    let font = if current {
        theme::semibold(theme::text::BODY)
    } else {
        egui::FontId::proportional(theme::text::BODY)
    };
    painter.text(
        rect.left_center() + Vec2::new(40.0, 0.0),
        egui::Align2::LEFT_CENTER,
        page.title(),
        font,
        text_color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, enabled, current, page.title())
    });
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response.on_hover_text("Tick every item on the Welcome page first.")
    };
    response.clicked()
}

/// The bar under the page: Close wizard on the left, Back and Next on the right.
pub fn nav_bar(app: &mut LabApp, ui: &mut Ui) {
    let page = app.progress.page();
    let index = page.index();
    ui.horizontal(|ui| {
        if theme::button(ui, true, "Close wizard") {
            app.close_wizard();
        }
        theme::hint(
            ui,
            "Reopen it any time from \"Setup wizard\" in the sidebar.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let back_label = format!("{} Back", theme::icon::BACK);
            let next_label = format!("Next {}", theme::icon::NEXT);
            if page == Page::Finished {
                if theme::primary_button(ui, true, "Open Lab Manager") {
                    app.progress.finished = true;
                    app.save_progress();
                    app.show_tab(Tab::Pcs);
                }
            } else {
                let allowed = page != Page::Welcome || welcome_complete(&app.progress, &app.cfg);
                if theme::primary_button(ui, allowed, &next_label) {
                    go_to(app, index + 1);
                }
                if index > 0 && theme::button(ui, true, &back_label) {
                    go_to(app, index - 1);
                }
                if !allowed {
                    theme::hint(ui, "Tick every item to continue.");
                }
            }
            if page == Page::Finished && theme::button(ui, true, &back_label) {
                go_to(app, index - 1);
            }
        });
    });
}

// -------------------------------------------------------------------------------- Pages

#[allow(clippy::cast_precision_loss)]
pub fn page(app: &mut LabApp, ui: &mut Ui) {
    let index = app.progress.page().index();
    ui.label(
        RichText::new(format!("Page {} of {PAGE_COUNT}", index + 1))
            .font(theme::semibold(theme::text::SMALL))
            .color(theme::MUTED),
    );
    ui.add_space(theme::space::XS);
    theme::progress_bar(ui, index as f32 / (PAGE_COUNT - 1) as f32);
    ui.add_space(theme::space::L);
    match app.progress.page() {
        Page::Welcome => welcome(app, ui),
        Page::Server => server(app, ui),
        Page::Lab => lab(app, ui),
        Page::Install => install_page(app, ui),
        Page::Step(n) => step_page(app, ui, n),
        Page::Extras => extras(app, ui),
        Page::Finished => finished(app, ui),
    }
}

/// Ticks for a list of checks; saves the progress when one changes.
fn checklist(app: &mut LabApp, ui: &mut Ui, checks: &[Check]) {
    let mut changed = false;
    for item in checks {
        let mut ticked = app.progress.checks.contains(item.id);
        if theme::checklist_item(ui, &mut ticked, &item.text) {
            changed = true;
            if ticked {
                app.progress.checks.insert(item.id.to_string());
            } else {
                app.progress.checks.remove(item.id);
            }
        }
    }
    if changed {
        app.save_progress();
    }
}

fn welcome(app: &mut LabApp, ui: &mut Ui) {
    let intro = format!(
        "This wizard turns this PC into the lab server for {} student PCs in the domain {}: \
         automatic student sign-in, allowed programs and websites, MySQL and classroom control. \
         Expect most of a day, mostly waiting for installs. You can close the wizard at any \
         time; it continues where you left off.",
        app.cfg.pc_count, app.cfg.domain
    );
    theme::page_header(ui, "Set up the computer lab", &intro);
    let checks = welcome_checks(&app.cfg);
    theme::card(
        ui,
        None,
        "Before you start",
        "Tick each item when it is true. Next becomes available once all are ticked.",
        |ui| checklist(app, ui, &checks),
    );
    theme::callout(
        ui,
        Tone::Info,
        "Passwords are never saved. Each step asks for the ones it needs.",
    );
    theme::card(
        ui,
        None,
        "Moving a lab to a new server?",
        "A backup file from the old server fills in every setting. Open it on the Backup page, \
         press \"Use only its settings\", then come back here.",
        |ui| {
            if theme::button(ui, true, "Restore from a backup file") {
                app.show_tab(crate::Tab::Backup);
            }
        },
    );
}

/// Problems in the settings, shown on the pages where they are entered.
fn settings_problems_callout(app: &LabApp, ui: &mut Ui) {
    let problems = tabs::settings_problems(app);
    if !problems.is_empty() {
        theme::callout(
            ui,
            Tone::Warning,
            &format!("Fix before installing:\n  - {}", problems.join("\n  - ")),
        );
    }
}

fn server(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "This server",
        "Lab Manager gives this PC a new name and a fixed address on the lab network. Detect \
         reads its current network settings so you can choose from lists.",
    );
    let busy = app.runner.is_busy();
    theme::card(ui, None, "Name and network", "", |ui| {
        ui.horizontal(|ui| {
            if theme::button(ui, !busy, "Detect") {
                app.start(detect_task());
            }
            let found = match &app.wizard.detected {
                Some(d) => format!(
                    "This PC is now called {} with time zone \"{}\".",
                    d.computer_name, d.time_zone
                ),
                None => {
                    "Reads the network adapters, addresses and time zones. Changes nothing.".into()
                }
            };
            theme::hint(ui, &found);
        });
        ui.add_space(theme::space::S);
        tabs::settings_grid(ui, "wizard-server", |ui| {
            tabs::settings_row(ui, "Server name", &mut app.cfg.server_name);
            adapter_row(app, ui);
            ui.label("Server IP address");
            let ip = ui.add(theme::field(&mut app.cfg.server_ip, theme::FIELD));
            if ip.changed() {
                rebase_network(&mut app.cfg, &mut app.settings_text);
            }
            ui.end_row();
            tabs::settings_row(ui, "Router / gateway", &mut app.cfg.gateway);
            time_zone_row(app, ui);
            ui.label("Lab network");
            ui.label(
                RichText::new(format!(
                    "{}0 to {}255",
                    app.cfg.network_prefix, app.cfg.network_prefix
                ))
                .color(theme::MUTED),
            );
            ui.end_row();
            ui.label("Student PCs (fixed addresses)");
            ui.label(RichText::new(app.cfg.pc_ip_summary()).color(theme::MUTED));
            ui.end_row();
        });
        tabs::server_seat_field(ui, &mut app.cfg);
        ui.add_space(theme::space::XS);
        theme::disclosure(ui, "wizard-server-advanced", "Advanced settings", |ui| {
            let c = &mut app.cfg;
            let t = &mut app.settings_text;
            tabs::settings_grid(ui, "wizard-server-advanced-grid", |ui| {
                tabs::settings_row(ui, "Internet DNS (comma-separated)", &mut t.dns_forwarders);
                tabs::settings_row(
                    ui,
                    "AdGuard address (second server address)",
                    &mut c.adguard_ip,
                );
                tabs::settings_row(ui, "Filtered PC address ranges", &mut t.filter_subnets);
            });
        });
    });
    settings_problems_callout(app, ui);
}

fn adapter_row(app: &mut LabApp, ui: &mut Ui) {
    ui.label("Network adapter");
    let adapters = app
        .wizard
        .detected
        .as_ref()
        .map(|d| d.adapters.clone())
        .unwrap_or_default();
    let before = app.adapter.clone();
    ui.vertical(|ui| {
        if adapters.is_empty() {
            ui.add(
                theme::field(&mut app.adapter, theme::FIELD)
                    .hint_text("e.g. Ethernet (or press Detect)"),
            );
        } else {
            egui::ComboBox::from_id_salt("wizard-adapter")
                .width(360.0)
                .selected_text(app.adapter.as_str())
                .show_ui(ui, |ui| {
                    for a in &adapters {
                        let label = format!("{} ({})", a.name, a.status);
                        ui.selectable_value(&mut app.adapter, a.name.clone(), label);
                    }
                });
            if let Some(a) = adapters.iter().find(|a| a.name == app.adapter) {
                let now = if a.ip.is_empty() {
                    "no IPv4 address yet".to_string()
                } else if a.gateway.is_empty() {
                    format!("now {}/{}", a.ip, a.prefix_length)
                } else {
                    format!("now {}/{}, router {}", a.ip, a.prefix_length, a.gateway)
                };
                theme::hint(ui, &now);
            }
        }
    });
    ui.end_row();
    if app.adapter != before {
        app.progress.adapter = app.adapter.trim().to_string();
        app.save_progress();
    }
}

fn time_zone_row(app: &mut LabApp, ui: &mut Ui) {
    ui.label("Time zone");
    let zones = app
        .wizard
        .detected
        .as_ref()
        .map(|d| d.time_zones.as_slice())
        .unwrap_or_default();
    if zones.is_empty() {
        ui.add(theme::field(&mut app.cfg.time_zone, theme::FIELD));
    } else {
        let selected = zones
            .iter()
            .find(|z| z.id == app.cfg.time_zone)
            .map(|z| z.name.clone())
            .unwrap_or_else(|| app.cfg.time_zone.clone());
        egui::ComboBox::from_id_salt("wizard-time-zone")
            .width(360.0)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for z in zones {
                    ui.selectable_value(&mut app.cfg.time_zone, z.id.clone(), &z.name);
                }
            });
    }
    ui.end_row();
}

fn lab(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "The lab",
        "Names for the domain, the student PCs and the two accounts. The defaults suit most labs.",
    );
    theme::card(ui, None, "Domain, PCs and accounts", "", |ui| {
        let c = &mut app.cfg;
        tabs::settings_grid(ui, "wizard-lab", |ui| {
            tabs::settings_row(ui, "Domain name", &mut c.domain);
            tabs::settings_row(ui, "Domain short name", &mut c.net_bios);
            tabs::settings_row(ui, "PC name prefix", &mut c.pc_prefix);
            tabs::settings_row(ui, "Your admin account", &mut c.admin_user);
            tabs::settings_row(ui, "Student account", &mut c.student_user);
        });
        ui.add_space(theme::space::S);
        tabs::pc_address_fields(ui, c, &mut app.settings_text);
        ui.add_space(theme::space::XS);
        theme::disclosure(ui, "wizard-lab-advanced", "Advanced settings", |ui| {
            let c = &mut app.cfg;
            let t = &mut app.settings_text;
            tabs::settings_grid(ui, "wizard-lab-advanced-grid", |ui| {
                tabs::settings_row(ui, "Student group", &mut c.student_group);
                tabs::settings_row(ui, "Student files folder on each PC", &mut c.student_files);
                tabs::settings_row(ui, "Software share folder", &mut c.software_root);
                tabs::settings_row(ui, "Student Work folder", &mut c.student_work_root);
                tabs::settings_row(ui, "Logs folder", &mut c.log_root);
                tabs::settings_row(ui, "Class folders in Student Work", &mut t.class_folders);
                tabs::settings_row(ui, "Edge home page", &mut c.home_page);
                ui.label("");
                ui.checkbox(
                    &mut c.reset_student_profile,
                    "Reset the student account at every restart",
                );
                ui.end_row();
                ui.label("");
                theme::hint(ui, tabs::USB_NOTE);
                ui.end_row();
            });
        });
    });
    settings_problems_callout(app, ui);
}

fn summary_row(ui: &mut Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).color(theme::MUTED));
    ui.label(RichText::new(value).color(theme::INK));
    ui.end_row();
}

fn install_page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Install Lab Manager",
        "Check the summary, then install. Lab Manager saves the settings, copies itself to \
         Program Files and puts a shortcut on your desktop and in the Start menu. After each \
         restart, open it from there.",
    );
    theme::card(ui, None, "Summary", "", |ui| {
        let c = &app.cfg;
        tabs::settings_grid(ui, "wizard-summary", |ui| {
            summary_row(
                ui,
                "Server",
                &format!("{} at {}", c.server_name, c.server_ip),
            );
            summary_row(ui, "Network adapter", app.adapter.trim());
            summary_row(ui, "Router", &c.gateway);
            summary_row(ui, "Time zone", &c.time_zone);
            summary_row(ui, "Domain", &format!("{} ({})", c.domain, c.net_bios));
            summary_row(
                ui,
                "Student PCs",
                &format!("{p}01 to {p}{n:02}", p = c.pc_prefix, n = c.pc_count),
            );
            summary_row(
                ui,
                "Accounts",
                &format!("{} (you), {} (students)", c.admin_user, c.student_user),
            );
            summary_row(ui, "Lab data", &c.software_root);
        });
    });

    let problems = tabs::settings_problems(app);
    let busy = app.runner.is_busy();
    let target = install::target_exe();
    theme::card(ui, None, "Install", "", |ui| {
        theme::status_line(
            ui,
            config::app_settings_path().is_file(),
            "Settings saved for Lab Manager and the setup scripts",
        );
        theme::status_line(
            ui,
            install::is_installed(),
            &format!("Lab Manager copied to {}", target.display()),
        );
        theme::status_line(
            ui,
            app.progress.shortcuts,
            "Shortcut on your desktop and in the Start menu",
        );
        ui.add_space(theme::space::S);
        if !problems.is_empty() {
            theme::callout(
                ui,
                Tone::Error,
                &format!(
                    "Go back and fix these first:\n  - {}",
                    problems.join("\n  - ")
                ),
            );
            ui.add_space(theme::space::S);
        }
        if let Some(err) = &app.wizard.install_error {
            theme::callout(ui, Tone::Error, err);
            ui.add_space(theme::space::S);
        }
        let label = if install::is_installed() {
            "Install again"
        } else {
            "Install"
        };
        if theme::primary_button(ui, !busy && problems.is_empty(), label) {
            run_install(app);
        }
    });
}

fn run_install(app: &mut LabApp) {
    app.wizard.install_error = None;
    if !tabs::save_settings(app) {
        app.wizard.install_error =
            Some("The settings could not be saved: see the output below.".into());
        return;
    }
    // The installed service runs the installed exe: stop it so the exe can be replaced.
    // The install task below starts it again.
    match crate::service::stop_installed() {
        Ok(true) => app.note(
            LineKind::Info,
            "Lab Manager service stopped for the update.",
        ),
        Ok(false) => {}
        Err(err) => app.note(LineKind::Warning, format!("Install: {err}")),
    }
    match install::copy_exe() {
        Ok(done) => app.note(LineKind::Success, done),
        Err(err) => {
            app.note(LineKind::Error, format!("Install: {err}"));
            app.wizard.install_error = Some(err);
            return;
        }
    }
    app.start(install::shortcut_task(true));
}

fn step_page(app: &mut LabApp, ui: &mut Ui, step: u8) {
    theme::page_header(
        ui,
        &format!("Step {step} of {STEP_COUNT}: {}", tabs::step_title(step)),
        "",
    );
    ui.horizontal(|ui| {
        let (text, fg, bg) = if app.runner.is_busy() && app.running_step == Some(step) {
            ("Running", theme::ACCENT, theme::ACCENT_SOFT)
        } else if step_done(&app.progress, &app.cfg, step) {
            ("Done", theme::GREEN, theme::GREEN_SOFT)
        } else if app.wizard.failed_step == Some(step) {
            (
                "Did not finish: read the red lines below",
                theme::RED,
                theme::RED_SOFT,
            )
        } else if MANUAL_STEPS.contains(&step) {
            ("Done when every item is ticked", theme::MUTED, theme::LINE)
        } else {
            ("Not run yet", theme::MUTED, theme::LINE)
        };
        theme::pill(ui, text, fg, bg);
        mark_done_button(app, ui, step);
        let check_label = format!("{} Check what is already set up", theme::icon::REFRESH);
        if theme::button_with_tip(
            ui,
            !app.runner.is_busy(),
            &check_label,
            "Looks on this server which steps are done. Changes nothing.",
        ) {
            let task = check_task(app);
            app.start(task);
        }
    });
    if let Some(detail) = app
        .wizard
        .checked
        .as_ref()
        .and_then(|c| c.steps.iter().find(|s| s.step == step))
    {
        theme::hint(ui, &format!("Found on this server: {}", detail.detail));
    }
    ui.add_space(theme::space::S);

    let before = before_checks(step, &app.cfg);
    if !before.is_empty() {
        theme::card(ui, None, "Before you run this step", "", |ui| {
            checklist(app, ui, &before)
        });
    }
    tabs::step(app, ui, step);
    let after = after_checks(step, &app.cfg);
    if !after.is_empty() {
        theme::card(ui, None, "Before you go on", "", |ui| {
            checklist(app, ui, &after);
        });
    }
    if step == 1 || step == 2 {
        theme::callout(
            ui,
            Tone::Info,
            "The server restarts after this step. Open Lab Manager again from the desktop \
             shortcut and the wizard continues here.",
        );
    }
}

/// For a step that was done another way: tick it (or take the tick away) by hand.
fn mark_done_button(app: &mut LabApp, ui: &mut Ui, step: u8) {
    if MANUAL_STEPS.contains(&step) || (app.runner.is_busy() && app.running_step == Some(step)) {
        return;
    }
    if app.progress.steps_done.contains(&step) {
        if theme::button_with_tip(
            ui,
            true,
            "Mark as not done",
            "Takes the tick away, for example to run the step again.",
        ) {
            set_step_done(app, step, false);
        }
    } else if theme::button_with_tip(
        ui,
        true,
        "I did this another way: mark as done",
        "Only if this step was done outside Lab Manager and worked. \
         \"Check what is already set up\" on the Finished page can also find it.",
    ) {
        set_step_done(app, step, true);
    }
}

fn extras(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Office and RapidTyping",
        "Both are optional. Do them now if you have them, or later from the Software \
         page: Office when the school licence arrives, RapidTyping when you want the typing \
         course for the whole class.",
    );
    tabs::office(app, ui);
    tabs::rapid_typing(app, ui);
}

fn finished(app: &mut LabApp, ui: &mut Ui) {
    let open: Vec<u8> = (1..=STEP_COUNT)
        .filter(|&n| !step_done(&app.progress, &app.cfg, n))
        .collect();
    let intro = if open.is_empty() {
        "Every setup step is done. From now on, use Lab Manager from the desktop shortcut for \
         the daily work."
            .to_string()
    } else {
        format!(
            "{} of {STEP_COUNT} steps are done. The ones without a tick can be finished later \
             here: open the setup wizard from the sidebar.",
            STEP_COUNT as usize - open.len()
        )
    };
    let title = if open.is_empty() {
        "The lab is set up"
    } else {
        "Setup summary"
    };
    theme::page_header(ui, title, &intro);
    progress_card(app, ui);
    theme::card(
        ui,
        None,
        "Every day",
        "These pages are where you run the lab once it is set up.",
        |ui| {
            ui.horizontal(|ui| {
                for (label, tab) in [
                    ("PCs", Tab::Pcs),
                    ("Allowed programs", Tab::Programs),
                    ("Websites", Tab::Websites),
                ] {
                    if theme::button(ui, true, label) {
                        app.progress.finished = true;
                        app.save_progress();
                        app.show_tab(tab);
                    }
                }
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_round_trip() {
        for index in 0..PAGE_COUNT {
            assert_eq!(Page::from_index(index).index(), index);
        }
        assert_eq!(Page::from_index(4), Page::Step(1));
        assert_eq!(Page::from_index(PAGE_COUNT - 3), Page::Step(STEP_COUNT));
        assert_eq!(Page::from_index(PAGE_COUNT - 2), Page::Extras);
        assert_eq!(Page::from_index(PAGE_COUNT - 1), Page::Finished);
        assert_eq!(Page::from_index(99), Page::Finished);
    }

    #[test]
    fn check_output_is_read() {
        let output = vec![
            "Step 1: done - name SERVER01, address 192.168.10.10".to_string(),
            r#"LABCHECK:{"Steps":[{"Step":1,"Done":true,"Detail":"name SERVER01"},{"Step":8,"Done":false,"Detail":"not linked"}],"OutsideOu":"LAB-03"}"#.to_string(),
        ];
        let state = parse_check(&output).unwrap();
        assert_eq!(state.steps.len(), 2);
        assert!(state.steps[0].done);
        assert_eq!(state.steps[1].step, 8);
        // ConvertTo-Json in Windows PowerShell can write a one-item list as a plain string.
        assert_eq!(state.outside_ou, vec!["LAB-03".to_string()]);
        let empty =
            parse_check(&[r#"LABCHECK:{"Steps":[],"OutsideOu":null}"#.to_string()]).unwrap();
        assert!(empty.outside_ou.is_empty());
        assert!(parse_check(&output[..1]).is_err());
    }

    #[test]
    fn progress_from_older_versions_loads() {
        // A progress file written by 1.6.0 or earlier has none of the newer keys.
        let old: SetupProgress =
            serde_json::from_str(r#"{"Page":15,"Finished":false,"StepsDone":[1,2]}"#).unwrap();
        assert_eq!(old.page(), Page::Extras);
        assert!(old.app_locker_mode.is_empty());
        assert!(!old.app_locker_has_rapid_typing);
        assert!(page_after_install(&old));
        assert!(!page_after_install(&SetupProgress::default()));
    }

    #[test]
    fn server_ip_moves_the_network() {
        let mut cfg = LabConfig::default();
        let mut text = SettingsText {
            filter_subnets: cfg.filter_subnets.join(", "),
            first_pc_ip: cfg.default_pc_ip(1),
            ..SettingsText::default()
        };
        cfg.pc_addresses.insert("7".into(), "192.168.10.200".into());
        cfg.server_ip = "10.20.30.10".into();
        rebase_network(&mut cfg, &mut text);
        assert_eq!(cfg.network_prefix, "10.20.30.");
        assert_eq!(cfg.pc_ip(7), "10.20.30.200");
        assert_eq!(text.first_pc_ip, "10.20.30.101");
        assert_eq!(cfg.gateway, "10.20.30.1");
        assert_eq!(cfg.adguard_ip, "10.20.30.11");
        assert_eq!(cfg.pc_ip(1), "10.20.30.101");
        assert_eq!(text.filter_subnets, "10.20.30.96/27, 10.20.30.128/28");

        // A half-typed address changes nothing.
        cfg.server_ip = "10.20.".into();
        rebase_network(&mut cfg, &mut text);
        assert_eq!(cfg.network_prefix, "10.20.30.");
        // An address the user set by hand in another network is kept.
        cfg.gateway = "172.16.0.1".into();
        cfg.server_ip = "10.20.31.10".into();
        rebase_network(&mut cfg, &mut text);
        assert_eq!(cfg.gateway, "172.16.0.1");
        assert_eq!(text.filter_subnets, "10.20.31.96/27, 10.20.31.128/28");
    }

    #[test]
    fn progress_round_trip() {
        let dir = std::env::temp_dir().join(format!("labmanager-wizard-{}", std::process::id()));
        let path = dir.join("setup-progress.json");
        assert_eq!(SetupProgress::load_from(&path).unwrap(), None);
        let progress = SetupProgress {
            page: 7,
            adapter: "Ethernet 2".into(),
            checks: ["welcome.cable".to_string()].into(),
            steps_done: [1, 2].into(),
            ..SetupProgress::default()
        };
        config::save_json(&path, &progress).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.to_lowercase().contains("password"));
        assert_eq!(SetupProgress::load_from(&path).unwrap(), Some(progress));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn welcome_needs_every_tick() {
        let cfg = LabConfig::default();
        let mut progress = SetupProgress::default();
        let checks = welcome_checks(&cfg);
        for item in &checks[..checks.len() - 1] {
            progress.checks.insert(item.id.to_string());
        }
        assert!(!welcome_complete(&progress, &cfg));
        progress
            .checks
            .insert(checks[checks.len() - 1].id.to_string());
        assert!(welcome_complete(&progress, &cfg));
    }

    #[test]
    fn manual_steps_are_done_by_ticks() {
        let cfg = LabConfig::default();
        let mut progress = SetupProgress::default();
        assert!(!step_done(&progress, &cfg, 9));
        progress.checks.insert("step9.bios".into());
        progress.checks.insert("step9.joined".into());
        assert!(step_done(&progress, &cfg, 9));
        // Steps with a button count only when their task succeeded.
        progress.checks.insert("step3.dhcprange".into());
        assert!(!step_done(&progress, &cfg, 3));
        progress.steps_done.insert(3);
        assert!(step_done(&progress, &cfg, 3));
    }

    #[test]
    fn detect_output_is_read() {
        let output = vec![
            "something else".to_string(),
            r#"LABDETECT:{"ComputerName":"WIN-AB12","TimeZone":"India Standard Time","Adapters":[{"Name":"Ethernet","Status":"Up","Ip":"192.168.1.5","PrefixLength":24,"Gateway":"192.168.1.1"}],"TimeZones":[{"Id":"UTC","Name":"(UTC) Coordinated Universal Time"}]}"#.to_string(),
        ];
        let d = parse_detect(&output).unwrap();
        assert_eq!(d.computer_name, "WIN-AB12");
        assert_eq!(d.adapters[0].gateway, "192.168.1.1");
        assert_eq!(d.adapters[0].prefix_length, 24);
        assert_eq!(d.time_zones[0].id, "UTC");
        assert!(parse_detect(&output[..1]).is_err());
    }
}

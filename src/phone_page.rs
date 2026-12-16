//! The Phone access page: the Cloudflare settings for the phone website, the tunnel
//! (`Install-LabTunnel.ps1`) and the switch that turns phone access on and off.
//!
//! Phone access is turned on only here, at the server. The phone can turn it off (its panic
//! button); this page then shows who did and when. The tunnel token typed here goes to the
//! script as an environment variable of that one task and is cleared from the window at once.

use crate::phone::{self, PhoneSettings};
use crate::runner::{LineKind, TaskKind};
use crate::theme::{self, Tone};
use crate::{After, LabApp, PendingTask};
use eframe::egui::{self, RichText, Ui};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// The script that installs, stops, checks and removes the tunnel.
pub const SCRIPT: &str = "Install-LabTunnel.ps1";
/// The arguments of the read-only check.
pub const STATUS_ARGS: &str = "-Action Status";
const STATE_PREFIX: &str = "LABTUNNEL:";
/// How often the window looks whether the phone (the service) changed the settings file.
const RELOAD_EVERY: Duration = Duration::from_secs(2);

/// What `Install-LabTunnel.ps1` reports about the tunnel service.
#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct TunnelState {
    pub installed: bool,
    pub running: bool,
    pub connected: bool,
    pub version: String,
}

/// The settings as typed on the page, before they are saved.
#[derive(Default, Clone, PartialEq, Eq)]
struct Form {
    team_name: String,
    hostname: String,
    aud: String,
    emails: String,
}

impl Form {
    fn of(settings: &PhoneSettings) -> Self {
        Self {
            team_name: settings.team_name.clone(),
            hostname: settings.hostname.clone(),
            aud: settings.aud.clone(),
            emails: settings.emails.join("\n"),
        }
    }

    /// The saved settings with this form's values (whether it is on stays as saved).
    fn apply(&self, saved: &PhoneSettings) -> PhoneSettings {
        PhoneSettings {
            team_name: self.team_name.trim().to_lowercase(),
            hostname: self.hostname.trim().trim_end_matches('/').to_lowercase(),
            aud: self.aud.trim().to_lowercase(),
            emails: phone::parse_emails(&self.emails),
            ..saved.clone()
        }
    }
}

#[derive(Default)]
pub struct PhonePage {
    /// The settings as saved in phone-access.json.
    pub settings: PhoneSettings,
    form: Form,
    token: String,
    /// The settings file as last read, and when that was checked.
    stamp: Option<String>,
    checked: Option<Instant>,
    load_error: Option<String>,
    /// The tunnel as the script last reported it.
    pub tunnel: Option<TunnelState>,
    /// The page has asked for the tunnel state (set to skip that check, as tests do).
    pub asked_status: bool,
    /// The file was read before (so a new stamp means another program wrote it).
    stamp_seen: bool,
}

/// Reads phone-access.json again when it changed (the phone may have turned access off).
/// Called every frame; looks at the file at most every `RELOAD_EVERY`.
pub fn poll(app: &mut LabApp) {
    let page = &mut app.phone;
    if page.checked.is_some_and(|t| t.elapsed() < RELOAD_EVERY) {
        return;
    }
    page.checked = Some(Instant::now());
    let stamp = crate::file_stamp(&PhoneSettings::path());
    if page.stamp.as_deref() == Some(stamp.as_str()) {
        return;
    }
    page.stamp_seen = page.stamp.is_some();
    page.stamp = Some(stamp);
    match PhoneSettings::load() {
        Ok(settings) => {
            // Keep what the teacher is typing; follow the file when nothing was changed.
            if page.form == Form::of(&page.settings) {
                page.form = Form::of(&settings);
            }
            // Changed elsewhere (the phone turned access off): look at the tunnel again.
            if page.stamp_seen && settings != page.settings {
                page.asked_status = false;
            }
            page.settings = settings;
            page.load_error = None;
        }
        Err(e) => page.load_error = Some(e),
    }
}

/// Saves whether phone access is on. Turning it on clears the "turned off from the phone" note.
pub fn set_enabled(app: &mut LabApp, on: bool) {
    let mut settings = app.phone.settings.clone();
    settings.enabled = on;
    if on {
        settings.turned_off_at = None;
        settings.turned_off_by.clear();
    }
    save(app, settings);
}

fn save(app: &mut LabApp, settings: PhoneSettings) -> bool {
    if let Err(e) = settings.save() {
        app.note(
            LineKind::Error,
            format!("Could not save the phone access settings: {e}"),
        );
        return false;
    }
    app.phone.settings = settings;
    // Read the file again at once, so the next look does not take this write for a change.
    app.phone.stamp = Some(crate::file_stamp(&PhoneSettings::path()));
    true
}

/// Reads the `LABTUNNEL:` line of a finished tunnel task.
pub fn finished(app: &mut LabApp, done: &crate::runner::FinishedTask) {
    let Some(line) = done
        .output
        .iter()
        .rev()
        .find(|l| l.starts_with(STATE_PREFIX))
    else {
        return;
    };
    match parse_state(line) {
        Ok(state) => app.phone.tunnel = Some(state),
        Err(e) => app.note(LineKind::Warning, e),
    }
}

fn parse_state(line: &str) -> Result<TunnelState, String> {
    serde_json::from_str(&line[STATE_PREFIX.len()..])
        .map_err(|e| format!("Could not read the tunnel state: {e}"))
}

fn task(app: &LabApp, title: &str, args: &str) -> PendingTask {
    let mut task = app.script_task(title, SCRIPT, args);
    task.kind = TaskKind::Tunnel;
    task
}

fn script_ready(app: &LabApp) -> bool {
    app.cfg.scripts_dir().join(SCRIPT).is_file()
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Phone access",
        "Run the lab from your phone: see the PCs, start a practical or an exam, change the web \
         filter, run updates and make a backup. Only the email addresses you list can sign in, \
         through Cloudflare; nothing on the school router is opened.",
    );
    if !app.phone.asked_status && script_ready(app) {
        let check = task(app, "Phone access: check the tunnel", STATUS_ARGS);
        if app.can_start(&check) {
            app.phone.asked_status = app.start_quiet(check);
        }
    }
    if let Some(e) = app.phone.load_error.clone() {
        theme::callout(ui, Tone::Error, &e);
    }
    status_card(app, ui);
    cloudflare_card(ui);
    settings_card(app, ui);
}

fn status_card(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let ready = script_ready(app);
    theme::card(ui, None, "Status", "", |ui| {
        let settings = &app.phone.settings;
        if settings.enabled {
            theme::callout(
                ui,
                Tone::Warning,
                &format!(
                    "Phone access is ON: https://{} answers the listed email addresses.",
                    settings.hostname
                ),
            );
        } else {
            theme::callout(ui, Tone::Info, "Phone access is off.");
        }
        if let Some(at) = settings.turned_off_at {
            theme::hint(
                ui,
                &format!(
                    "Last turned off from the phone by {} on {}.",
                    settings.turned_off_by,
                    at.format("%d %b %Y at %H:%M")
                ),
            );
        }
        ui.add_space(theme::space::S);
        match &app.phone.tunnel {
            Some(t) if t.installed => {
                ui.horizontal(|ui| {
                    let (text, fg, bg) = if t.connected {
                        ("Tunnel connected", theme::GREEN, theme::GREEN_SOFT)
                    } else if t.running {
                        (
                            "Tunnel running, not connected",
                            theme::AMBER,
                            theme::AMBER_SOFT,
                        )
                    } else {
                        ("Tunnel stopped", theme::MUTED, theme::LINE)
                    };
                    theme::pill(ui, text, fg, bg);
                    if !t.version.is_empty() {
                        ui.label(
                            RichText::new(format!("cloudflared {}", t.version)).color(theme::MUTED),
                        );
                    }
                });
            }
            Some(_) => theme::hint(ui, "The tunnel is not installed on this server."),
            None => theme::hint(ui, "Press Check to see the tunnel."),
        }
        ui.add_space(theme::space::S);
        ui.horizontal(|ui| {
            if theme::button(ui, ready && !busy, "Check") {
                let check = task(app, "Phone access: check the tunnel", STATUS_ARGS);
                app.start(check);
            }
            let tunnel_up = app.phone.tunnel.as_ref().is_some_and(|t| t.running);
            if theme::danger_button(
                ui,
                ready && !busy && (app.phone.settings.enabled || tunnel_up),
                "Turn phone access off",
            ) {
                turn_off(app);
            }
            let installed = app.phone.tunnel.as_ref().is_some_and(|t| t.installed);
            if theme::button(ui, ready && !busy && installed, "Remove the tunnel…") {
                let mut remove = task(app, "Phone access: remove the tunnel", "-Action Remove");
                remove.after = Some(After::PhoneAccess(false));
                app.ask(
                    "Remove the tunnel?",
                    "Remove",
                    "Phone access is turned off, and cloudflared, its service and the saved \
                     tunnel token are deleted from this server. To use the phone again you \
                     paste the token again. The tunnel itself stays in your Cloudflare account.",
                    None,
                    remove,
                );
            }
        });
        if !ready {
            theme::hint(
                ui,
                "The scripts are not on the share yet: run setup step 5 (Folders, shares and \
                 scripts) first.",
            );
        }
    });
}

/// Off at once: the settings file first (the phone site stops answering), then the tunnel.
fn turn_off(app: &mut LabApp) {
    set_enabled(app, false);
    let stop = task(app, "Phone access: stop the tunnel", "-Action Stop");
    app.start(stop);
}

fn cloudflare_card(ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "In Cloudflare (once)",
        "A free Cloudflare account with your school's domain is needed. In the Cloudflare \
         dashboard:",
        |ui| {
            for (n, text) in [
                "Networking > Tunnels: Create a tunnel named after the lab. Of the install \
                 command it shows, copy only the long token after --token; you paste it \
                 below. Do not run the command: Lab Manager installs the tunnel.",
                "In the tunnel, Routes > Add route > Published application: a subdomain such \
                 as lab on your school's domain, with the service URL http://localhost:8470.",
                "Access: add a self-hosted application for the same address, with a policy \
                 that allows only your email addresses (a one-time code by email, or Google). \
                 Copy the application's audience (AUD) tag.",
                "Your team domain, shown in the Zero Trust settings, is \
                 <team name>.cloudflareaccess.com: type the part before the first dot.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(format!("{}.", n + 1)).color(theme::MUTED));
                    ui.add(egui::Label::new(*text).wrap());
                });
            }
        },
    );
}

fn settings_card(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let ready = script_ready(app);
    theme::card(
        ui,
        None,
        "Settings",
        "The phone website checks every request against these, as well as Cloudflare.",
        |ui| {
            let form = &mut app.phone.form;
            row(
                ui,
                "Cloudflare team name:",
                &mut form.team_name,
                "yourschool",
            );
            row(ui, "Hostname:", &mut form.hostname, "lab.yourschool.org");
            row(ui, "Application audience (AUD) tag:", &mut form.aud, "");
            ui.horizontal_top(|ui| {
                crate::tabs::field_label(ui, "Email addresses (one per line):");
                ui.add(
                    egui::TextEdit::multiline(&mut form.emails)
                        .desired_width(theme::FIELD)
                        .desired_rows(3),
                );
            });
            ui.horizontal(|ui| {
                crate::tabs::field_label(ui, "Tunnel token:");
                ui.add(
                    theme::field(&mut app.phone.token, theme::FIELD)
                        .password(true)
                        .hint_text("Paste from Cloudflare"),
                );
            });
            let installed = app.phone.tunnel.as_ref().is_some_and(|t| t.installed);
            if installed {
                theme::hint(
                    ui,
                    "Leave the token empty to keep the one saved on this server.",
                );
            }

            let wanted = app.phone.form.apply(&app.phone.settings);
            let problems = wanted.problems();
            let changed = wanted != app.phone.settings;
            let seat = app.cfg.server_is_student_seat;
            if seat {
                theme::callout(
                    ui,
                    Tone::Warning,
                    "Phone access needs a dedicated server: students must not sign in here. \
                     Untick \"Students can also use this server\" in Settings first.",
                );
            }
            if !problems.is_empty() && wanted != PhoneSettings::default() {
                for p in &problems {
                    theme::callout(ui, Tone::Warning, p);
                }
            }
            let token_ok = installed || !app.phone.token.trim().is_empty();
            ui.add_space(theme::space::S);
            ui.horizontal(|ui| {
                if theme::button(ui, changed && problems.is_empty(), "Save") {
                    save(app, wanted.clone());
                }
                let can_turn_on = ready && !busy && !seat && problems.is_empty() && token_ok;
                if theme::primary_button(ui, can_turn_on, "Turn phone access on…") {
                    turn_on(app, wanted);
                }
            });
            if !ready {
                theme::hint(ui, "Available once setup step 5 has copied the scripts.");
            }
        },
    );
}

fn row(ui: &mut Ui, label: &str, value: &mut String, hint_text: &str) {
    ui.horizontal(|ui| {
        crate::tabs::field_label(ui, label);
        ui.add(theme::field(value, theme::FIELD).hint_text(hint_text));
    });
}

fn turn_on(app: &mut LabApp, wanted: PhoneSettings) {
    // Saved while still off: the phone site answers only once the tunnel is installed.
    let hostname = wanted.hostname.clone();
    let emails = wanted.emails.join(", ");
    if !save(app, wanted) {
        return;
    }
    let mut install = task(
        app,
        "Phone access: install and start the tunnel",
        "-Action Install",
    );
    let token = std::mem::take(&mut app.phone.token);
    let token = token.trim();
    if !token.is_empty() {
        install
            .env
            .push(("LAB_TUNNEL_TOKEN".to_string(), token.to_string()));
    }
    install.after = Some(After::PhoneAccess(true));
    app.ask(
        "Turn phone access on?",
        "Turn on",
        &format!(
            "Lab Manager downloads cloudflared from Cloudflare's GitHub page (checked against \
             its published checksum) unless it is in the Cloudflared folder on the share, \
             installs it as a service and connects it to your tunnel.\n\n\
             Then https://{hostname} lets {emails} see the PCs, restart them, start \
             practicals and exams, turn the web filter off and make backups from a phone. \
             Each of them can also turn phone access off again from the phone."
        ),
        None,
        install,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_state_is_read() {
        let state = parse_state(
            r#"LABTUNNEL:{"Installed":true,"Running":true,"Connected":false,"Version":"2026.11.1"}"#,
        )
        .unwrap();
        assert_eq!(
            state,
            TunnelState {
                installed: true,
                running: true,
                connected: false,
                version: "2026.11.1".into()
            }
        );
        assert!(parse_state("LABTUNNEL:{").is_err());
    }

    #[test]
    fn form_tidies_what_was_typed() {
        let saved = PhoneSettings {
            enabled: true,
            ..PhoneSettings::default()
        };
        let form = Form {
            team_name: " School ".into(),
            hostname: "Lab.Example.org/".into(),
            aud: "AB".repeat(32),
            emails: "Teacher@Example.org\nhead@example.org, teacher@example.org".into(),
        };
        let s = form.apply(&saved);
        assert!(s.enabled);
        assert_eq!(s.team_name, "school");
        assert_eq!(s.hostname, "lab.example.org");
        assert_eq!(s.aud, "ab".repeat(32));
        assert_eq!(s.emails, ["teacher@example.org", "head@example.org"]);
        assert!(s.problems().is_empty());
        assert!(Form::of(&s).apply(&s) == s);
    }
}

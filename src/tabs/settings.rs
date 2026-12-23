//! The Settings tab, PC address helpers and the AdGuard Home configuration card.

use super::{check_new_password, env, open_url, password_field, LABEL_WIDTH};
use crate::client_link;
use crate::config::{HomeWebsite, LabConfig};
use crate::logo;
use crate::runner::{LineKind, TaskKind};
use crate::students;
use crate::theme::{self, BarAction, Tone};
use crate::validate;
use crate::{LabApp, SettingsText};
use eframe::egui::{self, RichText, Ui};
use std::path::Path;

/// The AdGuard Home web page; it listens on the server only.
const ADGUARD_URL: &str = "http://127.0.0.1:3000";

/// Longest school name that fits on Lab Client's screens.
const MAX_SCHOOL_NAME: usize = 60;
const MAX_WEBSITE_NAME: usize = 40;

pub fn settings(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Settings",
        "Names and addresses every setup step and script uses. Changing them later renames \
         nothing that already exists.",
    );
    theme::callout(
        ui,
        Tone::Warning,
        "After setup, change these only if you know what the change affects.",
    );
    ui.add_space(theme::space::S);
    let problems = settings_problems(app);
    let unsaved = app.settings_unsaved();
    if unsaved && !problems.is_empty() {
        theme::callout(
            ui,
            Tone::Error,
            &format!("Fix before saving:\n  - {}", problems.join("\n  - ")),
        );
        ui.add_space(theme::space::S);
    }
    match theme::save_bar(
        ui,
        "Save settings",
        problems.is_empty() && (unsaved || app.saved_cfg.is_none()),
        usize::from(unsaved),
    ) {
        Some(BarAction::Save) => {
            save_settings(app);
        }
        Some(BarAction::Undo) => {
            if app.saved_cfg.is_some() {
                app.undo_settings();
            } else {
                app.cfg = LabConfig::default();
                app.refresh_settings_text();
            }
        }
        None => {}
    }
    settings_network_card(app, ui);
    settings_pcs_card(app, ui);
    settings_students_card(app, ui);
    settings_home_screen_card(app, ui);
    settings_folders_card(app, ui);
    if theme::primary_button(
        ui,
        problems.is_empty() && (unsaved || app.saved_cfg.is_none()),
        "Save settings",
    ) {
        save_settings(app);
    }
    ui.add_space(theme::space::M);
    ui.label(
        RichText::new("Web filter extras")
            .font(theme::semibold(theme::text::SECTION))
            .color(theme::INK),
    );
    ui.add_space(theme::space::S);
    adguard_card(app, ui);
    ui.add_space(theme::space::M);
    ui.label(
        RichText::new("Lab Manager itself")
            .font(theme::semibold(theme::text::SECTION))
            .color(theme::INK),
    );
    ui.add_space(theme::space::S);
    window_card(app, ui);
}

/// How the Lab Manager window behaves; saved at once (not with "Save settings").
fn window_card(app: &mut LabApp, ui: &mut Ui) {
    let mut keep = app.window_prefs.keep_in_tray;
    let mut sign_in = app.window_prefs.start_at_sign_in;
    let installed = crate::install::is_installed();
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "The Lab Manager window",
        "Saved as soon as you change it.",
        |ui| {
            ui.checkbox(
                &mut keep,
                "Closing the window keeps Lab Manager running in the notification area \
                 (next to the clock)",
            );
            ui.add_enabled_ui(installed && !busy, |ui| {
                ui.checkbox(
                    &mut sign_in,
                    "Start Lab Manager there when an administrator signs in",
                );
            });
            if !installed {
                theme::hint(
                    ui,
                    "Starting at sign-in needs the installed Lab Manager (setup program, or \
                     the page \"Install Lab Manager\" in the setup wizard).",
                );
            }
            theme::hint(
                ui,
                "The monthly updates do not need the window: the Lab Manager service runs \
                 them. A change to \"Closing the window\" counts from the next start.",
            );
        },
    );
    if keep != app.window_prefs.keep_in_tray {
        app.window_prefs.keep_in_tray = keep;
        app.save_window_prefs();
    }
    if sign_in != app.window_prefs.start_at_sign_in {
        app.window_prefs.start_at_sign_in = sign_in;
        app.save_window_prefs();
        app.apply_sign_in_choice();
    }
}

fn settings_network_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(ui, None, "Server and network", "", |ui| {
        let c = &mut app.cfg;
        let t = &mut app.settings_text;
        settings_grid(ui, "settings-network", |ui| {
            settings_row(ui, "Server name", &mut c.server_name);
            ui.label("Server IP address");
            let ip = ui.add(theme::field(&mut c.server_ip, theme::FIELD));
            if ip.changed() {
                crate::wizard::rebase_network(c, t);
            }
            ui.end_row();
            settings_row(ui, "Router / gateway", &mut c.gateway);
            settings_row(
                ui,
                "Network (first three numbers and a dot)",
                &mut c.network_prefix,
            );
            settings_row(ui, "Domain name", &mut c.domain);
            settings_row(ui, "Domain short name", &mut c.net_bios);
            settings_row(ui, "Time zone", &mut c.time_zone);
            settings_row(ui, "Internet DNS (comma-separated)", &mut t.dns_forwarders);
            settings_row(
                ui,
                "AdGuard address (second server address)",
                &mut c.adguard_ip,
            );
        });
        server_seat_field(ui, c);
    });
}

fn settings_pcs_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(ui, None, "Lab PCs and accounts", "", |ui| {
        let c = &mut app.cfg;
        let t = &mut app.settings_text;
        pc_address_fields(ui, c, t);
        ui.add_space(theme::space::S);
        settings_grid(ui, "settings-pcs", |ui| {
            settings_row(ui, "PC name prefix", &mut c.pc_prefix);
            settings_row(ui, "Filtered PC address ranges", &mut t.filter_subnets);
            settings_row(ui, "Admin account", &mut c.admin_user);
            settings_row(ui, "Student account", &mut c.student_user);
            settings_row(ui, "Student group", &mut c.student_group);
            ui.label("");
            ui.checkbox(
                &mut c.reset_student_profile,
                "Reset the student account at every restart",
            );
            ui.end_row();
        });
    });
}

/// Student configuration: the classes and sections students choose from in Lab Client and how
/// many students each section has. Names are never stored: students type theirs at check-in.
fn settings_students_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Students",
        "The classes and sections students choose from in Lab Client.",
        |ui| {
            let c = &mut app.cfg;
            let t = &mut app.settings_text;
            for (class, entries) in students::group(&c.sections) {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [110.0, 20.0],
                        egui::Label::new(
                            RichText::new(format!("Class {class}"))
                                .strong()
                                .color(theme::INK),
                        ),
                    );
                    let text = t.new_sections.entry(class.clone()).or_default();
                    ui.add(theme::field(text, 60.0).hint_text("B"));
                    if theme::button(ui, !text.trim().is_empty(), "Add section") {
                        match students::add_section(&mut c.sections, &class, text) {
                            Ok(_) => {
                                text.clear();
                                t.students_error = None;
                            }
                            Err(e) => t.students_error = Some(e),
                        }
                    }
                    if theme::button(ui, true, "Remove class") {
                        students::remove_class(&mut c.sections, &mut c.class_sizes, &class);
                        t.new_sections.remove(&class);
                    }
                });
                ui.indent(("class", class.as_str()), |ui| {
                    for entry in &entries {
                        ui.horizontal(|ui| {
                            let (_, section) = students::split(entry);
                            let shown = if section.is_empty() {
                                "(no section)"
                            } else {
                                section
                            };
                            ui.add_sized(
                                [90.0, 20.0],
                                egui::Label::new(format!("Section {shown}")),
                            );
                            ui.label("Students");
                            let mut count = c.roll_count(entry);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut count)
                                        .range(1..=client_link::MAX_ROLL),
                                )
                                .changed()
                            {
                                c.class_sizes.insert(entry.clone(), count);
                            }
                            if theme::button(ui, true, "Remove") {
                                students::remove_section(
                                    &mut c.sections,
                                    &mut c.class_sizes,
                                    entry,
                                );
                            }
                        });
                    }
                });
                ui.add_space(theme::space::XS);
            }
            ui.horizontal(|ui| {
                ui.label("New class");
                ui.add(theme::field(&mut t.new_class, 90.0).hint_text("11"));
                ui.label("first section");
                ui.add(theme::field(&mut t.new_class_section, 70.0).hint_text("A"));
                let ready =
                    !t.new_class.trim().is_empty() && !t.new_class_section.trim().is_empty();
                if theme::button(ui, ready, "Add class") {
                    match students::add_section(&mut c.sections, &t.new_class, &t.new_class_section)
                    {
                        Ok(_) => {
                            t.new_class.clear();
                            t.new_class_section.clear();
                            t.students_error = None;
                        }
                        Err(e) => t.students_error = Some(e),
                    }
                }
            });
            if let Some(error) = &t.students_error {
                theme::hint(ui, error);
            }
            theme::hint(
                ui,
                &format!(
                    "Lab Client offers roll numbers 1 to the number of students (at most {}). \
                     Student names are not stored: each student types their name at check-in, \
                     so a changed roll number never shows an old name. Press Save settings \
                     after changing this.",
                    client_link::MAX_ROLL
                ),
            );
        },
    );
}

/// What Lab Client shows on the PCs: the school's name and logo and the website buttons.
fn settings_home_screen_card(app: &mut LabApp, ui: &mut Ui) {
    let description = "The school's name and logo fill the screen until a class starts. The \
                       websites are buttons during a class (Class page). A change shows after \
                       the PC's next restart.";
    let mut logo = None;
    let allow_list = crate::websites::current_mode(app) == "AllowList";
    let allowed = validate::parse_site_list(&app.allowed_sites).0;
    theme::card(ui, None, "School and class screen", description, |ui| {
        let c = &mut app.cfg;
        settings_grid(ui, "settings-home-screen", |ui| {
            settings_row(ui, "School name", &mut c.school_name);
        });
        ui.add_space(theme::space::S);
        logo_row(ui, c, &mut logo);
        ui.add_space(theme::space::S);
        theme::list_heading(ui, "Websites");
        let mut remove = None;
        for (i, site) in c.home_websites.iter().enumerate() {
            ui.horizontal(|ui| {
                if theme::button(ui, true, "Remove") {
                    remove = Some(i);
                }
                ui.label(RichText::new(&site.name).strong().color(theme::INK));
                ui.label(RichText::new(&site.url).color(theme::MUTED));
                if allow_list && !is_allowed_site(&allowed, &site.url) {
                    ui.label(
                        RichText::new("not on the allowed list (Websites page)").color(theme::RED),
                    );
                }
            });
        }
        if let Some(i) = remove {
            c.home_websites.remove(i);
        }
        if c.home_websites.is_empty() {
            theme::hint(ui, "None: the home screen shows only the Edge home page.");
        }
        ui.add_space(theme::space::S);
        let new = &mut app.settings_text.new_website;
        settings_grid(ui, "settings-new-website", |ui| {
            ui.label("New website: name");
            ui.add(theme::field(&mut new.name, theme::FIELD).hint_text("Khan Academy"));
            ui.end_row();
            ui.label("Address");
            ui.add(
                theme::field(&mut new.url, theme::FIELD).hint_text("https://www.khanacademy.org"),
            );
            ui.end_row();
        });
        let site = HomeWebsite {
            name: new.name.trim().to_string(),
            url: new.url.trim().to_string(),
        };
        if theme::button(ui, home_website_problem(&site).is_none(), "Add website") {
            c.home_websites.push(site);
            *new = HomeWebsite::default();
        }
        theme::hint(
            ui,
            "Copy the address from the browser, with https:// at the start. Students open a \
             website without tabs and without an address bar. Press Save settings after \
             changing this.",
        );
    });
    if let Some(result) = logo {
        match result {
            Ok(text) => app.note(LineKind::Info, text),
            Err(e) => app.note(LineKind::Error, e),
        }
    }
}

/// The school's logo: choose or remove. `done` gets what happened.
fn logo_row(ui: &mut Ui, cfg: &LabConfig, done: &mut Option<Result<&'static str, String>>) {
    let file = logo::shared_file(cfg);
    let ready = Path::new(&cfg.software_root).is_dir();
    let is_set = file.is_file();
    ui.horizontal_wrapped(|ui| {
        crate::tabs::field_label(ui, "School logo");
        if theme::button(ui, ready, "Choose a picture...") {
            if let Some(path) = crate::wallpaper::pick_picture("Choose the school's logo") {
                let saved = logo::save(&path, &file);
                *done = Some(saved.map(|()| "The school's logo was saved for the PCs."));
            }
        }
        if theme::button(ui, is_set, "Remove") {
            *done = Some(logo::remove(cfg).map(|()| "The school's logo was removed."));
        }
        theme::hint(
            ui,
            if is_set {
                "A logo is set."
            } else if ready {
                "No logo is set: only the school's name is shown."
            } else {
                "Run setup step 5 (Folders and shares) first."
            },
        );
    });
}

/// Whether the allow-list lets students open this address: its host or a parent of it is listed.
fn is_allowed_site(allowed: &[String], url: &str) -> bool {
    client_link::web_host(url).is_some_and(|host| {
        allowed
            .iter()
            .any(|a| host == *a || host.ends_with(&format!(".{a}")))
    })
}

fn home_website_problem(site: &HomeWebsite) -> Option<String> {
    let length = site.name.trim().chars().count();
    if length == 0 || length > MAX_WEBSITE_NAME {
        return Some(format!(
            "Website \"{}\": the name needs 1 to {MAX_WEBSITE_NAME} characters",
            site.url
        ));
    }
    (!client_link::is_web_address(&site.url)).then(|| {
        format!(
            "Website \"{}\": write the address like https://www.example.org",
            site.name
        )
    })
}

fn settings_folders_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(ui, None, "Folders and browser", "", |ui| {
        let c = &mut app.cfg;
        let t = &mut app.settings_text;
        settings_grid(ui, "settings-folders", |ui| {
            settings_row(ui, "Student files folder on each PC", &mut c.student_files);
            settings_row(ui, "Software share folder", &mut c.software_root);
            settings_row(ui, "Student Work folder", &mut c.student_work_root);
            settings_row(ui, "Logs folder", &mut c.log_root);
            settings_row(ui, "Class folders in Student Work", &mut t.class_folders);
            settings_row(ui, "Edge home page", &mut c.home_page);
            ui.label("");
            theme::hint(
                ui,
                "A new home page reaches the PCs when setup step 8 (Group Policy) runs again.",
            );
            ui.end_row();
        });
    });
}

pub(crate) fn adguard_card(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let description = format!(
        "Blocks ads, trackers and harmful sites for every lab PC. It runs on this server behind \
         its DNS, on the second server address {}, so the lists above keep working. Choose block \
         lists and add your own rules in its web page, which opens only on this server.",
        app.cfg.adguard_ip
    );
    theme::card(
        ui,
        None,
        "Ad and tracker blocker (AdGuard Home)",
        &description,
        |ui| {
            password_field(ui, "AdGuard password:", &mut app.secrets.adguard);
            password_field(ui, "Same password again:", &mut app.secrets.adguard_again);
            theme::hint(
                ui,
                &format!(
                    "First time: a new password for the AdGuard page (user name {}). Later \
                     (update): the password you use there now.",
                    app.cfg.admin_user
                ),
            );
            ui.add_space(theme::space::XS);
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, !busy, "Install or update AdGuard") {
                    adguard_install(app);
                }
                if theme::button(ui, true, "Open AdGuard") {
                    open_url(app, ADGUARD_URL);
                }
                if theme::button(ui, !app.runner.query_busy(), "Show AdGuard status") {
                    let mut task = app.script_task(
                        "AdGuard: status",
                        "Install-LabAdGuard.ps1",
                        "-Step Status",
                    );
                    task.kind = TaskKind::Query;
                    app.start(task);
                }
                if theme::danger_button(ui, !busy, "Remove AdGuard") {
                    let task = app.script_task(
                        "AdGuard: remove",
                        "Install-LabAdGuard.ps1",
                        "-Step Remove",
                    );
                    app.ask(
                        "Remove AdGuard Home?",
                        "Remove AdGuard",
                        "The ad blocker and its settings and rules are deleted, and the server's DNS \
                         sends look-ups straight to the internet DNS servers again. The lab web \
                         filter keeps working.",
                        None,
                        task,
                    );
                }
            });
        },
    );
}

fn adguard_install(app: &mut LabApp) {
    if let Some(problem) = check_new_password(&app.secrets.adguard, &app.secrets.adguard_again) {
        app.note(LineKind::Error, format!("AdGuard: {problem}."));
        return;
    }
    let mut task = app.script_task(
        "AdGuard: install or update",
        "Install-LabAdGuard.ps1",
        "-Step Install",
    );
    task.env = env(&[("LAB_ADGUARD_PASSWORD", &app.secrets.adguard)]);
    app.secrets.adguard.clear();
    app.secrets.adguard_again.clear();
    let body = format!(
        "The server gets the second address {} and AdGuard Home is downloaded from GitHub (or \
         taken from {}\\AdGuard). All internet look-ups then go through it. Internet look-ups \
         stop for a few seconds while the server's DNS restarts.",
        app.cfg.adguard_ip, app.cfg.software_root
    );
    app.ask(
        "Install AdGuard Home now?",
        "Install AdGuard",
        &body,
        None,
        task,
    );
}

pub(crate) fn settings_grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .min_col_width(LABEL_WIDTH + 40.0)
        .spacing([12.0, 8.0])
        .show(ui, add);
}

pub(crate) fn settings_row(ui: &mut Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(theme::field(value, theme::FIELD));
    ui.end_row();
}

/// A full Windows path such as D:\Folder (drive letter, colon, backslash, a name).
fn is_full_path(path: &str) -> bool {
    path.len() >= 4 && path.as_bytes()[0].is_ascii_alphabetic() && path.get(1..3) == Some(":\\")
}

/// `PcIpOffset` for a typed first PC address: Some when it is `<network><1..=254>`.
pub(crate) fn first_pc_offset(network_prefix: &str, first: &str) -> Option<u32> {
    first
        .trim()
        .strip_prefix(network_prefix)
        .and_then(|last| last.parse::<u32>().ok())
        .filter(|last| (1..=254).contains(last))
        .map(|last| last - 1)
}

/// Every PC address must be a usable address in the server's network, used only once.
pub(crate) fn pc_address_problems(c: &LabConfig) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: Vec<(String, u32)> = Vec::new();
    for n in 1..=c.pc_count {
        let ip = c.pc_ip(n);
        let name = format!("{}{n:02}", c.pc_prefix);
        let last = ip
            .strip_prefix(&c.network_prefix)
            .and_then(|rest| rest.parse::<u32>().ok());
        if !validate::is_ipv4(&ip) || !last.is_some_and(|l| (1..=254).contains(&l)) {
            problems.push(format!(
                "{name}: \"{ip}\" is not a PC address in the network {} (last number 1 to 254)",
                c.network_prefix
            ));
            continue;
        }
        if let Some((other, _)) = seen.iter().find(|(_, m)| c.pc_ip(*m) == ip) {
            problems.push(format!("{name} and {other} both have the address {ip}"));
        }
        seen.push((name, n));
    }
    problems
}

/// The tick box that makes the server a student seat or a dedicated server.
pub fn server_seat_field(ui: &mut Ui, c: &mut LabConfig) {
    ui.add_space(theme::space::S);
    ui.checkbox(
        &mut c.server_is_student_seat,
        format!(
            "Students can also use this server (as seat {})",
            c.pc_count + 1
        ),
    );
    theme::hint(
        ui,
        if c.server_is_student_seat {
            "The server is also a student PC: students may sign in on it and get the student rules."
        } else {
            "Dedicated server: only you sign in on it. If the server was a student seat before, \
             run the Group Policy step (8) again to take that away."
        },
    );
}

/// How many PCs share one row of the "Address of each PC" table.
const PCS_PER_ROW: u32 = 3;

/// Number of PCs, the first PC address and each PC's own address (Settings and the wizard).
pub fn pc_address_fields(ui: &mut Ui, c: &mut LabConfig, text: &mut SettingsText) {
    settings_grid(ui, "pc-count-and-first-address", |ui| {
        ui.label("Number of student PCs");
        ui.add(egui::DragValue::new(&mut c.pc_count).range(1..=99));
        ui.end_row();
        ui.label("");
        theme::hint(
            ui,
            &format!(
                "The PCs are called {p}01 to {p}{n:02}.",
                p = c.pc_prefix,
                n = c.pc_count
            ),
        );
        ui.end_row();
        ui.label("First PC address");
        let first = ui.add(theme::field(&mut text.first_pc_ip, theme::FIELD));
        if first.changed() {
            if let Some(offset) = first_pc_offset(&c.network_prefix, &text.first_pc_ip) {
                c.pc_ip_offset = offset;
            }
        }
        ui.end_row();
        ui.label("");
        theme::hint(
            ui,
            "The other PCs get the next addresses, one after another. Give a single PC another \
             address below.",
        );
        ui.end_row();
    });
    let changed = (1..=c.pc_count)
        .filter(|&n| c.pc_ip(n) != c.default_pc_ip(n))
        .count();
    let title = format!("Address of each PC ({changed} changed)");
    theme::disclosure(ui, "pc-address-table", &title, |ui| {
        pc_address_disclosure_body(ui, c, changed);
    });
}

fn pc_address_disclosure_body(ui: &mut Ui, c: &mut LabConfig, changed: usize) {
    theme::hint(
        ui,
        "A PC that has already joined keeps its old address until \"Join this PC\" runs \
         on it again.",
    );
    egui::Grid::new("pc-address-grid")
        .num_columns(3 * PCS_PER_ROW as usize)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for n in 1..=c.pc_count {
                let key = n.to_string();
                let default = c.default_pc_ip(n);
                let mut value = c
                    .pc_addresses
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| default.clone());
                ui.label(format!("{}{n:02}", c.pc_prefix));
                if ui.add(theme::field(&mut value, 130.0)).changed() {
                    c.pc_addresses.insert(key.clone(), value.clone());
                }
                if value.trim() != default && c.pc_addresses.contains_key(&key) {
                    if theme::icon_button(ui, theme::icon::REFRESH, &format!("Back to {default}")) {
                        c.pc_addresses.remove(&key);
                    }
                } else {
                    ui.label("");
                }
                if n % PCS_PER_ROW == 0 {
                    ui.end_row();
                }
            }
        });
    if changed > 0 && theme::button(ui, true, "Reset all (one after another)") {
        c.pc_addresses.clear();
    }
}

pub fn settings_problems(app: &LabApp) -> Vec<String> {
    let mut problems = Vec::new();
    check_network_and_names(&app.cfg, &mut problems);
    check_pc_ips_and_subnets(&app.cfg, &app.settings_text, &mut problems);
    problems.extend(section_problems(&app.cfg.sections));
    if app.cfg.school_name.chars().count() > MAX_SCHOOL_NAME {
        problems.push(format!(
            "The school name may have at most {MAX_SCHOOL_NAME} characters"
        ));
    }
    problems.extend(
        app.cfg
            .home_websites
            .iter()
            .filter_map(home_website_problem),
    );
    for (label, path) in [
        ("Student files folder", &app.cfg.student_files),
        ("Software share folder", &app.cfg.software_root),
        ("Student Work folder", &app.cfg.student_work_root),
        ("Logs folder", &app.cfg.log_root),
    ] {
        if !is_full_path(path) {
            problems.push(format!("{label} must be a full path like D:\\Folder"));
        }
    }
    problems
}

/// The classes students choose from in Lab Client: at least one, each short, no repeats.
fn section_problems(sections: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    if sections.is_empty() {
        problems.push("Students: add at least one class, for example 9 A".into());
    }
    for (i, s) in sections.iter().enumerate() {
        if !client_link::is_section(s) {
            problems.push(format!(
                "Class \"{s}\": letters, digits, spaces and hyphens, at most 12 characters"
            ));
        } else if sections[..i].iter().any(|o| o.eq_ignore_ascii_case(s)) {
            problems.push(format!("Class \"{s}\" is in the list twice"));
        }
    }
    problems
}

fn check_network_and_names(c: &LabConfig, problems: &mut Vec<String>) {
    for (label, ip) in [
        ("Server IP", &c.server_ip),
        ("Gateway", &c.gateway),
        ("AdGuard", &c.adguard_ip),
    ] {
        if !validate::is_ipv4(ip) {
            problems.push(format!("{label} address \"{ip}\" is not an IP address"));
        } else if !ip.starts_with(&c.network_prefix) {
            problems.push(format!(
                "{label} address {ip} is not in the network {}",
                c.network_prefix
            ));
        }
    }
    if !c.network_prefix.ends_with('.') || c.network_prefix.split('.').count() != 4 {
        problems.push("Network must look like 192.168.10. (three numbers and a dot)".into());
    }
    if !validate::is_simple_name(&c.server_name, 15) {
        problems.push("Server name: letters, digits and hyphens, at most 15 characters".into());
    }
    if !validate::is_simple_name(&c.net_bios, 15) {
        problems
            .push("Domain short name: letters, digits and hyphens, at most 15 characters".into());
    }
    if !validate::is_valid_domain(&c.domain.to_ascii_lowercase()) {
        problems.push("Domain name must look like lab.internal".into());
    }
    for (label, name) in [
        ("Admin account", &c.admin_user),
        ("Student account", &c.student_user),
    ] {
        if !validate::is_simple_name(name, 20) {
            problems.push(format!("{label}: letters, digits and hyphens only"));
        }
    }
    if c.adguard_ip == c.server_ip || c.adguard_ip == c.gateway {
        problems.push("AdGuard address must differ from the server and router addresses".into());
    }
}

fn check_pc_ips_and_subnets(c: &LabConfig, text: &SettingsText, problems: &mut Vec<String>) {
    if first_pc_offset(&c.network_prefix, &text.first_pc_ip).is_none() {
        problems.push(format!(
            "First PC address \"{}\" must be an address in the network {}, for example {}101",
            text.first_pc_ip.trim(),
            c.network_prefix,
            c.network_prefix
        ));
    }
    problems.extend(pc_address_problems(c));
    let pc_ips: Vec<String> = (1..=c.pc_count).map(|n| c.pc_ip(n)).collect();
    for (label, ip) in [
        ("Server IP", &c.server_ip),
        ("Gateway", &c.gateway),
        ("AdGuard", &c.adguard_ip),
    ] {
        if let Some(n) = pc_ips.iter().position(|pc| pc == ip) {
            problems.push(format!(
                "{label} address {ip} is also the address of {}{:02}: change the PC address start",
                c.pc_prefix,
                n + 1
            ));
        }
    }
    let forwarders = validate::split_list(&text.dns_forwarders);
    if forwarders.is_empty() || !forwarders.iter().all(|f| validate::is_ipv4(f)) {
        problems.push("Internet DNS: one or more IP addresses, comma-separated".into());
    }
    let subnets = validate::split_list(&text.filter_subnets);
    if subnets.is_empty()
        || !subnets.iter().all(|s| {
            s.split_once('/').is_some_and(|(ip, bits)| {
                validate::is_ipv4(ip) && bits.parse::<u8>().is_ok_and(|b| b <= 32)
            })
        })
    {
        problems.push("Filtered PC address ranges must look like 192.168.10.96/27".into());
    } else {
        let unfiltered: Vec<&String> = pc_ips
            .iter()
            .filter(|ip| !subnets.iter().any(|s| validate::in_subnet(ip, s)))
            .collect();
        if let (Some(first), Some(last)) = (unfiltered.first(), unfiltered.last()) {
            problems.push(format!(
                "Filtered PC address ranges miss {} PC address(es) ({first} to {last}): \
                 the web filter would not apply to those PCs",
                unfiltered.len()
            ));
        }
    }
}

/// Saves the settings if they are valid. Returns true when saved.
pub fn save_settings(app: &mut LabApp) -> bool {
    let problems = settings_problems(app);
    if !problems.is_empty() {
        app.note(
            LineKind::Error,
            format!("Settings not saved:\n  - {}", problems.join("\n  - ")),
        );
        return false;
    }
    app.cfg.dns_forwarders = validate::split_list(&app.settings_text.dns_forwarders);
    app.cfg.filter_subnets = validate::split_list(&app.settings_text.filter_subnets);
    app.cfg.class_folders = validate::split_list(&app.settings_text.class_folders);
    app.cfg.tidy_class_sizes();
    app.cfg.tidy_pc_addresses();
    match app.cfg.save() {
        Ok(paths) => {
            app.saved_cfg = Some(app.cfg.clone());
            for p in paths {
                app.note(
                    LineKind::Success,
                    format!("Settings saved to {}", p.display()),
                );
            }
            app.sync_local_scripts();
            true
        }
        Err(e) => {
            app.note(LineKind::Error, e);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_pc_address_sets_the_offset() {
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10.101"), Some(100));
        assert_eq!(first_pc_offset("192.168.10.", " 192.168.10.1 "), Some(0));
        assert_eq!(first_pc_offset("192.168.10.", "192.168.11.101"), None);
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10.255"), None);
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10."), None);
    }

    #[test]
    fn home_screen_websites_are_checked() {
        for site in &LabConfig::default().home_websites {
            assert_eq!(home_website_problem(site), None);
        }
        let site = |name: &str, url: &str| HomeWebsite {
            name: name.into(),
            url: url.into(),
        };
        assert!(home_website_problem(&site("", "https://example.org")).is_some());
        assert!(home_website_problem(&site("Example", "example.org")).is_some());
        let allowed = ["khanacademy.org".to_string()];
        assert!(is_allowed_site(
            &allowed,
            "https://www.khanacademy.org/math"
        ));
        assert!(!is_allowed_site(&allowed, "https://notkhanacademy.org"));
    }

    #[test]
    fn pc_addresses_are_checked() {
        let mut cfg = LabConfig::default();
        assert!(pc_address_problems(&cfg).is_empty());
        cfg.pc_addresses.insert("7".into(), "192.168.10.108".into());
        cfg.pc_addresses.insert("9".into(), "192.168.11.9".into());
        cfg.pc_addresses
            .insert("10".into(), "192.168.10.256".into());
        let problems = pc_address_problems(&cfg);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].contains("LAB-08 and LAB-07"));
        assert!(problems[1].starts_with("LAB-09"));
        assert!(problems[2].starts_with("LAB-10"));
        cfg.pc_addresses.clear();
        cfg.pc_ip_offset = 240;
        assert!(pc_address_problems(&cfg)
            .iter()
            .any(|p| p.starts_with("LAB-15")));
    }

    #[test]
    fn sections_are_checked() {
        let list = |text: &str| validate::split_list(text);
        assert!(section_problems(&list("6 A, 7 A, 10-B")).is_empty());
        assert_eq!(section_problems(&list("")).len(), 1);
        assert_eq!(section_problems(&list("9 A, 9 a")).len(), 1);
        assert_eq!(
            section_problems(&list("9/A, a very long class name")).len(),
            2
        );
    }

    #[test]
    fn full_paths_never_panic() {
        assert!(is_full_path("D:\\Software"));
        assert!(!is_full_path("D:Software"));
        assert!(!is_full_path("Software"));
        assert!(!is_full_path("D€\\Software"));
        assert!(!is_full_path("€:\\x"));
    }
}

//! The tabs of Lab Manager (the Wallpaper page is in wallpaper.rs).

use crate::config::{self, AllowedPrograms, AppEntry, LabConfig, RemoveEntry, WindowsAppEntry};
use crate::runner::{ps_quote, LineKind, TaskKind};
use crate::theme::{self, BarAction, Tone};
use crate::validate;
use crate::{installers, After, LabApp, PcStatus, PendingTask, SettingsText, Tab};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, Ui, Vec2};
use std::path::Path;

pub(crate) const LABEL_WIDTH: f32 = 230.0;

pub(crate) fn field_label(ui: &mut Ui, label: &str) {
    ui.allocate_ui_with_layout(
        Vec2::new(LABEL_WIDTH, 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(LABEL_WIDTH);
            ui.add(egui::Label::new(label).truncate());
        },
    );
}

fn password_field(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.add(theme::field(value, theme::FIELD_SHORT).password(true));
    });
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String, width: f32) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.add(theme::field(value, width));
    });
}

/// Checks a new password typed twice. Returns the problem, if any.
fn check_new_password(first: &str, second: &str) -> Option<String> {
    check_typed_twice(first, second, validate::password_problem)
}

/// The student password typed twice: only a minimum length, as the student group has its own
/// relaxed password policy.
fn check_student_password(first: &str, second: &str) -> Option<String> {
    check_typed_twice(first, second, validate::student_password_problem)
}

fn check_typed_twice(
    first: &str,
    second: &str,
    rule: fn(&str) -> Option<&'static str>,
) -> Option<String> {
    if first != second {
        return Some("the two passwords are not the same".into());
    }
    rule(first).map(|p| format!("the password needs {p}"))
}

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn names_arg(names: &[String]) -> String {
    if names.is_empty() {
        String::new()
    } else {
        format!(
            "-ComputerName {}",
            names
                .iter()
                .map(|n| ps_quote(n))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

pub(crate) fn plain_task(title: &str, body: String) -> PendingTask {
    PendingTask {
        kind: TaskKind::Generic,
        title: title.to_string(),
        body,
        env: Vec::new(),
        after: None,
        setup_step: None,
    }
}

/// "Restart 5 PCs": the confirm button of an action on PCs.
fn pcs_label(verb: &str, count: usize) -> String {
    match count {
        1 => format!("{verb} 1 PC"),
        n => format!("{verb} {n} PCs"),
    }
}

/// What a PC action from the PCs page does: (script action, verb, question, warning).
const PC_ACTIONS: [(&str, &str, &str, &str); 4] = [
    (
        "Restart",
        "Restart",
        "Restart the selected PCs now?",
        "The PCs restart at once, without a warning to the students. Open programs are closed \
         and anything not saved is lost.",
    ),
    (
        "PowerOff",
        "Power off",
        "Power off the selected PCs now?",
        "The PCs shut down at once, without a warning to the students. Open programs are closed \
         and anything not saved is lost. Power on switches them on again.",
    ),
    (
        "SignOut",
        "Sign out",
        "Sign the students out?",
        "Open programs are closed and anything not saved is lost. The student is signed in \
         again automatically with a fresh session.",
    ),
    (
        "Lock",
        "Lock",
        "Lock the selected PCs?",
        "The PCs show the sign-in screen; programs keep running. To open a PC again, type the \
         student password on it, or restart it.",
    ),
];

// =============================================================================== Setup
/// Number of setup steps (cards "1" to "11").
pub const STEP_COUNT: u8 = 11;

/// Short title of each setup step, used by the setup wizard.
pub fn step_title(number: u8) -> &'static str {
    match number {
        1 => "Server name and address",
        2 => "Create the domain",
        3 => "Internet look-ups (DNS)",
        4 => "Accounts",
        5 => "Folders and shares",
        6 => "MySQL server",
        7 => "Veyon classroom control",
        8 => "Group Policy",
        9 => "Join the student PCs",
        10 => "Add the PCs to Veyon",
        _ => "Lock down",
    }
}

/// Shows the card of one setup step. The Setup page and the setup wizard share these.
pub fn step(app: &mut LabApp, ui: &mut Ui, number: u8) {
    match number {
        1 => step_1(app, ui),
        2 => step_2(app, ui),
        3 => step_3(app, ui),
        4 => step_4(app, ui),
        5 => step_5(app, ui),
        6 => step_6(app, ui),
        7 => step_7(app, ui),
        8 => step_8(app, ui),
        9 => step_9(app, ui),
        10 => step_10(app, ui),
        _ => step_11(app, ui),
    }
}

/// A script task that counts as the given setup step when it succeeds.
fn step_task(app: &LabApp, number: u8, title: &str, script: &str, args: &str) -> PendingTask {
    let mut task = app.script_task(title, script, args);
    task.setup_step = Some(number);
    task
}

fn step_1(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let explanation = format!(
        "Sets this PC to {} with address {} (gateway {}) and time zone \"{}\".",
        app.cfg.server_name, app.cfg.server_ip, app.cfg.gateway, app.cfg.time_zone
    );
    theme::card(
        ui,
        Some("1"),
        "Server name, fixed IP address, time zone",
        &explanation,
        |ui| {
            ui.horizontal(|ui| {
                field_label(ui, "Network adapter name:");
                ui.add(
                    theme::field(&mut app.adapter, theme::FIELD_SHORT).hint_text("e.g. Ethernet"),
                );
                if theme::button(ui, !busy, "List network adapters") {
                    let task = app.script_task(
                        "List network adapters",
                        "Invoke-LabSetup.ps1",
                        "-Step ListAdapters",
                    );
                    app.start(task);
                }
            });
            ui.horizontal(|ui| {
                if theme::primary_button(ui, !busy && !app.adapter.trim().is_empty(), "Run step 1")
                {
                    let args = format!(
                        "-Step ServerBasics -AdapterName {}",
                        ps_quote(app.adapter.trim())
                    );
                    let task =
                        step_task(app, 1, "Step 1: server basics", "Invoke-LabSetup.ps1", &args);
                    app.start(task);
                }
                if theme::danger_button(ui, !busy, "Restart the server") {
                    let task = plain_task("Restart the server", "Restart-Computer -Force".into());
                    app.ask(
                        "Restart the server?",
                        "Restart the server",
                        "Save your work in other programs first. Start Lab Manager again after the restart.",
                        None,
                        task,
                    );
                }
            });
            theme::hint(
                ui,
                "After step 1, restart the server: the new name needs a restart.",
            );
        },
    );
}

fn step_2(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let explanation = format!(
        "Installs Active Directory and DNS and creates the domain {} ({}). \
         The server restarts by itself at the end.",
        app.cfg.domain, app.cfg.net_bios
    );
    theme::card(ui, Some("2"), "Create the domain", &explanation, |ui| {
        password_field(ui, "Safe Mode (DSRM) password:", &mut app.secrets.dsrm);
        password_field(ui, "Same password again:", &mut app.secrets.dsrm_again);
        theme::hint(
            ui,
            "Write this password down and keep it safe. It is needed only to repair Active Directory.",
        );
        if theme::primary_button(ui, !busy, "Run step 2") {
            match check_new_password(&app.secrets.dsrm, &app.secrets.dsrm_again) {
                Some(problem) => app.note(LineKind::Error, format!("Step 2: {problem}.")),
                None => {
                    let mut task = step_task(
                        app,
                        2,
                        "Step 2: create the domain",
                        "Invoke-LabSetup.ps1",
                        "-Step Domain",
                    );
                    task.env = env(&[("LAB_DSRM_PASSWORD", &app.secrets.dsrm)]);
                    app.secrets.dsrm.clear();
                    app.secrets.dsrm_again.clear();
                    app.ask(
                        "Create the domain now?",
                        "Create the domain",
                        "The server restarts automatically when this finishes. Afterwards sign in \
                         as the domain Administrator and start Lab Manager again.",
                        None,
                        task,
                    );
                }
            }
        }
    });
}

fn step_3(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let addresses = app.cfg.pc_ip_summary();
    let explanation = format!(
        "Internet look-ups go through {} (family-safe). The student PCs get the fixed addresses \
         {addresses} when they join (step 9): the lab has no DHCP server of its own.",
        app.cfg.dns_forwarders.join(", ")
    );
    let warning = format!(
        "The router keeps handing out addresses (DHCP) to other devices. In the router's \
         settings, check that its DHCP range does not include {} or {addresses}. \
         If it does, make the router's range smaller.",
        app.cfg.server_ip
    );
    theme::card(
        ui,
        Some("3"),
        "Internet look-ups (DNS)",
        &explanation,
        |ui| {
            theme::callout(ui, Tone::Warning, &warning);
            ui.add_space(theme::space::XS);
            if theme::primary_button(ui, !busy, "Run step 3") {
                let task = step_task(
                    app,
                    3,
                    "Step 3: internet look-ups (DNS)",
                    "Invoke-LabSetup.ps1",
                    "-Step Network",
                );
                app.start(task);
            }
        },
    );
}

fn step_4(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let explanation = format!(
        "Creates the folders for computers and users, the group \"{}\", your admin account {}\\{} \
         and the student account {}\\{}, which signs in automatically on the PCs.",
        app.cfg.student_group,
        app.cfg.net_bios,
        app.cfg.admin_user,
        app.cfg.net_bios,
        app.cfg.student_user
    );
    theme::card(ui, Some("4"), "Accounts", &explanation, |ui| {
        let admin_label = format!("Password for {}:", app.cfg.admin_user);
        let student_label = format!("Password for {}:", app.cfg.student_user);
        password_field(ui, &admin_label, &mut app.secrets.admin);
        password_field(ui, "Same password again:", &mut app.secrets.admin_again);
        password_field(ui, &student_label, &mut app.secrets.student);
        password_field(ui, "Same password again:", &mut app.secrets.student_again);
        theme::hint(
            ui,
            "PCs sign in as the student by themselves. If someone signs out, the student \
             password is typed at the sign-in screen, so a simple one such as \"password\" is \
             allowed (at least 4 characters; only the student group gets these relaxed rules).",
        );
        if theme::primary_button(ui, !busy, "Run step 4") {
            let problem = check_new_password(&app.secrets.admin, &app.secrets.admin_again)
                .map(|p| format!("{} password: {p}", app.cfg.admin_user))
                .or_else(|| {
                    check_student_password(&app.secrets.student, &app.secrets.student_again)
                        .map(|p| format!("{} password: {p}", app.cfg.student_user))
                });
            match problem {
                Some(p) => app.note(LineKind::Error, format!("Step 4: {p}.")),
                None => {
                    let mut task = step_task(
                        app,
                        4,
                        "Step 4: accounts",
                        "Invoke-LabSetup.ps1",
                        "-Step Accounts",
                    );
                    task.env = env(&[
                        ("LAB_ADMIN_PASSWORD", &app.secrets.admin),
                        ("LAB_STUDENT_PASSWORD", &app.secrets.student),
                    ]);
                    app.secrets.admin.clear();
                    app.secrets.admin_again.clear();
                    // The student password stays filled in for step 8 (automatic sign-in).
                    app.secrets.student_again.clear();
                    app.start(task);
                }
            }
        }
        theme::hint(
            ui,
            "From now on, sign in to the server as your admin account.",
        );
    });
}

fn step_5(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let explanation = format!(
        "Creates {}, {} and {}, shares them, and copies the scripts and lists into {}.",
        app.cfg.software_root, app.cfg.student_work_root, app.cfg.log_root, app.cfg.software_root
    );
    theme::card(
        ui,
        Some("5"),
        "Folders, shares and scripts",
        &explanation,
        |ui| {
            if theme::primary_button(ui, !busy, "Run step 5") {
                let mut task = step_task(
                    app,
                    5,
                    "Step 5: folders and shares",
                    "Invoke-LabSetup.ps1",
                    "-Step Shares",
                );
                task.after = Some(After::DeployToShare);
                app.start(task);
            }
            ui.add_space(theme::space::S);
            theme::hint(
                ui,
                &format!(
                    "Then choose the installers you downloaded. Lab Manager copies each one into {} \
                     with the name the Software page expects.",
                    app.cfg.software_root
                ),
            );
            installers::checklist(app, ui);
        },
    );
}

fn step_6(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        Some("6"),
        "MySQL server",
        "Students' MySQL Workbench connects to a MySQL server on this PC, with one database and login per seat.",
        |ui| {
            ui.horizontal(|ui| {
                field_label(ui, "MySQL Server installer (.msi):");
                ui.add(theme::field(&mut app.mysql_installer, theme::FIELD));
                if theme::button(ui, !busy, "Browse...") {
                    if let Some(path) = installers::pick_installer("MySQL Server installer") {
                        app.mysql_installer = path.to_string_lossy().into_owned();
                    }
                }
                if theme::button(ui, !busy, "Run the installer") {
                    match installer_task("MySQL Server installer", &app.mysql_installer) {
                        Ok(task) => app.start(task),
                        Err(e) => app.note(LineKind::Error, e),
                    }
                }
            });
            theme::hint(
                ui,
                "In the installer choose Development Computer, port 3306, tick \"Open Windows Firewall ports\", and set a root password.",
            );
            password_field(ui, "MySQL root password:", &mut app.secrets.mysql_root);
            if theme::primary_button(
                ui,
                !busy && !app.secrets.mysql_root.is_empty(),
                "Create the student databases",
            ) {
                let mut task = step_task(
                    app,
                    6,
                    "Step 6: MySQL databases and logins",
                    "New-LabMySqlUsers.ps1",
                    "-Mode Create -Apply",
                );
                task.env = env(&[("LAB_MYSQL_ROOT_PASSWORD", &app.secrets.mysql_root)]);
                app.start(task);
            }
            theme::hint(
                ui,
                &format!(
                    "Seat NN uses login labNN with password \"{}\" on {}. Each PC's MySQL \
                     Workbench shows that seat's connection; students type the password when \
                     they connect.",
                    config::MYSQL_SEAT_PASSWORD,
                    app.cfg.server_ip
                ),
            );
        },
    );
}

fn step_7(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        Some("7"),
        "Veyon classroom control",
        "See all screens, lock them, show your screen, switch PCs on and off.",
        |ui| {
            ui.horizontal(|ui| {
                field_label(ui, "Veyon installer (.exe):");
                ui.add(theme::field(&mut app.veyon_installer, theme::FIELD));
                if theme::button(ui, !busy, "Browse...") {
                    if let Some(path) = installers::pick_installer("Veyon installer") {
                        app.veyon_installer = path.to_string_lossy().into_owned();
                    }
                }
                if theme::button(ui, !busy, "Run the installer") {
                    match installer_task("Veyon installer", &app.veyon_installer) {
                        Ok(task) => app.start(task),
                        Err(e) => app.note(LineKind::Error, e),
                    }
                }
            });
            theme::hint(
                ui,
                "Install everything, including Veyon Master. Then in Veyon Configurator: General, \
                 Authentication method, Key file authentication, Apply.",
            );
            ui.horizontal(|ui| {
                if theme::primary_button(ui, !busy, "Create the Veyon keys and export them") {
                    let task =
                        step_task(app, 7, "Step 7: Veyon keys", "Invoke-LabSetup.ps1", "-Step Veyon");
                    app.start(task);
                }
                if theme::button(ui, !busy, "Open Veyon Configurator") {
                    let body = "Start-Process -FilePath (Join-Path $env:ProgramFiles 'Veyon\\veyon-configurator.exe')"
                        .to_string();
                    app.start(plain_task("Open Veyon Configurator", body));
                }
            });
        },
    );
}

fn step_8(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        Some("8"),
        "Group Policy: the lab rules",
        "Creates or updates all lab policies: automatic student sign-in, student restrictions, Edge \
         limited to the allowed sites (left open when the web filter is in block-list mode or \
         off), Documents kept in the student files folder, allowed programs \
         (audit mode at first), the startup script, remote management, the firewall and \
         Windows Security (virus protection, SmartScreen, core isolation), Windows Update (no restarts during lessons, updates shared between \
         the PCs) and the server seat (or, for a dedicated server, no student sign-in on it). All \
         existing policies are backed up first.",
        |ui| {
            let label = format!("Password of {} (from step 4):", app.cfg.student_user);
            password_field(ui, &label, &mut app.secrets.student);
            let mut block_usb = app.cfg.block_usb_storage;
            if ui
                .checkbox(&mut block_usb, "Block pen drives and other removable storage")
                .changed()
            {
                app.cfg.block_usb_storage = block_usb;
                if !save_settings(app) {
                    app.cfg.block_usb_storage = !block_usb;
                }
            }
            if theme::primary_button(ui, !busy && !app.secrets.student.is_empty(), "Run step 8") {
                let mut task = step_task(
                    app,
                    8,
                    "Step 8: Group Policy",
                    "Invoke-LabSetup.ps1",
                    "-Step GroupPolicy",
                );
                task.env = env(&[("LAB_STUDENT_PASSWORD", &app.secrets.student)]);
                app.secrets.student.clear();
                app.ask(
                    "Create or update the lab policies?",
                    "Write the policies",
                    "All existing Group Policy objects are backed up to GPO-Backups on the data drive \
                     first. Run this again whenever you change the student password.",
                    None,
                    task,
                );
            }
            ui.add_space(theme::space::S);
            theme::hint(
                ui,
                "Separate Administrator passwords (Windows LAPS): every PC gets its own random \
                 password, changed every 30 days and 24 hours after it was used. Read it on the \
                 PCs page. Run step 8 first.",
            );
            if theme::button(ui, !busy, "Turn on separate Administrator passwords") {
                let task = app.script_task(
                    "Separate Administrator passwords (LAPS)",
                    "Invoke-LabSetup.ps1",
                    "-Step Laps",
                );
                app.ask(
                    "Turn on separate Administrator passwords?",
                    "Turn on LAPS",
                    "This adds the LAPS fields to Active Directory once (this cannot be undone, but \
                     it changes nothing else) and sets the policy for the lab PCs. Each PC stores \
                     its new password at its next restart. Other local administrator accounts \
                     made when Windows was installed keep their old password.",
                    None,
                    task,
                );
            }
        },
    );
}

fn step_9(app: &mut LabApp, ui: &mut Ui) {
    let kit = app.cfg.join_kit_dir();
    let description = format!(
        "Each PC gets its lab name and a fixed address from the \"Join this PC\" kit in {}.",
        kit.display()
    );
    theme::card(
        ui,
        Some("9"),
        "Join each student PC to the domain",
        &description,
        |ui| {
            let user = format!("{}\\{}", app.cfg.net_bios, app.cfg.admin_user);
            for (number, line) in [
                format!(
                    "Copy the JoinPC folder to a USB stick, or on the PC open \\\\{}\\Software\\JoinPC \
                     and sign in as {user}.",
                    app.cfg.server_ip
                ),
                format!(
                    "On the PC, signed in as its local administrator, double-click \"{}\".",
                    config::JOIN_KIT_LAUNCHER
                ),
                format!(
                    "Type the PC's number (7 for {}07). Check the name and address it shows and \
                     type Y, then the {user} password. The PC gets its address, joins the domain \
                     and restarts.",
                    app.cfg.pc_prefix
                ),
            ]
            .iter()
            .enumerate()
            {
                ui.label(format!("{}. {line}", number + 1));
            }
            ui.add_space(theme::space::XS);
            if theme::button(ui, true, "Open the JoinPC folder") {
                open_join_kit(app);
            }
            ui.add_space(theme::space::S);
            join_command_box(app, ui);
            ui.add_space(theme::space::XS);
            theme::disclosure(
                ui,
                "step9-addresses",
                "Name and address of every PC",
                |ui| pc_address_grid(app, ui),
            );
            outside_ou_box(app, ui);
            theme::hint(
                ui,
                "Before joining, set a BIOS password, boot from the internal disk only, and enable \
                 Wake on LAN. The first start after joining installs all software (20 to 40 \
                 minutes): do not switch the PC off.",
            );
        },
    );
}

/// PCs that joined outside the Lab-Computers OU (found by "Check what is already set up") get
/// none of the lab policies, so no automatic student sign-in: offer to move them.
fn outside_ou_box(app: &mut LabApp, ui: &mut Ui) {
    let outside = app
        .wizard
        .checked
        .as_ref()
        .map(|c| c.outside_ou.clone())
        .unwrap_or_default();
    if outside.is_empty() {
        return;
    }
    ui.add_space(theme::space::S);
    theme::callout(
        ui,
        Tone::Warning,
        &format!(
            "{} joined the domain outside the Lab-Computers folder, so the lab policies (automatic \
             student sign-in, startup script, allowed programs) do not apply to them.",
            outside.join(", ")
        ),
    );
    ui.add_space(theme::space::XS);
    if theme::primary_button(ui, !app.runner.is_busy(), "Move them to Lab-Computers") {
        let task = app.script_task(
            "Move lab PCs to Lab-Computers",
            "Invoke-LabSetup.ps1",
            "-Step LabComputers",
        );
        let body = format!(
            "{} are moved into Lab-Computers in Active Directory. Restart them twice afterwards so \
             they pick up the lab policies. Then press \"Check what is already set up\" again.",
            outside.join(", ")
        );
        app.ask(
            "Move these PCs to Lab-Computers?",
            "Move the PCs",
            &body,
            None,
            task,
        );
    }
}

/// The command typed on a student PC to join through the join web server.
pub fn join_command(cfg: &LabConfig) -> String {
    format!("irm {}/join | iex", cfg.server_ip.trim())
}

/// Step 9, the one-command way: start/stop the join web server and copy the command.
fn join_command_box(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let command = join_command(&app.cfg);
    ui.label(RichText::new("Or with one command").strong());
    theme::hint(
        ui,
        "Start the join web server, then on each PC open PowerShell as its local administrator \
         and type the command below. It downloads the same Join this PC script and runs it.",
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new(&command).monospace());
        if theme::button(ui, true, "Copy") {
            ui.ctx().copy_text(command.clone());
            app.note(LineKind::Success, format!("Copied: {command}"));
        }
    });
    ui.horizontal(|ui| {
        if theme::button(ui, !busy, "Start the join web server (4 hours)") {
            let task = app.script_task(
                "Start the join web server",
                "Start-LabJoinServer.ps1",
                "-Hours 4",
            );
            app.start(task);
        }
        if theme::button(ui, !busy, "Stop the join web server") {
            let task = app.script_task(
                "Stop the join web server",
                "Start-LabJoinServer.ps1",
                "-Stop",
            );
            app.start(task);
        }
    });
    theme::hint(
        ui,
        "It uses plain web traffic on the lab network and stops by itself after 4 hours. Stop it \
         as soon as all PCs have joined: while it runs, another device on the network could \
         pretend to be the server.",
    );
}

/// Every lab PC with its fixed address, three PCs per row.
fn pc_address_grid(app: &LabApp, ui: &mut Ui) {
    let names = app.cfg.pc_names();
    egui::Grid::new("pc-addresses")
        .num_columns(6)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(app.cfg.pc_ip(number)).monospace());
                if (i + 1) % 3 == 0 {
                    ui.end_row();
                }
            }
        });
}

/// Opens the JoinPC folder on the share, copying the scripts and settings first if it is missing.
fn open_join_kit(app: &mut LabApp) {
    if !app
        .cfg
        .join_kit_dir()
        .join(config::JOIN_KIT_LAUNCHER)
        .is_file()
    {
        app.deploy_to_share();
    }
    let path = app.cfg.join_kit_dir().to_string_lossy().into_owned();
    open_in_explorer(app, &path);
}

fn step_10(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        Some("10"),
        "Add the PCs to Veyon",
        "When the PCs have joined, add them to Veyon Master so you can see and control their \
         screens. Switch the PCs on first: Veyon can then also switch them on later.",
        |ui| {
            if theme::primary_button(ui, !busy, "Add the PCs to Veyon") {
                let task = step_task(
                    app,
                    10,
                    "Step 10: add the PCs to Veyon",
                    "Invoke-LabSetup.ps1",
                    "-Step VeyonComputers",
                );
                app.start(task);
            }
            theme::hint(
                ui,
                "Check on the PCs page that every PC shows as on. You can run this again after \
                 adding or replacing a PC.",
            );
        },
    );
}

fn step_11(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        Some("11"),
        "Lock down",
        "When the PCs work as expected:",
        |ui| {
            ui.horizontal(|ui| {
                if theme::button(ui, true, "Allowed programs: test, then enforce") {
                    app.show_tab(Tab::Programs);
                }
                if theme::button(ui, true, "Websites: turn on the filter") {
                    app.show_tab(Tab::Websites);
                }
            });
        },
    );
}

pub(crate) fn office(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "Later: Microsoft Office, when the school licence arrives",
        "Writes the Office configuration with your volume licence key and downloads Office to the \
         share. The server needs internet access for this.",
        |ui| {
            ui.checkbox(
                &mut app.secrets.office_kms,
                "The school activates Office through a KMS server (no key needed)",
            );
            if !app.secrets.office_kms {
                text_field(
                    ui,
                    "Office LTSC 2024 MAK key:",
                    &mut app.secrets.office_key,
                    320.0,
                );
            }
            if theme::primary_button(ui, !busy, "Write configuration and download Office") {
                let key = app.secrets.office_key.trim().to_ascii_uppercase();
                if !app.secrets.office_kms && !is_product_key(&key) {
                    app.note(
                        LineKind::Error,
                        "The key must look like XXXXX-XXXXX-XXXXX-XXXXX-XXXXX.",
                    );
                } else {
                    let mut task = app.script_task(
                        "Office: configuration and download",
                        "Invoke-LabSetup.ps1",
                        "-Step Office",
                    );
                    if !app.secrets.office_kms {
                        task.env = env(&[("LAB_OFFICE_KEY", &key)]);
                    }
                    app.start(task);
                }
            }
            theme::hint(
                ui,
                "Then switch Office on in the Software page, turn the web filter off, restart the PCs, \
                 check Office is activated, and turn the filter on again.",
            );
        },
    );
}

/// How far the RapidTyping classroom install is, from the files on this server and what the
/// app ran. Each stage needs the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RapidTypingStage {
    /// Click the button: it makes the folder and the share.
    NoFolder,
    /// Install RapidTyping into the folder.
    NotInstalled,
    /// Installed (or updated) since the button last protected it: click the button again.
    NotProtected,
    /// The allowed-programs rules were written before RapidTyping was installed.
    RulesMissing,
    Ready,
}

/// The stage, looked up at most every 2 seconds (and after each task): the page is drawn
/// many times a second, and these are file checks on the server's disk.
pub(crate) fn rapid_typing_stage(app: &mut LabApp) -> RapidTypingStage {
    if let Some((when, stage)) = app.rapid_typing_cache {
        if when.elapsed() < std::time::Duration::from_secs(2) {
            return stage;
        }
    }
    let stage = read_rapid_typing_stage(app);
    app.rapid_typing_cache = Some((std::time::Instant::now(), stage));
    stage
}

fn read_rapid_typing_stage(app: &LabApp) -> RapidTypingStage {
    let exe = app.cfg.rapid_typing_exe();
    if !Path::new(&app.cfg.rapid_typing_dir()).is_dir() {
        RapidTypingStage::NoFolder
    } else if !exe.is_file() {
        RapidTypingStage::NotInstalled
    } else if app.progress.rapid_typing_protected != crate::file_stamp(&exe) {
        RapidTypingStage::NotProtected
    } else if !app.progress.app_locker_has_rapid_typing {
        RapidTypingStage::RulesMissing
    } else {
        RapidTypingStage::Ready
    }
}

/// The task that writes the allowed-programs rules again in the mode they were last written in.
/// Runs an allowed-programs task; enforcing (really blocking) is confirmed first.
fn start_app_locker(app: &mut LabApp, task: PendingTask) {
    if task.after == Some(After::AppLocker("Enforce")) {
        app.ask(
            "Write the rules in enforce mode?",
            "Block other programs",
            "Students can then start only the allowed programs. PCs apply the rules at their next \
             restart.",
            None,
            task,
        );
    } else {
        app.start(task);
    }
}

fn app_locker_again_task(app: &LabApp) -> PendingTask {
    let mode: &'static str = if app.progress.app_locker_mode == "Enforce" {
        "Enforce"
    } else {
        "Audit"
    };
    let mut task = app.script_task(
        &format!("Allowed programs: apply again ({})", mode.to_lowercase()),
        "New-LabAppLockerPolicy.ps1",
        &format!("-Mode {mode}"),
    );
    task.after = Some(After::AppLocker(mode));
    task
}

pub(crate) fn rapid_typing(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let folder = app.cfg.rapid_typing_dir();
    let share = format!(r"\\{}\RapidTyping", app.cfg.server_name);
    theme::card(
        ui,
        None,
        "Optional: RapidTyping for the whole class",
        &format!(
            "One copy of RapidTyping on this server, in {folder} (shared as {share}). Students \
             start it from a desktop shortcut and their results stay on the server, so the \
             teacher sees every student's progress in RapidTyping's administrator account."
        ),
        |ui| {
            theme::hint(
                ui,
                &format!(
                    "1. Click the button below: it makes the folder and the share.\n\
                     2. Install RapidTyping on this server into {folder} and tick \"Multi-user \
                     installation\".\n\
                     3. Open RapidTyping once, signed in as {}. The first account it creates is \
                     the teacher's administrator account: give it a password before any student \
                     opens RapidTyping.\n\
                     4. Click the button again: students get access and the program files are \
                     protected.\n\
                     5. On the Programs page, apply the rules again (audit or enforce) so students \
                     may start it. The PCs get the shortcut at their next restart.",
                    app.cfg.admin_user
                ),
            );
            ui.add_space(theme::space::XS);
            let stage = rapid_typing_stage(app);
            theme::status_line(
                ui,
                stage != RapidTypingStage::NoFolder,
                &format!("Folder {folder} and share made"),
            );
            theme::status_line(
                ui,
                !matches!(
                    stage,
                    RapidTypingStage::NoFolder | RapidTypingStage::NotInstalled
                ),
                "RapidTyping installed there",
            );
            theme::status_line(
                ui,
                matches!(
                    stage,
                    RapidTypingStage::RulesMissing | RapidTypingStage::Ready
                ),
                "Students have access, program files protected",
            );
            theme::status_line(
                ui,
                stage == RapidTypingStage::Ready,
                "Allowed programs applied again, so students may start it",
            );
            ui.add_space(theme::space::XS);
            let next = match stage {
                RapidTypingStage::NoFolder => Some("Next: click \"Set up the RapidTyping folder\"."),
                RapidTypingStage::NotInstalled => Some(
                    "Next: install RapidTyping into the folder (steps 2 and 3), then click the \
                     button again.",
                ),
                RapidTypingStage::NotProtected => Some(
                    "Next: click \"Set up the RapidTyping folder\" again. RapidTyping is installed \
                     (or was updated) since the program files were last protected.",
                ),
                RapidTypingStage::RulesMissing => Some(
                    "Next: apply the allowed programs again (button below), or students cannot \
                     start RapidTyping.",
                ),
                RapidTypingStage::Ready => None,
            };
            if let Some(next) = next {
                theme::callout(ui, Tone::Warning, next);
                ui.add_space(theme::space::XS);
            }
            ui.horizontal_wrapped(|ui| {
                let first = matches!(
                    stage,
                    RapidTypingStage::NoFolder
                        | RapidTypingStage::NotInstalled
                        | RapidTypingStage::NotProtected
                );
                let label = "Set up the RapidTyping folder";
                let clicked = if first {
                    theme::primary_button(ui, !busy, label)
                } else {
                    theme::button(ui, !busy, label)
                };
                if clicked {
                    let mut task = app.script_task(
                        "RapidTyping: folder and share",
                        "Invoke-LabSetup.ps1",
                        "-Step RapidTyping",
                    );
                    task.after = Some(After::RapidTyping);
                    app.start(task);
                }
                if stage == RapidTypingStage::RulesMissing {
                    let task = app_locker_again_task(app);
                    if theme::primary_button(ui, !busy, &task.title) {
                        start_app_locker(app, task);
                    }
                }
            });
            theme::hint(
                ui,
                "After updating RapidTyping, click the button again so the new program files are \
                 protected too. This card notices an update by itself.",
            );
        },
    );
}

fn is_product_key(key: &str) -> bool {
    let parts: Vec<&str> = key.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .all(|p| p.len() == 5 && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn installer_task(title: &str, path: &str) -> Result<PendingTask, String> {
    let path = path.trim();
    let lower = path.to_ascii_lowercase();
    if !Path::new(path).is_file() {
        return Err(format!("{title}: file not found: {path}"));
    }
    let body = if lower.ends_with(".msi") {
        format!(
            "$p = Start-Process -FilePath msiexec.exe -ArgumentList ('/i \"' + {} + '\"') -Wait -PassThru\n\
             Write-Output ('Installer finished, exit code ' + $p.ExitCode)",
            ps_quote(path)
        )
    } else if lower.ends_with(".exe") {
        format!(
            "$p = Start-Process -FilePath {} -Wait -PassThru\n\
             Write-Output ('Installer finished, exit code ' + $p.ExitCode)",
            ps_quote(path)
        )
    } else {
        return Err(format!("{title}: choose an .msi or .exe file."));
    };
    Ok(plain_task(title, body))
}

// ================================================================================= PCs
/// True when a startup log line reports a failure: an ERROR or FATAL line, or the closing
/// "--- Finished with 2 error(s) ---" line with more than zero errors.
fn log_has_error(line: &str) -> bool {
    if line.contains("ERROR") || line.contains("FATAL") {
        return true;
    }
    line.split_once("Finished with ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|count| count.parse::<u32>().ok())
        .is_some_and(|count| count > 0)
}

/// True when the PC's last start reported an error.
fn pc_has_error(pc: &PcStatus) -> bool {
    log_has_error(&pc.last_log) || pc.problems.iter().any(|l| log_has_error(l))
}

pub fn pcs(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let names = app.cfg.pc_names();
    // A smaller PC count in Settings must not leave PCs selected that no longer exist.
    app.pc_selected.retain(|n| names.contains(n));

    theme::page_header(
        ui,
        "Lab PCs",
        "The seating plan of the lab. Click PCs to select them; click one PC to see its details.",
    );
    auto_refresh_pcs(app, ui);
    pcs_summary(app, ui, &names);
    ui.add_space(theme::space::M);
    pcs_toolbar(app, ui, busy, &names);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
        for name in &names {
            let status = app.pcs.iter().find(|p| &p.name == name);
            let selected = app.pc_selected.contains(name);
            if pc_tile(ui, name, status, selected).clicked() {
                if selected {
                    app.pc_selected.remove(name);
                } else {
                    app.pc_selected.insert(name.clone());
                }
            }
        }
    });
    ui.add_space(theme::space::M);
    pcs_problems(app, ui);
}

/// Reads which PCs are on, their addresses and their last startup problems. Only reads.
fn status_task(app: &LabApp) -> PendingTask {
    let mut task = app.script_task("PC status", "Get-LabStatus.ps1", "");
    task.kind = TaskKind::Status;
    task
}

/// While the PCs page is open, the status is read again every minute in the background.
fn auto_refresh_pcs(app: &mut LabApp, ui: &Ui) {
    // Not before the settings exist, and not while the user is in the setup wizard.
    if app.saved_cfg.is_none() || app.pcs_auto_paused || app.runner.query_busy() {
        return;
    }
    let due = app
        .pcs_refreshed
        .is_none_or(|when| when.elapsed() >= crate::PCS_REFRESH);
    if due {
        let task = status_task(app);
        app.start_quiet(task);
    } else if let Some(when) = app.pcs_refreshed {
        ui.ctx()
            .request_repaint_after(crate::PCS_REFRESH.saturating_sub(when.elapsed()));
    }
}

/// Empties the student files folder on the selected PCs (typing DELETE confirms).
fn delete_files(app: &mut LabApp, selected: &[String], all: bool) {
    // All PCs: no names, which the script reads as every lab PC (also ones added later).
    let names: &[String] = if all { &[] } else { selected };
    let args = format!("{} -Confirm:$false", names_arg(names));
    let task = app.script_task("Delete student files", "Clear-LabStudentFiles.ps1", &args);
    let who = if all {
        "ALL lab PCs".to_string()
    } else {
        selected.join(", ")
    };
    let action = if all {
        format!("Delete files on all {} PCs", selected.len())
    } else {
        format!("Delete files on {} PC(s)", selected.len())
    };
    app.ask(
        "Permanently delete student files?",
        &action,
        &format!(
            "Everything in {} on {who} is deleted and cannot be recovered. Ask students to copy \
             what they need to Student Work first.",
            app.cfg.student_files
        ),
        Some("DELETE"),
        task,
    );
}

/// The toolbar: actions on the left, the selected PC's details on the right. The details column
/// is always there with the same rows, so selecting a PC never moves the tiles below.
fn pcs_toolbar(app: &mut LabApp, ui: &mut Ui, busy: bool, names: &[String]) {
    theme::panel(ui, |ui| {
        let gap = theme::space::L;
        let details = (ui.available_width() * 0.38).clamp(260.0, 420.0);
        let actions = (ui.available_width() - details - gap).max(200.0);
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            let left = ui.allocate_ui_with_layout(Vec2::new(actions, 0.0), layout, |ui| {
                ui.set_width(actions);
                pcs_toolbar_actions(app, ui, busy, names);
            });
            ui.add_space(gap);
            let right = ui.allocate_ui_with_layout(Vec2::new(details, 0.0), layout, |ui| {
                ui.set_width(details);
                pc_details(app, ui);
            });
            // A divider as tall as the taller column. Not ui.separator(): in a horizontal
            // layout it takes all the height left and the card grows to the window's bottom.
            let x = left.response.rect.right() + gap / 2.0;
            let top = left.response.rect.top();
            let bottom = left
                .response
                .rect
                .bottom()
                .max(right.response.rect.bottom());
            ui.painter()
                .vline(x, top..=bottom, Stroke::new(1.0, theme::LINE));
        });
    });
}

fn pcs_toolbar_actions(app: &mut LabApp, ui: &mut Ui, busy: bool, names: &[String]) {
    ui.horizontal_wrapped(|ui| {
        if theme::primary_button(
            ui,
            !app.runner.query_busy(),
            &format!("{}  Refresh status", theme::icon::REFRESH),
        ) {
            app.start(status_task(app));
        }
        if theme::button(ui, true, "Select all") {
            app.pc_selected = app.cfg.pc_names().into_iter().collect();
        }
        if theme::button(ui, !app.pc_selected.is_empty(), "Select none") {
            app.pc_selected.clear();
        }
    });
    ui.add_space(theme::space::XS);
    pc_actions(app, ui, busy, names);
    ui.add_space(theme::space::XS);
    theme::hint(
        ui,
        "Power on works for PCs that were switched on at least once since Refresh status \
             recorded their network card, with Wake-on-LAN on in their BIOS and a network cable.",
    );
}

/// The actions on the selected PCs, after "With N selected:".
fn pc_actions(app: &mut LabApp, ui: &mut Ui, busy: bool, names: &[String]) {
    ui.horizontal_wrapped(|ui| {
        let selected: Vec<String> = app.pc_selected.iter().cloned().collect();
        let lead = match selected.len() {
            0 => "Select PCs for these:".to_string(),
            n => format!("With {n} selected:"),
        };
        ui.label(
            RichText::new(lead)
                .font(theme::semibold(theme::text::SMALL))
                .color(theme::MUTED),
        );
        let label = "Power on";
        if theme::button(ui, !busy && !selected.is_empty(), label) {
            let task = app.script_task("Power on PCs", "Start-LabPCs.ps1", &names_arg(&selected));
            app.start(task);
        }
        let label = "List local accounts";
        if theme::button(ui, !busy && !selected.is_empty(), label) {
            let args = format!("-Mode List {}", names_arg(&selected));
            let task = app.script_task(
                "Local accounts",
                "Invoke-LabLocalAccounts.ps1",
                args.trim_end(),
            );
            app.start(task);
        }
        for (action, verb, question, warning) in PC_ACTIONS {
            let label = verb;
            if theme::danger_button(ui, !busy && !selected.is_empty(), label) {
                let args = format!("-Action {action} {}", names_arg(&selected));
                let title = format!("{verb} PCs");
                let task = app.script_task(&title, "Invoke-LabPcAction.ps1", args.trim_end());
                app.ask(
                    question,
                    &pcs_label(verb, selected.len()),
                    warning,
                    None,
                    task,
                );
            }
        }
        let all = selected.len() == names.len();
        let files_label = "Delete student files";
        if theme::danger_button(ui, !busy && !selected.is_empty(), files_label) {
            delete_files(app, &selected, all);
        }
        let label = "Remove local accounts";
        if theme::danger_button(ui, !busy && !selected.is_empty(), label) {
            let args = format!("-Mode Remove {}", names_arg(&selected));
            let task = app.script_task(
                "Remove local accounts",
                "Invoke-LabLocalAccounts.ps1",
                args.trim_end(),
            );
            app.ask(
                "Remove the extra local accounts?",
                &pcs_label("Remove accounts on", selected.len()),
                "Every local account except the built-in Administrator, Guest and the Windows \
                 system accounts is deleted, for example one made when Windows was installed. \
                 Their folders in C:\\Users stay. A PC without a LAPS Administrator password yet \
                 is skipped. Press List local accounts first to see what goes.",
                Some("DELETE"),
                task,
            );
        }
    });
}

fn pcs_summary(app: &LabApp, ui: &mut Ui, names: &[String]) {
    ui.horizontal(|ui| {
        if app.pcs.is_empty() {
            let text = if app.runner.query_kind_is(TaskKind::Status) {
                "Reading which PCs are switched on…"
            } else {
                "Press Refresh status to see which PCs are switched on."
            };
            theme::empty_state(ui, theme::icon::PCS, text);
            return;
        }
        let known: Vec<&PcStatus> = names
            .iter()
            .filter_map(|n| app.pcs.iter().find(|p| &p.name == n))
            .collect();
        let on = known.iter().filter(|p| p.online).count();
        let errors = known.iter().filter(|p| pc_has_error(p)).count();
        theme::pill(ui, &format!("{on} on"), theme::GREEN, theme::GREEN_SOFT);
        theme::pill(
            ui,
            &format!("{} off", known.len() - on),
            theme::MUTED,
            theme::LINE,
        );
        if errors > 0 {
            let text = format!("{errors} with a startup error",);
            theme::pill(ui, &text, theme::RED, theme::RED_SOFT);
        }
        if !app.pc_selected.is_empty() {
            let text = format!("{} selected", app.pc_selected.len());
            theme::pill(ui, &text, theme::ACCENT, theme::ACCENT_SOFT);
        }
    });
}

/// Everything known about the one selected PC, with its startup log one click away. The rows
/// are the same whether or not one PC is selected, and each is one line (the full text shows on
/// hover), so this column always has the same height.
fn pc_details(app: &mut LabApp, ui: &mut Ui) {
    let name = match app.pc_selected.len() {
        1 => app.pc_selected.first().cloned(),
        _ => None,
    };
    let status = name
        .as_ref()
        .and_then(|n| app.pcs.iter().find(|p| &p.name == n).cloned());
    let title = name.clone().unwrap_or_else(|| "PC details".to_string());
    ui.label(
        RichText::new(title)
            .font(theme::semibold(theme::text::SECTION))
            .color(theme::INK),
    );
    let empty = match (&name, app.pc_selected.len()) {
        (Some(_), _) => "Not checked yet: press Refresh status.".to_string(),
        (None, 0) => "Click one PC to see its details here.".to_string(),
        (None, n) => format!("{n} selected. Pick one to see its details."),
    };
    let dash = "-".to_string();
    let rows: [(&str, String, egui::Color32); 5] = match &status {
        None => [
            ("Status", empty, theme::MUTED),
            ("Address", dash.clone(), theme::MUTED),
            ("Last startup", dash.clone(), theme::MUTED),
            ("Updates", dash.clone(), theme::MUTED),
            ("Problems", dash, theme::MUTED),
        ],
        Some(pc) => {
            let or_dash = |t: &str| {
                if t.is_empty() {
                    "-".to_string()
                } else {
                    t.to_string()
                }
            };
            let problems = match pc.problems.len() {
                0 => ("None".to_string(), theme::MUTED),
                1 => (pc.problems[0].clone(), theme::RED),
                n => (
                    format!("{} (and {} more)", pc.problems[0], n - 1),
                    theme::RED,
                ),
            };
            [
                (
                    "Status",
                    if pc.online {
                        "On"
                    } else {
                        "Off or not reachable"
                    }
                    .to_string(),
                    theme::INK,
                ),
                ("Address", or_dash(&pc.ip), theme::INK),
                ("Last startup", or_dash(&pc.last_log), theme::INK),
                ("Updates", or_dash(&pc.update_log), theme::INK),
                ("Problems", problems.0, problems.1),
            ]
        }
    };
    for (label, value, color) in rows {
        ui.horizontal(|ui| {
            let size = Vec2::new(90.0, ui.spacing().interact_size.y);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_size(size);
                ui.label(
                    RichText::new(label)
                        .color(theme::MUTED)
                        .size(theme::text::SMALL),
                );
            });
            ui.add(egui::Label::new(RichText::new(value).color(color)).truncate());
        });
    }
    ui.add_space(theme::space::XS);
    let one = name.is_some();
    let mut open_log = false;
    let mut show_password = false;
    ui.horizontal_wrapped(|ui| {
        open_log = theme::button(ui, one, "Open the startup log");
        show_password = theme::button(
            ui,
            one && !app.runner.is_busy(),
            "Show the Administrator password",
        );
    });
    let Some(name) = name else { return };
    if show_password {
        let args = names_arg(std::slice::from_ref(&name));
        let task = app.script_task("Administrator password", "Get-LabAdminPassword.ps1", &args);
        app.start(task);
    }
    if open_log {
        let path = Path::new(&app.cfg.log_root).join(format!("{name}.log"));
        let text = match config::read_text(&path) {
            Ok(t) => {
                let lines: Vec<&str> = t.lines().collect();
                lines[lines.len().saturating_sub(400)..].join("\n")
            }
            Err(e) => e,
        };
        app.log_view = Some((format!("Startup log of {name}"), text));
    }
}

/// One seat of the seating plan: name, on/off, fixed address. Click to select.
fn pc_tile(ui: &mut Ui, name: &str, status: Option<&PcStatus>, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(122.0, 84.0), Sense::click());
    let error = status.is_some_and(pc_has_error);
    let (state, dot) = match status {
        Some(_) if error => ("Startup error", theme::RED),
        Some(pc) if pc.online => ("On", theme::GREEN),
        Some(_) => ("Off", theme::SIDE_MUTED),
        None => ("Not checked", theme::LINE_STRONG),
    };
    let stroke = if selected {
        Stroke::new(2.0, theme::ACCENT)
    } else if response.hovered() {
        Stroke::new(1.0, theme::LINE_STRONG)
    } else {
        Stroke::new(1.0, theme::LINE)
    };
    let painter = ui.painter();
    let fill = if selected {
        theme::ACCENT_SOFT
    } else {
        theme::CARD
    };
    painter.rect(
        rect,
        CornerRadius::same(theme::radius::CARD),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let left = rect.left() + 14.0;
    painter.text(
        egui::pos2(left, rect.top() + 20.0),
        egui::Align2::LEFT_CENTER,
        theme::icon::PCS,
        egui::FontId::proportional(18.0),
        if selected {
            theme::ACCENT
        } else {
            theme::SIDE_MUTED
        },
    );
    painter.circle_filled(egui::pos2(rect.right() - 18.0, rect.top() + 20.0), 5.0, dot);
    painter.text(
        egui::pos2(left, rect.top() + 46.0),
        egui::Align2::LEFT_CENTER,
        name,
        theme::semibold(theme::text::BODY),
        theme::INK,
    );
    // The fixed address of a PC that is on, otherwise its state.
    let ip = status
        .map(|p| p.ip.as_str())
        .filter(|ip| !ip.is_empty() && !error);
    let (second, font) = match ip {
        Some(ip) => (ip, egui::FontId::monospace(theme::text::SMALL)),
        None => (state, egui::FontId::proportional(theme::text::SMALL)),
    };
    // A long address (e.g. 192.168.10.104) is set in a smaller size so it never runs past the
    // tile's right edge; how wide it is depends on the monospace font Windows provides.
    let color = if error { theme::RED } else { theme::MUTED };
    let room = rect.right() - 10.0 - left;
    let mut galley = painter.layout_no_wrap(second.to_owned(), font.clone(), color);
    if galley.size().x > room {
        let size = (font.size * room / galley.size().x).max(8.0);
        galley = painter.layout_no_wrap(
            second.to_owned(),
            egui::FontId::new(size, font.family),
            color,
        );
    }
    let top = rect.top() + 66.0 - galley.size().y / 2.0;
    painter.galley(egui::pos2(left, top), galley, color);
    let description = format!(
        "{name}, {state}{}",
        if error { ", startup error" } else { "" }
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, &description)
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut tip = Vec::new();
    if let Some(pc) = status {
        if !pc.last_log.is_empty() {
            tip.push(format!("Last startup log line:\n{}", pc.last_log));
        }
        if !pc.problems.is_empty() {
            tip.push(format!(
                "Problems at the last start:\n{}",
                pc.problems.join("\n")
            ));
        }
        if !pc.update_log.is_empty() {
            tip.push(format!("Windows updates:\n{}", pc.update_log));
        }
    }
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip.join("\n\n"))
    }
}

fn pcs_problems(app: &LabApp, ui: &mut Ui) {
    let problems: Vec<&PcStatus> = app.pcs.iter().filter(|p| pc_has_error(p)).collect();
    if !problems.is_empty() {
        theme::card(
            ui,
            None,
            "Startup problems",
            "These PCs reported errors at their last start. Select a PC and open its startup log for details.",
            |ui| {
                egui::Grid::new("pc-problems")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for pc in &problems {
                            ui.label(RichText::new(&pc.name).font(theme::semibold(theme::text::BODY)));
                            ui.vertical(|ui| {
                                let lines: Vec<&String> = if pc.problems.is_empty() {
                                    vec![&pc.last_log]
                                } else {
                                    pc.problems.iter().collect()
                                };
                                for line in lines {
                                    let color = if log_has_error(line) {
                                        theme::RED
                                    } else {
                                        theme::AMBER
                                    };
                                    ui.label(RichText::new(line.as_str()).color(color));
                                }
                            });
                            ui.end_row();
                        }
                    });
            },
        );
    }
    if !app.pcs.is_empty() {
        let updates = app.pcs.iter().any(|p| !p.update_log.is_empty());
        theme::disclosure(ui, "pc-log-lines", "Last log lines of every PC", |ui| {
            egui::Grid::new("pc-log-lines")
                .striped(true)
                .num_columns(if updates { 4 } else { 3 })
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    for header in ["PC", "Address", "Startup"] {
                        ui.label(RichText::new(header).strong());
                    }
                    if updates {
                        ui.label(RichText::new("Windows updates").strong());
                    }
                    ui.end_row();
                    for pc in &app.pcs {
                        ui.label(&pc.name);
                        ui.label(RichText::new(&pc.ip).color(theme::MUTED));
                        ui.label(&pc.last_log);
                        if updates {
                            ui.label(&pc.update_log);
                        }
                        ui.end_row();
                    }
                });
        });
    }
}

// ============================================================================ Software
/// Shows why the lists could not be read, with a way to try again.
pub(crate) fn lists_problem(app: &mut LabApp, ui: &mut Ui) {
    let dir = app.cfg.config_dir();
    if !dir.is_dir() {
        theme::callout(
            ui,
            Tone::Info,
            &format!(
                "The lists are kept in {}, which setup step 5 (Folders, shares and scripts) creates. Run that step first.",
                dir.display()
            ),
        );
        ui.add_space(theme::space::XS);
        if theme::button(ui, true, "Open the setup wizard") {
            app.open_wizard();
        }
        return;
    }
    if let Some(err) = app.lists_error.clone() {
        theme::callout(ui, Tone::Error, &err);
        ui.add_space(theme::space::XS);
        if theme::button(ui, true, "Read the lists again") {
            app.reload_lists();
        }
        ui.add_space(theme::space::S);
    }
}

pub fn software(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Software on the lab PCs",
        "Each PC checks these lists at every start and installs, updates or removes programs from \
         the Software share.",
    );
    lists_problem(app, ui);
    let Some(list) = app.software.as_ref() else {
        return;
    };
    let labels = [
        format!("Programs to install ({})", list.apps.len()),
        format!("Programs to remove ({})", list.remove.len()),
        format!("Windows apps to remove ({})", list.windows_apps.len()),
    ];
    new_builtins_note(
        ui,
        app.new_builtins.0,
        "programs and Windows apps to remove",
    );
    let changes = software_changes(app);
    match theme::save_bar(ui, "Save the software list", changes > 0, changes) {
        Some(BarAction::Save) => save_software(app),
        Some(BarAction::Undo) => {
            app.software = app.software_saved.clone();
            app.new_builtins.0 = 0;
        }
        None => {}
    }
    theme::tabs(ui, &labels, &mut app.software_tab);
    theme::two_columns(ui, |ui, column| match (app.software_tab, column) {
        (0, 0) => install_list(app, ui),
        (0, _) => {
            install_details(app, ui);
            let selected = app.software_selected;
            installers::share_box(app, ui, selected);
        }
        (1, 0) => remove_list(app, ui),
        (1, _) => remove_details(app, ui),
        (_, 0) => windows_apps_list(app, ui),
        _ => windows_app_details(app, ui),
    });
    ui.horizontal_wrapped(|ui| {
        theme::hint(
            ui,
            "Each PC installs, updates and removes programs at its next restart.",
        );
        if theme::button(ui, true, "Restart PCs on the PCs page") {
            app.switch_tab(Tab::Pcs);
        }
    });
    ui.add_space(theme::space::M);
    office(app, ui);
    rapid_typing(app, ui);
}

/// Says that built-in entries were added to a list saved by an older Lab Manager.
fn new_builtins_note(ui: &mut Ui, count: usize, what: &str) {
    if count == 0 {
        return;
    }
    theme::callout(
        ui,
        Tone::Info,
        &format!(
            "This version of Lab Manager suggests {count} more {what}. They are in the lists \
             below but not saved yet: check the ticks, then save to keep them, or undo."
        ),
    );
    ui.add_space(theme::space::S);
}

/// Changes between the saved software list and the one on the page.
fn software_changes(app: &LabApp) -> usize {
    match (&app.software_saved, &app.software) {
        (Some(saved), Some(now)) => {
            theme::change_count(&saved.apps, &now.apps)
                + theme::change_count(&saved.remove, &now.remove)
                + theme::change_count(&saved.windows_apps, &now.windows_apps)
        }
        (None, Some(_)) => 1,
        _ => 0,
    }
}

fn install_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Installed on every PC, in this order",
        "Untick a program to pause it: the PCs then leave it as it is. Click a row to edit it.",
        |ui| {
            for (i, entry) in list.apps.iter_mut().enumerate() {
                let version = match entry.version.trim() {
                    "" | "0" => "any version".to_string(),
                    v => format!("{v} or newer"),
                };
                let row = theme::TickRow {
                    name: &entry.name,
                    note: &version,
                    selectable: true,
                    selected: app.software_selected == i,
                    ..Default::default()
                }
                .show(ui, &mut entry.enabled);
                if row.clicked || row.toggled {
                    app.software_selected = i;
                }
            }
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, true, &format!("{} Add program", theme::icon::ADD)) {
                    list.apps.push(AppEntry {
                        name: installers::NEW_PROGRAM.into(),
                        enabled: false,
                        version: "0".into(),
                        ..Default::default()
                    });
                    app.software_selected = list.apps.len() - 1;
                }
                let i = app.software_selected;
                let has = i < list.apps.len();
                if theme::button(ui, has && i > 0, "Move up") {
                    list.apps.swap(i, i - 1);
                    app.software_selected -= 1;
                }
                if theme::button(ui, has && i + 1 < list.apps.len(), "Move down") {
                    list.apps.swap(i, i + 1);
                    app.software_selected += 1;
                }
                if theme::button(ui, has, "Delete (PCs uninstall it)") {
                    let removed = list.apps.remove(i);
                    // Only a usable name pattern can be uninstalled; a new, never-saved entry has none.
                    let pattern = removed.match_pattern.trim();
                    if !pattern.is_empty()
                        && pattern != "*"
                        && !list
                            .remove
                            .iter()
                            .any(|r| r.match_pattern == removed.match_pattern)
                    {
                        list.remove.push(RemoveEntry {
                            name: removed.name,
                            enabled: true,
                            match_pattern: removed.match_pattern,
                            ..Default::default()
                        });
                    }
                    app.software_selected = i.saturating_sub(1);
                }
            });
            theme::hint(
                ui,
                "Deleting a program here also adds it to Programs to remove, so the PCs uninstall it.",
            );
        },
    );
}

/// A label and a field in a details grid.
fn grid_field(ui: &mut Ui, label: &str, value: &mut String, tip: &str) -> egui::Response {
    ui.label(label);
    let mut response = ui.add(theme::field(value, theme::FIELD_SHORT + 20.0));
    if !tip.is_empty() {
        response = response.on_hover_text(tip);
    }
    ui.end_row();
    response
}

fn details_grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([10.0, 7.0])
        .min_col_width(170.0)
        .show(ui, add);
}

/// The editor for the selected program to install.
fn install_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.apps.get_mut(app.software_selected) else {
            theme::hint(ui, "Select a program on the left to edit it.");
            return;
        };
        details_grid(ui, "app-edit", |ui| {
            grid_field(ui, "Name", &mut entry.name, "");
            grid_field(
                ui,
                "Lowest version",
                &mut entry.version,
                "0 = any version. PCs with an older version update at their next restart. \
                 Choosing an installer below fills this in.",
            );
            grid_field(
                ui,
                "Installer file",
                &mut entry.file,
                "Path inside the Software share, e.g. Java\\temurin-jdk25.msi",
            );
        });
        // What only matters when adding a new kind of installer.
        theme::disclosure(
            ui,
            "app-edit-advanced",
            "Advanced: how it is installed and recognised",
            |ui| {
                details_grid(ui, "app-edit-advanced-grid", |ui| {
                    grid_field(
                        ui,
                        "Name in Installed apps",
                        &mut entry.match_pattern,
                        "Pattern for the name in Settings > Apps > Installed apps. * = anything.",
                    );
                    grid_field(ui, "Silent install options", &mut entry.args, "");
                    grid_field(ui, "Run afterwards", &mut entry.after_file, "");
                    grid_field(ui, "with options", &mut entry.after_args, "");
                });
                theme::hint(
                    ui,
                    "{SHARE} = the Software share, {JAVA_HOME} = the Java folder; \
                     %ProgramFiles% and similar are filled in on each PC.",
                );
            },
        );
        if entry.match_pattern.contains("Temurin") {
            theme::hint(
                ui,
                "Java: download the Eclipse Temurin JDK .msi for Windows x64 from adoptium.net \
                 (version 25, LTS), then choose it under \"Installer on the share\".",
            );
        }
        ui.add_space(theme::space::S);
        theme::callout(
            ui,
            Tone::Info,
            "New program? Also allow its folder on the Allowed programs page, or students cannot \
             open it.",
        );
    });
}

/// What a name typed into the remove list's add box becomes, or why it cannot be added.
fn check_new_removal(list: &config::SoftwareList, input: &str) -> Result<String, String> {
    let name = input.trim();
    if name.is_empty() {
        return Err(String::new());
    }
    if name.chars().all(|c| c == '*') {
        return Err("Type a program's name, not only *.".into());
    }
    if let Some(r) = list
        .remove
        .iter()
        .find(|r| r.match_pattern.eq_ignore_ascii_case(name))
    {
        return Err(format!("{} is already in this list.", r.name));
    }
    Ok(format!(
        "Removes every program called \"{name}\" in Settings > Apps > Installed apps. Use * for \
         any text, e.g. Adobe Acrobat*."
    ))
}

fn remove_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Removed from every PC",
        "Untick a program to keep it on the PCs without deleting it from this list.",
        |ui| {
            let check = check_new_removal(list, &app.software_remove_input);
            let ok = check.as_deref().map_err(String::as_str);
            let hint = "Name in Installed apps, e.g. Google Chrome";
            if theme::add_box(ui, &mut app.software_remove_input, hint, ok) {
                let name = app.software_remove_input.trim().to_string();
                list.remove.push(RemoveEntry {
                    name: name.trim_end_matches('*').trim().to_string(),
                    enabled: true,
                    match_pattern: name,
                    ..Default::default()
                });
                app.software_remove_input.clear();
                app.software_remove_selected = list.remove.len() - 1;
            }
            ui.add_space(theme::space::S);
            let config::SoftwareList { apps, remove, .. } = list;
            let mut delete = None;
            for (i, entry) in remove.iter_mut().enumerate() {
                let conflict = entry.enabled
                    && apps.iter().any(|a| {
                        a.enabled
                            && config::patterns_overlap(&a.match_pattern, &entry.match_pattern)
                    });
                let note = if entry.features.is_empty() {
                    entry.match_pattern.clone()
                } else {
                    format!("{}  + Windows features", entry.match_pattern)
                };
                let row = theme::TickRow {
                    name: &entry.name,
                    note: &note,
                    selectable: true,
                    selected: app.software_remove_selected == i,
                    problem: conflict.then_some("also in Programs to install"),
                    remove: Some("Delete from this list (the PCs then leave the program alone)"),
                    ..Default::default()
                }
                .show(ui, &mut entry.enabled);
                if row.clicked || row.toggled {
                    app.software_remove_selected = i;
                }
                if row.removed {
                    delete = Some(i);
                }
            }
            for entry in remove.iter().filter(|r| !r.enabled) {
                if let Some(app) = apps.iter().find(|a| {
                    a.enabled && config::patterns_overlap(&a.match_pattern, &entry.match_pattern)
                }) {
                    theme::hint(
                        ui,
                        &format!(
                            "{} can only be ticked once \"{}\" is no longer installed: change or \
                             untick it in Programs to install first.",
                            entry.name, app.name
                        ),
                    );
                }
            }
            if let Some(i) = delete {
                remove.remove(i);
                app.software_remove_selected = app
                    .software_remove_selected
                    .min(remove.len().saturating_sub(1));
            }
            if remove.is_empty() {
                theme::empty_state(
                    ui,
                    theme::icon::SOFTWARE,
                    "Nothing is removed from the PCs. Add a program above.",
                );
            }
        },
    );
}

/// The editor for the selected program to remove.
fn remove_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.remove.get_mut(app.software_remove_selected) else {
            theme::hint(ui, "Select a program on the left to edit it.");
            return;
        };
        let mut features = entry.features.join(", ");
        details_grid(ui, "remove-edit", |ui| {
            grid_field(ui, "Name", &mut entry.name, "");
            grid_field(
                ui,
                "Name in Installed apps",
                &mut entry.match_pattern,
                "Pattern for the name in Settings > Apps > Installed apps. * = anything.",
            );
            grid_field(
                ui,
                "Uninstall options",
                &mut entry.uninstall_args,
                "Only for an .exe uninstaller without a silent mode of its own, e.g. \
                 --force-uninstall for Google Chrome. .msi programs need none.",
            );
            if grid_field(
                ui,
                "Windows features to turn off",
                &mut features,
                "Names as Get-WindowsOptionalFeature shows them, separated by commas.",
            )
            .changed()
            {
                entry.features = validate::split_list(&features);
            }
        });
        if !entry.features.is_empty() {
            theme::hint(
                ui,
                "The PCs turn these Windows features off once, when they are on; the change \
                 finishes at the PC's next restart.",
            );
        }
        if entry
            .features
            .iter()
            .any(|f| f.eq_ignore_ascii_case("VirtualMachinePlatform"))
        {
            ui.add_space(theme::space::S);
            theme::callout(
                ui,
                Tone::Warning,
                "VirtualMachinePlatform is also used by Windows Sandbox, Android apps and other \
                 virtual machines: turning it off stops those too.",
            );
        }
    });
}

/// What a package name typed into the Windows apps add box becomes, or why it cannot be added.
fn check_new_windows_app(list: &config::SoftwareList, input: &str) -> Result<String, String> {
    let name = input.trim();
    if name.is_empty() {
        return Err(String::new());
    }
    if !validate::is_windows_app_name(name) {
        return Err(
            "Type the package name as Get-AppxPackage shows it, e.g. Microsoft.BingNews \
             (letters, digits, . - _ and * only)."
                .into(),
        );
    }
    if config::is_kept_windows_app(name) {
        return Err("The lab needs this app: it is always kept.".into());
    }
    if let Some(w) = list
        .windows_apps
        .iter()
        .find(|w| w.packages.iter().any(|p| config::patterns_overlap(p, name)))
    {
        return Err(format!("Already covered by \"{}\".", w.name));
    }
    Ok(format!(
        "Removes the Store app \"{name}\" for every user and from new profiles. * = any text."
    ))
}

/// The muted text after a Windows apps entry: its first name and how many more.
fn windows_app_note(entry: &WindowsAppEntry) -> String {
    let names: Vec<&str> = entry
        .packages
        .iter()
        .chain(&entry.capabilities)
        .chain(&entry.features)
        .map(String::as_str)
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, rest @ ..] => format!("{first} + {} more", rest.len()),
    }
}

fn windows_apps_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Windows apps removed from every PC",
        "Apps that come with Windows and the lab does not need. Untick a line to keep those \
         apps on the PCs.",
        |ui| {
            let check = check_new_windows_app(list, &app.software_winapp_input);
            let ok = check.as_deref().map_err(String::as_str);
            let hint = "Store app package name, e.g. Microsoft.BingNews";
            if theme::add_box(ui, &mut app.software_winapp_input, hint, ok) {
                let name = app.software_winapp_input.trim().to_string();
                list.windows_apps.push(WindowsAppEntry {
                    name: name.clone(),
                    enabled: true,
                    packages: vec![name],
                    ..Default::default()
                });
                app.software_winapp_input.clear();
                app.software_winapp_selected = list.windows_apps.len() - 1;
            }
            ui.add_space(theme::space::S);
            let mut delete = None;
            for (i, entry) in list.windows_apps.iter_mut().enumerate() {
                let note = windows_app_note(entry);
                let row = theme::TickRow {
                    name: &entry.name,
                    note: &note,
                    selectable: true,
                    selected: app.software_winapp_selected == i,
                    remove: Some("Delete from this list (the PCs then leave these apps alone)"),
                    ..Default::default()
                }
                .show(ui, &mut entry.enabled);
                if row.clicked || row.toggled {
                    app.software_winapp_selected = i;
                }
                if row.removed {
                    delete = Some(i);
                }
            }
            if let Some(i) = delete {
                list.windows_apps.remove(i);
                app.software_winapp_selected = app
                    .software_winapp_selected
                    .min(list.windows_apps.len().saturating_sub(1));
            }
            if list.windows_apps.is_empty() {
                theme::empty_state(
                    ui,
                    theme::icon::SOFTWARE,
                    "No Windows apps are removed. Add a package name above.",
                );
            }
        },
    );
}

/// The editor for the selected Windows apps entry, and the apps the lab always keeps.
fn windows_app_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.windows_apps.get_mut(app.software_winapp_selected) else {
            theme::hint(ui, "Select a line on the left to edit it.");
            return;
        };
        let mut packages = entry.packages.join(", ");
        let mut capabilities = entry.capabilities.join(", ");
        let mut features = entry.features.join(", ");
        details_grid(ui, "winapp-edit", |ui| {
            grid_field(ui, "Name", &mut entry.name, "");
            if grid_field(
                ui,
                "Store apps",
                &mut packages,
                "Package names as Get-AppxPackage shows them (Name), separated by commas. \
                 * = any text.",
            )
            .changed()
            {
                entry.packages = validate::split_list(&packages);
            }
            if grid_field(
                ui,
                "Optional features",
                &mut capabilities,
                "Names as Get-WindowsCapability shows them, without the ~~~~ part, separated by \
                 commas (Settings > System > Optional features).",
            )
            .changed()
            {
                entry.capabilities = validate::split_list(&capabilities);
            }
            if grid_field(
                ui,
                "Windows features to turn off",
                &mut features,
                "Names as Get-WindowsOptionalFeature shows them, separated by commas.",
            )
            .changed()
            {
                entry.features = validate::split_list(&features);
            }
        });
        let all: Vec<&str> = entry
            .packages
            .iter()
            .chain(&entry.capabilities)
            .chain(&entry.features)
            .map(String::as_str)
            .collect();
        if all.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for name in &all {
                    ui.label(
                        RichText::new(*name)
                            .monospace()
                            .color(theme::MUTED)
                            .size(theme::text::SMALL),
                    );
                }
            });
            ui.add_space(theme::space::S);
        }
        if entry.one_drive {
            theme::hint(
                ui,
                "OneDrive: the PCs also uninstall the copy in Program Files, stop new profiles \
                 (the student's) installing it at sign-in, and turn it off by policy, so a copy \
                 an administrator already has stops syncing.",
            );
            ui.add_space(theme::space::S);
        }
        theme::hint(
            ui,
            "Store apps are removed for every user and from new profiles, so a reset student \
             profile does not get them back. Optional features and Windows features finish at \
             the PC's next restart.",
        );
    });
    ui.add_space(theme::space::S);
    theme::callout(
        ui,
        Tone::Warning,
        "Unticking a line later stops the removal but does not bring the apps back: the Store is \
         closed on the lab PCs, so a removed app has to be reinstalled by hand.",
    );
    ui.add_space(theme::space::S);
    theme::card(
        ui,
        None,
        "Always kept",
        "The lab needs these, so the PCs never remove them, even if a line above names them. \
         Lab software (MySQL Workbench, NetBeans, Java, RapidTyping, Veyon, LibreOffice), \
         PowerShell, remote management (WinRM), printing and Print to PDF are not Store apps \
         and are not touched either.",
        |ui| {
            for (package, what) in config::KEPT_WINDOWS_APPS {
                ui.horizontal_wrapped(|ui| {
                    ui.label(*what);
                    ui.label(
                        RichText::new(*package)
                            .monospace()
                            .color(theme::MUTED)
                            .size(theme::text::SMALL),
                    );
                });
            }
        },
    );
}

fn software_problem(list: &config::SoftwareList) -> Option<String> {
    for entry in &list.apps {
        if entry.name.trim().is_empty()
            || entry.match_pattern.trim().is_empty()
            || entry.file.trim().is_empty()
        {
            return Some(format!(
                "\"{}\": name, name pattern and installer file are all needed. Not saved.",
                entry.name
            ));
        }
        if !validate::is_share_relative_path(entry.file.trim()) {
            return Some(format!(
                "\"{}\": the installer file must be a path inside the Software share, for example \
                 LibreOffice\\libreoffice.msi. Not saved.",
                entry.name
            ));
        }
    }
    for entry in &list.remove {
        let pattern = entry.match_pattern.trim();
        if pattern.is_empty() || pattern.chars().all(|c| c == '*') {
            return Some(
                "Every program to remove needs a specific name pattern (not empty, not just *). Not saved."
                    .into(),
            );
        }
        if entry
            .features
            .iter()
            .any(|f| !validate::is_simple_name(f, 100))
        {
            return Some(format!(
                "\"{}\": a Windows feature name has letters, digits, - and _ only. Not saved.",
                entry.name
            ));
        }
        if !entry.enabled {
            continue;
        }
        // Installed and removed at every start, forever: refuse the contradiction.
        if let Some(app) = list
            .apps
            .iter()
            .find(|a| a.enabled && config::patterns_overlap(&a.match_pattern, pattern))
        {
            return Some(format!(
                "\"{}\" would be installed and removed at every start (it is in both lists). \
                 Untick it in one of them. Not saved.",
                app.name
            ));
        }
    }
    for entry in &list.windows_apps {
        if entry.name.trim().is_empty() {
            return Some("Every line of Windows apps to remove needs a name. Not saved.".into());
        }
        if entry.packages.is_empty()
            && entry.capabilities.is_empty()
            && entry.features.is_empty()
            && !entry.one_drive
        {
            return Some(format!(
                "\"{}\": name at least one Store app, optional feature or Windows feature. Not saved.",
                entry.name
            ));
        }
        if let Some(bad) = entry
            .packages
            .iter()
            .chain(&entry.capabilities)
            .find(|n| !validate::is_windows_app_name(n))
        {
            return Some(format!(
                "\"{}\": \"{bad}\" is not a package or optional feature name (letters, digits, \
                 . - _ and * only). Not saved.",
                entry.name
            ));
        }
        if let Some(kept) = entry
            .packages
            .iter()
            .find(|p| config::is_kept_windows_app(p))
        {
            return Some(format!(
                "\"{}\": {kept} would remove an app the lab always keeps. Not saved.",
                entry.name
            ));
        }
        if entry
            .features
            .iter()
            .any(|f| !validate::is_simple_name(f, 100))
        {
            return Some(format!(
                "\"{}\": a Windows feature name has letters, digits and - only. Not saved.",
                entry.name
            ));
        }
    }
    None
}

pub(crate) fn save_software(app: &mut LabApp) {
    let Some(list) = app.software.as_ref() else {
        return;
    };
    if let Some(problem) = software_problem(list) {
        app.note(LineKind::Error, problem);
        return;
    }
    let path = app.cfg.config_dir().join("software.json");
    match config::save_json(&path, list) {
        Ok(()) => {
            app.software_saved = Some(list.clone());
            app.new_builtins.0 = 0;
            app.note(
                LineKind::Success,
                format!(
                    "Software list saved to {}. PCs apply it at their next restart.",
                    path.display()
                ),
            );
        }
        Err(e) => app.note(LineKind::Error, e),
    }
}

// ============================================================================ Programs
/// The folders and tools as (rule, ticked) pairs in a stable order, for counting changes.
fn program_rules(p: &AllowedPrograms) -> Vec<(String, bool, bool)> {
    let mut rules: Vec<(String, bool, bool)> = p
        .allowed_program_folders
        .iter()
        .map(|f| (f.clone(), true, true))
        .chain(
            p.disabled_program_folders
                .iter()
                .map(|f| (f.clone(), true, false)),
        )
        .chain(
            p.blocked_windows_tools
                .iter()
                .map(|t| (t.clone(), false, true)),
        )
        .chain(
            p.disabled_windows_tools
                .iter()
                .map(|t| (t.clone(), false, false)),
        )
        .collect();
    rules.sort();
    rules
}

/// Changes between the saved allowed-programs lists and the ones on the page.
pub(crate) fn programs_changes(app: &LabApp) -> usize {
    match (&app.programs_saved, &app.programs) {
        (Some(saved), Some(now)) => {
            theme::change_count(&program_rules(saved), &program_rules(now))
                + usize::from(saved.block_store_apps != now.block_store_apps)
        }
        (None, Some(_)) => 1,
        _ => 0,
    }
}

pub fn programs(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::page_header(
        ui,
        "Programs students may open",
        "Students can open only programs in the allowed folders, plus what Windows itself needs. \
         Administrators are never restricted.",
    );
    lists_problem(app, ui);
    let Some(p) = app.programs.as_ref() else {
        return;
    };
    let labels = [
        format!(
            "Allowed folders ({} of {})",
            p.allowed_program_folders.len(),
            p.allowed_program_folders.len() + p.disabled_program_folders.len()
        ),
        format!("Blocked Windows tools ({})", p.blocked_windows_tools.len()),
        "Store apps".to_string(),
    ];
    let (tone, mode) = match app.progress.app_locker_mode.as_str() {
        "Enforce" => (
            Tone::Success,
            "Rules on the PCs: block. Students cannot open other programs.",
        ),
        "Audit" => (
            Tone::Warning,
            "Rules on the PCs: test only. Nothing is blocked; what would be blocked is logged.",
        ),
        _ => (
            Tone::Info,
            "Lab Manager has not applied these rules on this server yet.",
        ),
    };
    theme::callout(ui, tone, mode);
    ui.add_space(theme::space::S);
    if rapid_typing_stage(app) == RapidTypingStage::RulesMissing {
        theme::callout(
            ui,
            Tone::Warning,
            "RapidTyping was installed after the rules were last applied: apply them again so \
             students may start it.",
        );
        ui.add_space(theme::space::S);
    }
    new_builtins_note(ui, app.new_builtins.1, "program folders (unticked)");
    ui.horizontal_wrapped(|ui| {
        ui.label("Apply as:");
        let modes = ["Test (only log)", "Block"];
        let chosen = Some(usize::from(app.programs_mode == "Enforce"));
        if let Some(i) = theme::segmented(ui, true, &modes, chosen) {
            app.programs_mode = if i == 1 { "Enforce" } else { "Audit" };
        }
    });
    theme::hint(
        ui,
        "Test first: on a lab PC signed in as admin, Event Viewer > Applications and Services \
         Logs > Microsoft > Windows > AppLocker shows what would be blocked (events 8003 and \
         8022). PCs use new rules after their next restart.",
    );
    ui.add_space(theme::space::S);
    let changes = programs_changes(app);
    let label = if changes > 0 {
        "Save and apply to the lab"
    } else {
        "Apply to the lab"
    };
    match theme::save_bar(ui, label, !busy, changes) {
        Some(BarAction::Save) => {
            if save_programs(app) {
                apply_programs(app);
            }
        }
        Some(BarAction::Undo) => {
            app.programs = app.programs_saved.clone();
            app.new_builtins.1 = 0;
        }
        None => {}
    }
    theme::tabs(ui, &labels, &mut app.programs_tab);
    match app.programs_tab {
        0 => theme::card(
            ui,
            None,
            "Program folders students may open",
            "Ticked folders are allowed. Untick one to block it again without deleting it. \
             %PROGRAMFILES% means both Program Files folders; * = anything.",
            |ui| rule_list(app, ui, true),
        ),
        1 => theme::card(
            ui,
            None,
            "Windows tools students may not open",
            "Ticked tools are blocked. Untick one to let students open it.",
            |ui| rule_list(app, ui, false),
        ),
        _ => theme::card(
            ui,
            None,
            "Microsoft Store apps",
            "Store apps live outside the allowed folders, so they need a rule of their own.",
            |ui| {
                if let Some(p) = app.programs.as_mut() {
                    theme::TickRow {
                        name: "Block Microsoft Store apps",
                        note: "Calculator, Photos, Paint, Notepad, Terminal and others",
                        ..Default::default()
                    }
                    .show(ui, &mut p.block_store_apps);
                }
            },
        ),
    }
}

/// What a path typed into the add box becomes, or why it cannot be added.
fn check_new_rule(p: &AllowedPrograms, folders: bool, input: &str) -> Result<String, String> {
    let path = input.trim();
    if path.is_empty() {
        return Err(String::new());
    }
    if !validate::is_valid_applocker_path(path) {
        return Err(
            "Start with %PROGRAMFILES%\\, %WINDIR%\\, %SYSTEM32%\\, %OSDRIVE%\\ or %REMOVABLE%\\ \
             and name a folder or file."
                .into(),
        );
    }
    let (on, off) = if folders {
        (&p.allowed_program_folders, &p.disabled_program_folders)
    } else {
        (&p.blocked_windows_tools, &p.disabled_windows_tools)
    };
    if on.iter().any(|r| r.eq_ignore_ascii_case(path)) {
        return Err(format!("{path} is already in this list."));
    }
    if off.iter().any(|r| r.eq_ignore_ascii_case(path)) {
        return Err(format!(
            "{path} is in this list but unticked: tick it below."
        ));
    }
    Ok(if folders {
        format!("Students may open the programs in {path}.")
    } else {
        format!("Students may not open {path}.")
    })
}

/// The allowed folders (`folders`) or the blocked tools, ticked and unticked, in name order.
fn rule_list(app: &mut LabApp, ui: &mut Ui, folders: bool) {
    let Some(p) = app.programs.as_mut() else {
        return;
    };
    let check = check_new_rule(p, folders, &app.programs_input);
    let ok = check.as_deref().map_err(String::as_str);
    let hint = if folders {
        "Add a folder, e.g. %PROGRAMFILES%\\GeoGebra\\*"
    } else {
        "Add a tool, e.g. %SYSTEM32%\\notepad.exe"
    };
    if theme::add_box(ui, &mut app.programs_input, hint, ok) {
        let path = app.programs_input.trim().to_string();
        if folders {
            p.allowed_program_folders.push(path);
        } else {
            p.blocked_windows_tools.push(path);
        }
        app.programs_input.clear();
    }
    ui.add_space(theme::space::S);
    theme::search_box(ui, &mut app.programs_search);
    ui.add_space(theme::space::XS);
    let (on, off) = if folders {
        (
            &mut p.allowed_program_folders,
            &mut p.disabled_program_folders,
        )
    } else {
        (&mut p.blocked_windows_tools, &mut p.disabled_windows_tools)
    };
    let mut rows: Vec<(String, bool)> = on
        .iter()
        .map(|r| (r.clone(), true))
        .chain(off.iter().map(|r| (r.clone(), false)))
        .collect();
    rows.sort_by_key(|(r, _)| r.to_lowercase());
    let search = app.programs_search.trim().to_lowercase();
    let mut shown = 0;
    let (mut flip, mut delete) = (None, None);
    for (rule, ticked) in &rows {
        if !search.is_empty() && !rule.to_lowercase().contains(&search) {
            continue;
        }
        shown += 1;
        let mut value = *ticked;
        let row = theme::TickRow {
            name: rule,
            mono: true,
            problem: (!validate::is_valid_applocker_path(rule)).then_some("not a valid rule"),
            remove: Some("Delete from this list"),
            ..Default::default()
        }
        .show(ui, &mut value);
        if row.toggled {
            flip = Some((rule.clone(), value));
        }
        if row.removed {
            delete = Some(rule.clone());
        }
    }
    if let Some((rule, ticked)) = flip {
        let (from, to) = if ticked {
            (&mut *off, &mut *on)
        } else {
            (&mut *on, &mut *off)
        };
        from.retain(|r| r != &rule);
        to.push(rule);
    }
    if let Some(rule) = delete {
        on.retain(|r| r != &rule);
        off.retain(|r| r != &rule);
    }
    if shown == 0 {
        theme::empty_state(
            ui,
            theme::icon::PROGRAMS,
            if search.is_empty() {
                "This list is empty. Add one above."
            } else {
                "Nothing in this list matches the search."
            },
        );
    }
}

/// Writes the rules in the mode chosen on the page; blocking is confirmed first.
fn apply_programs(app: &mut LabApp) {
    let mode = app.programs_mode;
    let title = if mode == "Enforce" {
        "Allowed programs: block"
    } else {
        "Allowed programs: test mode"
    };
    let mut task = app.script_task(
        title,
        "New-LabAppLockerPolicy.ps1",
        &format!("-Mode {mode}"),
    );
    task.after = Some(After::AppLocker(mode));
    if mode == "Enforce" {
        app.ask(
            "Really block everything else?",
            "Block other programs",
            "Test first (guide 13.1). PCs apply the rules at their next restart.",
            None,
            task,
        );
    } else {
        app.start(task);
    }
}

fn save_programs(app: &mut LabApp) -> bool {
    let Some(programs) = app.programs.clone() else {
        return false;
    };
    let bad: Vec<&String> = program_rules_iter(&programs)
        .filter(|p| !validate::is_valid_applocker_path(p))
        .collect();
    if !bad.is_empty() {
        app.note(
            LineKind::Error,
            format!(
                "Not saved. Each line must start with %PROGRAMFILES%\\, %WINDIR%\\, %SYSTEM32%\\, \
                 %OSDRIVE%\\ or %REMOVABLE%\\ and name a folder or file: {}",
                bad.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
        return false;
    }
    if programs.allowed_program_folders.is_empty() {
        app.note(
            LineKind::Error,
            "Not saved: at least one allowed program folder must be ticked.",
        );
        return false;
    }
    let path = app.cfg.config_dir().join("allowed-programs.json");
    match config::save_json(&path, &programs) {
        Ok(()) => {
            app.runner
                .note(LineKind::Info, format!("Saved {}.", path.display()));
            app.programs_saved = Some(programs);
            app.new_builtins.1 = 0;
            true
        }
        Err(e) => {
            app.note(LineKind::Error, e);
            false
        }
    }
}

/// Every folder and tool rule in the lists, ticked or not.
fn program_rules_iter(p: &AllowedPrograms) -> impl Iterator<Item = &String> {
    p.allowed_program_folders
        .iter()
        .chain(&p.disabled_program_folders)
        .chain(&p.blocked_windows_tools)
        .chain(&p.disabled_windows_tools)
}

// ============================================================================ Websites
/// The AdGuard Home web page; it listens on the server only.
const ADGUARD_URL: &str = "http://127.0.0.1:3000";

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

/// Opens a web address in the default browser.
fn open_url(app: &mut LabApp, url: &str) {
    if let Err(e) = std::process::Command::new("explorer.exe").arg(url).spawn() {
        app.note(LineKind::Error, format!("Could not open {url}: {e}"));
    }
}

/// Sets the DNS filter mode and the matching Edge policy in one task, so they never disagree.
pub(crate) fn filter_task(
    app: &LabApp,
    title: &str,
    mode: &'static str,
    edge_step: &str,
) -> PendingTask {
    let body = format!(
        "& {} -Mode {mode}\n& {} -Step {edge_step}",
        ps_quote(&app.script_path("Set-LabWebFilter.ps1")),
        ps_quote(&app.script_path("Invoke-LabSetup.ps1"))
    );
    let mut task = plain_task(title, body);
    task.after = Some(After::WebFilter(mode));
    task
}

/// Turns the web filter back on in the mode the lab used before it was switched off: the
/// allow-list, unless the block-list was turned on last.
pub(crate) fn filter_back_on_task(app: &LabApp) -> PendingTask {
    if app.progress.web_filter_mode == "BlockList" {
        filter_task(app, "Web filter: block-list", "BlockList", "EdgeOpen")
    } else {
        filter_task(app, "Web filter: allow-list", "AllowList", "EdgeAllowList")
    }
}

/// Lists the last line of every PC's Windows Update log. Only reads.
pub(crate) fn update_progress_body(cfg: &LabConfig) -> String {
    let logs = Path::new(&cfg.log_root)
        .join("*-WindowsUpdate.log")
        .to_string_lossy()
        .into_owned();
    format!(
        "Get-ChildItem -Path {} | Sort-Object Name | ForEach-Object {{ '{{0}}: {{1}}' -f $_.BaseName, (Get-Content -LiteralPath $_.FullName -Tail 1) }}",
        ps_quote(&logs)
    )
}

// ========================================================================= Maintenance
pub fn maintenance(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Maintenance",
        "Monthly updates and the occasional clean-up.",
    );
    maintenance_updates(app, ui);
    maintenance_mysql(app, ui);
    maintenance_other(app, ui);
}

fn maintenance_updates(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "Windows updates, once a month",
        "Updates need the internet, so the web filter is switched off while they run. Do these three in order.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, !busy, "1. Turn the filter off and start updates") {
                    let body = format!(
                        "& {} -Mode Off\n& {}",
                        ps_quote(&app.script_path("Set-LabWebFilter.ps1")),
                        ps_quote(&app.script_path("Start-LabWindowsUpdate.ps1"))
                    );
                    let mut task = plain_task("Windows updates", body);
                    task.after = Some(After::FilterOffForUpdates);
                    app.ask(
                        "Start Windows updates on all PCs?",
                        "Turn the filter off and update",
                        "The web filter stays off until you press step 3. PCs restart by themselves when an update needs it.",
                        None,
                        task,
                    );
                }
                if theme::button(ui, !app.runner.query_busy(), "2. Show update progress") {
                    let mut task = plain_task("Update progress", update_progress_body(&app.cfg));
                    task.kind = TaskKind::Query;
                    app.start(task);
                }
                if theme::button(ui, !busy, "3. Turn the filter back on") {
                    let task = filter_back_on_task(app);
                    app.start(task);
                }
            });
            theme::hint(
                ui,
                "Run step 1 again after the PCs restart, until every PC says \"Nothing to install\". \
                 Step 3 turns on the allow-list again, or the block-list if that was on last. The \
                 PCs page shows each PC's last update line after \"Refresh status\".",
            );
        },
    );
}

fn maintenance_mysql(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "MySQL databases",
        if app.cfg.server_is_student_seat {
            "Seat NN has database and login labNN. The last seat is the server seat. \
             \"Create or repair\" also sets every login's password back to the lab password."
        } else {
            "Seat NN (PC number NN) has database and login labNN. \"Create or repair\" also \
             sets every login's password back to the lab password."
        },
        |ui| {
            password_field(ui, "MySQL root password:", &mut app.secrets.mysql_root);
            let root = app.secrets.mysql_root.clone();
            let ready = !busy && !root.is_empty();
            ui.horizontal(|ui| {
                if theme::primary_button(ui, ready, "Create or repair all logins") {
                    let mut task = app.script_task(
                        "MySQL: create logins",
                        "New-LabMySqlUsers.ps1",
                        "-Mode Create -Apply",
                    );
                    task.env = env(&[("LAB_MYSQL_ROOT_PASSWORD", &root)]);
                    app.start(task);
                }
                if theme::danger_button(ui, ready, "Empty ALL databases") {
                    let mut task = app.script_task(
                        "MySQL: empty all databases",
                        "New-LabMySqlUsers.ps1",
                        "-Mode Reset -Apply",
                    );
                    task.env = env(&[("LAB_MYSQL_ROOT_PASSWORD", &root)]);
                    app.ask(
                        "Empty every student database?",
                        "Empty all databases",
                        "All tables in every labNN database are deleted. Logins stay.",
                        Some("DELETE"),
                        task,
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label("Seat:");
                ui.add(egui::DragValue::new(&mut app.mysql_seat).range(1..=app.cfg.seat_count()));
                if theme::danger_button(ui, ready, "Empty this seat's database") {
                    let seat = app.mysql_seat;
                    let mut task = app.script_task(
                        "MySQL: empty one database",
                        "New-LabMySqlUsers.ps1",
                        &format!("-Mode Reset -Seat {seat} -Apply"),
                    );
                    task.env = env(&[("LAB_MYSQL_ROOT_PASSWORD", &root)]);
                    app.ask(
                        &format!("Empty database lab{seat:02}?"),
                        &format!("Empty lab{seat:02}"),
                        "All its tables are deleted. The login stays.",
                        None,
                        task,
                    );
                }
            });
        },
    );
}

fn maintenance_other(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(ui, None, "Network and classroom control", "", |ui| {
        ui.horizontal(|ui| {
            if theme::button(ui, true, "Open the JoinPC folder (new or replaced PC)") {
                open_join_kit(app);
            }
            if theme::button(ui, !busy, "Add PCs to Veyon") {
                let task = app.script_task(
                    "Add PCs to Veyon",
                    "Invoke-LabSetup.ps1",
                    "-Step VeyonComputers",
                );
                app.start(task);
            }
        });
    });
}

pub(crate) fn open_in_explorer(app: &mut LabApp, path: &str) {
    if !Path::new(path).is_dir() {
        app.note(LineKind::Error, format!("{path} does not exist yet."));
        return;
    }
    if let Err(e) = std::process::Command::new("explorer.exe").arg(path).spawn() {
        app.note(LineKind::Error, format!("Could not open {path}: {e}"));
    }
}

// ============================================================================ Settings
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
    // Checked as you type, not only when saving.
    let problems = settings_problems(app);
    if app.settings_unsaved() && !problems.is_empty() {
        ui.add_space(theme::space::S);
        theme::callout(
            ui,
            Tone::Error,
            &format!("Fix before saving:\n  - {}", problems.join("\n  - ")),
        );
    }
    ui.add_space(theme::space::M);
    theme::card(ui, None, "Server and network", "", |ui| {
        let c = &mut app.cfg;
        let t = &mut app.settings_text;
        settings_grid(ui, "settings-network", |ui| {
            settings_row(ui, "Server name", &mut c.server_name);
            ui.label("Server IP address");
            let ip = ui.add(theme::field(&mut c.server_ip, theme::FIELD));
            if ip.changed() {
                // Same as in the wizard: the router and PC addresses move to the new network.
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
    if theme::primary_button(ui, true, "Save settings") {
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
                        if theme::icon_button(
                            ui,
                            theme::icon::REFRESH,
                            &format!("Back to {default}"),
                        ) {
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
    });
}

pub(crate) fn settings_problems(app: &LabApp) -> Vec<String> {
    let c = &app.cfg;
    let mut problems = Vec::new();
    let fixed = [
        ("Server IP", &c.server_ip),
        ("Gateway", &c.gateway),
        ("AdGuard", &c.adguard_ip),
    ];
    for (label, ip) in fixed {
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
    if first_pc_offset(&c.network_prefix, &app.settings_text.first_pc_ip).is_none() {
        problems.push(format!(
            "First PC address \"{}\" must be an address in the network {}, for example {}101",
            app.settings_text.first_pc_ip.trim(),
            c.network_prefix,
            c.network_prefix
        ));
    }
    problems.extend(pc_address_problems(c));
    let pc_ips: Vec<String> = (1..=c.pc_count).map(|n| c.pc_ip(n)).collect();
    for (label, ip) in fixed {
        if let Some(n) = pc_ips.iter().position(|pc| pc == ip) {
            problems.push(format!(
                "{label} address {ip} is also the address of {}{:02}: change the PC address start",
                c.pc_prefix,
                n + 1
            ));
        }
    }
    let forwarders = validate::split_list(&app.settings_text.dns_forwarders);
    if forwarders.is_empty() || !forwarders.iter().all(|f| validate::is_ipv4(f)) {
        problems.push("Internet DNS: one or more IP addresses, comma-separated".into());
    }
    let subnets = validate::split_list(&app.settings_text.filter_subnets);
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
    for (label, path) in [
        ("Student files folder", &c.student_files),
        ("Software share folder", &c.software_root),
        ("Student Work folder", &c.student_work_root),
        ("Logs folder", &c.log_root),
    ] {
        if !is_full_path(path) {
            problems.push(format!("{label} must be a full path like D:\\Folder"));
        }
    }
    problems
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
    fn startup_errors_are_recognised() {
        assert!(log_has_error(
            "2026-12-11 08:00:05  ERROR    LibreOffice: not found"
        ));
        assert!(log_has_error(
            "2026-12-11 08:00:05  FATAL    lab.json missing"
        ));
        assert!(log_has_error(
            "2026-12-11 08:00:09  --- Finished with 2 error(s) ---"
        ));
        assert!(!log_has_error(
            "2026-12-11 08:00:09  --- Finished with 0 error(s) ---"
        ));
        assert!(!log_has_error("2026-12-11 08:00:06  OK       Java 21"));
        assert!(!log_has_error(""));
    }

    #[test]
    fn pc_status_reads_problems_and_updates() {
        // Output of Get-LabStatus.ps1 (run under PowerShell 7 against sample logs).
        let line = r#"[{"Name":"LAB-01","Online":false,"Ip":"192.168.10.101","LastLog":"2026-12-11 08:00:09  --- Finished with 1 error(s) ---","Problems":["2026-12-11 08:00:01  WARNING  could not look up LAB\\student","2026-12-11 08:00:05  ERROR    LibreOffice: Installer not found"],"UpdateLog":""},{"Name":"LAB-02","Online":true,"Ip":"192.168.10.102","LastLog":"2026-12-11 08:00:09  --- Finished with 0 error(s) ---","Problems":[],"UpdateLog":"2026-12-11 09:30:00  Install result code 2"},{"Name":"LAB-03","Online":false,"Ip":"192.168.10.103","LastLog":"","Problems":"2026-12-11 08:00:01  WARNING  only one"}]"#;
        let pcs: Vec<PcStatus> = serde_json::from_str(line).unwrap();
        assert!(pc_has_error(&pcs[0]));
        assert_eq!(pcs[0].problems.len(), 2);
        assert!(!pc_has_error(&pcs[1]));
        assert!(pcs[1].update_log.contains("result code 2"));
        // A warning alone is shown but does not count as a startup error.
        assert_eq!(pcs[2].problems.len(), 1);
        assert!(!pc_has_error(&pcs[2]));
        // Status from an older Get-LabStatus.ps1 without the new keys still loads.
        let old: Vec<PcStatus> =
            serde_json::from_str(r#"[{"Name":"LAB-01","Online":true,"Ip":"x","LastLog":""}]"#)
                .unwrap();
        assert!(old[0].problems.is_empty());
    }

    #[test]
    fn join_command_uses_the_server_address() {
        let cfg = LabConfig::default();
        assert_eq!(join_command(&cfg), "irm 192.168.10.10/join | iex");
    }

    #[test]
    fn first_pc_address_sets_the_offset() {
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10.101"), Some(100));
        assert_eq!(first_pc_offset("192.168.10.", " 192.168.10.1 "), Some(0));
        assert_eq!(first_pc_offset("192.168.10.", "192.168.11.101"), None);
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10.255"), None);
        assert_eq!(first_pc_offset("192.168.10.", "192.168.10."), None);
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
    fn product_keys() {
        assert!(is_product_key("ABCDE-12345-FGHIJ-67890-KLMNO"));
        assert!(!is_product_key("ABCDE-12345"));
        assert!(!is_product_key("XXXXX-XXXXX-XXXXX-XXXXX-XXXX!"));
    }

    #[test]
    fn names_argument() {
        assert_eq!(names_arg(&[]), "");
        assert_eq!(
            names_arg(&["LAB-01".into(), "LAB-02".into()]),
            "-ComputerName 'LAB-01','LAB-02'"
        );
    }

    #[test]
    fn new_password_checks() {
        assert!(check_new_password("Lab#Seat2026", "Lab#Seat2026").is_none());
        assert!(check_new_password("Lab#Seat2026", "Lab#Seat2027").is_some());
        assert!(check_new_password("abc", "abc").is_some());
        assert!(check_student_password("password", "password").is_none());
        assert!(check_student_password("password", "Password").is_some());
    }

    #[test]
    fn full_paths_never_panic() {
        assert!(is_full_path("D:\\Software"));
        assert!(!is_full_path("D:Software"));
        assert!(!is_full_path("Software"));
        // A multi-byte character right after the drive letter used to panic the Settings page.
        assert!(!is_full_path("D€\\Software"));
        assert!(!is_full_path("€:\\x"));
    }

    #[test]
    fn software_list_contradictions_are_refused() {
        let mut list: config::SoftwareList =
            serde_json::from_str(config::DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software_problem(&list).is_none());
        let first = list.apps[0].clone();
        list.remove.push(RemoveEntry {
            name: first.name,
            enabled: true,
            match_pattern: first.match_pattern,
            ..Default::default()
        });
        assert!(software_problem(&list).is_some());
        // Unticked in one list: no contradiction.
        list.remove.last_mut().unwrap().enabled = false;
        assert!(software_problem(&list).is_none());
        // A different pattern for the same program is caught too.
        let jdk = list
            .apps
            .iter()
            .position(|a| a.name.contains("Java"))
            .unwrap();
        list.apps[jdk].match_pattern = "Eclipse Temurin JDK*21*".into();
        assert!(software_problem(&list).unwrap().contains("Java"));
        list.apps[jdk].enabled = false;
        assert!(software_problem(&list).is_none());
        // Feature names are checked.
        list.remove[0].features = vec!["Bad name; rm".into()];
        assert!(software_problem(&list).is_some());
    }

    #[test]
    fn windows_apps_list_is_checked() {
        let mut list: config::SoftwareList =
            serde_json::from_str(config::DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software_problem(&list).is_none());
        // Adding: a new app is fine, a kept one, a covered one or a bad name is refused.
        assert!(check_new_windows_app(&list, "Microsoft.MicrosoftPCManager").is_ok());
        assert!(check_new_windows_app(&list, "Microsoft.WindowsCalculator").is_err());
        assert!(check_new_windows_app(&list, "Microsoft.BingNews").is_err());
        assert!(check_new_windows_app(&list, "king.com.CandyCrushSaga").is_err());
        assert!(check_new_windows_app(&list, "Bing News").is_err());
        assert!(check_new_windows_app(&list, "").is_err());
        // Saving: a kept app typed into a line is refused, also as a pattern.
        list.windows_apps[0]
            .packages
            .push("Microsoft.SecHealthUI".into());
        assert!(software_problem(&list).unwrap().contains("always keeps"));
        list.windows_apps[0].packages.pop();
        list.windows_apps[0].packages.push("Microsoft.*".into());
        assert!(software_problem(&list).is_some());
        list.windows_apps[0].packages.pop();
        list.windows_apps[0]
            .capabilities
            .push("Bad name; rm".into());
        assert!(software_problem(&list).is_some());
        list.windows_apps[0].capabilities.pop();
        let empty = WindowsAppEntry {
            name: "Nothing".into(),
            enabled: true,
            ..Default::default()
        };
        list.windows_apps.push(empty);
        assert!(software_problem(&list).unwrap().contains("Nothing"));
        list.windows_apps.pop();
        assert!(software_problem(&list).is_none());
        assert_eq!(
            windows_app_note(&list.windows_apps[0]),
            "Microsoft.BingNews + 8 more"
        );
    }

    #[test]
    fn program_rules_are_checked_before_adding() {
        let programs: AllowedPrograms =
            serde_json::from_str(config::DEFAULT_PROGRAMS_JSON).unwrap();
        assert!(check_new_rule(&programs, true, "%PROGRAMFILES%\\GeoGebra\\*").is_ok());
        assert!(check_new_rule(&programs, true, "C:\\Games\\*").is_err());
        assert!(
            check_new_rule(&programs, true, "%programfiles%\\libreoffice\\*")
                .unwrap_err()
                .contains("already")
        );
        let off = programs.disabled_program_folders[0].clone();
        assert!(check_new_rule(&programs, true, &off)
            .unwrap_err()
            .contains("unticked"));
        // A tick switched off counts as one change, not two.
        let mut changed = programs.clone();
        let tool = changed.blocked_windows_tools.remove(0);
        changed.disabled_windows_tools.push(tool);
        assert_eq!(
            theme::change_count(&program_rules(&programs), &program_rules(&changed)),
            1
        );
    }
}

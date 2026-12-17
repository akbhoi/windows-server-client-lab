//! Setup steps 1 to 11 (shared with the setup wizard), plus Office and RapidTyping setup cards.

use super::{
    check_new_password, check_student_password, env, field_label, open_join_kit, password_field,
    plain_task, text_field, USB_NOTE,
};
use crate::config::{self, LabConfig};
use crate::runner::{ps_quote, LineKind};
use crate::theme::{self, Tone};
use crate::{installers, office, After, LabApp, PendingTask, Tab};
use eframe::egui::{self, RichText, Ui};
use std::path::Path;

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

/// Shows the card of one setup step. The setup wizard embeds these step cards directly.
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
                if theme::button(ui, !busy, &format!("{}  Browse...", theme::icon::FOLDER)) {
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
                if theme::button(ui, !busy, &format!("{}  Browse...", theme::icon::FOLDER)) {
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
            theme::hint(ui, USB_NOTE);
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
            step_8_laps(app, ui, busy);
        },
    );
}

fn step_8_laps(app: &mut LabApp, ui: &mut Ui, busy: bool) {
    theme::hint(
        ui,
        "Separate Administrator passwords (Windows LAPS): every PC gets its own random \
         password, changed every 30 days and 24 hours after it was used. Read it on the \
         PCs page. Run step 8 first.",
    );
    if theme::button(
        ui,
        !busy,
        &format!(
            "{}  Turn on separate Administrator passwords",
            theme::icon::KEY
        ),
    ) {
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
            if theme::button(
                ui,
                true,
                &format!("{}  Open the JoinPC folder", theme::icon::FOLDER),
            ) {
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
        if theme::button(ui, true, &format!("{}  Copy", theme::icon::COPY)) {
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

/// The teacher's own Office configuration file, checked at most every 2 seconds (and after each
/// task): the page is drawn many times a second. `None`: the built-in configuration is used.
pub(crate) fn office_status(app: &mut LabApp) -> Option<Result<office::Summary, String>> {
    if let Some((when, status)) = &app.office_cache {
        if when.elapsed() < std::time::Duration::from_secs(2) {
            return status.clone();
        }
    }
    let status = office::status(&app.cfg);
    app.office_cache = Some((std::time::Instant::now(), status.clone()));
    status
}

/// The Windows Open dialog for an Office Deployment Tool configuration file.
fn pick_office_config() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .set_title("Choose your Office configuration file")
            .add_filter("Office configuration (.xml)", &["xml"])
            .pick_file()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Chooses, checks and copies the teacher's own configuration file.
fn choose_office_config(app: &mut LabApp) {
    let Some(path) = pick_office_config() else {
        return;
    };
    app.office_cache = None;
    match office::use_file(&app.cfg, &path) {
        Ok(summary) => {
            app.note(
                LineKind::Success,
                format!(
                    "Office configuration: {} will be used ({}). Click \"Write configuration and \
                     download Office\" to use it.",
                    path.display(),
                    summary.products.join(", ")
                ),
            );
            for warning in summary.warnings {
                app.note(LineKind::Warning, warning);
            }
        }
        Err(e) => app.note(LineKind::Error, e),
    }
}

pub(crate) fn office(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let status = office_status(app);
    theme::card(
        ui,
        None,
        "Later: Microsoft Office, when the school licence arrives",
        "Writes the Office configuration with your volume licence key and downloads Office to the \
         share. The server needs internet access for this.",
        |ui| {
            match &status {
                None => {
                    theme::status_line(
                        ui,
                        false,
                        "Configuration: built in (Office LTSC 2024 Professional Plus, 64-bit, \
                         English, without Outlook, Skype for Business and OneDrive)",
                    );
                    if theme::button(ui, !busy, "Use my own configuration file...") {
                        choose_office_config(app);
                    }
                }
                Some(Ok(summary)) => {
                    theme::status_line(
                        ui,
                        true,
                        &format!(
                            "Configuration: your own file ({})",
                            summary.products.join(", ")
                        ),
                    );
                    for warning in &summary.warnings {
                        theme::callout(ui, Tone::Warning, warning);
                    }
                }
                Some(Err(e)) => theme::callout(
                    ui,
                    Tone::Error,
                    &format!(
                        "Your own Office configuration file cannot be used. Choose it again, or \
                         use the built-in configuration. {e}"
                    ),
                ),
            }
            if status.is_some() {
                ui.horizontal_wrapped(|ui| {
                    if theme::button(ui, !busy, "Choose another file...") {
                        choose_office_config(app);
                    }
                    if theme::button(ui, !busy, "Use the built-in configuration") {
                        app.office_cache = None;
                        match office::stop_using(&app.cfg) {
                            Ok(()) => app.note(
                                LineKind::Info,
                                "Office configuration: the built-in one will be used again. Your \
                                 own file was removed from the server; your original stays.",
                            ),
                            Err(e) => app.note(LineKind::Error, e),
                        }
                    }
                });
                theme::hint(
                    ui,
                    &format!(
                        "Your file's own product key (PIDKEY) and activation settings are used. \
                         Its SourcePath is set to \\\\{}\\Software\\Office, where Office is \
                         downloaded and the PCs install from.",
                        app.cfg.server_name
                    ),
                );
            } else {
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
            }
            let usable = !matches!(status, Some(Err(_)));
            if theme::primary_button(
                ui,
                !busy && usable,
                "Write configuration and download Office",
            ) {
                let custom = status.is_some();
                let key = app.secrets.office_key.trim().to_ascii_uppercase();
                if !custom && !app.secrets.office_kms && !is_product_key(&key) {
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
                    if !custom && !app.secrets.office_kms {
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
            rapid_typing_steps_hint(ui, &folder, &app.cfg.admin_user);
            ui.add_space(theme::space::XS);
            let stage = rapid_typing_stage(app);
            rapid_typing_checklist(ui, stage, &folder);
            ui.add_space(theme::space::XS);
            if let Some(next) = rapid_typing_next_message(stage) {
                theme::callout(ui, Tone::Warning, next);
                ui.add_space(theme::space::XS);
            }
            rapid_typing_buttons(app, ui, stage, busy);
            theme::hint(
                ui,
                "After updating RapidTyping, click the button again so the new program files are \
                 protected too. This card notices an update by itself.",
            );
        },
    );
}

fn rapid_typing_steps_hint(ui: &mut Ui, folder: &str, admin_user: &str) {
    theme::hint(
        ui,
        &format!(
            "1. Click the button below: it makes the folder and the share.\n\
             2. Install RapidTyping on this server into {folder} and tick \"Multi-user \
             installation\".\n\
             3. Open RapidTyping once, signed in as {admin_user}. The first account it creates is \
             the teacher's administrator account: give it a password before any student \
             opens RapidTyping.\n\
             4. Click the button again: students get access and the program files are \
             protected.\n\
             5. On the Programs page, apply the rules again (audit or enforce) so students \
             may start it. The PCs get the shortcut at their next restart."
        ),
    );
}

fn rapid_typing_checklist(ui: &mut Ui, stage: RapidTypingStage, folder: &str) {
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
}

fn rapid_typing_next_message(stage: RapidTypingStage) -> Option<&'static str> {
    match stage {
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
    }
}

fn rapid_typing_buttons(app: &mut LabApp, ui: &mut Ui, stage: RapidTypingStage, busy: bool) {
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
}

fn is_product_key(key: &str) -> bool {
    let parts: Vec<&str> = key.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .all(|p| p.len() == 5 && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn installer_task(title: &str, path: &str) -> Result<PendingTask, String> {
    let trimmed = path.trim();
    if trimmed.contains('"') {
        return Err(format!("{title}: path cannot contain double quotes."));
    }
    let file = Path::new(trimmed);
    if !file.is_file() {
        return Err(format!("{title}: file not found: {trimmed}"));
    }
    let ext = file.extension().and_then(|e| e.to_str());
    let body = if ext.is_some_and(|e| e.eq_ignore_ascii_case("msi")) {
        format!(
            "$msi = {}\n\
             $p = Start-Process -FilePath msiexec.exe -ArgumentList ('/i \"{{0}}\"' -f $msi) -Wait -PassThru\n\
             Write-Output ('Installer finished, exit code ' + $p.ExitCode)",
            ps_quote(trimmed)
        )
    } else if ext.is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        format!(
            "$p = Start-Process -FilePath {} -Wait -PassThru\n\
             Write-Output ('Installer finished, exit code ' + $p.ExitCode)",
            ps_quote(trimmed)
        )
    } else {
        return Err(format!("{title}: choose an .msi or .exe file."));
    };
    Ok(plain_task(title, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_command_uses_the_server_address() {
        let cfg = LabConfig::default();
        assert_eq!(join_command(&cfg), "irm 192.168.10.10/join | iex");
    }

    #[test]
    fn product_keys() {
        assert!(is_product_key("ABCDE-12345-FGHIJ-67890-KLMNO"));
        assert!(!is_product_key("ABCDE-12345"));
        assert!(!is_product_key("XXXXX-XXXXX-XXXXX-XXXXX-XXXX!"));
    }

    #[test]
    fn installer_task_quotes_msi_with_double_quotes_and_escapes_apostrophes() {
        let dir = std::env::temp_dir().join(format!(
            "lab-manager-setup-installer-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("Teacher's Installers");
        std::fs::create_dir_all(&sub).unwrap();
        let msi = sub.join("mysql-installer-community.msi");
        let exe = sub.join("veyon setup.exe");
        std::fs::write(&msi, b"msi").unwrap();
        std::fs::write(&exe, b"exe").unwrap();

        let msi_task = installer_task("Run MySQL installer", &msi.to_string_lossy()).unwrap();
        assert!(
            msi_task.body.contains("Teacher''s Installers"),
            "PowerShell literal must escape apostrophes: {}",
            msi_task.body
        );
        assert!(
            msi_task
                .body
                .contains("-ArgumentList ('/i \"{0}\"' -f $msi)"),
            "msiexec must receive double-quoted path via -f: {}",
            msi_task.body
        );

        let exe_task = installer_task("Run Veyon installer", &exe.to_string_lossy()).unwrap();
        assert!(exe_task.body.contains("Start-Process -FilePath '"));
        assert!(installer_task("Bad quote", "C:\\bad\"path.msi").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

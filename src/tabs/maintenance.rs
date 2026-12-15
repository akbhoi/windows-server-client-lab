//! The Maintenance tab: monthly Windows updates, MySQL database resets and JoinPC / Veyon helpers.

use super::{
    env, filter_back_on_task, open_join_kit, password_field, plain_task, update_progress_body,
};
use crate::runner::{ps_quote, TaskKind};
use crate::theme;
use crate::validate;
use crate::{After, LabApp};
use eframe::egui::{self, Ui};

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

/// When lab PCs restart after Windows updates (`Start-LabWindowsUpdate.ps1 -Restart`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateRestart {
    At,
    Now,
    Never,
}

impl UpdateRestart {
    fn arg(self) -> &'static str {
        match self {
            UpdateRestart::At => "At",
            UpdateRestart::Now => "Now",
            UpdateRestart::Never => "Never",
        }
    }
}

/// What the Maintenance page remembers while it is open.
#[derive(Debug)]
pub struct MaintenancePage {
    pub restart: UpdateRestart,
    /// `HH:MM`, used when `restart` is `At`.
    pub restart_at: String,
}

impl Default for MaintenancePage {
    fn default() -> Self {
        MaintenancePage {
            restart: UpdateRestart::At,
            restart_at: "16:00".into(),
        }
    }
}

/// The arguments of `Start-LabWindowsUpdate.ps1` for the chosen restart, or why they are not valid.
pub(crate) fn update_args(page: &MaintenancePage) -> Result<String, &'static str> {
    match page.restart {
        UpdateRestart::At if !validate::is_clock_time(page.restart_at.trim()) => {
            Err("Write the restart time like 16:00.")
        }
        UpdateRestart::At => Ok(format!("-Restart At -RestartAt {}", page.restart_at.trim())),
        other => Ok(format!("-Restart {}", other.arg())),
    }
}

fn maintenance_updates(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "Windows updates, once a month",
        "The web filter stays on: it always lets the Windows Update servers through, so students \
         get no open internet while the PCs update.",
        |ui| {
            ui.label("Restart the PCs when an update needs it:");
            ui.horizontal(|ui| {
                theme::choice(
                    ui,
                    &mut app.maintenance.restart,
                    &[
                        (UpdateRestart::At, "At a set time"),
                        (UpdateRestart::Now, "Straight away"),
                        (UpdateRestart::Never, "Only when I restart them"),
                    ],
                );
                if app.maintenance.restart == UpdateRestart::At {
                    ui.add(theme::field(&mut app.maintenance.restart_at, 70.0));
                }
            });
            let args = update_args(&app.maintenance);
            if let Err(problem) = args {
                theme::callout(ui, theme::Tone::Error, problem);
            }
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, !busy && args.is_ok(), "Start updates on all PCs") {
                    if let Ok(args) = &args {
                        let task = app.script_task(
                            "Windows updates",
                            "Start-LabWindowsUpdate.ps1",
                            args,
                        );
                        let when = match app.maintenance.restart {
                            UpdateRestart::At => format!(
                                "PCs that need a restart restart at {} (tomorrow if that time has passed).",
                                app.maintenance.restart_at.trim()
                            ),
                            UpdateRestart::Now => {
                                "PCs restart as soon as their updates are installed, also during a lesson."
                                    .into()
                            }
                            UpdateRestart::Never => {
                                "PCs wait until you restart them from the PCs page.".into()
                            }
                        };
                        app.ask(
                            "Start Windows updates on all PCs?",
                            "Start updates",
                            &format!("The web filter stays on. {when}"),
                            None,
                            task,
                        );
                    }
                }
                if theme::button(ui, !app.runner.query_busy(), "Show update progress") {
                    let mut task = plain_task("Update progress", update_progress_body(&app.cfg));
                    task.kind = TaskKind::Query;
                    app.start(task);
                }
            });
            theme::hint(
                ui,
                "Run it again after the PCs restart, until every PC says \"up to date\". The PCs \
                 page shows each PC's last update line after \"Refresh status\".",
            );
            theme::disclosure(
                ui,
                "updates-filter-off",
                "If updates do not download with the filter on",
                |ui| {
                    theme::hint(
                        ui,
                        "The old way: the web filter is switched off for the whole lab while \
                         updates run. Do it only when no class is in, and turn the filter back on \
                         afterwards.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        if theme::danger_button(
                            ui,
                            !busy && args.is_ok(),
                            "Turn the filter off and start updates",
                        ) {
                            if let Ok(args) = &args {
                                let body = format!(
                                    "& {} -Mode Off\n& {} {args}",
                                    ps_quote(&app.script_path("Set-LabWebFilter.ps1")),
                                    ps_quote(&app.script_path("Start-LabWindowsUpdate.ps1"))
                                );
                                let mut task = plain_task("Windows updates (filter off)", body);
                                task.after = Some(After::FilterOffForUpdates);
                                app.ask(
                                    "Turn the web filter off and start updates?",
                                    "Turn the filter off and update",
                                    "Students get the open internet until you press \"Turn the filter back on\".",
                                    None,
                                    task,
                                );
                            }
                        }
                        if theme::button(ui, !busy, "Turn the filter back on") {
                            let task = filter_back_on_task(app);
                            app.start(task);
                        }
                    });
                },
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
        ui.horizontal_wrapped(|ui| {
            if theme::button(
                ui,
                true,
                &format!(
                    "{}  Open the JoinPC folder (new or replaced PC)",
                    theme::icon::FOLDER
                ),
            ) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_restart_arguments() {
        let mut page = MaintenancePage::default();
        assert_eq!(update_args(&page).unwrap(), "-Restart At -RestartAt 16:00");
        page.restart_at = " 7:00".into();
        assert!(update_args(&page).is_err());
        page.restart = UpdateRestart::Now;
        assert_eq!(update_args(&page).unwrap(), "-Restart Now");
        page.restart = UpdateRestart::Never;
        assert_eq!(update_args(&page).unwrap(), "-Restart Never");
    }
}

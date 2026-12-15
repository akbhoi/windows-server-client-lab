//! The Maintenance tab: MySQL database resets and JoinPC / Veyon helpers.

use super::{env, open_join_kit, password_field};
use crate::theme;
use crate::LabApp;
use eframe::egui::{self, Ui};

pub fn maintenance(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(ui, "Maintenance", "Databases and the occasional clean-up.");
    maintenance_mysql(app, ui);
    maintenance_other(app, ui);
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

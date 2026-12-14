//! The Maintenance tab: monthly Windows updates, MySQL database resets and JoinPC / Veyon helpers.

use super::{
    env, filter_back_on_task, open_join_kit, password_field, plain_task, update_progress_body,
};
use crate::runner::{ps_quote, TaskKind};
use crate::theme;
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

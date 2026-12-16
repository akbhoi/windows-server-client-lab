//! The Updates tab: Windows updates now, the monthly schedule the background service runs,
//! and what the service has done.

use super::{filter_back_on_task, plain_task, update_progress_body};
use crate::runner::{ps_quote, TaskKind};
use crate::schedule::{
    describe_time, MonthDay, Schedules, UpdateSchedule, WEEKDAY_NAMES, WEEK_NAMES,
};
use crate::service;
use crate::theme;
use crate::validate;
use crate::{After, LabApp};
use eframe::egui::{self, RichText, Ui};
use std::time::{Duration, Instant};

/// How often the page re-reads the activity log and the service heartbeat while it is open.
const REFRESH: Duration = Duration::from_secs(5);
/// How often the sidebar re-reads the service heartbeat.
const SERVICE_CHECK: Duration = Duration::from_secs(30);
/// Lines of the activity log shown.
const ACTIVITY_LINES: usize = 12;

pub fn updates(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Updates",
        "Windows updates for the lab PCs: now, or by themselves once a month.",
    );
    app.updates.refresh();
    updates_now(app, ui);
    updates_schedule(app, ui);
    updates_activity(app, ui);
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

/// What the Updates page remembers while the app is open.
#[derive(Debug)]
pub struct UpdatesPage {
    pub restart: UpdateRestart,
    /// `HH:MM`, used when `restart` is `At`.
    pub restart_at: String,
    /// The schedule as shown (with unsaved changes) and as saved; `None` until first read.
    schedule: Option<(UpdateSchedule, UpdateSchedule)>,
    /// Why the saved schedule could not be read or written.
    schedule_error: Option<String>,
    /// "Only these" PCs is chosen for the schedule; `None` until the schedule is first shown.
    only_pcs: Option<bool>,
    service_running: bool,
    service_checked: Option<Instant>,
    activity: Result<Vec<String>, String>,
    refreshed: Option<Instant>,
}

impl Default for UpdatesPage {
    fn default() -> Self {
        UpdatesPage {
            restart: UpdateRestart::At,
            restart_at: "16:00".into(),
            schedule: None,
            schedule_error: None,
            only_pcs: None,
            service_running: false,
            service_checked: None,
            activity: Ok(Vec::new()),
            refreshed: None,
        }
    }
}

impl UpdatesPage {
    /// Reads the saved schedule once, and the activity log and service state every few seconds.
    fn refresh(&mut self) {
        if self.schedule.is_none() {
            match Schedules::load() {
                Ok(saved) => self.schedule = Some((saved.updates.clone(), saved.updates)),
                Err(e) => {
                    self.schedule_error = Some(e);
                    let defaults = UpdateSchedule::default();
                    self.schedule = Some((defaults.clone(), defaults));
                }
            }
        }
        if self.refreshed.is_none_or(|at| at.elapsed() >= REFRESH) {
            self.service_running = service::is_running();
            self.service_checked = Some(Instant::now());
            self.activity = service::recent_activity(ACTIVITY_LINES);
            self.refreshed = Some(Instant::now());
        }
    }

    /// True when the background service answered in the last few minutes (for the sidebar).
    pub fn service_running(&mut self) -> bool {
        if self
            .service_checked
            .is_none_or(|at| at.elapsed() >= SERVICE_CHECK)
        {
            self.service_running = service::is_running();
            self.service_checked = Some(Instant::now());
        }
        self.service_running
    }
}

/// The arguments of `Start-LabWindowsUpdate.ps1` for the chosen restart, or why they are not valid.
pub(crate) fn update_args(page: &UpdatesPage) -> Result<String, &'static str> {
    match page.restart {
        UpdateRestart::At if !validate::is_clock_time(page.restart_at.trim()) => {
            Err("Write the restart time like 16:00.")
        }
        UpdateRestart::At => Ok(format!("-Restart At -RestartAt {}", page.restart_at.trim())),
        other => Ok(format!("-Restart {}", other.arg())),
    }
}

fn updates_now(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::card(
        ui,
        None,
        "Start updates now",
        "The web filter stays on: it always lets the Windows Update servers through, so students \
         get no open internet while the PCs update.",
        |ui| {
            ui.label("Restart the PCs when an update needs it:");
            ui.horizontal(|ui| {
                theme::choice(
                    ui,
                    &mut app.updates.restart,
                    &[
                        (UpdateRestart::At, "At a set time"),
                        (UpdateRestart::Now, "Straight away"),
                        (UpdateRestart::Never, "Only when I restart them"),
                    ],
                );
                if app.updates.restart == UpdateRestart::At {
                    ui.add(theme::field(&mut app.updates.restart_at, 70.0));
                }
            });
            let args = update_args(&app.updates);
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
                        let when = match app.updates.restart {
                            UpdateRestart::At => format!(
                                "PCs that need a restart restart at {} (tomorrow if that time has passed).",
                                app.updates.restart_at.trim()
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

fn updates_schedule(app: &mut LabApp, ui: &mut Ui) {
    let pc_names = app.cfg.pc_names();
    let running = app.updates.service_running;
    let mut save = false;
    let mut undo = false;
    theme::card(
        ui,
        None,
        "Every month, by themselves",
        "The Lab Manager service on the server starts the updates at the time you choose, also \
         when nobody is signed in. The web filter stays on.",
        |ui| {
            if let Some(problem) = &app.updates.schedule_error {
                theme::callout(
                    ui,
                    theme::Tone::Error,
                    &format!("The saved schedule could not be read or saved: {problem}"),
                );
            }
            let Some((schedule, saved)) = app.updates.schedule.as_mut() else {
                return;
            };
            let only = app
                .updates
                .only_pcs
                .get_or_insert(!schedule.computers.is_empty());
            ui.checkbox(
                &mut schedule.enabled,
                "Start Windows updates by themselves once a month",
            );
            ui.add_enabled_ui(schedule.enabled, |ui| {
                schedule_fields(ui, schedule, &pc_names, only);
            });
            let problem = schedule.problem().or_else(|| {
                (*only && schedule.computers.is_empty())
                    .then_some("Tick at least one PC, or choose All lab PCs.")
            });
            if let Some(problem) = problem {
                theme::callout(ui, theme::Tone::Error, problem);
            } else if schedule.enabled && schedule.computers.is_empty() && pc_names.is_empty() {
                theme::callout(ui, theme::Tone::Error, "The lab has no PCs in Settings.");
            }
            if saved.enabled {
                let now = chrono::Local::now().naive_local();
                if let Some(next) = saved.next_after(now) {
                    theme::status_line(ui, true, &format!("Next run: {}.", describe_time(next)));
                }
                if !running {
                    theme::callout(
                        ui,
                        theme::Tone::Warning,
                        "The Lab Manager service is not running on this server, so the saved \
                         schedule does nothing yet. Install Lab Manager with its setup program \
                         (or the page \"Install Lab Manager\" in the setup wizard), which also installs the \
                         service.",
                    );
                }
            }
            let changed = schedule != saved;
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, changed && problem.is_none(), "Save the schedule") {
                    save = true;
                }
                if changed && theme::button(ui, true, "Undo the changes") {
                    undo = true;
                }
            });
            theme::hint(
                ui,
                &format!(
                    "Times are the server's clock. A run the server misses (switched off at that \
                     time) still starts up to {} hours late, otherwise it waits for the next month. \
                     The service also uses the server's computer account on the PCs: run the \
                     setup step \"Group Policy\" once after installing this version.",
                    crate::schedule::GRACE_HOURS
                ),
            );
        },
    );
    if undo {
        if let Some((schedule, saved)) = app.updates.schedule.as_mut() {
            *schedule = saved.clone();
        }
        app.updates.only_pcs = None;
    }
    if save {
        save_schedule(app);
    }
}

fn save_schedule(app: &mut LabApp) {
    let Some((schedule, _)) = app.updates.schedule.clone() else {
        return;
    };
    // Keep any other jobs in the file as they are.
    let result = Schedules::load().and_then(|mut all| {
        all.updates = schedule.clone();
        all.save()
    });
    match result {
        Ok(()) => {
            app.updates.schedule_error = None;
            app.updates.schedule = Some((schedule.clone(), schedule.clone()));
            let text = if schedule.enabled {
                format!(
                    "Schedule saved: updates start on {} of every month at {}.",
                    schedule.day.describe(),
                    schedule.time.trim()
                )
            } else {
                "Schedule saved: no monthly updates.".to_string()
            };
            app.push_flash(theme::Tone::Success, text);
        }
        Err(e) => {
            app.updates.schedule_error = Some(e.clone());
            app.push_flash(
                theme::Tone::Error,
                format!("The schedule was not saved: {e}"),
            );
        }
    }
}

fn schedule_fields(
    ui: &mut Ui,
    schedule: &mut UpdateSchedule,
    pc_names: &[String],
    only: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("On");
        let by_weekday = matches!(schedule.day, MonthDay::Weekday { .. });
        let mut kind = usize::from(!by_weekday);
        if let Some(chosen) = theme::segmented(ui, true, &["a weekday", "a date"], Some(kind)) {
            kind = chosen;
        }
        match (kind, schedule.day) {
            (0, MonthDay::Date { .. }) => {
                schedule.day = MonthDay::Weekday {
                    week: 3,
                    weekday: 1,
                };
            }
            (1, MonthDay::Weekday { .. }) => schedule.day = MonthDay::Date { day: 15 },
            _ => {}
        }
        match &mut schedule.day {
            MonthDay::Weekday { week, weekday } => {
                ui.label("the");
                egui::ComboBox::from_id_salt("updates-week")
                    .selected_text(WEEK_NAMES[usize::from((*week).clamp(1, 5)) - 1])
                    .show_ui(ui, |ui| {
                        for (i, name) in WEEK_NAMES.iter().enumerate() {
                            ui.selectable_value(week, u8::try_from(i + 1).unwrap_or(1), *name);
                        }
                    });
                egui::ComboBox::from_id_salt("updates-weekday")
                    .selected_text(WEEKDAY_NAMES[usize::from((*weekday).min(6))])
                    .show_ui(ui, |ui| {
                        for (i, name) in WEEKDAY_NAMES.iter().enumerate() {
                            ui.selectable_value(weekday, u8::try_from(i).unwrap_or(0), *name);
                        }
                    });
            }
            MonthDay::Date { day } => {
                ui.label("day");
                ui.add(egui::DragValue::new(day).range(1..=28));
            }
        }
        ui.label("of every month, at");
        ui.add(theme::field(&mut schedule.time, 70.0));
    });
    ui.add_space(theme::space::XS);
    ui.horizontal_wrapped(|ui| {
        ui.label("Which PCs:");
        let mut all = !*only;
        if theme::choice(
            ui,
            &mut all,
            &[(true, "All lab PCs"), (false, "Only these")],
        ) {
            *only = !all;
            schedule.computers = if all { Vec::new() } else { pc_names.to_vec() };
        }
    });
    if *only {
        ui.horizontal(|ui| {
            if theme::button(ui, schedule.computers.len() < pc_names.len(), "Select all") {
                schedule.computers = pc_names.to_vec();
            }
            if theme::button(ui, !schedule.computers.is_empty(), "Clear") {
                schedule.computers.clear();
            }
            theme::hint(
                ui,
                &format!(
                    "{} of {} PCs chosen",
                    schedule.computers.len(),
                    pc_names.len()
                ),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for name in pc_names {
                let mut on = schedule.computers.contains(name);
                if ui.checkbox(&mut on, name.as_str()).changed() {
                    if on {
                        schedule.computers.push(name.clone());
                    } else {
                        schedule.computers.retain(|n| n != name);
                    }
                    // Keep the lab's order, so the saved file does not change by clicking order.
                    schedule
                        .computers
                        .sort_by_key(|n| pc_names.iter().position(|p| p == n));
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Restart the PCs when an update needs it:");
        let mut restart = match schedule.restart.as_str() {
            "Now" => UpdateRestart::Now,
            "Never" => UpdateRestart::Never,
            _ => UpdateRestart::At,
        };
        if theme::choice(
            ui,
            &mut restart,
            &[
                (UpdateRestart::At, "At a set time"),
                (UpdateRestart::Now, "Straight away"),
                (UpdateRestart::Never, "Only when I restart them"),
            ],
        ) {
            schedule.restart = restart.arg().to_string();
        }
        if restart == UpdateRestart::At {
            ui.add(theme::field(&mut schedule.restart_at, 70.0));
        }
    });
    ui.checkbox(
        &mut schedule.wake_first,
        format!(
            "Switch the PCs on first ({} minutes before the updates start)",
            crate::schedule::WAKE_WAIT_MINUTES
        ),
    );
    ui.checkbox(
        &mut schedule.second_round,
        format!(
            "Start the updates again {} minutes later (some updates appear only after others)",
            crate::schedule::SECOND_ROUND_MINUTES
        ),
    );
    ui.checkbox(
        &mut schedule.include_server,
        "Update the server too (it restarts like the PCs)",
    );
}

fn updates_activity(app: &mut LabApp, ui: &mut Ui) {
    let running = app.updates.service_running;
    theme::card(
        ui,
        None,
        "What the service did",
        "The newest first. The full output of each run is in the Logs folder next to it.",
        |ui| {
            theme::status_line(
                ui,
                running,
                if running {
                    "The Lab Manager service is running."
                } else {
                    "The Lab Manager service is not running."
                },
            );
            ui.add_space(theme::space::XS);
            match &app.updates.activity {
                Err(e) => theme::callout(ui, theme::Tone::Error, e),
                Ok(lines) if lines.is_empty() => {
                    theme::empty_state(ui, theme::icon::LOG, "Nothing yet.");
                }
                Ok(lines) => {
                    for line in lines {
                        ui.label(
                            RichText::new(line).font(egui::FontId::monospace(theme::text::SMALL)),
                        );
                    }
                }
            }
            theme::hint(
                ui,
                &format!("Log: {}", service::activity_log_path().display()),
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_restart_arguments() {
        let mut page = UpdatesPage::default();
        assert_eq!(update_args(&page).unwrap(), "-Restart At -RestartAt 16:00");
        page.restart_at = " 7:00".into();
        assert!(update_args(&page).is_err());
        page.restart = UpdateRestart::Now;
        assert_eq!(update_args(&page).unwrap(), "-Restart Now");
        page.restart = UpdateRestart::Never;
        assert_eq!(update_args(&page).unwrap(), "-Restart Never");
    }
}

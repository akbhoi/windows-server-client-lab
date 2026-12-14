//! The Printers page: share a printer that is plugged into the server (USB cable) with the lab
//! PCs, and look after its print queue.
//!
//! `Set-LabPrinter.ps1` does the work on the server and ends every action with a
//! `LABPRINTERS:{json}` line (the printers, their sharing, student permission and queue), which
//! this page shows. Sharing records the printer in `Config\printers.json`; the startup script
//! installs its driver and adds it to each lab PC at the next restart (`Sync-LabPrinters`).

use crate::runner::{ps_quote, LineKind, TaskKind};
use crate::theme::{self, Tone};
use crate::{validate, LabApp, PendingTask, Tab};
use eframe::egui::{self, RichText, Ui};
use serde::Deserialize;
use std::time::{Duration, Instant};

pub const SCRIPT: &str = "Set-LabPrinter.ps1";
/// Arguments of the read-only list; also in `READ_ONLY_SCRIPTS` (lib.rs).
pub const LIST_ARGS: &str = "-Action List";
pub const PRINTERS_PREFIX: &str = "LABPRINTERS:";
/// How often the page reads the queue again while it is open.
const REFRESH: Duration = Duration::from_secs(15);
/// The share name offered for a printer that is not shared yet.
const DEFAULT_SHARE_NAME: &str = "LabPrinter";
/// Width of the document name in the print queue; longer names end in "..." (full name on hover).
const DOCUMENT_WIDTH: f32 = 300.0;

/// What `Set-LabPrinter.ps1` reported.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct ServerPrinters {
    pub server: String,
    #[serde(default, deserialize_with = "one_or_many")]
    pub printers: Vec<Printer>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Printer {
    pub name: String,
    /// Get-Printer's PrinterStatus, e.g. "Normal", "Paused", "PaperOut".
    pub status: String,
    /// "USB cable", "Network" or the port name.
    pub connection: String,
    pub driver_name: String,
    /// 3 or 4; 0 when no 64-bit driver was found.
    pub driver_version: u32,
    /// The PCs can install the driver (a copy of its package, or a driver Windows has built in).
    pub driver_ready: bool,
    #[serde(default)]
    pub driver_note: String,
    pub shared: bool,
    #[serde(default)]
    pub share_name: String,
    pub students_can_print: bool,
    /// Listed in printers.json and switched on: the PCs add it at their next restart.
    pub on_lab_pcs: bool,
    /// The students' default printer on the lab PCs.
    pub default: bool,
    #[serde(default, deserialize_with = "one_or_many")]
    pub jobs: Vec<PrintJob>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct PrintJob {
    pub id: u32,
    pub document: String,
    /// The PC the document came from, e.g. "LAB-07".
    #[serde(default)]
    pub pc: String,
    #[serde(default)]
    pub pages: u32,
    #[serde(default)]
    pub job_status: String,
    /// "HH:mm" on the server.
    #[serde(default)]
    pub submitted: String,
}

/// ConvertTo-Json in Windows PowerShell can write a one-item list as the item itself and an
/// empty one as null: accept all three.
fn one_or_many<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany<T> {
        Many(Vec<T>),
        One(T),
    }
    Ok(match Option::<OneOrMany<T>>::deserialize(de)? {
        None => Vec::new(),
        Some(OneOrMany::One(item)) => vec![item],
        Some(OneOrMany::Many(list)) => list,
    })
}

/// The printers in the last `LABPRINTERS:` line of a task's output.
pub fn parse_printers(output: &[String]) -> Result<ServerPrinters, String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.starts_with(PRINTERS_PREFIX))
        .ok_or("the result line is missing")?;
    serde_json::from_str(&line[PRINTERS_PREFIX.len()..]).map_err(|e| e.to_string())
}

/// The printer's state in words for a teacher, and whether it is a problem.
pub fn status_text(status: &str) -> (&str, bool) {
    // A printer can report several states at once ("Paused, PaperOut"): the first one counts.
    let first = status.split(',').next().unwrap_or("").trim();
    match first {
        "" | "Normal" => ("Ready", false),
        "Paused" => ("Paused", true),
        "Printing" | "Processing" | "Busy" | "IOActive" => ("Printing", false),
        "WarmingUp" | "Initialization" | "Waiting" => ("Getting ready", false),
        "PowerSave" => ("Sleeping", false),
        "TonerLow" => ("Toner low", true),
        "NoToner" => ("No toner", true),
        "PaperJam" => ("Paper jam", true),
        "PaperOut" => ("Out of paper", true),
        "PaperProblem" => ("Paper problem", true),
        "ManualFeed" => ("Waiting for paper to be fed by hand", true),
        "DoorOpen" => ("A door is open", true),
        "OutputBinFull" => ("Output tray full", true),
        "Offline" | "NotAvailable" => ("Offline", true),
        "UserIntervention" | "PagePunt" | "OutOfMemory" => ("Needs attention", true),
        "Error" => ("Error", true),
        other => (other, true),
    }
}

/// The share name offered for a printer that is not shared yet: `LabPrinter`, or the printer's
/// own name in letters and digits when another printer already uses that.
pub fn suggested_share_name(state: &ServerPrinters, printer: &str) -> String {
    let taken = |name: &str| {
        state
            .printers
            .iter()
            .any(|p| p.shared && p.name != printer && p.share_name.eq_ignore_ascii_case(name))
    };
    if !taken(DEFAULT_SHARE_NAME) {
        return DEFAULT_SHARE_NAME.to_string();
    }
    let own: String = printer
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(validate::SHARE_NAME_MAX)
        .collect();
    if own.is_empty() || taken(&own) {
        String::new()
    } else {
        own
    }
}

/// State of the page that is not on the server.
#[derive(Default)]
pub struct PrintersPage {
    pub state: Option<ServerPrinters>,
    /// The printer chosen in the list (its name on the server).
    selected: Option<String>,
    /// The share name typed for the chosen printer, and which printer it belongs to.
    share_input: (String, String),
    refreshed: Option<Instant>,
    /// A background read failed: no more until Refresh is pressed.
    paused: bool,
}

impl PrintersPage {
    /// The chosen printer: the one clicked, otherwise the first shared one, otherwise the first.
    fn chosen<'a>(&self, state: &'a ServerPrinters) -> Option<&'a Printer> {
        let clicked = self
            .selected
            .as_ref()
            .and_then(|name| state.printers.iter().find(|p| &p.name == name));
        clicked
            .or_else(|| state.printers.iter().find(|p| p.shared))
            .or_else(|| state.printers.first())
    }
}

/// A task that runs Set-LabPrinter.ps1; its `LABPRINTERS:` line refreshes the page.
fn printer_task(app: &LabApp, title: &str, args: &str) -> PendingTask {
    let mut task = app.script_task(title, SCRIPT, args);
    task.kind = TaskKind::Printers;
    task
}

fn action_task(app: &LabApp, title: &str, action: &str, printer: &str, extra: &str) -> PendingTask {
    let args = format!("-Action {action} -Name {}{extra}", ps_quote(printer));
    printer_task(app, title, &args)
}

/// Reads the printers when the page opens, then every `REFRESH` while it stays open.
fn auto_refresh(app: &mut LabApp, ui: &Ui) {
    if app.saved_cfg.is_none() || app.printers.paused || app.runner.query_busy() {
        return;
    }
    let due = app
        .printers
        .refreshed
        .is_none_or(|when| when.elapsed() >= REFRESH);
    if due {
        let task = printer_task(app, "Read the printers", LIST_ARGS);
        if app.start_quiet(task) {
            app.printers.refreshed = Some(Instant::now());
        }
    } else if let Some(when) = app.printers.refreshed {
        ui.ctx()
            .request_repaint_after(REFRESH.saturating_sub(when.elapsed()));
    }
}

/// Handles the end of a Set-LabPrinter.ps1 task (lib.rs `finished`).
pub fn finished(app: &mut LabApp, done: &crate::runner::FinishedTask) {
    if done.quiet && !done.success {
        app.printers.paused = true;
        app.note(
            LineKind::Info,
            "The Printers page stops reading the queue by itself until you press Refresh.",
        );
    }
    match parse_printers(&done.output) {
        Ok(state) => {
            app.printers.state = Some(state);
            app.printers.refreshed = Some(Instant::now());
        }
        // A failed task already reported its error.
        Err(_) if !done.success => {}
        Err(err) => {
            // The same answer would come back every 15 s: stop reading until Refresh is pressed.
            if done.quiet {
                app.printers.paused = true;
            }
            app.note(
                LineKind::Warning,
                format!("Could not read the printers on the server: {err}"),
            );
        }
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    let refresh_task = printer_task(app, "Read the printers", LIST_ARGS);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            theme::page_header(
                ui,
                "Printers",
                "Share the printer that is plugged into the server, so students can print from \
                 every lab PC.",
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if theme::button(ui, app.can_start(&refresh_task), "Refresh") {
                app.printers.paused = false;
                app.printers.refreshed = Some(Instant::now());
                app.start(refresh_task.clone());
            }
        });
    });
    if !app.cfg.scripts_dir().is_dir() {
        theme::callout(
            ui,
            Tone::Info,
            "Printers can be shared once the software share exists: finish setup step 5 \
             (folders and shares) first.",
        );
        return;
    }
    auto_refresh(app, ui);
    let Some(state) = app.printers.state.clone() else {
        theme::empty_state(
            ui,
            theme::icon::PRINTERS,
            "Reading the printers on the server...",
        );
        return;
    };
    let shared = state.printers.iter().filter(|p| p.shared).count();
    if shared > 0 {
        let text = if shared == 1 {
            "1 printer is shared with the lab.".to_string()
        } else {
            format!("{shared} printers are shared with the lab.")
        };
        theme::callout(
            ui,
            Tone::Success,
            &format!("{text} Lab PCs get printer changes at their next restart."),
        );
        ui.add_space(theme::space::M);
    }
    picker(app, ui, &state);
    let Some(printer) = app.printers.chosen(&state).cloned() else {
        return;
    };
    printer_card(app, ui, &state, &printer);
    queue_card(app, ui, &printer);
    footer(app, ui);
}

/// "Printers on the server": one row per printer, a click chooses it.
fn picker(app: &mut LabApp, ui: &mut Ui, state: &ServerPrinters) {
    let chosen = app.printers.chosen(state).map(|p| p.name.clone());
    theme::card(
        ui,
        None,
        "Printers on the server",
        "Choose the printer to share.",
        |ui| {
            if state.printers.is_empty() {
                theme::empty_state(
                    ui,
                    theme::icon::PRINTERS,
                    "No printer is connected to the server. Plug the printer into the server \
                     with its USB cable, install the printer's software from the maker, then \
                     click Refresh.",
                );
                return;
            }
            for printer in &state.printers {
                let sharing = if printer.shared {
                    format!("Shared as {}", printer.share_name)
                } else {
                    "Not shared".to_string()
                };
                let row = theme::TickRow {
                    name: &printer.name,
                    note: &printer.connection,
                    selectable: true,
                    selected: chosen.as_deref() == Some(printer.name.as_str()),
                    problem: (!printer.driver_ready).then_some("driver may not work on the PCs"),
                    locked: Some(&sharing),
                    no_tick: true,
                    ..Default::default()
                }
                .show(ui, &mut true);
                if row.clicked {
                    app.printers.selected = Some(printer.name.clone());
                }
            }
            ui.add_space(theme::space::XS);
            theme::hint(
                ui,
                "Programs that only make files (Microsoft Print to PDF, OneNote, XPS, Fax) are \
                 not listed. Printer missing? Plug it into the server, install its software \
                 from the maker, then click Refresh.",
            );
        },
    );
}

/// The chosen printer: its state, sharing, student permission, default and queue controls.
fn printer_card(app: &mut LabApp, ui: &mut Ui, state: &ServerPrinters, printer: &Printer) {
    let busy = app.runner.is_busy();
    let (status, problem) = status_text(&printer.status);
    let explanation = format!("Connected to the server: {}", printer.connection);
    theme::card(ui, None, &printer.name, &explanation, |ui| {
        ui.horizontal_wrapped(|ui| {
            let (fg, bg) = if problem {
                (theme::AMBER, theme::AMBER_SOFT)
            } else {
                (theme::GREEN, theme::GREEN_SOFT)
            };
            theme::pill(ui, status, fg, bg);
            let version = match printer.driver_version {
                0 => String::new(),
                v => format!(" (version {v})"),
            };
            ui.label(
                RichText::new(format!("Driver: {}{version}", printer.driver_name))
                    .color(theme::MUTED),
            );
            if printer.driver_ready {
                ui.label(RichText::new("Ready for the lab PCs").color(theme::GREEN));
            }
        });
        if !printer.driver_ready && !printer.driver_note.is_empty() {
            ui.add_space(theme::space::S);
            theme::callout(ui, Tone::Warning, &printer.driver_note);
        }
        ui.add_space(theme::space::M);
        if printer.shared {
            shared_controls(app, ui, &state.server, printer, busy);
        } else {
            share_controls(app, ui, state, printer, busy);
        }
        ui.add_space(theme::space::M);
        ui.horizontal_wrapped(|ui| {
            let paused = printer.status.split(',').any(|s| s.trim() == "Paused");
            let (title, action) = if paused {
                ("Resume printing", "Resume")
            } else {
                ("Pause printing", "Pause")
            };
            if theme::button(ui, !busy, title) {
                let task = action_task(app, title, action, &printer.name, "");
                app.start(task);
            }
            if theme::button(ui, !busy, "Print a test page") {
                let task = action_task(app, "Print a test page", "TestPage", &printer.name, "");
                app.start(task);
            }
        });
    });
}

/// A printer that is not shared yet: the share name and the Share button.
fn share_controls(
    app: &mut LabApp,
    ui: &mut Ui,
    state: &ServerPrinters,
    printer: &Printer,
    busy: bool,
) {
    if app.printers.share_input.0 != printer.name {
        let suggested = suggested_share_name(state, &printer.name);
        app.printers.share_input = (printer.name.clone(), suggested);
    }
    let mut share = app.printers.share_input.1.clone();
    let taken = state.printers.iter().any(|p| {
        p.shared && p.name != printer.name && p.share_name.eq_ignore_ascii_case(share.trim())
    });
    let valid = validate::is_printer_share_name(share.trim()) && !taken;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Share name").color(theme::INK));
        ui.add(theme::field(&mut share, theme::FIELD_SHORT));
        let enabled = !busy && valid && printer.driver_ready;
        if theme::primary_button(ui, enabled, "Share with the lab PCs") {
            let args = format!(" -ShareName {}", ps_quote(share.trim()));
            let task = action_task(app, "Share the printer", "Share", &printer.name, &args);
            app.start(task);
        }
    });
    if taken {
        theme::hint(ui, "Another printer already uses this share name.");
    } else if !valid {
        theme::hint(
            ui,
            "Use letters, digits, dot, dash or underscore, no spaces (at most 80).",
        );
    } else if !printer.driver_ready {
        theme::hint(ui, "Fix the driver first: the PCs could not install it.");
    } else {
        theme::hint(
            ui,
            "Only lab accounts may print. Lab PCs add the printer at their next restart.",
        );
    }
    app.printers.share_input.1 = share;
}

/// A shared printer: its address, stop sharing, students may print, default printer.
fn shared_controls(app: &mut LabApp, ui: &mut Ui, server: &str, printer: &Printer, busy: bool) {
    let path = format!(r"\\{server}\{}", printer.share_name);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Address on the network").color(theme::INK));
        ui.label(RichText::new(&path).monospace());
        if theme::button(ui, true, "Copy") {
            ui.ctx().copy_text(path.clone());
        }
        if theme::danger_button(ui, !busy, "Stop sharing") {
            let task = action_task(
                app,
                "Stop sharing the printer",
                "Unshare",
                &printer.name,
                "",
            );
            app.ask(
                "Stop sharing this printer?",
                "Stop sharing",
                &format!(
                    "\"{}\" is removed from every lab PC at its next restart. Students can no \
                     longer print on it. You can share it again at any time.",
                    printer.name
                ),
                None,
                task,
            );
        }
    });
    if !printer.on_lab_pcs {
        theme::hint(
            ui,
            "Shared on the server, but not by Lab Manager: share it again here so the lab PCs \
             add it.",
        );
    }
    ui.add_space(theme::space::S);
    let mut students = printer.students_can_print;
    if ui
        .add_enabled(
            !busy,
            egui::Checkbox::new(&mut students, "Students can print"),
        )
        .changed()
    {
        let extra = format!(" -Allow {}", ps_bool(students));
        let task = action_task(
            app,
            if students {
                "Let students print"
            } else {
                "Stop students printing"
            },
            "Students",
            &printer.name,
            &extra,
        );
        if students {
            app.start(task);
        } else {
            app.ask(
                "Stop students printing?",
                "Stop printing",
                "Students cannot print on this printer until you tick \"Students can print\" \
                 again. Teachers and administrators can still print.",
                None,
                task,
            );
        }
    }
    let mut default = printer.default;
    if ui
        .add_enabled(
            !busy && printer.on_lab_pcs,
            egui::Checkbox::new(&mut default, "Default printer on every lab PC"),
        )
        .changed()
    {
        let extra = format!(" -Allow {}", ps_bool(default));
        let title = if default {
            "Make it the default printer"
        } else {
            "Clear the default printer"
        };
        let task = action_task(app, title, "Default", &printer.name, &extra);
        app.start(task);
    }
}

fn ps_bool(value: bool) -> &'static str {
    if value {
        "$true"
    } else {
        "$false"
    }
}

/// The documents waiting on the chosen printer.
fn queue_card(app: &mut LabApp, ui: &mut Ui, printer: &Printer) {
    let busy = app.runner.is_busy();
    let waiting = match printer.jobs.len() {
        0 => "Nothing is waiting to print.".to_string(),
        1 => "1 document waiting.".to_string(),
        n => format!("{n} documents waiting."),
    };
    theme::card(ui, None, "Print queue", &waiting, |ui| {
        if printer.jobs.is_empty() {
            return;
        }
        if theme::danger_button(ui, !busy, "Cancel all") {
            let task = action_task(app, "Cancel all documents", "CancelAll", &printer.name, "");
            app.ask(
                "Cancel every document?",
                &format!("Cancel {} documents", printer.jobs.len()),
                "Every document waiting on this printer is deleted from the queue. Students \
                 have to print again.",
                None,
                task,
            );
        }
        ui.add_space(theme::space::S);
        egui::Grid::new("print-queue")
            .striped(true)
            .num_columns(6)
            .spacing([theme::space::L, theme::space::S])
            .show(ui, |ui| {
                for heading in ["Document", "From PC", "Pages", "Status", "Sent", ""] {
                    ui.label(
                        RichText::new(heading)
                            .color(theme::MUTED)
                            .size(theme::text::SMALL),
                    );
                }
                ui.end_row();
                for job in &printer.jobs {
                    let size = egui::vec2(DOCUMENT_WIDTH, theme::CONTROL_HEIGHT);
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        ui.set_width(DOCUMENT_WIDTH);
                        ui.add(egui::Label::new(&job.document).truncate())
                            .on_hover_text(&job.document);
                    });
                    ui.label(&job.pc);
                    ui.label(if job.pages == 0 {
                        String::new()
                    } else {
                        job.pages.to_string()
                    });
                    ui.label(if job.job_status.trim().is_empty() {
                        "Waiting"
                    } else {
                        job.job_status.trim()
                    });
                    ui.label(&job.submitted);
                    if theme::button(ui, !busy, "Cancel") {
                        let extra = format!(" -JobId {}", job.id);
                        let task = action_task(
                            app,
                            "Cancel a document",
                            "CancelJob",
                            &printer.name,
                            &extra,
                        );
                        app.start(task);
                    }
                    ui.end_row();
                }
            });
    });
}

fn footer(app: &mut LabApp, ui: &mut Ui) {
    theme::panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Lab PCs get printer changes at their next restart.")
                    .color(theme::INK),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, true, "Go to PCs") {
                    app.show_tab(Tab::Pcs);
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(json: &str) -> Vec<String> {
        vec![
            "Lab Printer: Normal".into(),
            format!("{PRINTERS_PREFIX}{json}"),
        ]
    }

    #[test]
    fn parses_printers_and_jobs() {
        let json = r#"{"Server":"SERVER01","Printers":[{"Name":"Lab Printer","Status":"Normal","Connection":"USB cable","DriverName":"Lab PCL6","DriverVersion":4,"DriverReady":true,"DriverNote":"","Shared":true,"ShareName":"LabPrinter","StudentsCanPrint":true,"OnLabPcs":true,"Default":true,"Jobs":[{"Id":7,"Document":"Notes.pdf","Pc":"LAB-07","Pages":3,"Status":"","JobStatus":"Printing","Submitted":"10:42"},{"Id":8,"Document":"A.odt","Pc":"LAB-12","Pages":1,"Status":"","JobStatus":"","Submitted":"10:43"}]}]}"#;
        let state = parse_printers(&line(json)).unwrap();
        assert_eq!(state.server, "SERVER01");
        let printer = &state.printers[0];
        assert!(printer.shared && printer.default && printer.students_can_print);
        assert_eq!(printer.jobs.len(), 2);
        assert_eq!(printer.jobs[0].pc, "LAB-07");
        assert_eq!(printer.jobs[1].id, 8);
    }

    #[test]
    fn accepts_one_item_and_empty_lists_from_powershell() {
        // One printer and one job come out of Windows PowerShell 5.1 as plain objects.
        let json = r#"{"Server":"SERVER01","Printers":{"Name":"P","Status":"Paused","Connection":"USB cable","DriverName":"D","DriverVersion":3,"DriverReady":false,"DriverNote":"x","Shared":false,"ShareName":"","StudentsCanPrint":false,"OnLabPcs":false,"Default":false,"Jobs":{"Id":1,"Document":"d","Pc":"LAB-01","Pages":2,"Status":"","JobStatus":"","Submitted":""}}}"#;
        let state = parse_printers(&line(json)).unwrap();
        assert_eq!(state.printers.len(), 1);
        assert_eq!(state.printers[0].jobs.len(), 1);
        let empty = parse_printers(&line(r#"{"Server":"SERVER01","Printers":null}"#)).unwrap();
        assert!(empty.printers.is_empty());
        let none = parse_printers(&line(r#"{"Server":"SERVER01","Printers":[]}"#)).unwrap();
        assert!(none.printers.is_empty());
    }

    #[test]
    fn missing_or_broken_result_line_is_an_error() {
        assert!(parse_printers(&["No printer".into()]).is_err());
        assert!(parse_printers(&line("{not json")).is_err());
    }

    #[test]
    fn script_writes_the_keys_the_page_reads() {
        let script = crate::config::SCRIPTS
            .iter()
            .find(|(name, _)| *name == SCRIPT)
            .expect("Set-LabPrinter.ps1 is deployed")
            .1;
        for key in [
            "Server",
            "Printers",
            "Name",
            "Status",
            "Connection",
            "DriverName",
            "DriverVersion",
            "DriverReady",
            "DriverNote",
            "Shared",
            "ShareName",
            "StudentsCanPrint",
            "OnLabPcs",
            "Default",
            "Jobs",
            "Id",
            "Document",
            "Pc",
            "Pages",
            "JobStatus",
            "Submitted",
        ] {
            assert!(script.contains(&format!("{key} =")), "missing {key}");
        }
        assert!(script.contains(PRINTERS_PREFIX));
    }

    #[test]
    fn suggested_share_name_avoids_one_in_use() {
        let printer = |name: &str, share: &str| Printer {
            name: name.into(),
            shared: !share.is_empty(),
            share_name: share.into(),
            ..Default::default()
        };
        let mut state = ServerPrinters {
            server: "SERVER01".into(),
            printers: vec![printer("Lab Printer", ""), printer("Office Colour", "")],
        };
        assert_eq!(suggested_share_name(&state, "Office Colour"), "LabPrinter");
        state.printers[0] = printer("Lab Printer", "labprinter");
        assert_eq!(
            suggested_share_name(&state, "Office Colour"),
            "OfficeColour"
        );
        assert_eq!(suggested_share_name(&state, "Lab Printer"), "LabPrinter");
        assert_eq!(suggested_share_name(&state, "!!"), "");
    }

    #[test]
    fn status_in_plain_words() {
        assert_eq!(status_text("Normal"), ("Ready", false));
        assert_eq!(status_text(""), ("Ready", false));
        assert_eq!(status_text("PaperOut"), ("Out of paper", true));
        assert_eq!(status_text("Paused, PaperOut"), ("Paused", true));
        assert_eq!(status_text("Strange"), ("Strange", true));
    }

    #[test]
    fn chosen_printer_prefers_the_click_then_a_shared_one() {
        let printer = |name: &str, shared: bool| Printer {
            name: name.into(),
            shared,
            ..Default::default()
        };
        let state = ServerPrinters {
            server: "SERVER01".into(),
            printers: vec![printer("A", false), printer("B", true)],
        };
        let mut page = PrintersPage::default();
        assert_eq!(page.chosen(&state).unwrap().name, "B");
        page.selected = Some("A".into());
        assert_eq!(page.chosen(&state).unwrap().name, "A");
        page.selected = Some("gone".into());
        assert_eq!(page.chosen(&state).unwrap().name, "B");
        assert!(page.chosen(&ServerPrinters::default()).is_none());
    }
}

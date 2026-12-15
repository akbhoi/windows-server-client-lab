//! Practical tab: hand out a file to the lab PCs, watch each seat, and collect the work.
//!
//! The window only writes the practical (`practical.json`); the Lab Manager service talks to
//! Lab Client on the PCs, keeps the seats (`practical-status.json`) and collects the files.

use crate::client_link::{self, FileState, EXTENSIONS};
use crate::kit::{self, PcState};
use crate::practical::{self, PracticalDef, PracticalStatus, Seat};
use crate::theme::{self, Tone};
use crate::{service, LabApp};
use chrono::{Local, NaiveDateTime};
use eframe::egui::{self, RichText, Ui};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the page reads the seats again.
const REFRESH: Duration = Duration::from_secs(2);
/// A PC that has not reported for this long counts as not answering.
const QUIET_SECONDS: i64 = 20;

/// What the page remembers.
pub struct PracticalPage {
    title: String,
    blank: bool,
    extension: String,
    start_path: String,
    computers: Vec<String>,
    ends_at: String,
    running: Option<PracticalDef>,
    status: PracticalStatus,
    refreshed: Option<Instant>,
    error: Option<String>,
    confirm: Option<Confirm>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    End,
    Close,
}

impl Default for PracticalPage {
    fn default() -> Self {
        PracticalPage {
            title: String::new(),
            blank: true,
            extension: "docx".into(),
            start_path: String::new(),
            computers: Vec::new(),
            ends_at: String::new(),
            running: None,
            status: PracticalStatus::default(),
            refreshed: None,
            error: None,
            confirm: None,
        }
    }
}

impl PracticalPage {
    fn refresh(&mut self) {
        if self.refreshed.is_some_and(|at| at.elapsed() < REFRESH) {
            return;
        }
        self.refreshed = Some(Instant::now());
        match PracticalDef::load() {
            Ok(def) => self.running = def,
            Err(e) => self.error = Some(e),
        }
        match PracticalStatus::load() {
            Ok(status) => self.status = status,
            Err(e) => self.error = Some(e),
        }
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Practical",
        "Hand out a file to the lab PCs. Each student checks in with Lab Client, works, and \
         submits; the work is collected on the server.",
    );
    app.practical.refresh();
    if !app.updates.service_running() {
        theme::callout(
            ui,
            Tone::Warning,
            "The Lab Manager service is not running on this server. It talks to Lab Client on \
             the PCs, so a practical cannot run without it (see the Updates page).",
        );
        ui.add_space(theme::space::S);
    }
    if let Some(error) = app.practical.error.clone() {
        theme::callout(ui, Tone::Error, &error);
        ui.add_space(theme::space::S);
    }
    match app.practical.running.clone() {
        Some(def) => running(app, ui, &def),
        None => start_form(app, ui),
    }
    confirm_dialog(app, ui);
}

fn start_form(app: &mut LabApp, ui: &mut Ui) {
    let pc_names = app.cfg.pc_names();
    let page = &mut app.practical;
    let mut start = false;
    theme::card(ui, None, "Start a practical", "", |ui| {
        ui.horizontal(|ui| {
            super_label(ui, "Name");
            ui.add(theme::field(&mut page.title, theme::FIELD).hint_text("Spreadsheet 3"));
        });
        ui.horizontal_wrapped(|ui| {
            super_label(ui, "File");
            theme::choice(
                ui,
                &mut page.blank,
                &[(true, "A blank file"), (false, "A starting file")],
            );
        });
        if page.blank {
            ui.horizontal(|ui| {
                super_label(ui, "Kind of file");
                egui::ComboBox::from_id_salt("practical-ext")
                    .selected_text(kind_label(&page.extension))
                    .show_ui(ui, |ui| {
                        for ext in EXTENSIONS {
                            ui.selectable_value(
                                &mut page.extension,
                                ext.to_string(),
                                kind_label(ext),
                            );
                        }
                    });
            });
        } else {
            ui.horizontal(|ui| {
                super_label(ui, "Starting file");
                ui.add(
                    theme::field(&mut page.start_path, theme::FIELD)
                        .hint_text(r"C:\Users\...\Sheet.ods"),
                );
                if cfg!(windows) && theme::button(ui, true, "Choose...") {
                    if let Some(path) = pick_file() {
                        page.start_path = path.to_string_lossy().into_owned();
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            super_label(ui, "Which PCs");
            let mut all = page.computers.is_empty();
            if theme::choice(
                ui,
                &mut all,
                &[(true, "All lab PCs"), (false, "Only these")],
            ) {
                page.computers = if all { Vec::new() } else { pc_names.clone() };
            }
        });
        if !page.computers.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for name in &pc_names {
                    let mut on = page.computers.contains(name);
                    if ui.checkbox(&mut on, name.as_str()).changed() {
                        if on {
                            page.computers.push(name.clone());
                        } else if page.computers.len() > 1 {
                            page.computers.retain(|n| n != name);
                        }
                        page.computers
                            .sort_by_key(|n| pc_names.iter().position(|p| p == n));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            super_label(ui, "Ends at (optional)");
            ui.add(theme::field(&mut page.ends_at, 70.0).hint_text("11:30"));
        });
        let def = draft(page);
        let problem = match &def {
            Ok(def) => def.problem(),
            Err(problem) => Some(*problem),
        };
        if let Some(problem) = problem {
            theme::hint(ui, problem);
        }
        ui.add_space(theme::space::S);
        if theme::primary_button(ui, problem.is_none(), "Start practical") {
            start = true;
        }
        theme::hint(
            ui,
            "Students see the check-in in Lab Client within a few seconds. A PC that is switched \
             on later shows it too.",
        );
    });
    if start {
        if let Err(e) = start_practical(app) {
            app.practical.error = Some(e);
        }
    }
}

fn super_label(ui: &mut Ui, text: &str) {
    crate::tabs::field_label(ui, text);
}

fn kind_label(ext: &str) -> String {
    let name = match ext {
        "docx" => "Word document",
        "xlsx" => "Excel workbook",
        "pptx" => "PowerPoint presentation",
        "odt" => "LibreOffice Writer document",
        "ods" => "LibreOffice Calc spreadsheet",
        "odp" => "LibreOffice Impress presentation",
        "txt" => "Text file",
        "java" => "Java source file",
        "py" => "Python file",
        _ => "File",
    };
    format!("{name} (.{ext})")
}

/// The practical as the form describes it (without id and start time).
fn draft(page: &PracticalPage) -> Result<PracticalDef, &'static str> {
    let (start_file, extension) = if page.blank {
        (String::new(), page.extension.clone())
    } else {
        let path = Path::new(page.start_path.trim());
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if page.start_path.trim().is_empty() {
            return Err("Choose the starting file.");
        }
        if !client_link::is_extension(&ext) {
            return Err("The starting file must be a .docx, .xlsx, .pptx, .odt, .ods, .odp, .txt, .java or .py file.");
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        (name, ext)
    };
    Ok(PracticalDef {
        title: page.title.trim().to_string(),
        start_file,
        extension,
        computers: page.computers.clone(),
        ends_at: page.ends_at.trim().to_string(),
        ..PracticalDef::default()
    })
}

fn start_practical(app: &mut LabApp) -> Result<(), String> {
    let mut def = draft(&app.practical).map_err(str::to_string)?;
    if let Some(problem) = def.problem() {
        return Err(problem.to_string());
    }
    let now = Local::now().naive_local();
    def.id = practical::new_id(&def.title, now);
    def.started = Some(now);
    if !def.start_file.is_empty() {
        let source = PathBuf::from(app.practical.start_path.trim());
        let dir = practical::share_dir(&app.cfg).join(&def.id);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let target = dir.join(&def.start_file);
        std::fs::copy(&source, &target).map_err(|e| {
            format!(
                "cannot copy {} to {}: {e}",
                source.display(),
                target.display()
            )
        })?;
    }
    def.save()?;
    service::log_activity(&format!(
        "Practical \"{}\" started from the window.",
        def.title
    ))?;
    app.practical.running = Some(def);
    app.practical.status = PracticalStatus::default();
    app.practical.refreshed = None;
    app.practical.error = None;
    app.push_flash(
        Tone::Success,
        "Practical started. Students can check in now.".into(),
    );
    Ok(())
}

fn pick_file() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .set_title("Choose the starting file")
            .add_filter("Practical file", &EXTENSIONS)
            .pick_file()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// What a seat shows under its name, and its tile state.
fn seat_view(seat: Option<&Seat>, over: bool, now: NaiveDateTime) -> (PcState, String) {
    let Some(seat) = seat else {
        return (PcState::Off, "Not seen".into());
    };
    let quiet = seat
        .last_seen
        .is_none_or(|t| (now - t).num_seconds() > QUIET_SECONDS);
    if !seat.problem.is_empty() && seat.collected_at.is_none() {
        return (PcState::Problem, "Not collected".into());
    }
    if seat.collected_at.is_some() && (seat.submitted_at.is_some() || over) {
        let text = if seat.open_at_end {
            "Collected (was open)"
        } else {
            "Collected"
        };
        return (PcState::HandedIn, text.into());
    }
    if seat.submitted_at.is_some() {
        return (PcState::HandedIn, "Submitted".into());
    }
    let state = if quiet { PcState::Off } else { PcState::On };
    let text = match (&seat.check_in, seat.file_state) {
        (None, _) => "Not checked in".to_string(),
        (Some(_), FileState::Open) => "Working".into(),
        (Some(_), FileState::Saved) if !seat.saved_at.is_empty() => {
            format!("Saved {}", seat.saved_at)
        }
        (Some(_), _) => "Checked in".into(),
    };
    (state, text)
}

fn running(app: &mut LabApp, ui: &mut Ui, def: &PracticalDef) {
    let now = Local::now().naive_local();
    let over = def.is_over(now);
    let pcs: Vec<String> = app
        .cfg
        .pc_names()
        .into_iter()
        .filter(|pc| def.takes_part(pc))
        .collect();
    let status = if app.practical.status.id == def.id {
        app.practical.status.clone()
    } else {
        PracticalStatus::default()
    };
    let checked_in = pcs
        .iter()
        .filter(|pc| status.seats.get(*pc).is_some_and(|s| s.check_in.is_some()))
        .count();
    let submitted = pcs
        .iter()
        .filter(|pc| {
            status
                .seats
                .get(*pc)
                .is_some_and(|s| s.submitted_at.is_some())
        })
        .count();
    let collected = pcs
        .iter()
        .filter(|pc| {
            status
                .seats
                .get(*pc)
                .is_some_and(|s| s.collected_at.is_some())
        })
        .count();
    // The same section and roll number on two PCs.
    let mut by_student: BTreeMap<(String, u8), Vec<String>> = BTreeMap::new();
    for pc in &pcs {
        if let Some(c) = status.seats.get(pc).and_then(|s| s.check_in.as_ref()) {
            by_student
                .entry((c.section.clone(), c.roll))
                .or_default()
                .push(pc.clone());
        }
    }
    let twice: Vec<String> = by_student
        .iter()
        .filter(|(_, list)| list.len() > 1)
        .map(|((section, roll), list)| format!("{section}-{roll} on {}", list.join(" and ")))
        .collect();

    let started = def
        .started
        .map(|s| s.format("%H:%M").to_string())
        .unwrap_or_default();
    let when = if over {
        "Ended".to_string()
    } else if def.ends_at.is_empty() {
        format!("Started {started}, no set end")
    } else {
        format!("Started {started}, ends {}", def.ends_at)
    };
    theme::card(ui, None, &def.title, &when, |ui| {
        ui.horizontal_wrapped(|ui| {
            kit::stat_tile(ui, &checked_in.to_string(), "checked in", None);
            kit::stat_tile(ui, &submitted.to_string(), "submitted", Some(Tone::Success));
            kit::stat_tile(ui, &collected.to_string(), "collected", None);
            kit::stat_tile(ui, &pcs.len().to_string(), "PCs taking part", None);
        });
        if !twice.is_empty() {
            theme::callout(
                ui,
                Tone::Warning,
                &format!("The same student checked in twice: {}.", twice.join("; ")),
            );
        }
        ui.add_space(theme::space::S);
        ui.horizontal_wrapped(|ui| {
            if !over && theme::danger_button(ui, true, "End practical now") {
                app.practical.confirm = Some(Confirm::End);
            }
            if over && theme::button(ui, true, "Collect again") {
                let mut def = def.clone();
                def.collect_again = def.collect_again.wrapping_add(1);
                match def.save() {
                    Ok(()) => app.practical.running = Some(def),
                    Err(e) => app.practical.error = Some(e),
                }
            }
            if theme::button(
                ui,
                true,
                &format!("{}  Open the collected work", theme::icon::FOLDER),
            ) {
                let folder = status.folder.clone();
                crate::tabs::open_in_explorer(app, &folder);
            }
            if over && theme::button(ui, true, "Close this practical") {
                app.practical.confirm = Some(Confirm::Close);
            }
        });
        if !status.folder.is_empty() {
            theme::hint(ui, &format!("Collected into {}", status.folder));
        }
    });
    theme::card(ui, None, "Seats", "Updates every few seconds.", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for pc in &pcs {
                let seat = status.seats.get(pc);
                let (state, text) = seat_view(seat, over, now);
                let response = kit::pc_tile(ui, pc, state, &text, false);
                let who = seat
                    .and_then(|s| s.check_in.as_ref())
                    .map(client_link::CheckIn::label);
                let mut tip = who.unwrap_or_else(|| "Nobody checked in".into());
                if let Some(seat) = seat {
                    if !seat.problem.is_empty() {
                        tip.push_str(&format!("\n{}", seat.problem));
                    }
                }
                response.on_hover_text(tip);
            }
        });
        ui.add_space(theme::space::XS);
        ui.label(
            RichText::new(
                "A seat that was off at the end is collected when it is switched on again.",
            )
            .size(theme::text::SMALL)
            .color(theme::MUTED),
        );
    });
}

fn confirm_dialog(app: &mut LabApp, ui: &mut Ui) {
    let Some(confirm) = app.practical.confirm else {
        return;
    };
    let Some(def) = app.practical.running.clone() else {
        app.practical.confirm = None;
        return;
    };
    let (title, action, body) = match confirm {
        Confirm::End => (
            "End the practical now?",
            "End and collect",
            "Lab Client tells every student to save and close. The server then collects each \
             PC's last saved file; a file still open is marked \"was open\".",
        ),
        Confirm::Close => (
            "Close this practical?",
            "Close the practical",
            "The collected work stays on the server. Lab Client deletes the practical folder on \
             the PCs, also on PCs whose work was not collected yet.",
        ),
    };
    let result = kit::Dialog::new("practical-confirm", title, kit::DialogKind::Danger, action)
        .show(ui.ctx(), |ui| {
            ui.add(egui::Label::new(RichText::new(body).color(theme::INK)).wrap());
        });
    match result {
        Some(kit::DialogResult::Confirm) => {
            app.practical.confirm = None;
            let outcome = match confirm {
                Confirm::End => {
                    let mut def = def;
                    def.ended = true;
                    def.save().map(|()| Some(def))
                }
                Confirm::Close => std::fs::remove_file(practical::def_path())
                    .map(|()| None)
                    .map_err(|e| format!("cannot remove {}: {e}", practical::def_path().display())),
            };
            match outcome {
                Ok(def) => {
                    app.practical.running = def;
                    app.practical.refreshed = None;
                }
                Err(e) => app.practical.error = Some(e),
            }
        }
        Some(kit::DialogResult::Cancel) => app.practical.confirm = None,
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_link::CheckIn;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(h, m, s)
            .unwrap()
    }

    #[test]
    fn seats_show_what_the_student_is_doing() {
        let now = at(10, 50, 0);
        assert_eq!(seat_view(None, false, now).1, "Not seen");
        let mut seat = Seat {
            last_seen: Some(at(10, 49, 55)),
            ..Seat::default()
        };
        assert_eq!(
            seat_view(Some(&seat), false, now),
            (PcState::On, "Not checked in".into())
        );
        seat.check_in = Some(CheckIn {
            section: "9 A".into(),
            roll: 23,
            name: "ASHA VERMA".into(),
            activity: "p".into(),
        });
        seat.file_state = FileState::Saved;
        seat.saved_at = "10:48".into();
        assert_eq!(seat_view(Some(&seat), false, now).1, "Saved 10:48");
        seat.last_seen = Some(at(10, 40, 0));
        assert_eq!(seat_view(Some(&seat), false, now).0, PcState::Off);
        seat.submitted_at = Some(at(10, 49, 0));
        assert_eq!(
            seat_view(Some(&seat), false, now),
            (PcState::HandedIn, "Submitted".into())
        );
        seat.collected_at = Some(at(10, 49, 30));
        assert_eq!(seat_view(Some(&seat), false, now).1, "Collected");
        seat.submitted_at = None;
        seat.collected_at = None;
        seat.problem = "off".into();
        assert_eq!(seat_view(Some(&seat), true, now).0, PcState::Problem);
    }

    #[test]
    fn the_form_checks_the_starting_file() {
        let mut page = PracticalPage {
            title: "Sheet".into(),
            ..PracticalPage::default()
        };
        assert!(draft(&page).unwrap().problem().is_none());
        page.blank = false;
        assert!(draft(&page).is_err());
        page.start_path = r"C:\x\Task.EXE".into();
        assert!(draft(&page).is_err());
        page.start_path = "/tmp/Task 1.ODS".into();
        let def = draft(&page).unwrap();
        assert_eq!(def.extension, "ods");
        assert_eq!(def.start_file, "Task 1.ODS");
    }
}

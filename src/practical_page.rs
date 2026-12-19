//! Practical and Exam tabs: hand out a file to the lab PCs, watch each seat, and collect the
//! work. The two tabs share this code; the Exam tab adds the session, the seat plan and exam
//! mode (`exam_page`).
//!
//! The window only writes the practical or exam (`practical.json`); the Lab Manager service
//! talks to Lab Client on the PCs, keeps the seats (`practical-status.json`) and collects the
//! files. Only one practical or exam runs at a time.

use crate::client_link::{self, ActivityKind, FileState, EXTENSIONS};
use crate::history::{self, History, PastPractical};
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
/// Past practicals listed before "Show all".
const PAST_SHOWN: usize = 10;
/// The most past practicals the page reads.
const PAST_MAX: usize = 500;

/// What the page remembers.
pub struct PracticalPage {
    kind: ActivityKind,
    title: String,
    /// Exams: the academic session ("2026-27").
    session: String,
    /// Exams: the seat plan as typed or pasted ("LAB-07 = 9 A-23").
    plan_text: String,
    /// Exams: the program folders the exam allows; `None` until the list is first shown.
    pub(crate) programs: Option<Vec<String>>,
    source: Source,
    extension: String,
    /// The website's address, for [`Source::Website`].
    url: String,
    /// Locked mode (full screen).
    locked: bool,
    start_path: String,
    /// "Only these" PCs is chosen (otherwise all lab PCs).
    only: bool,
    computers: Vec<String>,
    ends_at: String,
    running: Option<PracticalDef>,
    status: PracticalStatus,
    /// The practical records (opened on first use) and the closed practicals or exams.
    history: Option<History>,
    past: Vec<PastPractical>,
    /// Show every past one, not only the newest [`PAST_SHOWN`].
    show_all_past: bool,
    refreshed: Option<Instant>,
    pub(crate) error: Option<String>,
    confirm: Option<Confirm>,
    /// "Turn exam mode on" is waiting for its confirmation (Exam tab).
    pub(crate) confirm_exam_mode: bool,
    /// Exam mode as last read (Exam tab).
    pub(crate) exam_mode: Option<crate::exam::ExamMode>,
}

/// What students work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Blank,
    StartFile,
    Website,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    End,
    Close,
}

impl Default for PracticalPage {
    fn default() -> Self {
        PracticalPage {
            kind: ActivityKind::Practical,
            title: String::new(),
            session: String::new(),
            plan_text: String::new(),
            programs: None,
            source: Source::Blank,
            extension: "docx".into(),
            url: String::new(),
            locked: true,
            start_path: String::new(),
            only: false,
            computers: Vec::new(),
            ends_at: String::new(),
            running: None,
            status: PracticalStatus::default(),
            history: None,
            past: Vec::new(),
            show_all_past: false,
            refreshed: None,
            error: None,
            confirm: None,
            confirm_exam_mode: false,
            exam_mode: None,
        }
    }
}

impl PracticalPage {
    /// The Exam tab's page.
    pub fn exam() -> Self {
        PracticalPage {
            kind: ActivityKind::Exam,
            ..PracticalPage::default()
        }
    }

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
        if !history::db_path().exists() {
            // Nothing recorded yet: the service makes the file with the first practical.
            self.past.clear();
        } else {
            if self.history.is_none() {
                match History::open_default() {
                    Ok(h) => self.history = Some(h),
                    Err(e) => self.error = Some(e),
                }
            }
            if let Some(h) = &self.history {
                match h.past(self.kind, PAST_MAX) {
                    Ok(past) => self.past = past,
                    Err(e) => self.error = Some(e),
                }
            }
        }
        if self.kind == ActivityKind::Exam {
            match crate::exam::ExamMode::load() {
                Ok(mode) => self.exam_mode = mode,
                Err(e) => self.error = Some(e),
            }
        }
    }

    pub(crate) fn plan_text_mut(&mut self) -> &mut String {
        &mut self.plan_text
    }

    /// Reads everything again on the next frame.
    pub(crate) fn refresh_soon(&mut self) {
        self.refreshed = None;
    }
}

/// The page state of a tab.
pub(crate) fn state(app: &mut LabApp, kind: ActivityKind) -> &mut PracticalPage {
    match kind {
        ActivityKind::Practical => &mut app.practical,
        ActivityKind::Exam => &mut app.exam,
    }
}

/// Writes the practical's student list (one row per student, over all its classes) as
/// `Students.csv` in its collected-work folder and opens it (Excel, or the CSV program).
fn export_students(app: &mut LabApp, kind: ActivityKind, id: &str, folder: &str) {
    match write_students(app, kind, id, folder) {
        Ok(path) => crate::tabs::open_path(app, &path),
        Err(e) => state(app, kind).error = Some(e),
    }
}

/// Writes `Students.csv` into the collected-work folder and returns its path.
fn write_students(
    app: &mut LabApp,
    kind: ActivityKind,
    id: &str,
    folder: &str,
) -> Result<PathBuf, String> {
    if folder.is_empty() || !Path::new(folder).is_dir() {
        return Err("Nothing was collected yet, so there is no folder for the list.".into());
    }
    let page = state(app, kind);
    if page.history.is_none() {
        page.history = Some(History::open_default()?);
    }
    let records = page
        .history
        .as_ref()
        .map(|h| h.students(id))
        .transpose()?
        .unwrap_or_default();
    let path = Path::new(folder).join("Students.csv");
    std::fs::write(&path, history::students_csv(&records)).map_err(|e| {
        format!(
            "cannot write {}: {e} (is it open in Excel?)",
            path.display()
        )
    })?;
    Ok(path)
}

/// Exports the collected work as zips (everything, and one per section). The student list
/// is written first so each section's zip carries its own rows; if it cannot be written the
/// zips are still made, without it, and the reason is shown.
fn export_zips(app: &mut LabApp, kind: ActivityKind, id: &str, folder: &str) {
    if let Err(e) = write_students(app, kind, id, folder) {
        state(app, kind).error = Some(format!("The zips are made without the student list: {e}"));
    }
    let task = crate::exam_page::export_task(folder, kind, &app.cfg.sections);
    app.start(task);
}

/// Runs a practical again as its next class: same files, same folder, and each student's
/// last collected work is copied back to the PC they check in at.
fn resume(app: &mut LabApp, kind: ActivityKind, def: &PracticalDef) {
    let next = def.resumed(Local::now().naive_local());
    match next.save() {
        Ok(()) => {
            let page = state(app, kind);
            page.running = Some(next);
            page.error = None;
            page.refreshed = None;
        }
        Err(e) => state(app, kind).error = Some(e),
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui, kind: ActivityKind) {
    match kind {
        ActivityKind::Practical => theme::page_header(
            ui,
            "Practical",
            "Hand out a file to the lab PCs. Each student checks in with Lab Client, works, and \
             submits; the work is collected on the server.",
        ),
        ActivityKind::Exam => theme::page_header(
            ui,
            "Exam",
            "The annual practical exam: the question file for every seat, check-in against the \
             seat plan, safety copies every 10 minutes, and exam mode, which locks the lab down.",
        ),
    }
    state(app, kind).refresh();
    if !app.updates.service_running() {
        theme::callout(
            ui,
            Tone::Warning,
            &format!(
                "The Lab Manager service is not running on this server. It talks to Lab Client \
                 on the PCs, so the {} cannot run without it (see the Updates page).",
                kind.noun()
            ),
        );
        ui.add_space(theme::space::S);
    }
    if let Some(error) = state(app, kind).error.clone() {
        theme::callout(ui, Tone::Error, &error);
        ui.add_space(theme::space::S);
    }
    if kind == ActivityKind::Exam {
        crate::exam_page::mode_card(app, ui);
    }
    match state(app, kind).running.clone() {
        Some(def) if def.kind == kind => running(app, ui, &def),
        Some(def) => {
            let other = def.kind.noun();
            theme::callout(
                ui,
                Tone::Info,
                &format!(
                    "The {other} \"{}\" is running. End and close it on the {} page before \
                     starting a{} {}.",
                    def.title,
                    if def.kind == ActivityKind::Exam {
                        "Exam"
                    } else {
                        "Practical"
                    },
                    if kind == ActivityKind::Exam { "n" } else { "" },
                    kind.noun()
                ),
            );
        }
        None => start_form(app, ui, kind),
    }
    past_card(app, ui, kind);
    confirm_dialog(app, ui, kind);
}

fn start_form(app: &mut LabApp, ui: &mut Ui, kind: ActivityKind) {
    let pc_names = app.cfg.pc_names();
    let sections = app.cfg.sections.clone();
    let sizes = app.cfg.class_sizes.clone();
    let exam = kind == ActivityKind::Exam;
    let page = state(app, kind);
    let mut start = false;
    let heading = if exam {
        "Prepare the exam"
    } else {
        "Start a practical"
    };
    theme::card(ui, None, heading, "", |ui| {
        ui.horizontal(|ui| {
            super_label(ui, "Name");
            let hint = if exam {
                "Practical Exam"
            } else {
                "Spreadsheet 3"
            };
            ui.add(theme::field(&mut page.title, theme::FIELD).hint_text(hint));
        });
        if exam {
            ui.horizontal(|ui| {
                super_label(ui, "Session");
                ui.add(theme::field(&mut page.session, 120.0).hint_text("2026-27"));
            });
        }
        ui.horizontal_wrapped(|ui| {
            super_label(ui, "Students get");
            theme::choice(
                ui,
                &mut page.source,
                &[
                    (Source::Blank, "A blank file"),
                    (Source::StartFile, "A starting file"),
                    (Source::Website, "A website"),
                ],
            );
        });
        match page.source {
            Source::Blank => {
                ui.horizontal(|ui| {
                    super_label(ui, "Kind of file");
                    egui::ComboBox::from_id_salt(("practical-ext", kind.noun()))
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
            }
            Source::StartFile => {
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
            Source::Website => {
                ui.horizontal(|ui| {
                    super_label(ui, "Website address");
                    ui.add(
                        theme::field(&mut page.url, theme::FIELD)
                            .hint_text("https://forms.example.org/test"),
                    );
                });
                theme::hint(
                    ui,
                    "Edge opens this page full screen, with one tab and no address bar. There \
                     is no check-in and nothing is collected: the website keeps the answers. \
                     The site must be allowed on the Websites page; in exam mode no website \
                     opens, and Edge must be one of the exam's programs.",
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            super_label(ui, "Full screen");
            theme::checklist_item(
                ui,
                &mut page.locked,
                "Students see only Lab Client and their work, over the whole screen",
            );
        });
        if page.locked {
            theme::hint(
                ui,
                "Starts by itself on every PC, without a restart. The taskbar is hidden and \
                 the student's program fills the screen with only its Close button; closing \
                 it shows Lab Client again. Students cannot close Lab Client; it goes away by \
                 itself when the practical or exam ends and the work is collected.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            super_label(ui, "Which PCs");
            let mut all = !page.only;
            if theme::choice(
                ui,
                &mut all,
                &[(true, "All lab PCs"), (false, "Only these")],
            ) {
                page.only = !all;
                page.computers = if all { Vec::new() } else { pc_names.clone() };
            }
        });
        if page.only {
            ui.horizontal(|ui| {
                if theme::button(ui, page.computers.len() < pc_names.len(), "Select all") {
                    page.computers = pc_names.clone();
                }
                if theme::button(ui, !page.computers.is_empty(), "Clear") {
                    page.computers.clear();
                }
                theme::hint(
                    ui,
                    &format!("{} of {} PCs chosen", page.computers.len(), pc_names.len()),
                );
            });
            ui.horizontal_wrapped(|ui| {
                for name in &pc_names {
                    let mut on = page.computers.contains(name);
                    if ui.checkbox(&mut on, name.as_str()).changed() {
                        if on {
                            page.computers.push(name.clone());
                        } else {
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
        if exam {
            crate::exam_page::exam_fields(ui, page);
        }
        let def = draft(page, &pc_names, &sections, &sizes);
        let problem = match &def {
            Ok(def) => def.problem().map(str::to_string),
            Err(problem) => Some(problem.clone()),
        };
        if let Some(problem) = &problem {
            theme::hint(ui, problem);
        }
        ui.add_space(theme::space::S);
        let button = if exam {
            "Start the exam"
        } else {
            "Start practical"
        };
        if theme::primary_button(ui, problem.is_none(), button) {
            start = true;
        }
        theme::hint(
            ui,
            "Students see the check-in in Lab Client within a few seconds. A PC that is switched \
             on later shows it too.",
        );
    });
    if start {
        if let Err(e) = start_practical(app, kind) {
            state(app, kind).error = Some(e);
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
        "accdb" => "Access database",
        "odt" => "LibreOffice Writer document",
        "ods" => "LibreOffice Calc spreadsheet",
        "odp" => "LibreOffice Impress presentation",
        "odb" => "LibreOffice Base database",
        "txt" => "Text file",
        "java" => "Java source file",
        "py" => "Python file",
        _ => "File",
    };
    format!("{name} (.{ext})")
}

/// The practical as the form describes it (without id and start time).
fn draft(
    page: &PracticalPage,
    pcs: &[String],
    sections: &[String],
    sizes: &BTreeMap<String, u8>,
) -> Result<PracticalDef, String> {
    if page.only && page.computers.is_empty() {
        return Err("Tick at least one PC, or choose All lab PCs.".into());
    }
    let (start_file, extension, url) = match page.source {
        Source::Blank => (String::new(), page.extension.clone(), String::new()),
        Source::Website => (String::new(), String::new(), page.url.trim().to_string()),
        Source::StartFile => {
            let path = Path::new(page.start_path.trim());
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if page.start_path.trim().is_empty() {
                return Err("Choose the starting file.".into());
            }
            if !client_link::is_extension(&ext) {
                return Err(format!(
                    "The starting file must be one of: {}.",
                    EXTENSIONS.map(|e| format!(".{e}")).join(", ")
                ));
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (name, ext, String::new())
        }
    };
    let exam = page.kind == ActivityKind::Exam;
    let seat_plan = if exam {
        practical::parse_seat_plan(&page.plan_text, pcs, sections, sizes)?
    } else {
        BTreeMap::new()
    };
    Ok(PracticalDef {
        kind: page.kind,
        session: if exam {
            page.session.trim().to_string()
        } else {
            String::new()
        },
        seat_plan,
        title: page.title.trim().to_string(),
        start_file,
        extension,
        computers: if page.only {
            page.computers.clone()
        } else {
            Vec::new()
        },
        ends_at: page.ends_at.trim().to_string(),
        url,
        locked: page.locked,
        ..PracticalDef::default()
    })
}

fn start_practical(app: &mut LabApp, kind: ActivityKind) -> Result<(), String> {
    let (pcs, sections) = (app.cfg.pc_names(), app.cfg.sections.clone());
    let sizes = app.cfg.class_sizes.clone();
    let mut def = draft(state(app, kind), &pcs, &sections, &sizes)?;
    if let Some(problem) = def.problem() {
        return Err(problem.to_string());
    }
    let now = Local::now().naive_local();
    def.id = practical::new_id(&def.title, now);
    def.started = Some(now);
    if !def.start_file.is_empty() {
        let source = PathBuf::from(state(app, kind).start_path.trim());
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
    let website = def.is_website();
    def.save()?;
    service::log_activity(&format!(
        "{} \"{}\" started from the window.",
        if def.is_exam() { "Exam" } else { "Practical" },
        def.title
    ))?;
    let page = state(app, kind);
    page.running = Some(def);
    page.status = PracticalStatus::default();
    page.refreshed = None;
    page.error = None;
    let noun = kind.folder();
    let text = if website {
        format!("{noun} started. The website opens on the PCs within a few seconds.")
    } else {
        format!("{noun} started. Students can check in now.")
    };
    app.push_flash(Tone::Success, text);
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
pub(crate) fn seat_view(seat: Option<&Seat>, over: bool, now: NaiveDateTime) -> (PcState, String) {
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
    if seat.check_in.is_some() && seat.file_state == FileState::None {
        match seat.restore {
            client_link::Restore::Copying => {
                return (PcState::On, "Getting earlier work".into());
            }
            client_link::Restore::Failed => {
                return (PcState::Problem, "Earlier work not copied".into());
            }
            _ => {}
        }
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

/// A seat of a website practical: there is no check-in, so only whether Lab Client is there.
fn website_seat_view(seat: Option<&Seat>, now: NaiveDateTime) -> (PcState, String) {
    let seen = seat
        .and_then(|s| s.last_seen)
        .is_some_and(|t| (now - t).num_seconds() <= QUIET_SECONDS);
    if seen {
        (PcState::On, "On the website".into())
    } else {
        (PcState::Off, "Not seen".into())
    }
}

/// Asks to restart the PCs taking part into the exam account, where Keyboard Filter also
/// blocks Ctrl+Alt+Del.
fn ask_restart(app: &mut LabApp, pcs: &[String], kind: ActivityKind) {
    let task = restart_task(app, pcs);
    let body = format!(
        "Every PC taking part restarts now and signs in as the exam account, where \
         Ctrl+Alt+Del is blocked too. Programs are closed without asking, so unsaved work is \
         lost. The full screen itself does not need this. These PCs restart once more when you \
         close the {}.",
        kind.noun()
    );
    app.ask(
        "Restart the PCs to block Ctrl+Alt+Del too?",
        &format!("Restart {} PCs", pcs.len()),
        &body,
        None,
        task,
    );
}

/// The PCs signed in as the exam account: only a restart brings their normal desktop back.
fn in_exam_account(status: &PracticalStatus) -> Vec<String> {
    let seats = status.seats.iter().filter(|(_, seat)| seat.exam_account);
    seats.map(|(pc, _)| pc.clone()).collect()
}

fn restart_task(app: &LabApp, pcs: &[String]) -> crate::PendingTask {
    let args = format!("-Action Restart {}", crate::tabs::names_arg(pcs));
    app.script_task("Restart PCs", "Invoke-LabPcAction.ps1", args.trim_end())
}

fn running(app: &mut LabApp, ui: &mut Ui, def: &PracticalDef) {
    let kind = def.kind;
    let noun = kind.noun();
    let now = Local::now().naive_local();
    let over = def.is_over(now);
    let website = def.is_website();
    let pcs: Vec<String> = app
        .cfg
        .pc_names()
        .into_iter()
        .filter(|pc| def.takes_part(pc))
        .collect();
    let status = if state(app, kind).status.id == def.id {
        state(app, kind).status.clone()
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
    // Exams: check-ins that do not match the seat plan.
    let off_plan: Vec<String> = pcs
        .iter()
        .filter_map(|pc| {
            let check_in = status.seats.get(pc).and_then(|s| s.check_in.as_ref())?;
            let planned = def.plan_mismatch(pc, Some(check_in))?;
            Some(format!(
                "{pc}: {}-{} checked in, plan says {planned}",
                check_in.section, check_in.roll
            ))
        })
        .collect();

    let started = def
        .started
        .map(|s| s.format("%H:%M").to_string())
        .unwrap_or_default();
    let started = def
        .class_started()
        .map(|s| s.format("%H:%M").to_string())
        .unwrap_or(started);
    let class = if def.round > 0 {
        format!("Class {}: ", def.round + 1)
    } else {
        String::new()
    };
    let when = if over {
        format!("{class}Ended")
    } else if def.ends_at.is_empty() {
        format!("{class}Started {started}, no set end")
    } else {
        format!("{class}Started {started}, ends {}", def.ends_at)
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
        if !off_plan.is_empty() {
            theme::callout(
                ui,
                Tone::Error,
                &format!("Not as in the seat plan: {}.", off_plan.join("; ")),
            );
        }
        ui.add_space(theme::space::S);
        ui.horizontal_wrapped(|ui| {
            if !over && theme::danger_button(ui, true, &format!("End the {noun} now")) {
                state(app, kind).confirm = Some(Confirm::End);
            }
            if def.locked
                && !over
                && theme::button_with_tip(
                    ui,
                    true,
                    "Restart PCs to block Ctrl+Alt+Del too",
                    "Not needed for the full screen. Restarted PCs sign in as the exam \
                     account, where Windows can also block Ctrl+Alt+Del (not on Windows 11 \
                     Pro). Unsaved work on them is lost.",
                )
            {
                ask_restart(app, &pcs, def.kind);
            }
            if over && !website && theme::button(ui, true, "Collect again") {
                let mut def = def.clone();
                def.collect_again = def.collect_again.wrapping_add(1);
                match def.save() {
                    Ok(()) => state(app, kind).running = Some(def),
                    Err(e) => state(app, kind).error = Some(e),
                }
            }
            if !website
                && theme::button(
                    ui,
                    true,
                    &format!("{}  Open the collected work", theme::icon::FOLDER),
                )
            {
                let folder = status.folder.clone();
                crate::tabs::open_in_explorer(app, &folder);
            }
            if over
                && !website
                && theme::button_with_tip(
                    ui,
                    true,
                    "Export as zips",
                    "One zip with everything, and one zip per section in the folder \
                     \"<name> - by section\", each with that section's student list.",
                )
            {
                export_zips(app, kind, &def.id, &status.folder);
            }
            if !website && theme::button(ui, true, "Student list (CSV)") {
                export_students(app, kind, &def.id, &status.folder);
            }
            if over
                && kind == ActivityKind::Practical
                && theme::button_with_tip(
                    ui,
                    true,
                    "Continue in a new class",
                    "Runs this practical again for the next class. Each student gets their \
                     last collected work on the PC they check in at.",
                )
            {
                resume(app, kind, def);
            }
            if over && theme::button(ui, true, &format!("Close this {noun}")) {
                state(app, kind).confirm = Some(Confirm::Close);
            }
        });
        if def.round > 0 {
            theme::hint(
                ui,
                "Students who checked in before get their last collected work back on the PC \
                 they sit at; new students start from the starting file.",
            );
        }
        if website {
            theme::hint(
                ui,
                &format!(
                    "Website: {}. Nothing is collected; the website keeps the answers.",
                    def.url
                ),
            );
        } else if !status.folder.is_empty() {
            theme::hint(ui, &format!("Collected into {}", status.folder));
        }
        if def.locked {
            theme::hint(
                ui,
                "Full screen: each PC goes back to the normal desktop by itself once this has ended \
                 and its work is collected.",
            );
        }
    });
    theme::card(ui, None, "Seats", "Updates every few seconds.", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for pc in &pcs {
                let seat = status.seats.get(pc);
                let (mut tile, mut text) = seat_view(seat, over, now);
                if website {
                    (tile, text) = website_seat_view(seat, now);
                }
                let check_in = seat.and_then(|s| s.check_in.as_ref());
                if let (Some(_), Some(planned)) = (check_in, def.plan_mismatch(pc, check_in)) {
                    tile = PcState::Problem;
                    text = format!("Plan: {planned}");
                }
                let response = kit::pc_tile(ui, pc, tile, &text, false);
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

/// The closed practicals (or exams): open the collected work or export it as one zip.
fn past_card(app: &mut LabApp, ui: &mut Ui, kind: ActivityKind) {
    let (title, empty) = match kind {
        ActivityKind::Practical => (
            "Past practicals",
            "Practicals you close are listed here, with their collected work.",
        ),
        ActivityKind::Exam => (
            "Past exams",
            "Exams you close are listed here, with their collected work.",
        ),
    };
    let page = state(app, kind);
    let total = page.past.len();
    let shown: Vec<PastPractical> = if page.show_all_past {
        page.past.clone()
    } else {
        page.past.iter().take(PAST_SHOWN).cloned().collect()
    };
    let mut open = None;
    let mut export = None;
    let mut students = None;
    let mut resume_id = None;
    let mut show_all = false;
    let nothing_running = page.running.is_none();
    theme::card(ui, None, title, "Newest first.", |ui| {
        if shown.is_empty() {
            theme::hint(ui, empty);
            return;
        }
        egui::Grid::new(("past", kind.noun()))
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Date").strong());
                ui.label(RichText::new("Name").strong());
                ui.label(RichText::new("Students").strong());
                ui.label("");
                ui.end_row();
                for p in &shown {
                    let date = p
                        .started
                        .map(|t| t.format("%d %b %Y, %H:%M").to_string())
                        .unwrap_or_default();
                    ui.label(date);
                    let name = if p.session.is_empty() {
                        p.title.clone()
                    } else {
                        format!("{} ({})", p.title, p.session)
                    };
                    ui.label(name);
                    ui.label(format!(
                        "{} checked in, {} collected",
                        p.checked_in, p.collected
                    ))
                    .on_hover_text(format!("{} submitted", p.submitted));
                    ui.horizontal(|ui| {
                        let has_folder = !p.folder.is_empty();
                        if theme::button(
                            ui,
                            has_folder,
                            &format!("{}  Open folder", theme::icon::FOLDER),
                        ) {
                            open = Some(p.folder.clone());
                        }
                        if theme::button_with_tip(
                            ui,
                            has_folder,
                            "Export as zips",
                            "One zip with everything, and one zip per section.",
                        ) {
                            export = Some((p.id.clone(), p.folder.clone()));
                        }
                        if theme::button_with_tip(
                            ui,
                            has_folder,
                            "Student list (CSV)",
                            "Who checked in, submitted and was collected, one row per student. \
                             Opens in Excel.",
                        ) {
                            students = Some((p.id.clone(), p.folder.clone()));
                        }
                        if kind == ActivityKind::Practical
                            && theme::button_with_tip(
                                ui,
                                nothing_running,
                                "Resume",
                                if nothing_running {
                                    "Runs it again as a new class: each student gets their last \
                                     collected work on the PC they check in at."
                                } else {
                                    "End and close the running practical or exam first."
                                },
                            )
                        {
                            resume_id = Some(p.id.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        if total > shown.len() {
            ui.add_space(theme::space::XS);
            if theme::button(ui, true, &format!("Show all {total}")) {
                show_all = true;
            }
        }
    });
    if show_all {
        state(app, kind).show_all_past = true;
    }
    if let Some(folder) = open {
        crate::tabs::open_in_explorer(app, &folder);
    }
    if let Some((id, folder)) = export {
        export_zips(app, kind, &id, &folder);
    }
    if let Some((id, folder)) = students {
        export_students(app, kind, &id, &folder);
    }
    if let Some(id) = resume_id {
        let saved = state(app, kind)
            .history
            .as_ref()
            .map(|h| h.definition(&id))
            .transpose();
        match saved {
            Ok(Some(Some(def))) => resume(app, kind, &def),
            Ok(_) => {
                state(app, kind).error = Some(format!("\"{id}\" is not in the practical records."))
            }
            Err(e) => state(app, kind).error = Some(e),
        }
    }
}

fn confirm_dialog(app: &mut LabApp, ui: &mut Ui, kind: ActivityKind) {
    let noun = kind.noun();
    let Some(confirm) = state(app, kind).confirm else {
        return;
    };
    let Some(def) = state(app, kind).running.clone() else {
        state(app, kind).confirm = None;
        return;
    };
    let restarting = if state(app, kind).status.id == def.id {
        in_exam_account(&state(app, kind).status)
    } else {
        Vec::new()
    };
    let (title, action, body) = match confirm {
        Confirm::End if def.is_website() => (
            format!("End the {noun} now?"),
            format!("End the {noun}"),
            "Lab Client closes the website on every PC. Answers the students did not send on \
             the website itself are lost."
                .to_string(),
        ),
        Confirm::End => (
            format!("End the {noun} now?"),
            "End and collect".to_string(),
            "Lab Client saves and closes every student's file and submits it. The server then \
             collects each PC's last saved file; a file that could not be closed is marked \
             \"was open\"."
                .to_string(),
        ),
        Confirm::Close => (
            format!("Close this {noun}?"),
            if !restarting.is_empty() {
                format!("Close and restart {} PCs", restarting.len())
            } else {
                format!("Close the {noun}")
            },
            format!(
                "The collected work stays on the server. Lab Client deletes the {noun} folder on \
                 the PCs, also on PCs whose work was not collected yet.{}{}",
                if kind == ActivityKind::Practical {
                    " You can resume it later from Past practicals."
                } else {
                    ""
                },
                if restarting.is_empty() {
                    String::new()
                } else {
                    format!(
                        " These PCs were started during the {noun} and restart now to get the \
                         normal desktop back; programs still open are closed without asking: {}.",
                        restarting.join(", ")
                    )
                }
            ),
        ),
    };
    let result = kit::Dialog::new(
        "practical-confirm",
        &title,
        kit::DialogKind::Danger,
        &action,
    )
    .show(ui.ctx(), |ui| {
        ui.add(egui::Label::new(RichText::new(&body).color(theme::INK)).wrap());
    });
    match result {
        Some(kit::DialogResult::Confirm) => {
            state(app, kind).confirm = None;
            let unlock =
                (confirm == Confirm::Close && !restarting.is_empty()).then(|| restarting.clone());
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
                Ok(new_def) => {
                    state(app, kind).running = new_def;
                    state(app, kind).refreshed = None;
                    if let Some(pcs) = unlock {
                        // The dialog was the confirmation: no second question.
                        let task = restart_task(app, &pcs);
                        app.start(task);
                    }
                }
                Err(e) => state(app, kind).error = Some(e),
            }
        }
        Some(kit::DialogResult::Cancel) => state(app, kind).confirm = None,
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
        assert!(draft(&page, &[], &[], &BTreeMap::new())
            .unwrap()
            .problem()
            .is_none());
        page.source = Source::StartFile;
        assert!(draft(&page, &[], &[], &BTreeMap::new()).is_err());
        page.start_path = r"C:\x\Task.EXE".into();
        assert!(draft(&page, &[], &[], &BTreeMap::new()).is_err());
        page.start_path = "/tmp/Task 1.ODS".into();
        let def = draft(&page, &[], &[], &BTreeMap::new()).unwrap();
        assert_eq!(def.extension, "ods");
        assert_eq!(def.start_file, "Task 1.ODS");
    }

    #[test]
    fn a_website_needs_a_valid_address_and_no_file() {
        let mut page = PracticalPage {
            title: "Quiz".into(),
            source: Source::Website,
            locked: true,
            ..PracticalPage::default()
        };
        let none = BTreeMap::new();
        page.url = "forms.example.org".into();
        assert!(draft(&page, &[], &[], &none).unwrap().problem().is_some());
        page.url = " https://forms.example.org/quiz ".into();
        let def = draft(&page, &[], &[], &none).unwrap();
        assert!(def.problem().is_none());
        assert!(def.is_website());
        assert!(def.locked);
        assert_eq!(def.url, "https://forms.example.org/quiz");
        assert!(def.extension.is_empty() && def.start_file.is_empty());
        let now = at(10, 0, 0);
        assert_eq!(website_seat_view(None, now).1, "Not seen");
    }

    #[test]
    fn only_these_pcs_needs_at_least_one() {
        let mut page = PracticalPage {
            title: "Sheet".into(),
            only: true,
            ..PracticalPage::default()
        };
        let none = BTreeMap::new();
        assert!(draft(&page, &[], &[], &none)
            .unwrap_err()
            .contains("at least one PC"));
        page.computers = vec!["LAB-02".into()];
        assert_eq!(draft(&page, &[], &[], &none).unwrap().computers, ["LAB-02"]);
        // All lab PCs: the ticks made before do not count.
        page.only = false;
        assert!(draft(&page, &[], &[], &none).unwrap().computers.is_empty());
    }

    #[test]
    fn the_exam_form_reads_the_seat_plan() {
        let mut page = PracticalPage::exam();
        page.title = "Practical Exam".into();
        page.session = "2026-27".into();
        let pcs = vec!["LAB-01".to_string()];
        let sections = vec!["10 A".to_string()];
        let def = draft(&page, &pcs, &sections, &BTreeMap::new()).unwrap();
        assert_eq!(def.kind, ActivityKind::Exam);
        assert!(def.problem().is_none());
        page.plan_text = "LAB-01 = 10 A-4".into();
        let def = draft(&page, &pcs, &sections, &BTreeMap::new()).unwrap();
        assert_eq!(def.seat_plan["LAB-01"], "10 A-4");
        page.plan_text = "LAB-02 = 10 A-4".into();
        assert!(draft(&page, &pcs, &sections, &BTreeMap::new()).is_err());
    }
}

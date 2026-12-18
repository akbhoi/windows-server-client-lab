//! Lab Client's window and its icon in the notification area.
//!
//! There is no Close, Quit or Exit anywhere: the window has no close button, closing it
//! (Alt+F4) only hides it, and the icon's menu has no Quit. The window is hidden after it has
//! drawn its first frames and comes back when the student clicks the icon, picks a menu item,
//! or the teacher starts a practical.

use crate::{
    check_in, lock, open_work, spawn_reporter, submit, Args, LocalWork, Page, Shared, SharedState,
    APP,
};
use eframe::egui::{self, RichText, Ui};
use lab_manager::client_link::{self, Activity, ActivityKind, FileState, Restore};
use lab_manager::kit;
use lab_manager::theme::{self, space, text, Tone, GREEN, INK, MUTED};
use lab_manager::tray::WindowHandle;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The check-in form and the Submit question.
#[derive(Default)]
struct Form {
    section: String,
    roll: u8,
    name: String,
    error: String,
    confirm_submit: bool,
    /// When "Open my file" (or Start) last started the program, until the file shows as open.
    opening_since: Option<Instant>,
    /// Open the file as soon as the server has copied it back (a later class).
    open_when_ready: bool,
}

/// How long "Open my file" stays greyed out after a press while the program starts. LibreOffice
/// and Access can take this long on a cold start; once the file shows as open, the open state
/// keeps the button greyed out instead.
const OPENING_SECONDS: u64 = 60;

/// Whether "Open my file" may be pressed: not while the file is open, nor while it is starting.
fn can_open(file_state: FileState, opening_since: Option<Instant>) -> bool {
    file_state != FileState::Open
        && opening_since.is_none_or(|t| t.elapsed() >= Duration::from_secs(OPENING_SECONDS))
}

struct ClientApp {
    args: Args,
    shared: SharedState,
    hwnd: Option<WindowHandle>,
    _tray: Option<tray::Tray>,
    form: Form,
    frames: u64,
    /// The window was asked to show before the first hide: keep it.
    keep_visible: bool,
    on_top: bool,
}

impl ClientApp {
    fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::install(&cc.egui_ctx);
        let shared = SharedState::default();
        let hwnd = match WindowHandle::of(cc) {
            Ok(h) => Some(h),
            Err(e) => {
                // Only on Windows is there a handle; elsewhere the window just stays visible.
                if cfg!(windows) {
                    eprintln!("Lab Client: {e}");
                }
                None
            }
        };
        let tray = hwnd.and_then(|h| match tray::Tray::new(h, cc.egui_ctx.clone(), &shared) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("Lab Client: {e}");
                None
            }
        });
        if let Some(h) = hwnd {
            if let Err(e) = lab_manager::tray::show_on_second_start(APP, h, cc.egui_ctx.clone()) {
                eprintln!("Lab Client: {e}");
            }
        }
        let ctx = cc.egui_ctx.clone();
        spawn_reporter(args.clone(), shared.clone(), move |show| {
            if show {
                if let Some(h) = hwnd {
                    h.show();
                }
            }
            ctx.request_repaint();
        });
        ClientApp {
            args,
            shared,
            hwnd,
            _tray: tray,
            form: Form {
                roll: 1,
                ..Form::default()
            },
            frames: 0,
            keep_visible: false,
            on_top: false,
        }
    }

    fn hide(&mut self) {
        if let Some(h) = self.hwnd {
            h.hide();
        }
        self.keep_visible = false;
    }

    /// Hides instead of closing, hides after the first frames, and keeps the window on top
    /// while it waits for the student (check-in, or time is up).
    fn handle_window(&mut self, ctx: &egui::Context) {
        let (asked, needs_student) = {
            let mut state = lock(&self.shared);
            let asked = std::mem::take(&mut state.show);
            (asked, needs_student(&state))
        };
        if asked {
            self.keep_visible = true;
            self.form.error.clear();
        }
        if self.frames == 2 && !self.keep_visible && !needs_student {
            self.hide();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide();
        }
        if needs_student != self.on_top {
            self.on_top = needs_student;
            let level = if needs_student {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
    }
}

/// True while a practical waits for this student: not checked in yet, or time is up and the
/// work was not submitted.
fn needs_student(state: &Shared) -> bool {
    let Some(activity) = state.activity() else {
        return false;
    };
    match &state.work {
        None => !activity.ended,
        Some(work) => activity.ended && !work.submitted,
    }
}

impl eframe::App for ClientApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_window(&ctx);
        self.frames += 1;
        let (badge, page) = {
            let state = lock(&self.shared);
            let pc = state
                .reply
                .as_ref()
                .map(|r| r.pc.clone())
                .filter(|pc| !pc.is_empty());
            let badge = match pc {
                Some(pc) => format!("Lab Client  ·  {pc}"),
                None => "Lab Client".to_string(),
            };
            (badge, state.page)
        };
        let hide = self.hwnd.is_some();
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                kit::client_card(ui, &badge, |ui| {
                    if let Some(chosen) = nav(ui, page, hide) {
                        match chosen {
                            Nav::Page(p) => lock(&self.shared).page = p,
                            Nav::Hide => self.hide(),
                        }
                    }
                    ui.add_space(space::M);
                    match page {
                        Page::Main => self.main_page(ui),
                        Page::Status => self.status_page(ui),
                        Page::Help => help_page(ui),
                        Page::About => self.about_page(ui),
                    }
                });
            });
    }
}

enum Nav {
    Page(Page),
    Hide,
}

/// The row of pages at the top of the card, and "Hide" (never "Close").
fn nav(ui: &mut Ui, page: Page, hide: bool) -> Option<Nav> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        for (p, label) in [
            (Page::Main, "Practical"),
            (Page::Status, "What is running"),
            (Page::Help, "Help"),
            (Page::About, "About"),
        ] {
            if ui.selectable_label(page == p, label).clicked() {
                chosen = Some(Nav::Page(p));
            }
        }
        if hide {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Hide")
                    .on_hover_text("Lab Client keeps running next to the clock.")
                    .clicked()
                {
                    chosen = Some(Nav::Hide);
                }
            });
        }
    });
    chosen
}

fn heading(ui: &mut Ui, text_: &str) {
    ui.label(
        RichText::new(text_)
            .font(theme::semibold(kit::DISPLAY))
            .color(INK),
    );
    ui.add_space(space::S);
}

fn body(ui: &mut Ui, text_: &str) {
    ui.label(RichText::new(text_).size(text::BODY + 1.0).color(MUTED));
}

impl ClientApp {
    fn main_page(&mut self, ui: &mut Ui) {
        let (reported, problem, activity, work, file_state, saved_at, sections, sizes) = {
            let state = lock(&self.shared);
            (
                state.reported_once,
                state.problem.clone(),
                state.activity().cloned(),
                state.work.clone(),
                state.file_state,
                state.saved_at.clone(),
                state
                    .reply
                    .as_ref()
                    .map(|r| r.sections.clone())
                    .unwrap_or_default(),
                state
                    .reply
                    .as_ref()
                    .map(|r| r.class_sizes.clone())
                    .unwrap_or_default(),
            )
        };
        let connected = lock(&self.shared).reply.is_some();
        if !reported {
            heading(ui, "Connecting...");
            body(
                ui,
                &format!("Lab Client is contacting {}.", self.args.server),
            );
            return;
        }
        if !connected {
            heading(ui, "Server not reachable");
            body(
                ui,
                "Lab Client cannot reach the lab server. It keeps trying. Tell your teacher if \
                 this does not go away.",
            );
            if !problem.is_empty() {
                ui.add_space(space::S);
                theme::hint(ui, &problem);
            }
            return;
        }
        let Some(activity) = activity else {
            heading(ui, "Nothing to do now");
            body(
                ui,
                "No practical or exam is running for this computer. This window opens by itself \
                 when your teacher starts one.",
            );
            return;
        };
        match work {
            None if activity.ended => {
                heading(ui, &activity.title);
                body(ui, &format!("This {} has ended.", activity.kind.noun()));
            }
            None => self.check_in_form(ui, &activity, &sections, &sizes),
            Some(work) => self.working(ui, &activity, work, file_state, &saved_at),
        }
        if !problem.is_empty() {
            ui.add_space(space::M);
            theme::hint(
                ui,
                &format!("Last contact with the server failed: {problem}"),
            );
        }
    }

    fn check_in_form(
        &mut self,
        ui: &mut Ui,
        activity: &Activity,
        sections: &[String],
        sizes: &BTreeMap<String, u8>,
    ) {
        heading(ui, &activity.title);
        body(
            ui,
            &format!(
                "Your teacher started {}. Tell Lab Client who you are, then press Start.",
                match activity.kind {
                    ActivityKind::Exam => "the exam",
                    ActivityKind::Practical => "a practical",
                }
            ),
        );
        if !activity.ends_at.is_empty() {
            ui.add_space(space::XS);
            body(ui, &format!("It ends at {}.", activity.ends_at));
        }
        ui.add_space(space::M);
        if sections.is_empty() {
            theme::callout(
                ui,
                Tone::Warning,
                "No classes are set up on the server yet. Tell your teacher.",
            );
            return;
        }
        if !sections.contains(&self.form.section) {
            self.form.section.clear();
        }
        let rolls = client_link::roll_count(sizes, &self.form.section);
        if self.form.roll > rolls {
            self.form.roll = 1;
        }
        egui::Grid::new("checkin")
            .num_columns(2)
            .spacing([space::M, space::S])
            .show(ui, |ui| {
                ui.label("Class and section");
                let shown = if self.form.section.is_empty() {
                    "Choose...".to_string()
                } else {
                    self.form.section.clone()
                };
                egui::ComboBox::from_id_salt("section")
                    .selected_text(shown)
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for s in sections {
                            ui.selectable_value(&mut self.form.section, s.clone(), s);
                        }
                    });
                ui.end_row();
                ui.label("Roll number");
                egui::ComboBox::from_id_salt("roll")
                    .selected_text(self.form.roll.to_string())
                    .width(200.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for r in 1..=rolls {
                            ui.selectable_value(&mut self.form.roll, r, r.to_string());
                        }
                    });
                ui.end_row();
                ui.label("Your full name");
                ui.add(theme::field(&mut self.form.name, 280.0).hint_text("as in the register"));
                ui.end_row();
            });
        let name = client_link::tidy_name(&self.form.name);
        ui.add_space(space::S);
        match &name {
            Some(n) if !self.form.section.is_empty() => {
                theme::hint(
                    ui,
                    &format!("You are {}-{} {n}.", self.form.section, self.form.roll),
                );
            }
            Some(_) => theme::hint(ui, "Choose your class and section."),
            None if self.form.name.trim().is_empty() => {
                theme::hint(ui, "Write your name.");
            }
            None => theme::hint(
                ui,
                "Use letters only (dots and hyphens are allowed), at most 60.",
            ),
        }
        ui.add_space(space::M);
        let ready = name.is_some() && !self.form.section.is_empty();
        let start = match activity.kind {
            ActivityKind::Exam => "Start the exam",
            ActivityKind::Practical => "Start practical",
        };
        if kit::client_button(ui, ready, start) {
            match check_in(
                &self.args,
                activity,
                &self.form.section,
                self.form.roll,
                &self.form.name,
            ) {
                Ok(work) => {
                    if work.waiting {
                        // Opened once the server has brought the earlier work.
                        self.form.open_when_ready = true;
                        self.form.error.clear();
                    } else {
                        self.form.error = match open_work(&self.args, &work) {
                            Ok(()) => {
                                self.form.opening_since = Some(Instant::now());
                                String::new()
                            }
                            Err(e) => e,
                        };
                    }
                    lock(&self.shared).work = Some(work);
                }
                Err(e) => self.form.error = e,
            }
        }
        if !self.form.error.is_empty() {
            ui.add_space(space::S);
            theme::callout(ui, Tone::Error, &self.form.error);
        }
    }

    fn working(
        &mut self,
        ui: &mut Ui,
        activity: &Activity,
        mut work: LocalWork,
        file_state: FileState,
        saved_at: &str,
    ) {
        heading(ui, &activity.title);
        body(ui, &format!("You are {}.", work.check_in.label()));
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            let shown = if work.submitted {
                FileState::Submitted
            } else {
                file_state
            };
            let (tone, label) = match shown {
                FileState::Open => (Some(Tone::Info), "Open".to_string()),
                FileState::Saved if !saved_at.is_empty() => (None, format!("Saved at {saved_at}")),
                FileState::Saved => (None, "Saved".to_string()),
                FileState::Submitted => (Some(Tone::Success), "Submitted".to_string()),
                FileState::None => (Some(Tone::Error), "File missing".to_string()),
            };
            kit::status_chip(ui, tone, &label);
            ui.label(RichText::new(&work.file).size(text::SMALL).color(MUTED));
        });
        ui.add_space(space::M);

        if work.waiting {
            let (tone, text_) = match activity.restore {
                Restore::Failed => (
                    Tone::Warning,
                    "Your work from the last class could not be copied to this computer yet. \
                     The server tries again in a few minutes. If it keeps failing, tell your \
                     teacher.",
                ),
                _ => (
                    Tone::Info,
                    "Getting your work from the last class. It opens by itself when it is here.",
                ),
            };
            theme::callout(ui, tone, text_);
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            return;
        }
        if self.form.open_when_ready {
            self.form.open_when_ready = false;
            self.form.error = match open_work(&self.args, &work) {
                Ok(()) => {
                    self.form.opening_since = Some(Instant::now());
                    String::new()
                }
                Err(e) => e,
            };
        }

        if work.submitted {
            let text_ = if activity.collected {
                format!(
                    "Submitted at {}. Your teacher has your work.",
                    work.submitted_at
                )
            } else {
                format!(
                    "Submitted at {}. The server is collecting your file.",
                    work.submitted_at
                )
            };
            theme::callout(ui, Tone::Success, &text_);
            return;
        }
        if activity.ended && activity.collected {
            theme::callout(ui, Tone::Success, "Time is up. Your teacher has your work.");
            return;
        }
        if activity.ended {
            theme::callout(
                ui,
                Tone::Warning,
                "Time is up. Save your file now and close it. Your teacher collects the last \
                 saved version.",
            );
            ui.add_space(space::M);
        }
        if file_state == FileState::Open {
            // It opened: closing it later makes the button available again at once.
            self.form.opening_since = None;
        }
        let may_open = can_open(file_state, self.form.opening_since);
        if kit::client_button(ui, may_open, "Open my file") {
            self.form.error = match open_work(&self.args, &work) {
                Ok(()) => {
                    self.form.opening_since = Some(Instant::now());
                    String::new()
                }
                Err(e) => e,
            };
        }
        if file_state == FileState::Open {
            theme::hint(ui, "Your file is open. Find it on the taskbar.");
        } else if !may_open {
            theme::hint(ui, "Your file is opening. Please wait.");
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        ui.add_space(space::S);
        let open = file_state == FileState::Open;
        if self.form.confirm_submit {
            theme::callout(
                ui,
                Tone::Warning,
                "Submit now? Changes you make after this are not collected.",
            );
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, !open, "Yes, submit") {
                    self.form.confirm_submit = false;
                    match submit(&self.args, &mut work) {
                        Ok(()) => {
                            self.form.error.clear();
                            lock(&self.shared).work = Some(work.clone());
                        }
                        Err(e) => self.form.error = e,
                    }
                }
                if theme::button(ui, true, "Not yet") {
                    self.form.confirm_submit = false;
                }
            });
        } else if theme::button_with_tip(
            ui,
            !open && file_state != FileState::None,
            "Submit my work",
            "Save and close your file first.",
        ) {
            self.form.confirm_submit = true;
        }
        if open {
            ui.add_space(space::XS);
            theme::hint(ui, "To submit, save your file and close it first.");
        }
        if !self.form.error.is_empty() {
            ui.add_space(space::S);
            theme::callout(ui, Tone::Error, &self.form.error);
        }
    }

    fn status_page(&mut self, ui: &mut Ui) {
        heading(ui, "What is running now");
        let state = lock(&self.shared);
        let connection = if state.reply.is_some() && state.problem.is_empty() {
            "connected".to_string()
        } else if !state.reported_once {
            "connecting...".to_string()
        } else {
            "not reachable".to_string()
        };
        let pc = state
            .reply
            .as_ref()
            .map(|r| r.pc.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "not known yet".into());
        let mut rows: Vec<(&str, String)> = vec![
            ("This computer", pc),
            ("Server", format!("{} ({connection})", self.args.server)),
        ];
        match state.activity() {
            Some(a) => {
                let mut what = a.title.clone();
                if a.ended {
                    what.push_str(" (ended)");
                } else if !a.ends_at.is_empty() {
                    what.push_str(&format!(" (ends at {})", a.ends_at));
                }
                let label = match a.kind {
                    ActivityKind::Exam => "Exam",
                    ActivityKind::Practical => "Practical",
                };
                rows.push((label, what));
            }
            None => rows.push(("Practical or exam", "none".into())),
        }
        if let Some(work) = &state.work {
            rows.push(("Checked in as", work.check_in.label()));
            let file = match (state.file_state, work.submitted) {
                (_, true) => format!("submitted at {}", work.submitted_at),
                (FileState::Open, _) => "open".into(),
                (FileState::Saved, _) => format!("saved at {}", state.saved_at),
                _ => "missing".into(),
            };
            rows.push(("Your file", file));
        }
        drop(state);
        info_grid(ui, "status", &rows);
    }

    fn about_page(&mut self, ui: &mut Ui) {
        heading(ui, "Lab Client");
        body(
            ui,
            &format!(
                "Version {}. Part of Lab Manager for the school computer lab.",
                env!("CARGO_PKG_VERSION")
            ),
        );
        ui.add_space(space::M);
        let rows = [
            ("Server", self.args.server.clone()),
            (
                "Your work",
                format!(
                    "{} and {}",
                    self.args.files.join("Practical").display(),
                    self.args.files.join("Exam").display()
                ),
            ),
        ];
        info_grid(ui, "about", &rows);
        ui.add_space(space::M);
        body(
            ui,
            "Lab Client starts when you sign in and keeps running next to the clock. It cannot \
             be closed: closing the window only hides it.",
        );
    }
}

fn help_page(ui: &mut Ui) {
    heading(ui, "Help");
    let steps = [
        (
            "Start",
            "When your teacher starts a practical, this window opens. Choose your class, \
             your roll number and write your name, then press Start practical.",
        ),
        (
            "Work",
            "Your file opens by itself. Save often (Ctrl+S). If you close it, use Open my file \
             to open it again.",
        ),
        (
            "Submit",
            "When you are done, save and close the file, then press Submit my work.",
        ),
        (
            "Time is up",
            "Save and close your file at once. Your teacher collects the last saved version.",
        ),
        (
            "Find me again",
            "Click the green icon next to the clock. If you do not see it, click the small \
             arrow next to the clock.",
        ),
    ];
    for (title, text_) in steps {
        ui.label(
            RichText::new(title)
                .font(theme::semibold(text::BODY + 1.0))
                .color(GREEN),
        );
        body(ui, text_);
        ui.add_space(space::S);
    }
}

fn info_grid(ui: &mut Ui, id: &str, rows: &[(&str, String)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([space::M, space::S])
        .show(ui, |ui| {
            for (label, value) in rows {
                ui.label(RichText::new(*label).color(MUTED));
                ui.label(RichText::new(value).color(INK));
                ui.end_row();
            }
        });
}

/// Opens the window (hidden after its first frames) and runs until Windows signs out.
pub fn run(args: Args) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lab Client")
            .with_inner_size([680.0, 700.0])
            .with_resizable(false)
            .with_close_button(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_taskbar(false),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: lab_manager::wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "Lab Client",
        options,
        Box::new(move |cc| Ok(Box::new(ClientApp::new(cc, args)))),
    )
    .map_err(|e| format!("Lab Client could not open its window: {e}"))
}

#[cfg(windows)]
mod tray {
    use crate::{lock, Page, SharedState};
    use lab_manager::tray::{icon_rgba, WindowHandle};
    use std::sync::Arc;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    /// The icon's colour: green, so it is not mistaken for Lab Manager's blue one.
    const CLIENT_GREEN: [u8; 4] = [0x15, 0x80, 0x3D, 0xFF];

    /// The icon next to the clock. Its menu has no Quit on purpose.
    pub struct Tray {
        _icon: TrayIcon,
    }

    impl Tray {
        pub fn new(
            hwnd: WindowHandle,
            ctx: eframe::egui::Context,
            shared: &SharedState,
        ) -> Result<Self, String> {
            let items = [
                (MenuItem::new("Open Lab Client", true, None), Page::Main),
                (
                    MenuItem::new("What is running now", true, None),
                    Page::Status,
                ),
                (MenuItem::new("Help", true, None), Page::Help),
                (MenuItem::new("About Lab Client", true, None), Page::About),
            ];
            let menu = Menu::new();
            for (i, (item, _)) in items.iter().enumerate() {
                if i == 2 {
                    menu.append(&PredefinedMenuItem::separator())
                        .map_err(|e| e.to_string())?;
                }
                menu.append(item).map_err(|e| e.to_string())?;
            }
            let (rgba, width, height) = icon_rgba(CLIENT_GREEN);
            let icon = Icon::from_rgba(rgba, width, height).map_err(|e| e.to_string())?;
            let tray = TrayIconBuilder::new()
                .with_tooltip("Lab Client")
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .build()
                .map_err(|e| format!("cannot add the notification-area icon: {e}"))?;

            let click_ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let left_click = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if left_click {
                    hwnd.show();
                    click_ctx.request_repaint();
                }
            }));
            let pages: Vec<_> = items
                .iter()
                .map(|(item, page)| (item.id().clone(), *page))
                .collect();
            let shared = shared.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if let Some((_, page)) = pages.iter().find(|(id, _)| *id == event.id) {
                    lock(&shared).page = *page;
                    hwnd.show();
                    ctx.request_repaint();
                }
            })));
            Ok(Tray { _icon: tray })
        }
    }
}

#[cfg(not(windows))]
mod tray {
    use crate::SharedState;
    use lab_manager::tray::WindowHandle;

    /// Other systems run Lab Client only for development: no icon.
    pub struct Tray;

    impl Tray {
        pub fn new(
            _hwnd: WindowHandle,
            _ctx: eframe::egui::Context,
            _shared: &SharedState,
        ) -> Result<Self, String> {
            Err("the notification-area icon exists only on Windows".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_manager::client_link::{CheckIn, Reply};

    #[test]
    fn open_my_file_is_greyed_out_while_opening_or_open() {
        assert!(can_open(FileState::Saved, None));
        assert!(can_open(FileState::None, None));
        assert!(!can_open(FileState::Open, None));
        assert!(!can_open(FileState::Saved, Some(Instant::now())));
        // A machine started less than a minute ago has no Instant that far back.
        if let Some(long_ago) = Instant::now().checked_sub(Duration::from_secs(OPENING_SECONDS + 1))
        {
            assert!(can_open(FileState::Saved, Some(long_ago)));
            assert!(!can_open(FileState::Open, Some(long_ago)));
        }
    }

    #[test]
    fn waits_for_the_student_only_when_needed() {
        let mut state = Shared::default();
        assert!(!needs_student(&state));
        let activity = Activity {
            id: "p".into(),
            ..Activity::default()
        };
        state.reply = Some(Reply {
            activity: Some(activity),
            ..Reply::default()
        });
        assert!(needs_student(&state), "not checked in");
        state.work = Some(LocalWork {
            kind: ActivityKind::Practical,
            check_in: CheckIn {
                section: "9 A".into(),
                roll: 1,
                name: "A".into(),
                activity: "p".into(),
            },
            file: "f".into(),
            submitted: false,
            submitted_at: String::new(),
            round: 0,
            waiting: false,
        });
        assert!(!needs_student(&state), "working");
        if let Some(a) = state.reply.as_mut().and_then(|r| r.activity.as_mut()) {
            a.ended = true;
        }
        assert!(needs_student(&state), "time is up");
        if let Some(w) = state.work.as_mut() {
            w.submitted = true;
        }
        assert!(!needs_student(&state), "submitted");
    }
}

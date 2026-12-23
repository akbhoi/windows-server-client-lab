//! Lab Client's window and its icon in the notification area.
//!
//! Normal mode: a small desktop window (title strip, page rail, status bar) that hides next to
//! the clock. There is no Close, Quit or Exit anywhere: the window has no close button, closing
//! it (Alt+F4) only hides it, and the icon's menu has no Quit. The window is hidden after it has
//! drawn its first frames and comes back when the student clicks the icon, picks a menu item,
//! or the teacher starts a practical.
//!
//! A locked practical: the window covers the whole screen, the taskbar included, for as long as
//! it runs. The student's program opens over it, full screen (guard.rs); closing the program
//! shows Lab Client again. No restart is needed.
//!
//! The school screen and the home screen (home.rs) cover the whole screen in the same way.

mod home;

use crate::{
    check_in, class_key, guard, lock, open_work, reopen_website, spawn_reporter, submit_now, win,
    Args, LocalWork, Page, Phase, Shared, SharedState, APP,
};
use chrono::{Local, NaiveTime, Timelike};
use eframe::egui::{self, RichText, Ui, Vec2};
use lab_manager::client_link::{self, Activity, ActivityKind, FileState, Restore};
use lab_manager::kit;
use lab_manager::theme::{self, icon, space, text, Tone, CARD, GREEN, INK, LINE, MUTED};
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
    /// Open the file as soon as the server has copied it back (a later class).
    open_when_ready: bool,
    /// The class of the practical the form is for ([`class_key`]).
    class: String,
}

impl Form {
    /// Empties the form when another practical or class starts: someone else may sit here now.
    fn start(&mut self, activity: &Activity) {
        let class = class_key(activity);
        if self.class != class {
            *self = Form {
                roll: 1,
                class,
                ..Form::default()
            };
        }
    }
}

/// The normal window's size, in points.
const WINDOW_SIZE: [f32; 2] = [820.0, 600.0];
/// Height of the normal window's title strip and status bar.
const TITLE_HEIGHT: f32 = 44.0;
const STATUS_HEIGHT: f32 = 28.0;

/// Whether "Open my file" may be pressed: not while the file is open, nor while it is starting.
fn can_open(file_state: FileState, opening: bool) -> bool {
    file_state != FileState::Open && !opening
}

/// Seconds from `now` to `ends_at` ("HH:MM" on the server's clock, which the PCs follow as
/// domain members). An end time more than 12 hours back is taken as after midnight.
fn seconds_left(ends_at: &str, now: NaiveTime) -> Option<i64> {
    let end = NaiveTime::parse_from_str(ends_at.trim(), "%H:%M").ok()?;
    let mut left =
        i64::from(end.num_seconds_from_midnight()) - i64::from(now.num_seconds_from_midnight());
    if left < -12 * 3600 {
        left += 24 * 3600;
    }
    Some(left.max(0))
}

struct ClientApp {
    args: Args,
    shared: SharedState,
    hwnd: Option<WindowHandle>,
    tray: Option<tray::Tray>,
    /// Adding the icon failed: not tried again.
    tray_failed: bool,
    form: Form,
    frames: u64,
    /// The window was asked to show before the first hide: keep it.
    keep_visible: bool,
    on_top: bool,
    /// What the screen shows (see [`Phase`]).
    phase: Phase,
    /// Full screen: what it shows, whether it is on top of everything, and the screen size
    /// last applied to the window.
    applied: Option<(Phase, bool, Vec2)>,
    /// The school screen and the home screen.
    home: Option<home::Home>,
}

impl ClientApp {
    fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::install(&cc.egui_ctx);
        let shared = SharedState::default();
        {
            let mut state = lock(&shared);
            state.shell = args.shell_window;
            state.follows_class = args.shell_window
                || !win::is_administrator().unwrap_or_else(|e| {
                    eprintln!("Lab Client: cannot tell who is signed in: {e}");
                    false
                });
        }
        if args.shell_window {
            let mut state = lock(&shared);
            state.reply = crate::home::recall(&args.files);
            state.work = state
                .activity()
                .and_then(|a| crate::load_local(&args.files, a));
        }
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
        // Not on a PC that starts in Lab Client: when a teacher asks for the desktop there, Windows
        // starts Lab Client a second time, and the window would open without a reason.
        if let Some(h) = hwnd.filter(|_| !args.shell_window) {
            if let Err(e) = lab_manager::tray::show_on_second_start(APP, h, cc.egui_ctx.clone()) {
                eprintln!("Lab Client: {e}");
            }
        }
        if let Some(h) = hwnd {
            let ctx = cc.egui_ctx.clone();
            guard::spawn(shared.clone(), args.files.clone(), h, move || {
                ctx.request_repaint()
            });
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
            home: Some(home::Home::load()),
            args,
            shared,
            hwnd,
            tray: None,
            tray_failed: false,
            form: Form {
                roll: 1,
                ..Form::default()
            },
            frames: 0,
            keep_visible: false,
            on_top: false,
            phase: Phase::Off,
            applied: None,
        }
    }

    /// The icon next to the clock, as soon as there is a taskbar.
    fn add_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() || self.tray_failed {
            return;
        }
        let Some(h) = self.hwnd else { return };
        if !win::has_taskbar() {
            // Explorer is still starting.
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        match tray::Tray::new(h, ctx.clone(), &self.shared) {
            Ok(t) => self.tray = Some(t),
            Err(e) => {
                eprintln!("Lab Client: {e}");
                self.tray_failed = true;
            }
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
        let phase = lock(&self.shared).phase();
        self.phase = phase;
        if phase != Phase::Off {
            // The home screen is behind the programs, except for a check-in. When time is up it
            // only comes to the front (`SharedState::show`): the student may still have to
            // save in their program.
            let top = match phase {
                Phase::Home => {
                    let state = lock(&self.shared);
                    needs_student(&state) && state.work.is_none()
                }
                _ => matches!(phase, Phase::Attend | Phase::School),
            };
            self.cover_screen(ctx, phase, top);
            return;
        }
        if self.applied.take().is_some() {
            self.leave_screen(ctx);
        }
        self.add_tray(ctx);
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
        } else if self.frames < 2 {
            ctx.request_repaint();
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

    /// Locked, the school screen or the home screen: never closes or hides, as large as the screen. On `top` of
    /// everything while it waits for the student; while the student works their program is in
    /// front (guard.rs).
    fn cover_screen(&mut self, ctx: &egui::Context, phase: Phase, top: bool) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.keep_visible = true;
        self.on_top = false;
        lock(&self.shared).show = false;
        let Some(screen) = ctx.input(|i| i.viewport().monitor_size) else {
            // Not known on the very first frame: ask again soon.
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        };
        if self.applied == Some((phase, top, screen)) {
            return;
        }
        self.applied = Some((phase, top, screen));
        let level = if top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        // The window library keeps the top pixel row for the window's shadow, and the desktop
        // shows through it: that row goes above the screen.
        let row = 1.0 / ctx.pixels_per_point();
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(0.0, -row)));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
            screen + Vec2::new(0.0, row),
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        // Not while the student's file is saved: the keys for it would land here instead.
        if top && !lock(&self.shared).closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// The locked practical is over: the small window again, hidden next to the
    /// clock.
    fn leave_screen(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::Normal,
        ));
        let size = Vec2::from(WINDOW_SIZE);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            let corner = ((screen - size) / 2.0).max(Vec2::ZERO);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(corner.to_pos2()));
        }
        lock(&self.shared).page = Page::Main;
        // Hidden a few frames later, like at the start: these commands would show it again.
        self.keep_visible = false;
        self.frames = 0;
        ctx.request_repaint();
    }

    /// Starts the student's program; in a locked practical it then covers the screen.
    fn open_file(&mut self, work: &LocalWork) {
        self.form.error = match open_work(&self.args, work) {
            Ok(()) => {
                lock(&self.shared).opening_since = Some(Instant::now());
                String::new()
            }
            Err(e) => e,
        };
    }

    /// Locked: the student's program in front again.
    fn back_to_work(&mut self) {
        let title = lock(&self.shared).keep().title;
        if let Some(title) = title {
            if let Err(e) = win::focus_window(&title) {
                self.form.error = format!("Cannot bring your file to the front: {e}");
            }
        }
    }
}

/// True while a practical waits for this student: not checked in yet, or time is up and the
/// work was neither submitted nor collected.
fn needs_student(state: &Shared) -> bool {
    let Some(activity) = state.activity() else {
        return false;
    };
    if activity.is_website() {
        return false;
    }
    match &state.work {
        None => !activity.ended,
        Some(work) => activity.ended && !work.submitted && !activity.collected,
    }
}

/// What the window shows, read once per frame.
struct View {
    reported: bool,
    connected: bool,
    problem: String,
    pc: String,
    activity: Option<Activity>,
    work: Option<LocalWork>,
    file_state: FileState,
    saved_at: String,
    sections: Vec<String>,
    sizes: BTreeMap<String, u8>,
    page: Page,
    closing: bool,
    note: String,
    website_open: bool,
    /// The student's program was just started.
    opening: bool,
    lock_problem: String,
    last_contact: Option<Instant>,
    /// The students' open programs, for the home screen.
    open: Vec<String>,
    /// The name of the website open on the home screen.
    site: Option<String>,
    /// Its window is there.
    site_shown: bool,
}

impl View {
    fn read(shared: &SharedState) -> Self {
        let state = lock(shared);
        let reply = state.reply.as_ref();
        View {
            reported: state.reported_once,
            connected: state.reported_once && reply.is_some() && state.problem.is_empty(),
            problem: state.problem.clone(),
            pc: reply
                .map(|r| r.pc.clone())
                .or_else(|| std::env::var("COMPUTERNAME").ok())
                .unwrap_or_default(),
            activity: state.activity().cloned(),
            work: state.work.clone(),
            file_state: state.file_state,
            saved_at: state.saved_at.clone(),
            sections: reply.map(|r| r.sections.clone()).unwrap_or_default(),
            sizes: reply.map(|r| r.class_sizes.clone()).unwrap_or_default(),
            page: state.page,
            closing: state.closing,
            note: state.time_up_note.clone(),
            website_open: state.website.is_some(),
            opening: state.is_opening(),
            lock_problem: state.lock_problem.clone(),
            last_contact: state.last_contact,
            open: state.open.programs.clone(),
            site: state.site_name(),
            site_shown: state.open.site.is_some(),
        }
    }

    /// The file's state as the student sees it.
    fn shown_state(&self) -> FileState {
        match &self.work {
            Some(w) if w.submitted => FileState::Submitted,
            _ => self.file_state,
        }
    }

    /// Time left, when the practical has an end time and has not ended.
    fn time_left(&self) -> Option<i64> {
        let a = self.activity.as_ref().filter(|a| !a.ended)?;
        seconds_left(&a.ends_at, Local::now().time())
    }
}

impl eframe::App for ClientApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_window(&ctx);
        self.frames += 1;
        let view = View::read(&self.shared);
        if view.time_left().is_some() || view.closing {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        match self.phase {
            Phase::Off => self.window_ui(ui, &view),
            Phase::Attend | Phase::Work => self.full_ui(ui, &view),
            Phase::School => self.school_ui(ui, &view),
            Phase::Home => self.home_ui(ui, &view),
        }
    }
}

impl ClientApp {
    /// Normal mode: title strip, page rail, status bar and the page.
    fn window_ui(&mut self, ui: &mut Ui, view: &View) {
        let title = egui::Panel::top("title")
            .exact_size(TITLE_HEIGHT)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDE)
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(ui, |ui| self.title_strip(ui, view))
            .response;
        ui.painter().hline(
            title.rect.x_range(),
            title.rect.bottom() - 0.5,
            egui::Stroke::new(1.0, LINE),
        );
        let status = egui::Panel::bottom("status")
            .exact_size(STATUS_HEIGHT)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SUBTLE)
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(ui, |ui| self.status_bar(ui, view))
            .response
            .rect;
        ui.painter().hline(
            status.x_range(),
            status.top() + 0.5,
            egui::Stroke::new(1.0, LINE),
        );
        let rail = egui::Panel::left("rail")
            .exact_size(196.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::PAPER)
                    .inner_margin(egui::Margin::symmetric(10, 14)),
            )
            .show(ui, |ui| {
                for (p, glyph, label) in [
                    (Page::Main, icon::PRACTICAL, "Practical"),
                    (Page::Status, icon::PCS, "What is running"),
                    (Page::Help, icon::HELP, "Help"),
                    (Page::About, icon::INFO, "About"),
                ] {
                    if kit::client_nav_item(ui, view.page == p, glyph, label) {
                        lock(&self.shared).page = p;
                    }
                    ui.add_space(2.0);
                }
            })
            .response
            .rect;
        ui.painter().vline(
            rail.right() - 0.5,
            rail.y_range(),
            egui::Stroke::new(1.0, LINE),
        );
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CARD))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(28, 24))
                            .show(ui, |ui| match view.page {
                                Page::Main => self.main_page(ui, view),
                                Page::Status => self.status_page(ui, view),
                                Page::Help => help_page(ui),
                                Page::About => self.about_page(ui),
                            });
                    });
            });
    }

    fn title_strip(&mut self, ui: &mut Ui, view: &View) {
        // Dragging the strip moves the window (it has no Windows title bar). Sensed before the
        // buttons, so they stay on top and keep their clicks.
        let drag = ui.interact(
            ui.max_rect(),
            ui.scope_id().with("drag"),
            egui::Sense::drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.horizontal_centered(|ui| {
            kit::client_logo(ui, 24.0);
            ui.add_space(space::XS);
            ui.label(
                RichText::new("Lab Client")
                    .font(theme::semibold(text::SECTION))
                    .color(INK),
            );
            if !view.pc.is_empty() {
                ui.label(RichText::new(&view.pc).size(text::SMALL).color(MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.hwnd.is_some()
                    && theme::button_with_tip(
                        ui,
                        true,
                        "Hide",
                        "Lab Client keeps running next to the clock.",
                    )
                {
                    self.hide();
                }
                ui.add_space(space::S);
                kit::connection_chip(ui, view.connected, connection_word(view), false);
            });
        });
    }

    fn status_bar(&self, ui: &mut Ui, view: &View) {
        ui.horizontal_centered(|ui| {
            let contact = match view.last_contact {
                Some(t) => format!("last answer {} s ago", t.elapsed().as_secs()),
                None => "no answer yet".into(),
            };
            ui.label(
                RichText::new(format!("Server {}  ·  {contact}", self.args.server))
                    .size(text::SMALL)
                    .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                        .size(text::SMALL)
                        .color(MUTED),
                );
            });
        });
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }

    /// Locked, the whole screen: the dark bar and the page in the middle.
    fn full_ui(&mut self, ui: &mut Ui, view: &View) {
        egui::Panel::top("client-bar")
            .exact_size(kit::CLIENT_BAR_HEIGHT)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(kit::CLIENT_BAR)
                    .inner_margin(egui::Margin::symmetric(20, 0)),
            )
            .show(ui, |ui| {
                let name = self.home.as_ref().map(|h| home::school_name(&h.info));
                client_bar(ui, view, name.unwrap_or("Lab Client"));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PAPER))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().min(960.0);
                        let side = (ui.available_width() - width) / 2.0;
                        ui.add_space(space::L);
                        ui.horizontal(|ui| {
                            ui.add_space(side.max(space::L));
                            ui.vertical(|ui| {
                                ui.set_width(width - space::L);
                                egui::Frame::new()
                                    .fill(CARD)
                                    .stroke(egui::Stroke::new(1.0, LINE))
                                    .corner_radius(egui::CornerRadius::same(16))
                                    .inner_margin(egui::Margin::same(36))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        self.main_page(ui, view);
                                    });
                                if !view.lock_problem.is_empty() {
                                    ui.add_space(space::S);
                                    theme::hint(ui, &view.lock_problem);
                                }
                            });
                        });
                    });
            });
    }
}

/// The dark bar: logo, practical, who, the connection and the time left.
fn client_bar(ui: &mut Ui, view: &View, name: &str) {
    ui.horizontal_centered(|ui| {
        kit::client_logo(ui, 28.0);
        ui.add_space(space::S);
        let title = view
            .activity
            .as_ref()
            .map(|a| a.title.clone())
            .unwrap_or_else(|| name.into());
        ui.label(
            RichText::new(title)
                .font(theme::semibold(text::SECTION))
                .color(egui::Color32::WHITE),
        );
        let who = match &view.work {
            Some(w) => w.check_in.label(),
            None => String::new(),
        };
        let line = [who.as_str(), view.pc.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("  ·  ");
        if !line.is_empty() {
            ui.add_space(space::S);
            ui.label(
                RichText::new(line)
                    .size(text::BODY)
                    .color(theme::CONSOLE_TEXT),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            kit::connection_chip(ui, view.connected, connection_word(view), true);
            ui.add_space(space::M);
            if let Some(left) = view.time_left() {
                let color = if left <= 300 {
                    theme::CONSOLE_WARNING
                } else {
                    egui::Color32::WHITE
                };
                // Right to left: "1:24:37 left".
                ui.label(
                    RichText::new("left")
                        .size(text::SMALL)
                        .color(theme::CONSOLE_TEXT),
                );
                ui.label(
                    RichText::new(kit::countdown(left))
                        .font(theme::semibold(text::HEADING))
                        .color(color),
                );
            }
        });
    });
}

/// "connected", "connecting..." or "not reachable".
fn connection_word(view: &View) -> &'static str {
    if view.connected {
        "Connected"
    } else if !view.reported {
        "Connecting..."
    } else {
        "Not reachable"
    }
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

/// A small grey label over a group of choices.
fn label(ui: &mut Ui, text_: &str) {
    ui.label(
        RichText::new(text_)
            .font(theme::semibold(text::SMALL))
            .color(MUTED),
    );
    ui.add_space(space::XS);
}

impl ClientApp {
    fn main_page(&mut self, ui: &mut Ui, view: &View) {
        if !view.reported {
            heading(ui, "Connecting...");
            body(
                ui,
                &format!("Lab Client is contacting {}.", self.args.server),
            );
            return;
        }
        if view.connected || view.activity.is_some() {
            // Shown below.
        } else {
            heading(ui, "Server not reachable");
            body(
                ui,
                "Lab Client cannot reach the lab server. It keeps trying. Tell your teacher if \
                 this does not go away.",
            );
            if !view.problem.is_empty() {
                ui.add_space(space::S);
                theme::hint(ui, &view.problem);
            }
            return;
        }
        let Some(activity) = view.activity.clone() else {
            heading(ui, "Nothing to do now");
            body(
                ui,
                "No practical or exam is running for this computer. This window opens by itself \
                 when your teacher starts one.",
            );
            return;
        };
        self.form.start(&activity);
        if activity.is_website() {
            self.website_page(ui, &activity, view);
        } else {
            match view.work.clone() {
                None if activity.ended => {
                    heading(ui, &activity.title);
                    body(ui, &format!("This {} has ended.", activity.kind.noun()));
                }
                None => self.check_in_form(ui, &activity, &view.sections, &view.sizes),
                Some(work) => self.working(ui, &activity, work, view),
            }
        }
        if !view.problem.is_empty() {
            ui.add_space(space::M);
            theme::hint(
                ui,
                &format!("Last contact with the server failed: {}", view.problem),
            );
        }
    }

    fn website_page(&mut self, ui: &mut Ui, activity: &Activity, view: &View) {
        heading(ui, &activity.title);
        if activity.ended {
            body(ui, &format!("This {} has ended.", activity.kind.noun()));
            return;
        }
        let host = client_link::web_host(&activity.url).unwrap_or_default();
        body(
            ui,
            &format!(
                "Your teacher opened a website for this {}: {host}",
                activity.kind.noun()
            ),
        );
        ui.add_space(space::M);
        if view.website_open {
            theme::hint(ui, "The website is open.");
        } else if kit::client_button(ui, true, "Open the website") {
            self.form.error = match reopen_website(&self.shared) {
                Ok(()) => String::new(),
                Err(e) => e,
            };
        }
        if !self.form.error.is_empty() {
            ui.add_space(space::S);
            theme::callout(ui, Tone::Error, &self.form.error);
        }
    }

    fn check_in_form(
        &mut self,
        ui: &mut Ui,
        activity: &Activity,
        sections: &[String],
        sizes: &BTreeMap<String, u8>,
    ) {
        let wide = ui.available_width() >= 760.0;
        if wide {
            ui.columns(2, |cols| {
                check_in_intro(&mut cols[0], activity);
                self.check_in_fields(&mut cols[1], activity, sections, sizes);
            });
        } else {
            check_in_intro(ui, activity);
            ui.add_space(space::M);
            self.check_in_fields(ui, activity, sections, sizes);
        }
    }

    fn check_in_fields(
        &mut self,
        ui: &mut Ui,
        activity: &Activity,
        sections: &[String],
        sizes: &BTreeMap<String, u8>,
    ) {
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
        label(ui, "CLASS AND SECTION");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::S);
            for s in sections {
                let selected = self.form.section == *s;
                if kit::client_choice(ui, selected, true, s, Vec2::new(96.0, 44.0)) {
                    self.form.section = s.clone();
                }
            }
        });
        ui.add_space(space::M);
        let rolls = client_link::roll_count(sizes, &self.form.section);
        if self.form.roll > rolls {
            self.form.roll = 1;
        }
        label(ui, "ROLL NUMBER");
        let enabled = !self.form.section.is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for r in 1..=rolls {
                let selected = enabled && self.form.roll == r;
                if kit::client_choice(ui, selected, enabled, &r.to_string(), Vec2::new(42.0, 34.0))
                {
                    self.form.roll = r;
                }
            }
        });
        ui.add_space(space::M);
        label(ui, "YOUR FULL NAME");
        ui.add(
            theme::field(&mut self.form.name, ui.available_width().min(360.0))
                .hint_text("as in the register"),
        );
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
                        self.open_file(&work);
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

    fn working(&mut self, ui: &mut Ui, activity: &Activity, work: LocalWork, view: &View) {
        let file_state = view.file_state;
        heading(ui, &activity.title);
        body(ui, &format!("You are {}.", work.check_in.label()));
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            let (tone, label) = match view.shown_state() {
                FileState::Open => (Some(Tone::Info), "Open".to_string()),
                FileState::Saved if !view.saved_at.is_empty() => {
                    (None, format!("Saved at {}", view.saved_at))
                }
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
            self.open_file(&work);
        }
        if view.closing {
            theme::callout(
                ui,
                Tone::Info,
                "Saving and closing your file. Please do not touch the keyboard or the mouse.",
            );
            return;
        }
        if !view.note.is_empty() && (work.submitted || activity.ended) {
            theme::callout(ui, Tone::Info, &view.note);
            ui.add_space(space::S);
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
        let open = file_state == FileState::Open;
        let may_open = can_open(file_state, view.opening);
        if open && self.phase != Phase::Off && !activity.ended {
            if kit::client_button(ui, true, "Back to my file") {
                self.back_to_work();
            }
        } else if kit::client_button(ui, may_open, "Open my file") {
            self.open_file(&work);
        }
        if open && self.phase == Phase::Off {
            theme::hint(ui, "Your file is open. Find it on the taskbar.");
        } else if !open && !may_open {
            theme::hint(ui, "Your file is opening. Please wait.");
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        ui.add_space(space::S);
        if self.form.confirm_submit {
            let question = if open {
                "Submit now? Lab Client saves and closes your file, then submits it. Changes \
                 you make after this are not collected."
            } else {
                "Submit now? Changes you make after this are not collected."
            };
            theme::callout(ui, Tone::Warning, question);
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, true, "Yes, submit") {
                    self.form.confirm_submit = false;
                    self.form.error = match submit_now(&self.args, &self.shared) {
                        Ok(()) => String::new(),
                        Err(e) => e,
                    };
                }
                if theme::button(ui, true, "Not yet") {
                    self.form.confirm_submit = false;
                    if self.phase != Phase::Off && open {
                        self.back_to_work();
                    }
                }
            });
        } else if theme::button_with_tip(
            ui,
            file_state != FileState::None,
            "Submit my work",
            "Your file is missing. Tell your teacher.",
        ) {
            self.form.confirm_submit = true;
        }
        if !self.form.error.is_empty() {
            ui.add_space(space::S);
            theme::callout(ui, Tone::Error, &self.form.error);
        }
    }

    fn status_page(&mut self, ui: &mut Ui, view: &View) {
        heading(ui, "What is running now");
        let pc = if view.pc.is_empty() {
            "not known yet".to_string()
        } else {
            view.pc.clone()
        };
        let mut rows: Vec<(&str, String)> = vec![
            ("This computer", pc),
            (
                "Server",
                format!(
                    "{} ({})",
                    self.args.server,
                    connection_word(view).to_lowercase()
                ),
            ),
        ];
        match &view.activity {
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
                if a.is_website() {
                    rows.push(("Website", client_link::web_host(&a.url).unwrap_or_default()));
                }
            }
            None => rows.push(("Practical or exam", "none".into())),
        }
        if let Some(work) = &view.work {
            rows.push(("Checked in as", work.check_in.label()));
            let file = match (view.file_state, work.submitted) {
                (_, true) => format!("submitted at {}", work.submitted_at),
                (FileState::Open, _) => "open".into(),
                (FileState::Saved, _) => format!("saved at {}", view.saved_at),
                _ => "missing".into(),
            };
            rows.push(("Your file", file));
        }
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

/// The left half of the check-in: what is running and what to do.
fn check_in_intro(ui: &mut Ui, activity: &Activity) {
    let noun = match activity.kind {
        ActivityKind::Exam => "Exam",
        ActivityKind::Practical => "Practical",
    };
    ui.label(
        RichText::new(noun.to_uppercase())
            .font(theme::semibold(text::SMALL))
            .color(GREEN),
    );
    ui.add_space(space::XS);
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
        ui.add_space(space::S);
        body(ui, &format!("It ends at {}.", activity.ends_at));
    }
    ui.add_space(space::M);
    theme::hint(
        ui,
        "Your file opens by itself after Start. Save often with Ctrl+S. At the end time Lab \
         Client saves, closes and submits it for you.",
    );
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
            "Your file opens by itself. Save often (Ctrl+S). In a full-screen practical, close \
             your file to see this window and the time left. Open my file opens it again.",
        ),
        (
            "Submit",
            "When you are done, press Submit my work. If your file is still open, Lab Client \
             saves and closes it first.",
        ),
        (
            "Time is up",
            "Lab Client saves, closes and submits your file by itself. Your teacher gets the \
             last saved version.",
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

/// Opens the window (hidden after its first frames in normal mode) and runs until Windows
/// signs out.
pub fn run(args: Args) -> Result<(), String> {
    let builder = egui::ViewportBuilder::default()
        .with_title("Lab Client")
        .with_decorations(false)
        .with_resizable(false)
        .with_close_button(false)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_taskbar(false)
        .with_inner_size(WINDOW_SIZE);
    let options = eframe::NativeOptions {
        viewport: builder,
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
    use lab_manager::client_link::{CheckIn, Reply, Screen};

    #[test]
    fn open_my_file_waits_while_the_file_is_open_or_opening() {
        assert!(can_open(FileState::Saved, false));
        assert!(!can_open(FileState::Open, false), "open");
        assert!(!can_open(FileState::Saved, true), "starting");
        let mut state = Shared::default();
        assert!(!state.is_opening());
        state.opening_since = Some(Instant::now());
        assert!(state.is_opening());
        // A minute later the program did not open the file: the student may try again.
        if let Some(long_ago) = Instant::now().checked_sub(Duration::from_secs(61)) {
            state.opening_since = Some(long_ago);
            assert!(!state.is_opening());
        }
    }

    #[test]
    fn the_form_is_empty_for_the_next_class() {
        let mut activity = Activity {
            id: "p".into(),
            ..Activity::default()
        };
        let mut form = Form::default();
        form.start(&activity);
        assert_eq!(form.roll, 1);
        form.name = "asha verma".into();
        form.section = "9 A".into();
        form.roll = 4;
        form.start(&activity);
        assert_eq!(
            form.name, "asha verma",
            "kept while the student fills it in"
        );
        activity.round = 1;
        form.start(&activity);
        assert!(form.name.is_empty() && form.section.is_empty());
        assert_eq!(form.roll, 1);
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

    #[test]
    fn the_end_time_counts_down_across_midnight() {
        let at = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap_or_default();
        assert_eq!(seconds_left("11:30", at(10, 0)), Some(5400));
        assert_eq!(
            seconds_left("11:30", at(11, 45)),
            Some(0),
            "past: zero, not negative"
        );
        assert_eq!(seconds_left("00:30", at(23, 30)), Some(3600));
        assert_eq!(seconds_left("", at(10, 0)), None);
        assert_eq!(seconds_left("soon", at(10, 0)), None);
    }

    #[test]
    fn a_locked_practical_covers_the_screen_without_a_restart() {
        let mut state = Shared::default();
        assert_eq!(state.phase(), Phase::Off, "nothing running");
        let reply = |locked| Reply {
            activity: Some(Activity {
                id: "p".into(),
                locked,
                ..Activity::default()
            }),
            ..Reply::default()
        };
        state.reply = Some(reply(false));
        assert_eq!(state.phase(), Phase::Off, "not a full-screen one");
        state.reply = Some(reply(true));
        assert_eq!(state.phase(), Phase::Attend, "check-in");
        state.work = Some(LocalWork {
            kind: ActivityKind::Practical,
            check_in: CheckIn {
                section: "9 A".into(),
                roll: 1,
                name: "A".into(),
                activity: "p".into(),
            },
            file: "f.docx".into(),
            submitted: false,
            submitted_at: String::new(),
            round: 0,
            waiting: false,
        });
        state.file_state = FileState::Saved;
        assert_eq!(state.phase(), Phase::Attend, "file closed");
        state.opening_since = Some(Instant::now());
        assert_eq!(state.phase(), Phase::Work, "program starting");
        state.opening_since = None;
        state.file_state = FileState::Open;
        assert_eq!(state.phase(), Phase::Work, "working");
        state.closing = true;
        assert_eq!(state.phase(), Phase::Attend, "saving at the end");
        state.closing = false;
        if let Some(a) = state.reply.as_mut().and_then(|r| r.activity.as_mut()) {
            a.ended = true;
        }
        assert_eq!(state.phase(), Phase::Attend, "time is up");
        if let Some(a) = state.reply.as_mut().and_then(|r| r.activity.as_mut()) {
            a.collected = true;
        }
        assert_eq!(state.phase(), Phase::Off, "ended and collected");
        assert!(!needs_student(&state), "nothing left to do");
        if let Some(a) = state.reply.as_mut().and_then(|r| r.activity.as_mut()) {
            a.ended = false;
            a.collected = false;
            a.url = "https://example.org".into();
        }
        state.work = None;
        assert_eq!(state.phase(), Phase::Attend, "website closed");
        assert!(!needs_student(&state), "a website needs no check-in");
        if let Some(a) = state.reply.as_mut().and_then(|r| r.activity.as_mut()) {
            a.ended = true;
        }
        assert_eq!(state.phase(), Phase::Off, "the website ended");
        state.reply = Some(Reply::default());
        assert_eq!(state.phase(), Phase::Off, "closed by the teacher");
    }

    #[test]
    fn the_class_page_decides_what_a_pc_shows_without_a_full_screen_practical() {
        let answer = |screen, activity: Option<(bool, bool)>| Reply {
            screen,
            activity: activity.map(|(locked, ended)| Activity {
                id: "p".into(),
                locked,
                ended,
                ..Activity::default()
            }),
            ..Reply::default()
        };
        for shell in [false, true] {
            let mut state = Shared {
                shell,
                follows_class: true,
                ..Shared::default()
            };
            let mut shows = |reply: Option<Reply>| {
                state.reply = reply;
                (state.phase(), state.sweeps())
            };
            let usual = if shell { Phase::Home } else { Phase::Off };
            assert_eq!(shows(None), (Phase::School, true), "no answer yet");
            for (screen, phase) in [
                (Some(Screen::School), Phase::School),
                (Some(Screen::Class), Phase::Home),
                (Some(Screen::Desktop), Phase::Off),
                (None, usual),
            ] {
                assert_eq!(shows(Some(answer(screen, None))).0, phase, "{screen:?}");
                let running = Some(answer(screen, Some((true, false))));
                assert_eq!(shows(running), (Phase::Attend, true), "a full-screen one");
                let ended = Some(answer(screen, Some((true, true))));
                assert_eq!(shows(ended).0, phase, "it ended");
            }
            // Not in full screen: the student needs the programs.
            let window = |screen| Some(answer(Some(screen), Some((false, false))));
            assert_eq!(shows(window(Screen::School)).0, usual);
            assert_eq!(shows(window(Screen::Class)).0, Phase::Home);
            assert_eq!(shows(window(Screen::Desktop)).0, Phase::Off);
        }
    }

    #[test]
    fn an_administrator_keeps_the_desktop() {
        let mut state = Shared::default();
        assert_eq!(state.phase(), Phase::Off);
        state.reply = Some(Reply {
            screen: Some(Screen::School),
            ..Reply::default()
        });
        assert_eq!(state.phase(), Phase::Off);
    }
}

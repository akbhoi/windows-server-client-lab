//! The school screen: the school's logo and name in large letters while no class has started.
//!
//! The home screen, during a class: buttons for the allowed programs and websites, the student's files, and Shut down. An open program covers
//! the whole screen with only its Close button (guard.rs), so the next one is opened after closing
//! it. Edge without tabs has no title bar, so a website gets a Close button in the corner from here.

use super::{body, connection_word, heading, needs_student, ClientApp, View};
use crate::home::{self, Entry, HomeInfo, Program};
use crate::{close_site, is_edge_file, lock, open_edge_file, open_site, win};
use chrono::Local;
use eframe::egui::{self, Align2, Color32, CornerRadius, RichText, Sense, Stroke, Ui, Vec2};
use lab_manager::kit;
use lab_manager::theme::{self, icon, radius, space, text, Tone, CARD, INK, LINE, MUTED};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Height of the bar while a website opens.
const SITE_BAR_HEIGHT: f32 = 40.0;
/// The Close button of a website, as large as the one in a Windows title bar.
const SITE_CLOSE: Vec2 = Vec2::new(46.0, 32.0);
/// The school's name is never smaller than this on the school screen.
const SMALLEST_NAME: f32 = 28.0;
const TILE: Vec2 = Vec2::new(148.0, 124.0);
const PICTURE: f32 = 44.0;
/// How long a program may take to show its window before another one can be opened.
const STARTING: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HomePage {
    #[default]
    Programs,
    Files,
}

/// The folder shown on the files page.
struct Folder {
    root: PathBuf,
    dir: PathBuf,
    /// `None` while it is read (a folder on the server can take a while).
    entries: Option<Result<Vec<Entry>, String>>,
    reading: Option<Receiver<Result<Vec<Entry>, String>>>,
}

pub struct Home {
    folder: PathBuf,
    pub info: HomeInfo,
    page: HomePage,
    files: Option<Folder>,
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    starting: Option<(String, Instant)>,
    /// Shut down (false) or Restart (true) was pressed: asks first.
    power: Option<bool>,
    error: String,
    /// Why the list of programs was not read.
    list_error: String,
    /// The school's logo, read once.
    logo: Option<Option<egui::TextureHandle>>,
}

impl Home {
    pub fn load() -> Self {
        let mut list_error = String::new();
        let folder = HomeInfo::folder().unwrap_or_else(|e| {
            list_error = e;
            PathBuf::new()
        });
        let info = HomeInfo::load(&folder).unwrap_or_else(|e| {
            list_error =
                format!("The list of programs could not be read. Tell your teacher. ({e})");
            HomeInfo::default()
        });
        Home {
            folder,
            info,
            page: HomePage::default(),
            files: None,
            pictures: HashMap::new(),
            starting: None,
            power: None,
            error: String::new(),
            list_error,
            logo: None,
        }
    }

    /// The school's logo; none when no logo is set or it cannot be read.
    fn logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let path = self.folder.join(home::LOGO_FILE);
        self.logo
            .get_or_insert_with(|| {
                if !path.exists() {
                    return None;
                }
                match image::open(&path) {
                    Ok(picture) => Some(texture(ctx, "school-logo", &picture.to_rgba8())),
                    Err(e) => {
                        eprintln!("Lab Client: {} was not read: {e}", path.display());
                        None
                    }
                }
            })
            .clone()
    }

    fn open_folder(&mut self, ctx: &egui::Context, root: &Path, dir: &Path) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (path, ctx) = (dir.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            // Nobody listens any more when another folder was opened meanwhile.
            let _ = tx.send(home::list_folder(&path));
            ctx.request_repaint();
        });
        self.page = HomePage::Files;
        self.files = Some(Folder {
            root: root.to_path_buf(),
            dir: dir.to_path_buf(),
            entries: None,
            reading: Some(rx),
        });
    }

    fn start(&mut self, program: &Program) {
        self.starting = None;
        self.error = match home::icons_file(&self.folder, &program.shortcut) {
            Some(path) => match win::open_path(&path) {
                Ok(()) => {
                    self.starting = Some((program.name.clone(), Instant::now()));
                    String::new()
                }
                Err(e) => format!("{} cannot be opened now ({e}).", program.name),
            },
            None => format!("{} has no shortcut.", program.name),
        };
    }

    /// Why nothing can be opened now: one program at a time.
    fn busy(&self, ctx: &egui::Context, open: &[String]) -> Option<String> {
        if let Some(title) = open.first() {
            let title = Some(title.as_str()).filter(|t| !t.is_empty());
            let title = title.unwrap_or("the open program");
            return Some(format!("Close {title} first to open something else."));
        }
        let (name, since) = self.starting.as_ref()?;
        if since.elapsed() >= STARTING {
            return None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        Some(format!("{name} is opening. Please wait."))
    }

    /// The program's picture, read once.
    fn picture(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureId> {
        if name.is_empty() {
            return None;
        }
        let folder = &self.folder;
        self.pictures
            .entry(name.to_string())
            .or_insert_with(|| {
                // Without a readable picture the button shows the program's first letter.
                let picture = image::open(home::icons_file(folder, name)?)
                    .ok()?
                    .to_rgba8();
                Some(texture(ctx, name, &picture))
            })
            .as_ref()
            .map(egui::TextureHandle::id)
    }
}

fn texture(ctx: &egui::Context, name: &str, picture: &image::RgbaImage) -> egui::TextureHandle {
    let size = [picture.width() as usize, picture.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, picture);
    ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR)
}

/// The largest letters in which `name` fits `width` on at most two lines, and its height.
fn name_size(ui: &Ui, name: &str, width: f32, largest: f32) -> (f32, f32) {
    let mut size = largest;
    loop {
        let galley = ui
            .painter()
            .layout(name.to_string(), theme::semibold(size), INK, width);
        if size <= SMALLEST_NAME || (galley.rows.len() <= 2 && galley.size().x <= width) {
            return (size, galley.size().y);
        }
        size = (size * 0.9).max(SMALLEST_NAME);
    }
}

impl ClientApp {
    /// Nothing has started: the school's logo and name in the middle of the screen, and a bar with
    /// the PC, the connection, Restart and Shut down.
    pub(super) fn school_ui(&mut self, ui: &mut Ui, view: &View) {
        let Some(mut home) = self.home.take() else {
            return;
        };
        egui::Panel::bottom("school-bar")
            .exact_size(kit::CLIENT_BAR_HEIGHT)
            .resizable(false)
            .frame(bar_frame())
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(&view.pc)
                            .size(text::BODY)
                            .color(theme::CONSOLE_TEXT),
                    );
                    bar_right(ui, &mut home, view);
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CARD))
            .show(ui, |ui| {
                let area = ui.available_size();
                let logo = home.logo(ui.ctx()).map(|logo| {
                    let whole = logo.resolution_vec2();
                    let room = Vec2::new(area.x * 0.6, area.y * 0.42);
                    let scale = (room.x / whole.x).min(room.y / whole.y);
                    (logo.id(), whole * scale)
                });
                let width = area.x * 0.88;
                let name = school_name(&home.info);
                let (size, name_height) = name_size(ui, name, width, area.y * 0.13);
                let gap = area.y * 0.05;
                let logo_height = logo.map_or(0.0, |(_, size)| size.y + gap);
                ui.add_space(((area.y - logo_height - name_height) / 2.0).max(0.0));
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_max_width(width);
                    if let Some(logo) = logo {
                        ui.image(logo);
                        ui.add_space(gap);
                    }
                    ui.label(RichText::new(name).font(theme::semibold(size)).color(INK));
                    for problem in [&home.error, &view.lock_problem] {
                        if !problem.is_empty() {
                            ui.add_space(space::M);
                            theme::hint(ui, problem);
                        }
                    }
                });
            });
        self.home = Some(home);
    }

    pub(super) fn home_ui(&mut self, ui: &mut Ui, view: &View) {
        let Some(mut home) = self.home.take() else {
            return;
        };
        if !view.open.is_empty() || view.site.is_some() {
            home.starting = None;
        }
        // A check-in comes on top of an open website.
        let waits = needs_student(&lock(&self.shared));
        if let Some(name) = view.site.as_ref().filter(|_| !waits) {
            self.site_ui(ui, &mut home, name, view.site_shown);
            self.home = Some(home);
            return;
        }
        egui::Panel::top("home-top")
            .exact_size(kit::CLIENT_BAR_HEIGHT)
            .resizable(false)
            .frame(bar_frame())
            .show(ui, |ui| top_bar(ui, &mut home, view));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PAPER))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 2.0 * space::L).min(1100.0);
                        let side = (ui.available_width() - width) / 2.0;
                        ui.add_space(space::L);
                        ui.horizontal_top(|ui| {
                            ui.add_space(side);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                self.home_content(ui, &mut home, view);
                                ui.add_space(space::L);
                            });
                        });
                    });
            });
        self.home = Some(home);
    }

    fn home_content(&mut self, ui: &mut Ui, home: &mut Home, view: &View) {
        let activity = view.activity.is_some();
        if activity {
            egui::Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(28))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.main_page(ui, view);
                });
            ui.add_space(space::L);
        }
        // A practical that waits for the student comes first: check in, then the programs.
        if needs_student(&lock(&self.shared)) {
            return;
        }
        if !activity && view.reported && !view.connected {
            theme::callout(
                ui,
                Tone::Warning,
                "The lab server is not reachable. You can work, but practicals and Student Work \
                 are not available. Tell your teacher if this does not go away.",
            );
            ui.add_space(space::M);
        }
        for error in [&home.list_error, &home.error, &view.lock_problem] {
            if !error.is_empty() {
                theme::callout(ui, Tone::Error, error);
                ui.add_space(space::M);
            }
        }
        match home.page {
            HomePage::Programs => self.programs(ui, home, view),
            HomePage::Files => self.files_page(ui, home, view),
        }
    }

    /// A website: its name and Close while it opens, then only a Close button in the corner of
    /// the screen, on top of Edge.
    fn site_ui(&mut self, ui: &mut Ui, home: &mut Home, name: &str, shown: bool) {
        if shown {
            if let Some(screen) = ui.input(|i| i.viewport().monitor_size) {
                if site_close(ui.ctx(), screen.x) {
                    home.error = close_site(&self.shared).err().unwrap_or_default();
                }
            }
        }
        egui::Panel::top("site-bar")
            .exact_size(SITE_BAR_HEIGHT)
            .resizable(false)
            .frame(bar_frame())
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if bar_button(ui, &format!("{}  Close", icon::CLOSE)) {
                        home.error = close_site(&self.shared).err().unwrap_or_default();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let name = RichText::new(name)
                            .font(theme::semibold(text::SECTION))
                            .color(Color32::WHITE);
                        ui.add(egui::Label::new(name).truncate());
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PAPER).inner_margin(28))
            .show(ui, |ui| {
                if !shown {
                    body(ui, &format!("{name} is opening. Please wait."));
                }
                if !home.error.is_empty() {
                    theme::callout(ui, Tone::Error, &home.error);
                }
            });
    }

    fn programs(&mut self, ui: &mut Ui, home: &mut Home, view: &View) {
        heading(ui, "Programs");
        let busy = home.busy(ui.ctx(), &view.open);
        let free = busy.is_none();
        match &busy {
            Some(text) => body(ui, text),
            None if home.info.programs.is_empty() => {
                body(
                    ui,
                    "No programs are set up on this computer. Tell your teacher.",
                );
            }
            _ => body(
                ui,
                "Click a program to open it. Close it to open another one.",
            ),
        }
        ui.add_space(space::M);
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::M);
            for i in 0..home.info.programs.len() {
                let program = home.info.programs[i].clone();
                let picture = home.picture(ui.ctx(), &program.icon);
                if tile(ui, free, &program.name, picture, None) {
                    clicked = Some(program);
                }
            }
        });
        if let Some(program) = clicked {
            home.start(&program);
        }
        if !home.info.websites.is_empty() {
            ui.add_space(space::L);
            heading(ui, "Websites");
            let mut clicked = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(space::M);
                for site in &home.info.websites {
                    if tile(ui, free, &site.name, None, Some(icon::WEBSITES)) {
                        clicked = Some(site.clone());
                    }
                }
            });
            if let Some(site) = clicked {
                home.error = match open_site(&self.shared, &site.name, &site.url) {
                    Ok(()) => String::new(),
                    Err(e) => format!("{} cannot be opened now ({e}).", site.name),
                };
            }
        }
        ui.add_space(space::L);
        heading(ui, "Files");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::M);
            if tile(ui, true, "My files", None, Some(icon::FOLDER)) {
                home.open_folder(ui.ctx(), &self.args.files, &self.args.files);
            }
            if tile(ui, true, "Student Work", None, Some(icon::USERS)) {
                let share = PathBuf::from(format!(r"\\{}\StudentWork", self.args.server));
                home.open_folder(ui.ctx(), &share, &share);
            }
        });
    }
}

fn bar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(kit::CLIENT_BAR)
        .inner_margin(egui::Margin::symmetric(20, 0))
}

/// A quiet button on the dark bars.
fn bar_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE))
            .fill(theme::CONSOLE_RAISED)
            .min_size(Vec2::new(0.0, theme::CONTROL_HEIGHT)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

/// The Close button of a website in the top right corner of the screen: a small window of its own
/// that stays in front of Edge. True when it was clicked.
fn site_close(ctx: &egui::Context, screen_width: f32) -> bool {
    let builder = egui::ViewportBuilder::default()
        .with_title("Close the website")
        .with_position(egui::pos2(screen_width - SITE_CLOSE.x, 0.0))
        .with_inner_size(SITE_CLOSE)
        .with_decorations(false)
        .with_has_shadow(false)
        .with_resizable(false)
        .with_taskbar(false)
        // The keyboard stays with the website.
        .with_active(false)
        .with_always_on_top();
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("site-close"),
        builder,
        |ui, _| {
            let (rect, answer) = ui.allocate_exact_size(ui.max_rect().size(), Sense::click());
            let fill = if answer.hovered() {
                theme::RED
            } else {
                theme::CONSOLE_RAISED
            };
            ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                icon::CLOSE,
                egui::FontId::proportional(text::SECTION),
                Color32::WHITE,
            );
            answer.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Close the website")
            });
            answer.clicked()
        },
    )
}

/// The school, the PC, the connection, and Restart and Shut down.
fn top_bar(ui: &mut Ui, home: &mut Home, view: &View) {
    ui.horizontal_centered(|ui| {
        kit::client_logo(ui, 28.0);
        ui.add_space(space::S);
        ui.label(
            RichText::new(school_name(&home.info))
                .font(theme::semibold(text::HEADING))
                .color(Color32::WHITE),
        );
        ui.add_space(space::S);
        ui.label(
            RichText::new(&view.pc)
                .size(text::BODY)
                .color(theme::CONSOLE_TEXT),
        );
        bar_right(ui, home, view);
    });
}

/// The right side of the dark bars: the clock, the connection, and Restart and Shut down.
fn bar_right(ui: &mut Ui, home: &mut Home, view: &View) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if let Some(restart) = home.power {
            if bar_button(ui, "Not now") {
                home.power = None;
            }
            if bar_button(
                ui,
                if restart {
                    "Yes, restart"
                } else {
                    "Yes, shut down"
                },
            ) {
                home.power = None;
                if let Err(e) = home::power(restart) {
                    home.error = e;
                }
            }
            ui.label(
                RichText::new("Save your work first. Continue?").color(theme::CONSOLE_WARNING),
            );
        } else {
            if bar_button(ui, &format!("{}  Shut down", icon::POWER)) {
                home.power = Some(false);
            }
            if bar_button(ui, &format!("{}  Restart", icon::REFRESH)) {
                home.power = Some(true);
            }
            ui.add_space(space::S);
            kit::connection_chip(ui, view.connected, connection_word(view), true);
            ui.add_space(space::S);
            ui.label(
                RichText::new(Local::now().format("%H:%M").to_string())
                    .font(theme::semibold(text::SECTION))
                    .color(Color32::WHITE),
            );
            ui.ctx().request_repaint_after(Duration::from_secs(5));
        }
    });
}

/// The school's name, or "Computer lab" while none is set in Lab Manager.
pub fn school_name(info: &HomeInfo) -> &str {
    let name = info.school_name.trim();
    if name.is_empty() {
        "Computer lab"
    } else {
        name
    }
}

/// A big button with a picture (or an icon, or the first letter) and a name.
/// Pale while `on` is false: another program is open or starting.
fn tile(
    ui: &mut Ui,
    on: bool,
    name: &str,
    picture: Option<egui::TextureId>,
    glyph: Option<&str>,
) -> bool {
    let sense = if on { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(TILE, sense);
    // Painted by hand: without this a screen reader hears a button without a name.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
    let hot = on && (response.hovered() || response.has_focus());
    let stroke = if hot {
        Stroke::new(2.0, theme::ACCENT)
    } else {
        Stroke::new(1.0, LINE)
    };
    let mut painter = ui.painter().clone();
    if !on {
        painter.multiply_opacity(0.45);
    }
    let corner = CornerRadius::same(radius::CARD);
    painter.rect(rect, corner, CARD, stroke, egui::StrokeKind::Inside);
    let middle = rect.center_top() + Vec2::new(0.0, 18.0 + PICTURE / 2.0);
    let square = egui::Rect::from_center_size(middle, Vec2::splat(PICTURE));
    if let Some(id) = picture {
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        painter.image(id, square, whole, Color32::WHITE);
    } else {
        painter.rect_filled(square, CornerRadius::same(10), theme::ACCENT_SOFT);
        let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        painter.text(
            middle,
            Align2::CENTER_CENTER,
            glyph.unwrap_or(&letter),
            theme::semibold(24.0),
            theme::ACCENT,
        );
    }
    let mut job = egui::text::LayoutJob::simple(
        name.to_string(),
        theme::semibold(text::BODY),
        INK,
        TILE.x - 16.0,
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let label = painter.layout_job(job);
    painter.galley(
        egui::pos2(rect.center().x, square.bottom() + 10.0),
        label,
        INK,
    );
    let response = response.on_hover_text(name);
    on && response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl ClientApp {
    fn files_page(&mut self, ui: &mut Ui, home: &mut Home, view: &View) {
        let busy = home.busy(ui.ctx(), &view.open);
        let Some(files) = home.files.as_mut() else {
            home.page = HomePage::Programs;
            return;
        };
        let answer = files.reading.as_ref().map(Receiver::try_recv);
        match answer {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(Ok(result)) => {
                files.entries = Some(result);
                files.reading = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                files.entries = Some(Err("The folder could not be read. Press Refresh.".into()));
                files.reading = None;
            }
        }
        let (root, dir) = (files.root.clone(), files.dir.clone());
        heading(ui, "Files");
        body(ui, &dir.display().to_string());
        if let Some(text) = &busy {
            body(ui, text);
        }
        ui.add_space(space::S);
        let mut go: Option<PathBuf> = None;
        let mut open: Option<PathBuf> = None;
        let mut back = false;
        ui.horizontal(|ui| {
            back = theme::button(ui, true, &format!("{}  Back", icon::BACK));
            if theme::button(ui, true, &format!("{}  Refresh", icon::REFRESH)) {
                go = Some(dir.clone());
            }
        });
        if back {
            if dir == root {
                home.page = HomePage::Programs;
                return;
            }
            go = dir.parent().map(Path::to_path_buf);
        }
        ui.add_space(space::S);
        match &files.entries {
            None => body(ui, "Opening the folder..."),
            Some(Err(e)) => theme::callout(ui, Tone::Error, e),
            Some(Ok(entries)) if entries.is_empty() => body(ui, "This folder is empty."),
            Some(Ok(entries)) => {
                for entry in entries {
                    let (glyph, color) = if entry.folder {
                        (icon::FOLDER, theme::ACCENT)
                    } else {
                        (icon::LOG, MUTED)
                    };
                    let clicked = ui
                        .horizontal(|ui| {
                            ui.label(RichText::new(glyph).size(text::ICON).color(color));
                            let label =
                                RichText::new(&entry.name).size(text::BODY + 1.0).color(INK);
                            ui.add(egui::Button::new(label).frame(false))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        })
                        .inner;
                    if clicked && entry.folder {
                        go = Some(entry.path.clone());
                    } else if clicked {
                        open = Some(entry.path.clone());
                    }
                }
            }
        }
        if let Some(dir) = go {
            home.open_folder(ui.ctx(), &root, &dir);
        }
        if let Some(path) = open.filter(|_| busy.is_none()) {
            home.starting = None;
            let result = if is_edge_file(&path) {
                open_edge_file(&self.shared, &path)
            } else {
                win::open_path(&path).inspect(|()| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    home.starting = Some((name.into_owned(), Instant::now()));
                })
            };
            home.error = match result {
                Ok(()) => String::new(),
                Err(e) => format!("Cannot open {}: {e}", path.display()),
            };
        }
    }
}

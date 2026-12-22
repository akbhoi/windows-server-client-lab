//! The home screen of a PC that starts in Lab Client instead of the Windows desktop: buttons for
//! the allowed programs, the student's files, and Shut down. The bar at the bottom stays free of
//! maximised programs (guard.rs), so it is always there: a click on it brings the home screen
//! back, and it has a button for every open program.

use super::{body, connection_word, heading, needs_student, ClientApp, View};
use crate::home::{self, Entry, HomeInfo, Program};
use crate::{lock, win};
use chrono::Local;
use eframe::egui::{self, Align2, Color32, CornerRadius, RichText, Sense, Stroke, Ui, Vec2};
use lab_manager::kit;
use lab_manager::theme::{self, icon, radius, space, text, Tone, CARD, INK, LINE, MUTED};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Height of the bar at the bottom, in points.
pub const BAR_HEIGHT: f32 = 52.0;
const TILE: Vec2 = Vec2::new(148.0, 124.0);
const PICTURE: f32 = 44.0;
/// How long "... is starting" is shown.
const STARTING: Duration = Duration::from_secs(8);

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
}

impl Home {
    pub fn load() -> Self {
        let mut error = String::new();
        let folder = HomeInfo::folder().unwrap_or_else(|e| {
            error = e;
            PathBuf::new()
        });
        let info = HomeInfo::load(&folder).unwrap_or_else(|e| {
            error = format!("The list of programs could not be read. Tell your teacher. ({e})");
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
            error,
        }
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
                let size = [picture.width() as usize, picture.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &picture);
                Some(ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR))
            })
            .as_ref()
            .map(egui::TextureHandle::id)
    }
}

impl ClientApp {
    pub(super) fn home_ui(&mut self, ui: &mut Ui, view: &View) {
        let Some(mut home) = self.home.take() else {
            return;
        };
        egui::Panel::top("home-top")
            .exact_size(kit::CLIENT_BAR_HEIGHT)
            .resizable(false)
            .frame(bar_frame())
            .show(ui, |ui| top_bar(ui, &mut home, view));
        let bar = egui::Panel::bottom("home-bar")
            .exact_size(BAR_HEIGHT)
            .resizable(false)
            .frame(bar_frame())
            .show(ui, |ui| self.bottom_bar(ui, &mut home, view));
        lock(&self.shared).bar_pixels =
            (bar.response.rect.height() * ui.ctx().pixels_per_point()).ceil() as i32;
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
        if !home.error.is_empty() {
            theme::callout(ui, Tone::Error, &home.error);
            ui.add_space(space::M);
        }
        match home.page {
            HomePage::Programs => self.programs(ui, home),
            HomePage::Files => files_page(ui, home),
        }
    }

    fn programs(&mut self, ui: &mut Ui, home: &mut Home) {
        heading(ui, "Programs");
        match &home.starting {
            Some((name, since)) if since.elapsed() < STARTING => {
                body(ui, &format!("{name} is starting. Please wait."));
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            _ if home.info.programs.is_empty() => {
                body(
                    ui,
                    "No programs are set up on this computer. Tell your teacher.",
                );
            }
            _ => body(ui, "Click a program to open it."),
        }
        ui.add_space(space::M);
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::M);
            for i in 0..home.info.programs.len() {
                let program = home.info.programs[i].clone();
                let picture = home.picture(ui.ctx(), &program.icon);
                if tile(ui, &program.name, picture, None) {
                    clicked = Some(program);
                }
            }
        });
        if let Some(program) = clicked {
            home.start(&program);
        }
        ui.add_space(space::L);
        heading(ui, "Files");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::M);
            if tile(ui, "My files", None, Some(icon::FOLDER)) {
                home.open_folder(ui.ctx(), &self.args.files, &self.args.files);
            }
            if tile(ui, "Student Work", None, Some(icon::USERS)) {
                let share = PathBuf::from(format!(r"\\{}\StudentWork", self.args.server));
                home.open_folder(ui.ctx(), &share, &share);
            }
        });
    }

    /// The bar that is always there: Home, the open programs and the clock.
    fn bottom_bar(&mut self, ui: &mut Ui, home: &mut Home, view: &View) {
        ui.horizontal_centered(|ui| {
            if bar_button(ui, &format!("{}  Home", icon::PCS)) {
                home.page = HomePage::Programs;
                home.power = None;
                if let Some(ours) = self.hwnd {
                    home.error = win::show_window(ours.raw()).err().unwrap_or_default();
                }
            }
            ui.add_space(space::S);
            let room = ui.available_width() - 90.0;
            let count = view.open.len().max(1) as f32;
            let width = (room / count - space::S).clamp(60.0, 220.0);
            for (hwnd, title) in &view.open {
                if ui.available_width() < width + 90.0 {
                    break;
                }
                let button = egui::Button::new(RichText::new(title).color(theme::CONSOLE_TEXT))
                    .fill(theme::CONSOLE_RAISED)
                    .truncate();
                let response = ui.add_sized([width, 34.0], button);
                if response.on_hover_text(title).clicked() {
                    home.error = win::show_window(*hwnd).err().unwrap_or_default();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(Local::now().format("%H:%M").to_string())
                        .font(theme::semibold(text::SECTION))
                        .color(Color32::WHITE),
                );
            });
        });
        ui.ctx().request_repaint_after(Duration::from_secs(5));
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
            }
        });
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
fn tile(ui: &mut Ui, name: &str, picture: Option<egui::TextureId>, glyph: Option<&str>) -> bool {
    let (rect, response) = ui.allocate_exact_size(TILE, Sense::click());
    // Painted by hand: without this a screen reader hears a button without a name.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hot = response.hovered() || response.has_focus();
    let stroke = if hot {
        Stroke::new(2.0, theme::ACCENT)
    } else {
        Stroke::new(1.0, LINE)
    };
    let painter = ui.painter();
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
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
        .clicked()
}

fn files_page(ui: &mut Ui, home: &mut Home) {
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
                        let label = RichText::new(&entry.name).size(text::BODY + 1.0).color(INK);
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
    if let Some(path) = open {
        home.error = match win::open_path(&path) {
            Ok(()) => String::new(),
            Err(e) => format!("Cannot open {}: {e}", path.display()),
        };
    }
}

//! The look of Lab Manager: colours, fonts and the few styled widgets the tabs share.
//!
//! A calm "school register" palette: cool paper background, white cards, an ink-blue
//! sidebar and one exercise-book blue for the main action on each card. Red is kept for
//! actions that delete, restart or open up the lab.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Sense, Stroke, TextStyle, Theme, Ui, Vec2,
};
use std::path::PathBuf;
use std::sync::Arc;

pub const INK: Color32 = Color32::from_rgb(0x1B, 0x25, 0x33);
pub const MUTED: Color32 = Color32::from_rgb(0x5B, 0x68, 0x78);
pub const PAPER: Color32 = Color32::from_rgb(0xF2, 0xF5, 0xF9);
pub const CARD: Color32 = Color32::WHITE;
pub const LINE: Color32 = Color32::from_rgb(0xD8, 0xDF, 0xE9);
pub const NAVY: Color32 = Color32::from_rgb(0x1F, 0x3A, 0x5F);
pub const NAVY_HOVER: Color32 = Color32::from_rgb(0x29, 0x48, 0x72);
pub const NAVY_SELECTED: Color32 = Color32::from_rgb(0x33, 0x56, 0x86);
pub const NAVY_TEXT: Color32 = Color32::from_rgb(0xE8, 0xEE, 0xF6);
pub const NAVY_MUTED: Color32 = Color32::from_rgb(0x9F, 0xB2, 0xCB);
pub const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x5D, 0xA8);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xE3, 0xEB, 0xF7);
pub const GREEN: Color32 = Color32::from_rgb(0x22, 0x7A, 0x4C);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(0xDF, 0xF1, 0xE6);
pub const RED: Color32 = Color32::from_rgb(0xB3, 0x38, 0x2C);
pub const RED_SOFT: Color32 = Color32::from_rgb(0xF8, 0xE2, 0xDF);
pub const AMBER: Color32 = Color32::from_rgb(0x8A, 0x5A, 0x0B);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(0xFB, 0xF0, 0xD8);
pub const CONSOLE: Color32 = Color32::from_rgb(0x16, 0x20, 0x2C);
pub const CONSOLE_TEXT: Color32 = Color32::from_rgb(0xD3, 0xDC, 0xE7);
pub const CONSOLE_ERROR: Color32 = Color32::from_rgb(0xFF, 0x8F, 0x85);
pub const CONSOLE_WARNING: Color32 = Color32::from_rgb(0xF2, 0xC3, 0x6B);
pub const CONSOLE_SUCCESS: Color32 = Color32::from_rgb(0x82, 0xD6, 0xA4);

/// The type scale: every text size in the app is one of these.
pub mod text {
    /// Page titles.
    pub const TITLE: f32 = 24.0;
    /// Dialog titles and the app name in the sidebar.
    pub const HEADING: f32 = 19.0;
    /// Card titles.
    pub const SECTION: f32 = 17.0;
    pub const BODY: f32 = 14.5;
    /// Hints, pills and notes.
    pub const SMALL: f32 = 12.5;
    pub const MONO: f32 = 13.0;
}

/// The spacing scale: every gap between blocks is one of these.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 16.0;
    pub const L: f32 = 24.0;
}

/// Font family used for headings and card titles (Segoe UI Semibold when available).
const SEMIBOLD: &str = "semibold";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Applies the fonts and the light theme. Called once at start-up.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Light);
    // The page is always light, but the title bar follows the Windows light/dark setting
    // (egui would otherwise force it to match the light page).
    ctx.options_mut(|o| o.sync_window_theme = false);
    ctx.style_mut_of(Theme::Light, |style| {
        style.text_styles = [
            (TextStyle::Heading, semibold(text::TITLE)),
            (TextStyle::Body, FontId::proportional(text::BODY)),
            (TextStyle::Button, FontId::proportional(text::BODY)),
            (TextStyle::Small, FontId::proportional(text::SMALL)),
            (TextStyle::Monospace, FontId::monospace(text::MONO)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(12.0, 5.0);
        style.spacing.interact_size = Vec2::new(40.0, 26.0);
        light_visuals(&mut style.visuals);
    });
}

fn light_visuals(v: &mut egui::Visuals) {
    *v = egui::Visuals::light();
    v.panel_fill = PAPER;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = Color32::WHITE;
    v.faint_bg_color = Color32::from_rgb(0xF4, 0xF6, 0xFA);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = RED;
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    w.inactive.weak_bg_fill = Color32::from_rgb(0xE8, 0xED, 0xF4);
    w.inactive.bg_fill = Color32::WHITE;
    w.inactive.bg_stroke = Stroke::new(1.0, LINE);
    w.inactive.fg_stroke = Stroke::new(1.0, INK);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xDC, 0xE5, 0xF1);
    w.hovered.bg_fill = Color32::from_rgb(0xF6, 0xF9, 0xFD);
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    w.hovered.fg_stroke = Stroke::new(1.5, INK);
    w.active.weak_bg_fill = Color32::from_rgb(0xCF, 0xDB, 0xEC);
    w.active.bg_fill = Color32::from_rgb(0xEC, 0xF1, 0xF8);
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.fg_stroke = Stroke::new(1.5, INK);
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
    ] {
        state.corner_radius = CornerRadius::same(6);
    }
}

/// Segoe UI and Cascadia Mono (or Consolas) from Windows, with egui's own fonts as fallback,
/// so the app looks like the rest of Windows and still runs where those files are missing.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
    let mut load = |key: &str, files: &[&str]| -> bool {
        let Some(bytes) = files.iter().find_map(|f| std::fs::read(dir.join(f)).ok()) else {
            return false;
        };
        fonts
            .font_data
            .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
        true
    };
    let regular = load("ui-regular", &["segoeui.ttf"]);
    let bold = load("ui-semibold", &["seguisb.ttf", "segoeuib.ttf"]);
    let mono = load("ui-mono", &["CascadiaMono.ttf", "consola.ttf"]);

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if regular {
        proportional.insert(0, "ui-regular".to_string());
    }
    // Icons (Phosphor, built into the exe) as a fallback of the text font, so an icon can
    // sit in any label or button text.
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut heading = proportional.clone();
    if bold {
        heading.insert(0, "ui-semibold".to_string());
    }
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), heading);
    if mono {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "ui-mono".to_string());
    }
    fonts
}

/// The page title and its short introduction, kept to a readable line length.
pub fn page_header(ui: &mut Ui, title: &str, intro: &str) {
    ui.label(RichText::new(title).font(semibold(text::TITLE)).color(INK));
    if !intro.is_empty() {
        ui.add_space(space::XS);
        ui.label(RichText::new(intro).color(MUTED));
    }
    ui.add_space(space::M);
}

/// A white card. `number` puts a round step badge before the title (setup steps only).
pub fn card(
    ui: &mut Ui,
    number: Option<&str>,
    title: &str,
    explanation: &str,
    add: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(number) = number {
                    step_badge(ui, number);
                    ui.add_space(space::XS);
                }
                ui.label(
                    RichText::new(title)
                        .font(semibold(text::SECTION))
                        .color(INK),
                );
            });
            if !explanation.is_empty() {
                ui.label(RichText::new(explanation).color(MUTED));
            }
            ui.add_space(space::S);
            add(ui);
        });
    ui.add_space(space::M);
}

fn step_badge(ui: &mut Ui, number: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 13.0, ACCENT_SOFT);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        number,
        semibold(text::BODY),
        ACCENT,
    );
}

fn filled_button(ui: &mut Ui, enabled: bool, text: &str, fill: Color32) -> bool {
    let button = egui::Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(fill)
        .stroke(Stroke::NONE)
        .min_size(Vec2::new(0.0, 30.0));
    ui.add_enabled(enabled, button).clicked()
}

/// The main action of a card.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    filled_button(ui, enabled, text, ACCENT)
}

/// An action that deletes, restarts or removes protection: always red, always confirmed.
pub fn danger_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    filled_button(ui, enabled, text, RED)
}

/// A secondary action.
pub fn button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    let button = egui::Button::new(text).min_size(Vec2::new(0.0, 30.0));
    ui.add_enabled(enabled, button).clicked()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Error,
    Info,
    Success,
}

impl Tone {
    /// Background and text colour of a box in this tone.
    pub fn colors(self) -> (Color32, Color32) {
        match self {
            Tone::Warning => (AMBER_SOFT, AMBER),
            Tone::Error => (RED_SOFT, RED),
            Tone::Info => (ACCENT_SOFT, ACCENT),
            Tone::Success => (GREEN_SOFT, GREEN),
        }
    }
}

/// A tinted box for a warning, an error or a hint.
pub fn callout(ui: &mut Ui, tone: Tone, text: &str) {
    let (fill, fg) = tone.colors();
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(fg));
        });
}

/// A small rounded label, e.g. "12 on".
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(text::SMALL));
        });
}

/// A round mark: a green tick when done, an empty ring when not.
pub fn tick_mark(ui: &mut Ui, done: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    paint_tick(ui.painter(), rect.center(), 8.0, done, GREEN, LINE);
}

/// Paints a tick in a filled circle (done) or an empty ring (not done).
pub fn paint_tick(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    done: bool,
    fill: Color32,
    ring: Color32,
) {
    if done {
        painter.circle_filled(center, radius, fill);
        let s = radius / 8.0;
        painter.line(
            vec![
                center + Vec2::new(-3.8, 0.2) * s,
                center + Vec2::new(-1.0, 3.0) * s,
                center + Vec2::new(4.0, -2.8) * s,
            ],
            Stroke::new(1.8 * s, Color32::WHITE),
        );
    } else {
        painter.circle_stroke(center, radius - 0.75, Stroke::new(1.5, ring));
    }
}

/// One line of a result list: a tick mark and the text.
pub fn status_line(ui: &mut Ui, done: bool, text: &str) {
    ui.horizontal(|ui| {
        tick_mark(ui, done);
        ui.label(RichText::new(text).color(if done { INK } else { MUTED }));
    });
}

/// A checklist item the user ticks by hand. Returns true when it was changed.
pub fn checklist_item(ui: &mut Ui, checked: &mut bool, text: &str) -> bool {
    ui.checkbox(checked, RichText::new(text).color(INK))
        .changed()
}

/// Muted helper text under a field or list.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(text::SMALL));
}

/// A turning arc that shows something is running. Unlike `ui.spinner()`, it does not ask
/// for a new frame itself: the app repaints 4 times a second while a task runs, which keeps
/// the software renderer of a server without a graphics driver from drawing 60 frames a second.
pub fn busy_mark(ui: &mut Ui, color: Color32) {
    let size = 14.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.input(|i| i.time);
    let start = (time * 4.0) % std::f64::consts::TAU;
    let points: Vec<egui::Pos2> = (0..=16)
        .map(|i| {
            let angle = start + f64::from(i) / 16.0 * 4.2;
            rect.center() + Vec2::new(angle.cos() as f32, angle.sin() as f32) * (size / 2.0 - 1.5)
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.0, color)));
}

/// The frame of a toast: a white card with a coloured edge and a shadow.
pub fn toast_frame(ui: &mut Ui, tone: Tone, add: impl FnOnce(&mut Ui)) {
    let (_, fg) = tone.colors();
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(40),
        })
        .show(ui, add);
}

/// The icons the app uses (Phosphor regular).
pub mod icon {
    pub use egui_phosphor::regular::{
        ARROWS_CLOCKWISE as REFRESH, DESKTOP as PCS, GEAR as SETTINGS, GLOBE as WEBSITES,
        IMAGE as WALLPAPER, MAGIC_WAND as WIZARD, MAGNIFYING_GLASS as SEARCH, PACKAGE as SOFTWARE,
        PLUS as ADD, QUESTION as HELP, SHIELD_CHECK as PROGRAMS, TRASH as REMOVE,
        WRENCH as MAINTENANCE, X as CLOSE,
    };
}

/// A small button with only an icon and a tooltip. Returns true when clicked.
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(icon).size(16.0).color(MUTED)).frame(false))
        .on_hover_text(tooltip)
        .clicked()
}

/// A quiet message where a list or result would be: nothing there yet, and what to do.
pub fn empty_state(ui: &mut Ui, icon: &str, text: &str) {
    ui.add_space(space::S);
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(20.0).color(MUTED));
        ui.label(RichText::new(text).color(MUTED));
    });
    ui.add_space(space::S);
}

/// Two cards side by side on a wide page, one under the other on a narrow one (below
/// `TWO_COLUMNS`), so nothing gets squeezed at the smallest window size.
/// `add` is called once per column with its index (0 = left).
pub fn two_columns(ui: &mut Ui, mut add: impl FnMut(&mut Ui, usize)) {
    if ui.available_width() >= TWO_COLUMNS {
        ui.columns(2, |cols| {
            add(&mut cols[0], 0);
            add(&mut cols[1], 1);
        });
    } else {
        add(ui, 0);
        add(ui, 1);
    }
}

/// Page width from which two columns fit.
pub const TWO_COLUMNS: f32 = 900.0;

/// A result toast with a close button (x). Returns true when it was closed.
pub fn toast(ui: &mut Ui, tone: Tone, text: &str) -> bool {
    let (_, fg) = tone.colors();
    let mut closed = false;
    toast_frame(ui, tone, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(text).color(fg)).wrap());
            if icon_button(ui, icon::CLOSE, "Close") {
                closed = true;
            }
        });
    });
    closed
}

/// A row of joined buttons where one is chosen (a mode switch). Returns the index clicked,
/// if it is not the chosen one already.
pub fn segmented(
    ui: &mut Ui,
    enabled: bool,
    options: &[&str],
    chosen: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, label) in options.iter().enumerate() {
            let selected = chosen == Some(i);
            let text = if selected {
                RichText::new(*label).color(Color32::WHITE)
            } else {
                RichText::new(*label).color(INK)
            };
            let last = i + 1 == options.len();
            let radius = CornerRadius {
                nw: if i == 0 { 6 } else { 0 },
                sw: if i == 0 { 6 } else { 0 },
                ne: if last { 6 } else { 0 },
                se: if last { 6 } else { 0 },
            };
            let button = egui::Button::new(text)
                .fill(if selected { ACCENT } else { CARD })
                .stroke(Stroke::new(1.0, if selected { ACCENT } else { LINE }))
                .corner_radius(radius)
                .min_size(Vec2::new(104.0, 30.0));
            if ui.add_enabled(enabled || selected, button).clicked() && !selected {
                clicked = Some(i);
            }
        }
    });
    clicked
}

//! The look of Lab Manager: colours, fonts and the few styled widgets the tabs share.
//!
//! The design comes from a Google Stitch design system ("Lab Manager"): a light, flat look
//! with a white sidebar, a cool grey page, white cards with a thin border, and one blue for
//! the main action on each card. Red is kept for actions that delete, restart or open up the
//! lab: outlined on the page, filled only in the confirmation dialog. Every text colour
//! reaches a 4.5:1 contrast on its background.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Sense, Stroke, TextStyle, Theme, Ui, Vec2,
};
use std::path::PathBuf;
use std::sync::Arc;

pub const INK: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
pub const MUTED: Color32 = Color32::from_rgb(0x64, 0x74, 0x8B);
pub const PAPER: Color32 = Color32::from_rgb(0xF6, 0xF7, 0xF9);
pub const CARD: Color32 = Color32::WHITE;
pub const LINE: Color32 = Color32::from_rgb(0xE2, 0xE8, 0xF0);
/// Border of buttons and fields: a little stronger than the card border.
pub const LINE_STRONG: Color32 = Color32::from_rgb(0xCB, 0xD5, 0xE1);
/// Quiet fills: hovered rows, the track of a segmented switch or a progress bar.
pub const SUBTLE: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const SIDE: Color32 = Color32::WHITE;
pub const SIDE_TEXT: Color32 = Color32::from_rgb(0x47, 0x55, 0x69);
pub const SIDE_MUTED: Color32 = Color32::from_rgb(0x7C, 0x8A, 0x9E);
pub const ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x1D, 0x4E, 0xD8);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xEA, 0xF0, 0xFD);
pub const GREEN: Color32 = Color32::from_rgb(0x15, 0x80, 0x3D);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(0xDC, 0xFC, 0xE7);
pub const RED: Color32 = Color32::from_rgb(0xC5, 0x22, 0x22);
pub const RED_HOVER: Color32 = Color32::from_rgb(0xA8, 0x1B, 0x1B);
pub const RED_SOFT: Color32 = Color32::from_rgb(0xFE, 0xE2, 0xE2);
pub const AMBER: Color32 = Color32::from_rgb(0xB4, 0x53, 0x09);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(0xFE, 0xF3, 0xC7);
pub const CONSOLE: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
pub const CONSOLE_TEXT: Color32 = Color32::from_rgb(0xCB, 0xD5, 0xE1);
pub const CONSOLE_ERROR: Color32 = Color32::from_rgb(0xFC, 0xA5, 0xA5);
pub const CONSOLE_WARNING: Color32 = Color32::from_rgb(0xFC, 0xD3, 0x4D);
pub const CONSOLE_SUCCESS: Color32 = Color32::from_rgb(0x86, 0xEF, 0xAC);

/// The type scale: every text size in the app is one of these.
pub mod text {
    /// Page titles.
    pub const TITLE: f32 = 26.0;
    /// Dialog titles and the app name in the sidebar.
    pub const HEADING: f32 = 19.0;
    /// Card titles.
    pub const SECTION: f32 = 16.0;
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

/// Corner radii: cards and dialogs, then buttons, fields, tiles and pills.
pub mod radius {
    pub const CARD: u8 = 12;
    pub const CONTROL: u8 = 8;
    pub const PILL: u8 = 99;
}

/// Height of buttons and one-line fields.
pub const CONTROL_HEIGHT: f32 = 34.0;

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
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 7.0);
        style.spacing.interact_size = Vec2::new(40.0, 30.0);
        style.spacing.text_edit_width = 280.0;
        style.spacing.icon_width = 18.0;
        style.spacing.icon_width_inner = 10.0;
        style.spacing.icon_spacing = 8.0;
        light_visuals(&mut style.visuals);
    });
}

fn light_visuals(v: &mut egui::Visuals) {
    *v = egui::Visuals::light();
    v.panel_fill = PAPER;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(radius::CARD);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(36),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(28),
    };
    v.menu_corner_radius = CornerRadius::same(radius::CONTROL);
    v.extreme_bg_color = Color32::WHITE;
    v.faint_bg_color = SUBTLE;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = RED;
    // Selected text and the focus ring of a field.
    v.selection.bg_fill = Color32::from_rgb(0xBF, 0xD3, 0xFB);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    v.text_edit_bg_color = Some(Color32::WHITE);

    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    // Buttons are white with a grey border; check boxes and fields too.
    w.inactive.weak_bg_fill = Color32::WHITE;
    w.inactive.bg_fill = Color32::WHITE;
    w.inactive.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    w.inactive.fg_stroke = Stroke::new(1.0, INK);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xF8, 0xFA, 0xFC);
    w.hovered.bg_fill = Color32::from_rgb(0xF8, 0xFA, 0xFC);
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x94, 0xA3, 0xB8));
    w.hovered.fg_stroke = Stroke::new(1.5, INK);
    w.hovered.expansion = 0.0;
    w.active.weak_bg_fill = SUBTLE;
    w.active.bg_fill = SUBTLE;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.fg_stroke = Stroke::new(1.5, INK);
    w.active.expansion = 0.0;
    w.open.weak_bg_fill = SUBTLE;
    w.open.bg_stroke = Stroke::new(1.0, ACCENT);
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = CornerRadius::same(radius::CONTROL);
    }
}

/// Segoe UI and Cascadia Mono (or Consolas) from Windows, with egui's own fonts as fallback,
/// so the app looks like the rest of Windows and still runs where those files are missing.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map_or_else(
        || PathBuf::from(r"C:\Windows\Fonts"),
        |w| PathBuf::from(w).join("Fonts"),
    );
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
    card_frame().show(ui, |ui| {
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

/// The frame of a card: white, a thin border, subtle elevation and rounded corners.
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(radius::CARD))
        .shadow(egui::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(10),
        })
        .inner_margin(Margin::symmetric(20, 18))
}

/// A card without a title, e.g. for a toolbar.
pub fn panel(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(space::M);
}

fn step_badge(ui: &mut Ui, number: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 13.0, ACCENT);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        number,
        semibold(text::SMALL),
        Color32::WHITE,
    );
}

/// A button in the given colours; the fill darkens while the pointer is on it.
/// Disabled buttons step down to a quiet grey surface so they never masquerade as clickable.
fn styled_button(
    ui: &mut Ui,
    enabled: bool,
    text: &str,
    (fill, hover_fill): (Color32, Color32),
    fg: Color32,
    stroke: Stroke,
) -> bool {
    // The colours go into the style for this one button, so egui picks the hover and
    // pressed fill in the same frame the pointer arrives. Not a `ui.scope`: in a wrapping
    // row a scope cannot move to the next line and would squeeze the button.
    let saved = ui.style().clone();
    let ((bg_idle, bg_hover), text_fg, border) = if enabled {
        ((fill, hover_fill), fg, stroke)
    } else {
        ((SUBTLE, SUBTLE), MUTED, Stroke::new(1.0, LINE))
    };
    let widgets = &mut ui.style_mut().visuals.widgets;
    for (state, bg) in [
        (&mut widgets.noninteractive, bg_idle),
        (&mut widgets.inactive, bg_idle),
        (&mut widgets.hovered, bg_hover),
        (&mut widgets.active, bg_hover),
    ] {
        state.weak_bg_fill = bg;
        state.bg_fill = bg;
        state.bg_stroke = border;
        state.fg_stroke = Stroke::new(1.0, text_fg);
    }
    let button = egui::Button::new(RichText::new(text).color(text_fg))
        .min_size(Vec2::new(0.0, CONTROL_HEIGHT));
    let mut resp = ui.add_enabled(enabled, button);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let clicked = resp.clicked();
    ui.set_style(saved);
    clicked
}

/// The main action of a card: filled blue.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    styled_button(
        ui,
        enabled,
        text,
        (ACCENT, ACCENT_HOVER),
        Color32::WHITE,
        Stroke::NONE,
    )
}

/// An action that deletes, restarts or removes protection: outlined red on the page, and
/// always confirmed in a dialog (where `danger_filled_button` is the final click).
pub fn danger_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    styled_button(
        ui,
        enabled,
        text,
        (CARD, RED_SOFT),
        RED,
        Stroke::new(1.0, RED),
    )
}

/// The final click of a destructive action, in the confirmation dialog: filled red.
pub fn danger_filled_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    styled_button(
        ui,
        enabled,
        text,
        (RED, RED_HOVER),
        Color32::WHITE,
        Stroke::NONE,
    )
}

/// A secondary action: white with a grey border.
pub fn button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    button_with_tip(ui, enabled, text, "")
}

/// A secondary action that explains why it is unavailable when disabled.
pub fn button_with_tip(ui: &mut Ui, enabled: bool, text: &str, disabled_tip: &str) -> bool {
    let button = egui::Button::new(text).min_size(Vec2::new(0.0, CONTROL_HEIGHT));
    let mut resp = ui.add_enabled(enabled, button);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    } else if !disabled_tip.is_empty() {
        resp = resp.on_disabled_hover_text(disabled_tip);
    }
    resp.clicked()
}

/// Width of a one-line field: `FIELD` for names, addresses and paths, `FIELD_SHORT` for
/// passwords and other short values.
pub const FIELD: f32 = 360.0;
pub const FIELD_SHORT: f32 = 240.0;

/// A one-line field as tall as a button, so fields and buttons line up in a row.
pub fn field(value: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .desired_width(width)
        .min_size(Vec2::new(0.0, CONTROL_HEIGHT))
        .align(egui::Align2::LEFT_CENTER)
}

/// A section that opens and closes ("Advanced …"), with the same title style everywhere.
pub fn disclosure(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    add: impl FnOnce(&mut Ui),
) -> egui::CollapsingResponse<()> {
    egui::CollapsingHeader::new(
        RichText::new(title)
            .font(semibold(text::BODY))
            .color(SIDE_TEXT),
    )
    .id_salt(id)
    .show(ui, add)
}

/// The tabs of a page with more than one list, under the page's save bar: the chosen one is
/// blue and underlined. Returns true when another tab was chosen.
pub fn tabs(ui: &mut Ui, labels: &[String], chosen: &mut usize) -> bool {
    let mut changed = false;
    let line = ui.painter().add(egui::Shape::Noop);
    let row = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::L;
            for (i, label) in labels.iter().enumerate() {
                let selected = *chosen == i;
                let galley = ui.painter().layout_no_wrap(
                    label.clone(),
                    semibold(text::BODY),
                    Color32::PLACEHOLDER,
                );
                let size = Vec2::new(galley.size().x, CONTROL_HEIGHT + 4.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let color = if selected {
                    ACCENT
                } else if response.hovered() {
                    INK
                } else {
                    SIDE_TEXT
                };
                let top = rect.center().y - galley.size().y / 2.0 - 1.0;
                ui.painter()
                    .galley(egui::pos2(rect.left(), top), galley, color);
                if selected {
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(rect.left(), rect.bottom() - 3.0),
                        rect.right_bottom(),
                    );
                    ui.painter().rect_filled(bar, CornerRadius::same(1), ACCENT);
                }
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() && !selected {
                    *chosen = i;
                    changed = true;
                }
            }
        })
        .response
        .rect;
    let width = ui.available_width().max(row.width());
    ui.painter().set(
        line,
        egui::Shape::hline(
            row.left()..=row.left() + width,
            row.bottom() - 0.5,
            Stroke::new(1.0, LINE),
        ),
    );
    ui.add_space(space::M);
    changed
}

/// What the save bar of a list page was asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Save,
    Undo,
}

/// The bar at the top of a list page: the save (or apply) button, "Undo the changes" while
/// something is unsaved, and how many changes are waiting. It is always there, so the page
/// does not jump when the first change is made.
pub fn save_bar(ui: &mut Ui, label: &str, enabled: bool, changes: usize) -> Option<BarAction> {
    let mut action = None;
    let (bg, border) = if changes > 0 {
        (AMBER_SOFT, AMBER.gamma_multiply(0.35))
    } else {
        (CARD, LINE)
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let button_label = match changes {
                    0 => label.to_string(),
                    1 => format!("{label} (1 change)"),
                    n => format!("{label} ({n} changes)"),
                };
                if primary_button(ui, enabled, &button_label) {
                    action = Some(BarAction::Save);
                }
                if changes > 0 {
                    if button(ui, true, "Undo the changes") {
                        action = Some(BarAction::Undo);
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}  Not saved yet: the lab PCs still use the saved list.",
                            icon::WARNING
                        ))
                        .color(AMBER),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("{}  No unsaved changes.", icon::SUCCESS))
                            .color(MUTED)
                            .size(text::SMALL),
                    );
                }
            });
        });
    ui.add_space(space::M);
    action
}

/// Changes between the saved and the shown version of a list: entries added, removed or
/// edited (an edit counts once), or 1 when only the order changed.
pub fn change_count<T: PartialEq>(saved: &[T], now: &[T]) -> usize {
    let added = now.iter().filter(|e| !saved.contains(e)).count();
    let removed = saved.iter().filter(|e| !now.contains(e)).count();
    match added.max(removed) {
        0 if saved != now => 1,
        n => n,
    }
}

/// Height of a row in a tick list.
pub const ROW_HEIGHT: f32 = CONTROL_HEIGHT;

/// What happened on one row of a tick list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowResponse {
    /// The tick was set or cleared.
    pub toggled: bool,
    /// The bin was clicked.
    pub removed: bool,
    /// The row was clicked outside the tick and the bin (to select it).
    pub clicked: bool,
}

/// One row of a tick list: [tick] name  note ……… [bin]. An unticked entry stays in the list but
/// is not used, so it can be ticked again later without typing it again. The same row is used
/// on the Software, Allowed programs and Websites pages.
#[derive(Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct TickRow<'a> {
    pub name: &'a str,
    /// Muted text after the name.
    pub note: &'a str,
    /// The name is a path or a domain: shown in the code font.
    pub mono: bool,
    /// Rows that open details when clicked (Software): the chosen one is tinted. Other lists
    /// switch the tick when the row is clicked.
    pub selectable: bool,
    pub selected: bool,
    /// Shown in red after the name, e.g. "not a website address".
    pub problem: Option<&'a str>,
    /// The entry cannot be switched off or removed: this text replaces the bin.
    pub locked: Option<&'a str>,
    /// Tooltip of the bin; no bin when None.
    pub remove: Option<&'a str>,
    /// A plain list of things to choose from (Custom scripts): no tick box, a click selects.
    pub no_tick: bool,
}

impl TickRow<'_> {
    pub fn show(self, ui: &mut Ui, on: &mut bool) -> RowResponse {
        let mut out = RowResponse::default();
        let width = ui.available_width();
        let (rect, row) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
        let hovered = ui.rect_contains_pointer(rect);
        let fill = if self.selected {
            ACCENT_SOFT
        } else if hovered {
            SUBTLE
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::CONTROL), fill);
        if self.selected {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(radius::CONTROL),
                Stroke::new(1.0, ACCENT.gamma_multiply(0.35)),
                egui::StrokeKind::Inside,
            );
        }
        let inner = rect.shrink2(Vec2::new(space::S, 0.0));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(inner).layout(layout),
            |ui| {
                if let Some(locked) = self.locked {
                    ui.label(RichText::new(locked).color(MUTED).size(text::SMALL));
                } else if let Some(tip) = self.remove {
                    out.removed = icon_button(ui, icon::REMOVE, tip);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut value = *on || self.locked.is_some();
                    if !self.no_tick {
                        let check = ui.add_enabled(
                            self.locked.is_none(),
                            egui::Checkbox::without_text(&mut value),
                        );
                        if check.changed() {
                            *on = value;
                            out.toggled = true;
                        }
                    }
                    let color = if self.problem.is_some() {
                        RED
                    } else if value {
                        INK
                    } else {
                        MUTED
                    };
                    let mut name = RichText::new(self.name).color(color);
                    if self.mono {
                        name = name.monospace();
                    }
                    ui.add(egui::Label::new(name).truncate().selectable(false));
                    if let Some(problem) = self.problem {
                        ui.label(RichText::new(problem).color(RED).size(text::SMALL));
                    }
                    if !self.note.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(self.note).color(MUTED).size(text::SMALL),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    }
                });
            },
        );
        let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
        if row.clicked() && !out.toggled && !out.removed {
            if self.selectable {
                out.clicked = true;
            } else if self.locked.is_none() {
                *on = !*on;
                out.toggled = true;
            }
        }
        out
    }
}

/// A heading between the rows of a tick list, e.g. "Khan Academy".
pub fn list_heading(ui: &mut Ui, text: &str) {
    ui.add_space(space::S);
    ui.label(RichText::new(text).font(semibold(text::BODY)).color(MUTED));
}

/// The add box above a tick list: a field and a blue "+ Add". Returns true when the entry
/// should be added (the button, or Enter in the field). `problem` is shown under the field.
pub fn add_box(ui: &mut Ui, input: &mut String, hint_text: &str, ok: Result<&str, &str>) -> bool {
    let mut add = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 110.0).clamp(FIELD_SHORT, 520.0);
        let field = ui.add(field(input, width).hint_text(hint_text));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let can_add = ok.is_ok();
        if (primary_button(ui, can_add, &format!("{} Add", icon::ADD)) || enter) && can_add {
            add = true;
            field.request_focus();
        }
    });
    match ok {
        Ok(text) if !text.is_empty() => hint(ui, text),
        Err(problem) if !problem.is_empty() => {
            ui.label(RichText::new(problem).color(RED).size(text::SMALL));
        }
        _ => {}
    }
    add
}

/// The search field above a long list.
pub fn search_box(ui: &mut Ui, search: &mut String) {
    ui.add(field(search, FIELD_SHORT).hint_text(format!("{}  Search this list", icon::SEARCH)));
}

/// A choice of a few options shown side by side (the segmented switch), for a value that is
/// not a mode of the lab, e.g. how a picture fits the screen. Returns true when it changed.
pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let labels: Vec<&str> = options.iter().map(|(_, l)| *l).collect();
    let chosen = options.iter().position(|(v, _)| v == value);
    match segmented(ui, true, &labels, chosen) {
        Some(i) => {
            *value = options[i].0;
            true
        }
        None => false,
    }
}

/// A small action on the dark activity console ("Clear", "Copy all").
pub fn console_button(ui: &mut Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).color(CONSOLE_TEXT).size(text::SMALL))
            .fill(Color32::from_white_alpha(18))
            .stroke(Stroke::NONE),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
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

impl Tone {
    /// The icon that starts a box in this tone.
    pub fn icon(self) -> &'static str {
        match self {
            Tone::Warning => icon::WARNING,
            Tone::Error => icon::ERROR,
            Tone::Info => icon::INFO,
            Tone::Success => icon::SUCCESS,
        }
    }
}

/// A tinted box with an icon for a warning, an error or a hint.
pub fn callout(ui: &mut Ui, tone: Tone, text: &str) {
    let (fill, fg) = tone.colors();
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.25)))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(tone.icon()).size(17.0).color(fg));
                ui.add(egui::Label::new(RichText::new(text).color(fg)).wrap());
            });
        });
}

/// A small rounded label with a dot in its colour, e.g. "12 on".
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            // Dot and text side by side, also when the pill sits in a vertical layout.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, fg);
                ui.label(RichText::new(text).font(semibold(text::SMALL)).color(fg));
            });
        });
}

/// A thin bar that fills from the left: `fraction` from 0 to 1.
pub fn progress_bar(ui: &mut Ui, fraction: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), LINE);
    let mut done = rect;
    done.set_width(width * fraction.clamp(0.0, 1.0));
    if done.width() > 0.0 {
        painter.rect_filled(done, CornerRadius::same(3), ACCENT);
    }
}

/// A small upper-case label above a group, e.g. "EVERY DAY" in the sidebar.
pub fn group_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(11.5))
            .extra_letter_spacing(0.8)
            .color(SIDE_MUTED),
    );
}

/// The app mark: a blue rounded square with a monitor, then the name and a second line.
pub fn app_mark(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::CONTROL), ACCENT);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon::PCS,
            FontId::proportional(19.0),
            Color32::WHITE,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                RichText::new(title)
                    .font(semibold(text::SECTION))
                    .color(INK),
            );
            ui.add(
                egui::Label::new(RichText::new(subtitle).color(MUTED).size(text::SMALL)).truncate(),
            );
        });
    });
}

/// Paints one row of the sidebar or the wizard rail: a tinted pill with a crisp left accent
/// bar when chosen, or a quiet grey hover pill under the pointer.
pub fn paint_nav_row(painter: &egui::Painter, rect: egui::Rect, selected: bool, hovered: bool) {
    let fill = if selected {
        ACCENT_SOFT
    } else if hovered {
        SUBTLE
    } else {
        return;
    };
    painter.rect_filled(rect, CornerRadius::same(radius::CONTROL), fill);
    if selected {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 2.0, rect.top() + 7.0),
            egui::pos2(rect.left() + 5.0, rect.bottom() - 7.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    }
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
#[allow(clippy::cast_possible_truncation)]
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
        .corner_radius(CornerRadius::same(radius::CONTROL + 2))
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
        ARROWS_CLOCKWISE as REFRESH, ARROW_LEFT as BACK, ARROW_RIGHT as NEXT, CHECK,
        CHECK_CIRCLE as SUCCESS, COPY, DESKTOP as PCS, FILE_TEXT as LOG, FOLDER_OPEN as FOLDER,
        GEAR as SETTINGS, GLOBE as WEBSITES, IMAGE as WALLPAPER, INFO, KEY, LOCK,
        MAGIC_WAND as WIZARD, MAGNIFYING_GLASS as SEARCH, PACKAGE as SOFTWARE, PLUS as ADD, POWER,
        PRINTER as PRINTERS, QUESTION as HELP, SHIELD_CHECK as PROGRAMS, SIGN_OUT,
        TERMINAL_WINDOW as CUSTOM_SCRIPTS, TRASH as REMOVE, UPLOAD_SIMPLE as UPLOAD, USERS,
        WARNING, WARNING_CIRCLE as ERROR, WRENCH as MAINTENANCE, X as CLOSE,
    };
}

/// A small button with only an icon and a tooltip. Returns true when clicked.
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(icon).size(16.0).color(MUTED)).frame(false))
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A quiet message where a list or result would be: nothing there yet, and what to do.
pub fn empty_state(ui: &mut Ui, icon: &str, text: &str) {
    Frame::new()
        .fill(SUBTLE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(icon).size(19.0).color(MUTED));
                ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
            });
        });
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

/// A result toast with an icon and a close button (x). Returns true when it was closed.
pub fn toast(ui: &mut Ui, tone: Tone, text: &str) -> bool {
    let (_, fg) = tone.colors();
    let mut closed = false;
    toast_frame(ui, tone, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new(tone.icon()).size(16.0).color(fg));
            ui.add(egui::Label::new(RichText::new(text).color(fg)).wrap());
            if icon_button(ui, icon::CLOSE, "Close") {
                closed = true;
            }
        });
    });
    closed
}

/// A switch of several options where one is chosen (a mode switch): the options sit on a
/// grey track and the chosen one is filled blue. Returns the index clicked, if it is not the
/// chosen one already.
pub fn segmented(
    ui: &mut Ui,
    enabled: bool,
    options: &[&str],
    chosen: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    Frame::new()
        .fill(SUBTLE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(radius::CONTROL + 2))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // The track adds 4 px around the options: keep the whole switch as tall as a
                // button, so it lines up with the buttons beside it.
                ui.spacing_mut().button_padding.y = 3.0;
                for (i, label) in options.iter().enumerate() {
                    let selected = chosen == Some(i);
                    let text = if selected {
                        RichText::new(*label)
                            .font(semibold(text::BODY))
                            .color(Color32::WHITE)
                    } else {
                        RichText::new(*label).color(SIDE_TEXT)
                    };
                    let button = egui::Button::new(text)
                        .fill(if selected {
                            ACCENT
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(radius::CONTROL))
                        .min_size(Vec2::new(84.0, CONTROL_HEIGHT - 8.0));
                    let mut resp = ui.add_enabled(enabled || selected, button);
                    if enabled && !selected {
                        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() && !selected {
                        clicked = Some(i);
                    }
                }
            });
        });
    clicked
}

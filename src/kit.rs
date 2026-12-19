//! The components the new screens share (exam, practical, Lab Client, dialogs), built only from
//! the tokens in `theme`. Each function is named after the Stitch screen it comes from; see
//! docs/DESIGN-SYSTEM.md for which screen uses which component.

use crate::theme::{
    self, icon, radius, semibold, space, text, Tone, ACCENT, ACCENT_SOFT, AMBER, CARD,
    CONTROL_HEIGHT, GREEN, INK, LINE, LINE_STRONG, MUTED, RED, SUBTLE,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Order, RichText, Sense, Stroke, Ui, Vec2,
};

/// A PC that is off: the dot and the name of its tile.
pub const OFF: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
/// Fill of an amber (exam) button while the pointer is on it.
pub const AMBER_HOVER: Color32 = Color32::from_rgb(0x92, 0x40, 0x0E);
/// The dimmed page behind a dialog: INK at 45 %.
pub const SCRIM: Color32 = Color32::from_rgba_premultiplied(7, 10, 19, 115);
/// The dark backdrop of the Lab Client's full-screen cards.
pub const CLIENT_BACKDROP: Color32 = Color32::from_rgb(0x1E, 0x29, 0x3B);

/// Big numbers: the Lab Client's headings and the exam countdown.
pub const DISPLAY: f32 = 32.0;
/// The Lab Client's full-screen layout gap.
pub const XL: f32 = 40.0;
/// Lab Client buttons: students click them from further away.
pub const CLIENT_CONTROL_HEIGHT: f32 = 48.0;

/// Paints one button in the given colours. Shared by the amber and the Lab Client buttons.
fn filled_button(
    ui: &mut Ui,
    enabled: bool,
    label: RichText,
    (fill, hover): (Color32, Color32),
    height: f32,
    width: f32,
) -> bool {
    let (bg, hover_bg, fg) = if enabled {
        (fill, hover, Color32::WHITE)
    } else {
        (SUBTLE, SUBTLE, MUTED)
    };
    let saved = ui.style().clone();
    let widgets = &mut ui.style_mut().visuals.widgets;
    for (state, color) in [
        (&mut widgets.inactive, bg),
        (&mut widgets.hovered, hover_bg),
        (&mut widgets.active, hover_bg),
        (&mut widgets.noninteractive, bg),
    ] {
        state.weak_bg_fill = color;
        state.bg_fill = color;
        state.bg_stroke = if enabled {
            Stroke::NONE
        } else {
            Stroke::new(1.0, LINE)
        };
        state.fg_stroke = Stroke::new(1.0, fg);
    }
    let button = egui::Button::new(label.color(fg)).min_size(Vec2::new(width, height));
    // A full-width button keeps its label in the middle.
    let mut resp = if width > 0.0 {
        ui.with_layout(
            egui::Layout::top_down_justified(egui::Align::Center),
            |ui| ui.add_enabled(enabled, button),
        )
        .inner
    } else {
        ui.add_enabled(enabled, button)
    };
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui.set_style(saved);
    resp.clicked()
}

/// The action that starts or changes exam mode: filled amber. Used only for exam mode.
pub fn exam_button(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    filled_button(
        ui,
        enabled,
        RichText::new(label).font(semibold(text::BODY)),
        (AMBER, AMBER_HOVER),
        CONTROL_HEIGHT,
        0.0,
    )
}

/// A status chip in a tone, e.g. "Handed in" (success) or "1 off" (none: grey).
pub fn status_chip(ui: &mut Ui, tone: Option<Tone>, label: &str) {
    // Grey chips use the darker sidebar text: MUTED on SUBTLE is below 4.5:1.
    let (bg, fg) = tone.map_or((SUBTLE, theme::SIDE_TEXT), Tone::colors);
    theme::pill(ui, label, fg, bg);
}

/// A number with a label under it, e.g. "34" / "on", tinted by its tone.
pub fn stat_tile(ui: &mut Ui, value: &str, label: &str, tone: Option<Tone>) {
    let (bg, fg) = tone.map_or((CARD, INK), Tone::colors);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(
            1.0,
            if tone.is_some() {
                fg.gamma_multiply(0.25)
            } else {
                LINE
            },
        ))
        .corner_radius(CornerRadius::same(radius::CONTROL + 2))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(110.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(value).font(semibold(DISPLAY - 6.0)).color(fg));
                ui.label(RichText::new(label).size(text::SMALL).color(fg));
            });
        });
}

/// What a PC tile shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcState {
    On,
    Off,
    Problem,
    /// Handed in its practical or exam work.
    HandedIn,
    /// Already taking part (Add a PC dialog): shown greyed, cannot be chosen.
    Unavailable,
}

impl PcState {
    fn dot(self) -> Color32 {
        match self {
            PcState::On => GREEN,
            PcState::Off | PcState::Unavailable => OFF,
            PcState::Problem => RED,
            PcState::HandedIn => ACCENT,
        }
    }
}

/// Width and height of a PC tile.
pub const PC_TILE: Vec2 = Vec2::new(112.0, 64.0);

/// One PC of the lab grid: name and dot on top, the student (or a note) under it.
/// Returns the tile's response, so the caller can react to a click or a right click.
pub fn pc_tile(
    ui: &mut Ui,
    name: &str,
    state: PcState,
    under: &str,
    selected: bool,
) -> egui::Response {
    let sense = if state == PcState::Unavailable {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(PC_TILE, sense);
    let hovered = resp.hovered() && state != PcState::Unavailable;
    let (fill, border) = if selected {
        (ACCENT_SOFT, Stroke::new(1.5, ACCENT))
    } else if state == PcState::Problem {
        (theme::RED_SOFT, Stroke::new(1.0, RED.gamma_multiply(0.4)))
    } else if state == PcState::Unavailable {
        (SUBTLE, Stroke::new(1.0, LINE))
    } else if hovered {
        (CARD, Stroke::new(1.0, LINE_STRONG))
    } else {
        (CARD, Stroke::new(1.0, LINE))
    };
    let painter = ui.painter();
    let r = CornerRadius::same(radius::CONTROL);
    painter.rect_filled(rect, r, fill);
    painter.rect_stroke(rect, r, border, egui::StrokeKind::Inside);
    let pad = Vec2::new(10.0, 9.0);
    let name_color = match state {
        PcState::Off | PcState::Unavailable => MUTED,
        _ => INK,
    };
    painter.text(
        rect.left_top() + pad,
        Align2::LEFT_TOP,
        name,
        semibold(text::SMALL + 0.5),
        name_color,
    );
    let dot = egui::pos2(rect.right() - pad.x - 3.5, rect.top() + pad.y + 7.0);
    if state == PcState::HandedIn {
        painter.text(
            dot,
            Align2::CENTER_CENTER,
            icon::CHECK,
            egui::FontId::proportional(13.0),
            ACCENT,
        );
    } else {
        painter.circle_filled(dot, 4.0, state.dot());
    }
    if !under.is_empty() {
        painter.text(
            egui::pos2(rect.left() + pad.x, rect.bottom() - pad.y),
            Align2::LEFT_BOTTOM,
            under,
            egui::FontId::proportional(text::SMALL - 0.5),
            if state == PcState::Problem {
                RED
            } else {
                MUTED
            },
        );
    }
    if selected {
        painter.text(
            egui::pos2(rect.right() - pad.x, rect.bottom() - pad.y),
            Align2::RIGHT_BOTTOM,
            icon::CHECK,
            egui::FontId::proportional(13.0),
            ACCENT,
        );
    }
    if state == PcState::Unavailable {
        resp
    } else {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// The numbered steps of a flow (Exam: Prepare, Start, Monitor, Collect, Finish). Steps before
/// `current` show a tick, the current one is blue, later ones are grey.
pub fn stepper(ui: &mut Ui, steps: &[&str], current: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S;
        for (i, label) in steps.iter().enumerate() {
            let (fill, fg, mark) = match i.cmp(&current) {
                std::cmp::Ordering::Less => (GREEN, Color32::WHITE, icon::CHECK.to_string()),
                std::cmp::Ordering::Equal => (ACCENT, Color32::WHITE, (i + 1).to_string()),
                std::cmp::Ordering::Greater => (SUBTLE, MUTED, (i + 1).to_string()),
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 12.0, fill);
            if i > current {
                ui.painter()
                    .circle_stroke(rect.center(), 11.5, Stroke::new(1.0, LINE_STRONG));
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                mark,
                semibold(text::SMALL),
                fg,
            );
            let color = if i == current { INK } else { MUTED };
            ui.label(
                RichText::new(*label)
                    .font(semibold(text::BODY))
                    .color(color),
            );
            if i + 1 < steps.len() {
                let (line, _) = ui.allocate_exact_size(Vec2::new(36.0, 24.0), Sense::hover());
                let color = if i < current { GREEN } else { LINE_STRONG };
                ui.painter()
                    .hline(line.x_range(), line.center().y, Stroke::new(1.5, color));
            }
        }
    });
}

/// One row of a data table: its cells, and a tone that tints the row (a problem row).
pub struct TableRow<'a> {
    pub cells: Vec<&'a str>,
    pub tone: Option<Tone>,
}

/// A read-only table: header in small grey capitals, a line between rows, problem rows tinted.
/// `widths` are fractions of the table width and should add up to 1.
pub fn data_table(ui: &mut Ui, headers: &[&str], widths: &[f32], rows: &[TableRow<'_>]) {
    debug_assert_eq!(headers.len(), widths.len());
    let width = ui.available_width();
    let row_height = 34.0;
    let header = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let mut x = rect.left() + space::S;
        for (h, w) in headers.iter().zip(widths) {
            ui.painter().text(
                egui::pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                h.to_uppercase(),
                semibold(11.5),
                MUTED,
            );
            x += w * width;
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, LINE));
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    header(ui);
    for row in rows {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_height), Sense::hover());
        let fg = if let Some(tone) = row.tone {
            let (bg, fg) = tone.colors();
            ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
            fg
        } else {
            INK
        };
        let mut x = rect.left() + space::S;
        for (i, (cell, w)) in row.cells.iter().zip(widths).enumerate() {
            let font = if i == 0 {
                semibold(text::BODY)
            } else {
                egui::FontId::proportional(text::BODY)
            };
            let color = if i == 0 { INK } else { fg };
            let galley =
                ui.painter()
                    .layout((*cell).to_string(), font, color, w * width - space::S * 2.0);
            let top = rect.center().y - galley.size().y / 2.0;
            ui.painter().galley(egui::pos2(x, top), galley, color);
            x += w * width;
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, LINE));
    }
    ui.spacing_mut().item_spacing.y = space::S;
}

/// What a dialog's buttons asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogResult {
    Cancel,
    Confirm,
}

/// How the dialog's confirm button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// Blue: an ordinary action (Make backup, Import 37 rows).
    Normal,
    /// Filled red: delete, restart, filter off.
    Danger,
    /// Filled amber: start exam mode.
    Exam,
}

/// A modal dialog over a dimmed page: icon and title, a body, an optional typed word, then
/// Cancel and the confirm button. Escape cancels. The confirm button is enabled only when the
/// typed word matches exactly (capitals too) and `ready` is true.
pub struct Dialog<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub kind: DialogKind,
    pub confirm: &'a str,
    pub cancel: &'a str,
    /// The word to type ("DELETE", "START", "OFF") and the field's text.
    pub require_word: Option<(&'a str, &'a mut String)>,
    /// False keeps the confirm button disabled, e.g. while passwords do not match.
    pub ready: bool,
    pub width: f32,
}

impl<'a> Dialog<'a> {
    pub fn new(id: &'a str, title: &'a str, kind: DialogKind, confirm: &'a str) -> Self {
        Dialog {
            id,
            title,
            kind,
            confirm,
            cancel: "Cancel",
            require_word: None,
            ready: true,
            width: 480.0,
        }
    }

    /// Draws the scrim and the dialog. Returns the button pressed this frame, if any.
    pub fn show(self, ctx: &egui::Context, body: impl FnOnce(&mut Ui)) -> Option<DialogResult> {
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique((self.id, "scrim")))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                ui.painter().rect_filled(screen, CornerRadius::ZERO, SCRIM);
                // Swallow clicks and drags so nothing behind the dialog reacts.
                ui.allocate_rect(screen, Sense::click_and_drag());
            });
        let mut result = None;
        let Dialog {
            id,
            title,
            kind,
            confirm,
            cancel,
            mut require_word,
            ready,
            width,
        } = self;
        egui::Area::new(egui::Id::unique(id))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(CornerRadius::same(radius::CARD))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(46),
                    })
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            let (icon_text, fg, bg) = match kind {
                                DialogKind::Normal => (icon::INFO, ACCENT, ACCENT_SOFT),
                                DialogKind::Danger => (icon::WARNING, RED, theme::RED_SOFT),
                                DialogKind::Exam => (icon::LOCK, AMBER, theme::AMBER_SOFT),
                            };
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 18.0, bg);
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon_text,
                                egui::FontId::proportional(19.0),
                                fg,
                            );
                            ui.add_space(space::XS);
                            ui.label(
                                RichText::new(title)
                                    .font(semibold(text::HEADING))
                                    .color(INK),
                            );
                        });
                        ui.add_space(space::M);
                        body(ui);
                        let mut word_ok = true;
                        // Enter in the word field confirms, as in the app's current dialog.
                        let mut enter = false;
                        if let Some((word, typed)) = require_word.as_mut() {
                            ui.add_space(space::M);
                            ui.label(
                                RichText::new(format!("Type {word} to confirm"))
                                    .font(semibold(text::SMALL))
                                    .color(INK),
                            );
                            let field = ui.add(theme::field(typed, width).hint_text(*word));
                            // The field is focused when the dialog opens, so the word can
                            // be typed straight away.
                            if ui.memory(|m| m.focused().is_none()) {
                                field.request_focus();
                            }
                            word_ok = typed.trim() == *word;
                            enter =
                                field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        }
                        ui.add_space(space::L);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let enabled = ready && word_ok;
                            let pressed = match kind {
                                DialogKind::Normal => theme::primary_button(ui, enabled, confirm),
                                DialogKind::Danger => {
                                    theme::danger_filled_button(ui, enabled, confirm)
                                }
                                DialogKind::Exam => exam_button(ui, enabled, confirm),
                            };
                            if pressed || (enter && enabled) {
                                result = Some(DialogResult::Confirm);
                            }
                            if theme::button(ui, true, cancel) {
                                result = Some(DialogResult::Cancel);
                            }
                        });
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = Some(DialogResult::Cancel);
        }
        result
    }
}

/// One row of a context menu (right click on a PC, the tray menu): icon, label, red when it
/// restarts, shuts down or deletes. Returns true when clicked.
pub fn menu_item(ui: &mut Ui, item_icon: &str, label: &str, danger: bool) -> bool {
    let color = if danger { RED } else { INK };
    let width = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    if resp.hovered() {
        let fill = if danger { theme::RED_SOFT } else { SUBTLE };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius::CONTROL - 2), fill);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        item_icon,
        egui::FontId::proportional(16.0),
        if danger { RED } else { MUTED },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(text::BODY),
        color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// The frame of a context menu: a white card with the popup shadow.
pub fn menu_frame(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(radius::CONTROL + 2))
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(28),
        })
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            add(ui);
        });
}

/// A thin line between groups of a menu.
pub fn menu_separator(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 9.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, LINE));
}

/// Width of a toast in the stack.
pub const TOAST_WIDTH: f32 = 380.0;

/// One toast of the stack, always `TOAST_WIDTH` wide so the edges of a stack line up.
/// Returns true when its close button was clicked.
pub fn toast(ui: &mut Ui, tone: Tone, message: &str) -> bool {
    let (_, fg) = tone.colors();
    let mut closed = false;
    theme::toast_frame(ui, tone, |ui| {
        ui.set_width(TOAST_WIDTH);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S;
            ui.label(RichText::new(tone.icon()).size(16.0).color(fg));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, icon::CLOSE, "Close") {
                    closed = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(message).color(fg)).wrap());
                });
            });
        });
    });
    closed
}

/// Toasts stacked in the bottom-right corner, newest on top, above the activity bar.
/// Closed toasts are removed from `toasts`.
pub fn toast_stack(ctx: &egui::Context, bottom_margin: f32, toasts: &mut Vec<(Tone, String)>) {
    if toasts.is_empty() {
        return;
    }
    let mut closed = None;
    egui::Area::new(egui::Id::unique("kit-toast-stack"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-space::M, -bottom_margin))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = space::S;
            for (i, (tone, message)) in toasts.iter().enumerate().rev() {
                if toast(ui, *tone, message) {
                    closed = Some(i);
                }
            }
        });
    if let Some(i) = closed {
        toasts.remove(i);
    }
}

/// The Lab Client's full-screen layout: a dark backdrop and one white card in the middle.
/// `badge` is the small line at the top of the card (e.g. "Lab Client · LAB-23").
pub fn client_card(ui: &mut Ui, badge: &str, add: impl FnOnce(&mut Ui)) {
    let screen = ui.max_rect();
    ui.painter()
        .rect_filled(screen, CornerRadius::ZERO, CLIENT_BACKDROP);
    let card_width = 560.0_f32.min(screen.width() - XL * 2.0);
    let builder = egui::UiBuilder::new()
        .max_rect(screen)
        .layout(egui::Layout::top_down(egui::Align::Center).with_main_align(egui::Align::Center));
    ui.scope_builder(builder, |ui| {
        ui.add_space((screen.height() / 2.0 - 260.0).max(XL));
        Frame::new()
            .fill(CARD)
            .corner_radius(CornerRadius::same(radius::CARD + 4))
            .shadow(egui::Shadow {
                offset: [0, 12],
                blur: 40,
                spread: 0,
                color: Color32::from_black_alpha(80),
            })
            .inner_margin(Margin::same(XL as i8))
            .show(ui, |ui| {
                ui.set_width(card_width);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(
                        RichText::new(format!("{}  {badge}", icon::PCS))
                            .size(text::SMALL)
                            .color(MUTED),
                    );
                    ui.add_space(space::M);
                    add(ui);
                });
            });
    });
}

/// The Lab Client's main button: blue, 48 px tall, as wide as the card.
pub fn client_button(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    let width = ui.available_width();
    filled_button(
        ui,
        enabled,
        RichText::new(label).font(semibold(text::SECTION + 1.0)),
        (ACCENT, theme::ACCENT_HOVER),
        CLIENT_CONTROL_HEIGHT,
        width,
    )
}

/// A Lab Client button of a set width (0: as wide as its label): blue, 48 px tall.
pub fn client_button_width(ui: &mut Ui, enabled: bool, label: &str, width: f32) -> bool {
    filled_button(
        ui,
        enabled,
        RichText::new(label).font(semibold(text::SECTION + 1.0)),
        (ACCENT, theme::ACCENT_HOVER),
        CLIENT_CONTROL_HEIGHT,
        width,
    )
}

/// A button on Lab Client's dark bar, 36 px tall and as wide as its label: green for Submit
/// (`primary`), dark grey otherwise.
pub fn client_bar_button(ui: &mut Ui, enabled: bool, label: &str, primary: bool) -> bool {
    let colors = if primary {
        (GREEN, Color32::from_rgb(0x16, 0x65, 0x34))
    } else {
        (theme::CONSOLE_RAISED, theme::CONSOLE_RAISED_HOVER)
    };
    filled_button(
        ui,
        enabled,
        RichText::new(label).font(semibold(text::BODY)),
        colors,
        36.0,
        0.0,
    )
}

/// The dark app bar of Lab Client's locked mode (full screen and the bar over the work).
pub const CLIENT_BAR: Color32 = theme::CONSOLE;
/// Height of that bar, in points.
pub const CLIENT_BAR_HEIGHT: f32 = 56.0;

/// Lab Client's mark: a green rounded square with an L, `size` points wide.
pub fn client_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same((size / 4.0) as u8), GREEN);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "L",
        semibold(size * 0.55),
        Color32::WHITE,
    );
}

/// One choice of a grid of big buttons (a class, a roll number). Returns true when clicked.
pub fn client_choice(ui: &mut Ui, selected: bool, enabled: bool, label: &str, size: Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = enabled && resp.hovered();
    let (fill, stroke, fg) = if !enabled {
        (SUBTLE, Stroke::new(1.0, LINE), theme::SIDE_MUTED)
    } else if selected {
        (ACCENT_SOFT, Stroke::new(2.0, ACCENT), theme::ACCENT_HOVER)
    } else if hovered {
        (theme::PAPER, Stroke::new(1.0, ACCENT), INK)
    } else {
        (CARD, Stroke::new(1.0, LINE_STRONG), INK)
    };
    let radius = CornerRadius::same(radius::CONTROL);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter()
        .rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    let font = if selected {
        semibold(text::SECTION)
    } else {
        egui::FontId::proportional(text::SECTION)
    };
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

/// One page in the Lab Client window's navigation rail: an icon and a name; the current page
/// is white with a blue marker on its left. Returns true when clicked.
pub fn client_nav_item(ui: &mut Ui, selected: bool, item_icon: &str, label: &str) -> bool {
    let size = Vec2::new(ui.available_width(), 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let radius = CornerRadius::same(6);
    if selected {
        ui.painter().rect_filled(rect, radius, CARD);
        let marker = egui::Rect::from_min_size(
            rect.left_top() + Vec2::new(0.0, 10.0),
            Vec2::new(3.0, rect.height() - 20.0),
        );
        ui.painter()
            .rect_filled(marker, CornerRadius::same(2), ACCENT);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, radius, SUBTLE);
    }
    let color = if selected { INK } else { theme::SIDE_TEXT };
    ui.painter().text(
        rect.left_center() + Vec2::new(16.0, 0.0),
        Align2::LEFT_CENTER,
        item_icon,
        egui::FontId::proportional(text::ICON),
        color,
    );
    let font = if selected {
        semibold(text::BODY)
    } else {
        egui::FontId::proportional(text::BODY)
    };
    ui.painter().text(
        rect.left_center() + Vec2::new(46.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A dot and a word for the connection to the server: green when connected, grey otherwise.
pub fn connection_chip(ui: &mut Ui, connected: bool, label: &str, dark: bool) {
    let (bg, fg, dot) = match (connected, dark) {
        (true, false) => (theme::GREEN_SOFT, GREEN, GREEN),
        (false, false) => (SUBTLE, theme::SIDE_TEXT, OFF),
        (true, true) => (
            theme::CONSOLE_RAISED,
            theme::CONSOLE_TEXT,
            theme::CONSOLE_SUCCESS,
        ),
        (false, true) => (theme::CONSOLE_RAISED, theme::CONSOLE_TEXT, OFF),
    };
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, dot);
                ui.label(RichText::new(label).size(text::SMALL).color(fg));
            });
        });
}

/// Time left as the exam countdown shows it: `1:24:37`, or `24:37` under an hour.
pub fn countdown(seconds: i64) -> String {
    let s = seconds.max(0);
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m:02}:{sec:02}")
    }
}

/// A quiet text button under the Lab Client's main button ("This is not me").
pub fn client_link(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).color(ACCENT).size(text::BODY + 1.0)).frame(false),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an sRGB colour.
    fn luminance(c: Color32) -> f64 {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn countdown_reads_like_a_clock() {
        assert_eq!(countdown(5077), "1:24:37");
        assert_eq!(countdown(65), "01:05");
        assert_eq!(countdown(-3), "00:00");
    }

    #[test]
    fn button_text_is_readable() {
        // White text on every filled button, and the tone text on its soft fill.
        for fill in [ACCENT, theme::ACCENT_HOVER, RED, AMBER, AMBER_HOVER, GREEN] {
            assert!(contrast(Color32::WHITE, fill) >= 4.5, "{fill:?}");
        }
        for tone in [Tone::Info, Tone::Success, Tone::Warning, Tone::Error] {
            let (bg, fg) = tone.colors();
            assert!(contrast(fg, bg) >= 4.5, "{tone:?}");
        }
        assert!(contrast(MUTED, CARD) >= 4.5);
        // Grey chips. (Disabled buttons use MUTED on SUBTLE: WCAG exempts disabled controls.)
        assert!(contrast(theme::SIDE_TEXT, SUBTLE) >= 4.5);
    }
}

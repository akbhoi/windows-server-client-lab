//! The design-system test UI: every token and component of Lab Manager, and sample screens
//! built only from them (Practical, Start exam mode, Delete confirmation, Lab Client).
//!
//! `cargo run --example ui_gallery`. It runs nothing on the lab: no PowerShell, no network.
//! `LAB_GALLERY_PAGE=<0..6>` opens a given page first (used for screenshots).

use eframe::egui::{self, Color32, RichText, Vec2};
use lab_manager::kit::{self, DialogKind, DialogResult, PcState, TableRow};
use lab_manager::theme::{self, icon, space, text, Tone};

const PAGES: [(&str, &str); 7] = [
    (icon::INFO, "Tokens"),
    (icon::WIZARD, "Components"),
    (icon::PCS, "Practical page"),
    (icon::LOCK, "Start exam mode"),
    (icon::REMOVE, "Delete confirmation"),
    (icon::USERS, "Lab Client check-in"),
    (icon::REFRESH, "Lab Client resume"),
];

const STUDENTS: [&str; 12] = [
    "Asha",
    "Rohan",
    "Meera",
    "Kabir",
    "Ananya",
    "Devika",
    "Arjun",
    "Priya",
    "Vikram",
    "Neha",
    "Siddharth",
    "Isha",
];

struct Gallery {
    page: usize,
    toasts: Vec<(Tone, String)>,
    selected: Vec<usize>,
    mode: usize,
    typed: String,
    dialog_open: bool,
    section: usize,
    roll: usize,
    name: String,
    search: String,
    menu_for: Option<usize>,
}

impl Gallery {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let page = std::env::var("LAB_GALLERY_PAGE")
            .ok()
            .and_then(|p| p.parse::<usize>().ok())
            .filter(|p| *p < PAGES.len())
            .unwrap_or(0);
        Gallery {
            page,
            toasts: vec![
                (Tone::Success, "Practical started on 37 PCs".to_string()),
                (
                    Tone::Info,
                    "LAB-05 handed in Spreadsheet 3 (ASHA VERMA)".to_string(),
                ),
                (
                    Tone::Error,
                    "LAB-14 did not answer. Check that it is on.".to_string(),
                ),
            ],
            selected: vec![11],
            mode: 0,
            typed: "STA".to_string(),
            dialog_open: true,
            section: 1,
            roll: 23,
            name: "Asha Verma".to_string(),
            search: String::new(),
            menu_for: Some(11),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(space::L);
        theme::app_mark(ui, "UI gallery", "Lab Manager design system");
        ui.add_space(space::M);
        ui.horizontal(|ui| {
            ui.add_space(space::S + 2.0);
            theme::group_label(ui, "Pages");
        });
        ui.add_space(space::XS);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (glyph, label)) in PAGES.iter().enumerate() {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), egui::Sense::click());
            let selected = self.page == i;
            theme::paint_nav_row(ui.painter(), rect, selected, resp.hovered());
            let color = if selected {
                theme::ACCENT
            } else {
                theme::SIDE_TEXT
            };
            ui.painter().text(
                rect.left_center() + Vec2::new(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                *glyph,
                egui::FontId::proportional(18.0),
                color,
            );
            ui.painter().text(
                rect.left_center() + Vec2::new(42.0, 0.0),
                egui::Align2::LEFT_CENTER,
                *label,
                if selected {
                    theme::semibold(text::BODY)
                } else {
                    egui::FontId::proportional(text::BODY)
                },
                color,
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.page = i;
                self.dialog_open = true;
            }
        }
    }

    fn tokens(ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Tokens",
            "Every colour, size and gap in Lab Manager, the Lab Client and the phone site.",
        );
        theme::card(
            ui,
            None,
            "Colours",
            "Text colours reach 4.5:1 on their background.",
            |ui| {
                let swatches: [(&str, Color32); 16] = [
                    ("INK", theme::INK),
                    ("MUTED", theme::MUTED),
                    ("PAPER", theme::PAPER),
                    ("LINE", theme::LINE),
                    ("LINE_STRONG", theme::LINE_STRONG),
                    ("SUBTLE", theme::SUBTLE),
                    ("ACCENT", theme::ACCENT),
                    ("ACCENT_SOFT", theme::ACCENT_SOFT),
                    ("GREEN", theme::GREEN),
                    ("GREEN_SOFT", theme::GREEN_SOFT),
                    ("AMBER", theme::AMBER),
                    ("AMBER_SOFT", theme::AMBER_SOFT),
                    ("RED", theme::RED),
                    ("RED_SOFT", theme::RED_SOFT),
                    ("OFF", kit::OFF),
                    ("CONSOLE", theme::CONSOLE),
                ];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(space::M, space::M);
                    for (name, color) in swatches {
                        // A sized child, so the row wraps (a plain `vertical` never wraps).
                        ui.allocate_ui(Vec2::new(120.0, 100.0), |ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(Vec2::new(120.0, 56.0), egui::Sense::hover());
                            ui.painter().rect(
                                rect,
                                egui::CornerRadius::same(theme::radius::CONTROL),
                                color,
                                egui::Stroke::new(1.0, theme::LINE),
                                egui::StrokeKind::Inside,
                            );
                            ui.label(RichText::new(name).font(theme::semibold(text::SMALL)));
                            ui.label(
                                RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    color.r(),
                                    color.g(),
                                    color.b()
                                ))
                                .monospace()
                                .color(theme::MUTED),
                            );
                        });
                    }
                });
            },
        );
        theme::card(
            ui,
            None,
            "Type scale",
            "Segoe UI on Windows, Inter on the phone.",
            |ui| {
                for (size, label) in [
                    (
                        kit::DISPLAY,
                        "Display 32: Lab Client headings, exam countdown",
                    ),
                    (text::TITLE, "Title 26: page titles"),
                    (text::HEADING, "Heading 19: dialog titles"),
                    (text::SECTION, "Section 16: card titles"),
                    (text::BODY, "Body 14.5: everything else"),
                    (text::SMALL, "Small 12.5: hints, pills, notes"),
                ] {
                    ui.label(
                        RichText::new(label)
                            .font(theme::semibold(size))
                            .color(theme::INK),
                    );
                }
                ui.label(RichText::new("Mono 13: D:\\Software\\Scripts, nios.ac.in").monospace());
            },
        );
        theme::card(ui, None, "Spacing, corners and heights", "", |ui| {
            ui.horizontal(|ui| {
                for gap in [space::XS, space::S, space::M, space::L, kit::XL] {
                    ui.vertical(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(gap, 40.0), egui::Sense::hover());
                        ui.painter().rect_filled(
                            rect,
                            egui::CornerRadius::ZERO,
                            theme::ACCENT_SOFT,
                        );
                        ui.label(RichText::new(format!("{gap}")).size(text::SMALL));
                    });
                    ui.add_space(space::L);
                }
            });
            theme::hint(
                ui,
                "Corners: 12 cards and dialogs, 8 controls, 99 pills. Heights: 34 controls, 48 Lab Client buttons.",
            );
        });
    }

    fn components(&mut self, ui: &mut egui::Ui) {
        theme::page_header(ui, "Components", "The parts every page is built from.");
        theme::card(
            ui,
            None,
            "Buttons",
            "One blue button per card. Red and amber are reserved.",
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    theme::primary_button(ui, true, &format!("{} Start practical", icon::NEXT));
                    theme::button(ui, true, "Send message");
                    theme::danger_button(ui, true, &format!("{} Restart all", icon::POWER));
                    theme::danger_filled_button(ui, true, "Delete files");
                    kit::exam_button(ui, true, &format!("{} Start exam mode", icon::LOCK));
                    theme::primary_button(ui, false, "Disabled");
                });
            },
        );
        theme::two_columns(ui, |ui, col| {
            if col == 0 {
                theme::card(ui, None, "Chips and stat tiles", "", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        kit::status_chip(ui, Some(Tone::Success), "Handed in");
                        kit::status_chip(ui, Some(Tone::Info), "Working");
                        kit::status_chip(ui, Some(Tone::Warning), "1 no file");
                        kit::status_chip(ui, Some(Tone::Error), "1 seat mismatch");
                        kit::status_chip(ui, None, "3 off");
                    });
                    ui.add_space(space::S);
                    ui.horizontal(|ui| {
                        kit::stat_tile(ui, "34", "on", Some(Tone::Success));
                        kit::stat_tile(ui, "6", "off", None);
                        kit::stat_tile(ui, "1", "problem", Some(Tone::Error));
                    });
                });
            } else {
                theme::card(ui, None, "Switches and progress", "", |ui| {
                    if let Some(i) = theme::segmented(
                        ui,
                        true,
                        &["Allowed list only", "Block list", "Fully off"],
                        Some(self.mode),
                    ) {
                        self.mode = i;
                    }
                    ui.add_space(space::S);
                    theme::search_box(ui, &mut self.search);
                    ui.add_space(space::S);
                    ui.label(
                        RichText::new("Collecting files... 34 of 37 collected").color(theme::MUTED),
                    );
                    theme::progress_bar(ui, 34.0 / 37.0);
                });
            }
        });
        theme::card(ui, None, "Stepper", "", |ui| {
            kit::stepper(ui, &["Prepare", "Start", "Monitor", "Collect", "Finish"], 2);
        });
        theme::card(ui, None, "Callouts", "", |ui| {
            theme::callout(
                ui,
                Tone::Info,
                "Settings reach the PCs within 2 minutes. Use Apply now to send them at once.",
            );
            ui.add_space(space::S);
            theme::callout(ui, Tone::Warning, "Without this password the backup cannot be restored. Write it down and keep it somewhere safe.");
            ui.add_space(space::S);
            theme::callout(
                ui,
                Tone::Error,
                "LAB-14 could not be reached (off or no network).",
            );
        });
        theme::card(
            ui,
            None,
            "Data table",
            "Problem rows are tinted in their tone.",
            |ui| {
                kit::data_table(
                    ui,
                    &["PC", "Result", "Time"],
                    &[0.18, 0.64, 0.18],
                    &[
                        TableRow {
                            cells: vec![
                                "LAB-14",
                                "Could not reach the PC (off or no network)",
                                "10:42:08",
                            ],
                            tone: Some(Tone::Error),
                        },
                        TableRow {
                            cells: vec![
                                "LAB-27",
                                "Applied, but the student must sign out for programs to change",
                                "10:42:05",
                            ],
                            tone: Some(Tone::Warning),
                        },
                        TableRow {
                            cells: vec!["LAB-01", "Applied", "10:42:03"],
                            tone: None,
                        },
                        TableRow {
                            cells: vec!["LAB-02", "Applied", "10:42:03"],
                            tone: None,
                        },
                    ],
                );
            },
        );
        theme::two_columns(ui, |ui, col| {
            if col == 0 {
                theme::card(
                    ui,
                    None,
                    "PC tiles",
                    "On, off, problem, handed in, chosen, unavailable.",
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            kit::pc_tile(ui, "LAB-01", PcState::On, "Asha", false);
                            kit::pc_tile(ui, "LAB-08", PcState::Off, "", false);
                            kit::pc_tile(ui, "LAB-14", PcState::Problem, "No answer", false);
                            kit::pc_tile(ui, "LAB-05", PcState::HandedIn, "Handed in", false);
                            kit::pc_tile(ui, "LAB-19", PcState::On, "Selected", true);
                            kit::pc_tile(ui, "LAB-20", PcState::Unavailable, "In practical", false);
                        });
                    },
                );
            } else {
                theme::card(ui, None, "Menu and toast", "", |ui| {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(Vec2::new(230.0, 300.0), |ui| {
                            kit::menu_frame(ui, |ui| {
                                ui.set_width(220.0);
                                kit::menu_item(ui, icon::USERS, "Send a message", false);
                                kit::menu_item(ui, icon::REFRESH, "Apply settings now", false);
                                kit::menu_separator(ui);
                                kit::menu_item(ui, icon::POWER, "Restart", true);
                            });
                        });
                        ui.vertical(|ui| {
                            theme::toast(ui, Tone::Success, "Backup saved: 3.2 MB");
                        });
                    });
                });
            }
        });
    }

    fn practical(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            "Practical",
            "Send a file to every PC, watch who is working, and collect the work at the end.",
        );
        theme::panel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                kit::status_chip(ui, Some(Tone::Success), "Running now");
                ui.label(
                    RichText::new("Spreadsheet 3, Class 9 A").font(theme::semibold(text::SECTION)),
                );
                ui.label(RichText::new("Started 10:30, ends 11:20").color(theme::MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::danger_button(ui, true, "End practical now");
                    theme::button(ui, true, &format!("{} Add a PC", icon::ADD));
                    theme::primary_button(ui, true, "Send message to all");
                });
            });
        });
        ui.horizontal(|ui| {
            kit::stat_tile(ui, "12", "handed in", Some(Tone::Info));
            kit::stat_tile(ui, "25", "working", Some(Tone::Success));
            kit::stat_tile(ui, "3", "off", None);
            kit::stat_tile(ui, "1", "problem", Some(Tone::Error));
        });
        ui.add_space(space::M);
        let mut clicked = None;
        let mut right_clicked = None;
        let mut menu_anchor = None;
        theme::card(
            ui,
            None,
            "Seating plan",
            "Click a PC to choose it, right-click for actions.",
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(space::S);
                    for i in 0..40 {
                        let name = format!("LAB-{:02}", i + 1);
                        let (state, under) = match i {
                            7 | 22 | 38 => (PcState::Off, String::new()),
                            13 => (PcState::Problem, "No answer".to_string()),
                            4 | 9 | 16 | 18 | 25 | 27 | 30 | 33 | 34 | 36 | 2 | 20 => {
                                (PcState::HandedIn, STUDENTS[i % STUDENTS.len()].to_string())
                            }
                            _ => (PcState::On, STUDENTS[i % STUDENTS.len()].to_string()),
                        };
                        let resp =
                            kit::pc_tile(ui, &name, state, &under, self.selected.contains(&i));
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                        if resp.secondary_clicked() {
                            right_clicked = Some(i);
                        }
                        if self.menu_for == Some(i) {
                            menu_anchor = Some(resp.rect.right_top());
                        }
                    }
                });
            },
        );
        if let Some(i) = clicked {
            if let Some(pos) = self.selected.iter().position(|s| *s == i) {
                self.selected.remove(pos);
            } else {
                self.selected.push(i);
            }
            self.menu_for = None;
        }
        if right_clicked.is_some() {
            self.menu_for = right_clicked;
        }
        if let (Some(i), Some(anchor)) = (self.menu_for, menu_anchor) {
            let mut close = false;
            let menu = egui::Area::new(egui::Id::unique("pc-menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(anchor + Vec2::new(6.0, 0.0))
                .show(ui.ctx(), |ui| {
                    kit::menu_frame(ui, |ui| {
                        ui.set_width(220.0);
                        ui.label(
                            RichText::new(format!("LAB-{:02}", i + 1))
                                .font(theme::semibold(text::SMALL))
                                .color(theme::MUTED),
                        );
                        for (glyph, label, danger) in [
                            (icon::USERS, "Send a message", false),
                            (icon::PCS, "Open Veyon view", false),
                            (icon::REFRESH, "Apply settings now", false),
                            (icon::SIGN_OUT, "Sign student out", false),
                            (icon::POWER, "Restart", true),
                            (icon::POWER, "Shut down", true),
                        ] {
                            if kit::menu_item(ui, glyph, label, danger) {
                                close = true;
                            }
                        }
                        kit::menu_separator(ui);
                        close |= kit::menu_item(ui, icon::ADD, "Add to practical", false);
                        close |= kit::menu_item(ui, icon::LOG, "Show log", false);
                    });
                });
            // A click outside the menu closes it too (but not the right click that opened it).
            if close || (menu.response.clicked_elsewhere() && right_clicked.is_none()) {
                self.menu_for = None;
            }
        }
        kit::toast_stack(ui.ctx(), space::M, &mut self.toasts);
    }

    fn exam_page(ui: &mut egui::Ui) {
        theme::page_header(ui, "Exam", "Annual Practical Examination, once a session.");
        theme::panel(ui, |ui| {
            kit::stepper(ui, &["Prepare", "Start", "Monitor", "Collect", "Finish"], 0);
        });
        theme::card(ui, None, "Exam details", "", |ui| {
            ui.label("Annual Practical Examination 2026-27, Class 10 A, ends 12:00 PM");
            ui.label(RichText::new("Seat plan: 38 students loaded").color(theme::MUTED));
        });
    }

    fn start_exam_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialog_open {
            return;
        }
        let mut dialog = kit::Dialog::new(
            "start-exam",
            "Start exam mode?",
            DialogKind::Exam,
            "Start exam mode and restart PCs",
        );
        dialog.require_word = Some(("START", &mut self.typed));
        let result = dialog.show(ctx, |ui| {
            for (glyph, line) in [
                (icon::WEBSITES, "Websites: all blocked"),
                (
                    icon::PROGRAMS,
                    "Programs: only LibreOffice Calc, Excel, Lab Client",
                ),
                (icon::FOLDER, "Student Work share: closed"),
                (icon::LOCK, "USB: blocked"),
                (icon::POWER, "All 38 PCs that are on will restart now"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).size(17.0).color(theme::MUTED));
                    ui.label(line);
                });
            }
            ui.add_space(space::S);
            theme::callout(ui, Tone::Info, "Seat plan: Class 10 A, 38 students loaded");
        });
        if result.is_some() {
            self.dialog_open = false;
        }
    }

    fn delete_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialog_open {
            return;
        }
        let mut word = std::mem::take(&mut self.typed);
        if word == "STA" {
            word = "DEL".to_string();
        }
        let mut dialog = kit::Dialog::new(
            "delete-files",
            "Delete all student files?",
            DialogKind::Danger,
            "Delete files",
        );
        dialog.require_word = Some(("DELETE", &mut word));
        let result = dialog.show(ctx, |ui| {
            ui.label(
                "This deletes every file in C:\\StudentFiles on all 40 PCs. Students lose their \
                 saved work. This cannot be undone.",
            );
        });
        self.typed = word;
        if result == Some(DialogResult::Cancel) || result == Some(DialogResult::Confirm) {
            self.dialog_open = false;
        }
    }

    fn client_check_in(&mut self, ui: &mut egui::Ui) {
        kit::client_card(ui, "Lab Client · LAB-23", |ui| {
            ui.label(
                RichText::new("Spreadsheet 3")
                    .font(theme::semibold(kit::DISPLAY))
                    .color(theme::INK),
            );
            ui.label(
                RichText::new("Tell us who you are to start the practical.").color(theme::MUTED),
            );
            ui.add_space(space::L);
            ui.label(RichText::new("Class and section").font(theme::semibold(text::SMALL)));
            if let Some(i) = theme::segmented(
                ui,
                true,
                &["9 A", "9 B", "10 A", "10 B"],
                Some(self.section),
            ) {
                self.section = i;
            }
            ui.add_space(space::M);
            ui.label(RichText::new("Roll number").font(theme::semibold(text::SMALL)));
            egui::ComboBox::from_id_salt("roll")
                .width(160.0)
                .selected_text(self.roll.to_string())
                .show_ui(ui, |ui| {
                    for r in 1..=40 {
                        ui.selectable_value(&mut self.roll, r, r.to_string());
                    }
                });
            ui.add_space(space::M);
            ui.label(RichText::new("Your full name").font(theme::semibold(text::SMALL)));
            ui.add(theme::field(&mut self.name, ui.available_width()));
            theme::hint(
                ui,
                &format!("Saved as: {}", self.name.trim().to_uppercase()),
            );
            ui.add_space(space::L);
            kit::client_button(ui, !self.name.trim().is_empty(), "Start my practical");
        });
    }

    fn client_resume(ui: &mut egui::Ui) {
        kit::client_card(ui, "Lab Client · LAB-23", |ui| {
            ui.label(
                RichText::new("Your practical is still running")
                    .font(theme::semibold(kit::DISPLAY - 4.0))
                    .color(theme::INK),
            );
            ui.add_space(space::S);
            ui.label(RichText::new("Spreadsheet 3").font(theme::semibold(text::SECTION)));
            ui.label("Class 9 A, Roll 23, ASHA VERMA");
            ui.label(RichText::new("Last saved 10:42 AM").color(theme::MUTED));
            ui.add_space(space::L);
            kit::client_button(ui, true, "Resume my practical");
            ui.add_space(space::S);
            ui.vertical_centered(|ui| {
                kit::client_link(ui, "This is not me");
            });
        });
    }
}

impl eframe::App for Gallery {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // The Lab Client pages are full screen: no sidebar, as on a student PC.
        if self.page >= 5 {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ui, |ui| {
                    if self.page == 5 {
                        self.client_check_in(ui);
                    } else {
                        Self::client_resume(ui);
                    }
                    let back = egui::Area::new(egui::Id::unique("back"))
                        .anchor(egui::Align2::LEFT_TOP, Vec2::splat(space::M))
                        .show(&ctx, |ui| {
                            theme::button(ui, true, &format!("{} Back to the gallery", icon::BACK))
                        });
                    if back.inner {
                        self.page = 0;
                    }
                });
            return;
        }
        let side = egui::Frame::new()
            .fill(theme::SIDE)
            .inner_margin(egui::Margin::symmetric(16, 0));
        let side_rect = egui::Panel::left("gallery-nav")
            .exact_size(232.0)
            .resizable(false)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui))
            .response
            .rect;
        ui.painter().vline(
            side_rect.right() - 0.5,
            side_rect.y_range(),
            egui::Stroke::new(1.0, theme::LINE),
        );
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PAPER))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("gallery", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 40,
                                right: 40,
                                top: 32,
                                bottom: 24,
                            })
                            .show(ui, |ui| {
                                ui.set_max_width(ui.available_width().min(1180.0));
                                match self.page {
                                    0 => Self::tokens(ui),
                                    1 => self.components(ui),
                                    2 => self.practical(ui),
                                    3 | 4 => Self::exam_page(ui),
                                    _ => {}
                                }
                            });
                    });
            });
        match self.page {
            3 => self.start_exam_dialog(&ctx),
            4 => self.delete_dialog(&ctx),
            _ => {}
        }
        if (self.page == 3 || self.page == 4) && !self.dialog_open {
            egui::Area::new(egui::Id::unique("reopen"))
                .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-space::L, space::L))
                .show(&ctx, |ui| {
                    if theme::primary_button(ui, true, "Show the dialog again") {
                        self.dialog_open = true;
                    }
                });
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lab Manager UI gallery")
            .with_inner_size([1360.0, 900.0])
            .with_min_inner_size([960.0, 640.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Lab Manager UI gallery",
        options,
        Box::new(|cc| Ok(Box::new(Gallery::new(cc)))),
    )
}

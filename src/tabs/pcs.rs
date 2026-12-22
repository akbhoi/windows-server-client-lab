//! The Lab PCs tab: classroom seating plan, status filter & search, actions and startup logs.

use super::{contains_ignore_case, names_arg};
use crate::config;
use crate::kit;
use crate::runner::TaskKind;
use crate::theme;
use crate::{LabApp, PcStatus, PendingTask};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, Ui, Vec2};
use std::path::Path;

/// Filter for the classroom seating plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PcFilter {
    #[default]
    All,
    Online,
    Offline,
    Problems,
}

/// UI state of the Lab PCs tab (filter and quick search).
#[derive(Default)]
pub struct PcsPage {
    pub filter: PcFilter,
    pub search: String,
}

/// "Restart 5 PCs": the confirm button of an action on PCs.
fn pcs_label(verb: &str, count: usize) -> String {
    match count {
        1 => format!("{verb} 1 PC"),
        n => format!("{verb} {n} PCs"),
    }
}

struct PcActionSpec {
    script_action: &'static str,
    verb: &'static str,
    icon: &'static str,
    question: &'static str,
    warning: &'static str,
}

/// Session and power actions on selected PCs, ordered from gentlest (Lock) to most disruptive.
const PC_ACTIONS: [PcActionSpec; 4] = [
    PcActionSpec {
        script_action: "Lock",
        verb: "Lock",
        icon: theme::icon::LOCK,
        question: "Lock the selected PCs?",
        warning: "The PCs show the sign-in screen; programs keep running. To open a PC again, \
                  type the student password on it, or restart it.",
    },
    PcActionSpec {
        script_action: "SignOut",
        verb: "Sign out",
        icon: theme::icon::SIGN_OUT,
        question: "Sign the students out?",
        warning: "Open programs are closed and anything not saved is lost. The student is signed \
                  in again automatically with a fresh session.",
    },
    PcActionSpec {
        script_action: "Restart",
        verb: "Restart",
        icon: theme::icon::REFRESH,
        question: "Restart the selected PCs now?",
        warning: "The PCs restart at once, without a warning to the students. Open programs are \
                  closed and anything not saved is lost.",
    },
    PcActionSpec {
        script_action: "PowerOff",
        verb: "Power off",
        icon: theme::icon::POWER,
        question: "Power off the selected PCs now?",
        warning: "The PCs shut down at once, without a warning to the students. Open programs are \
                  closed and anything not saved is lost. Power on switches them on again and \
                  restarts them once for a fresh student account. Keep them plugged in: after a \
                  power cut, switch them on by hand.",
    },
];

/// True when a startup log line reports a failure: an ERROR or FATAL line, or the closing
/// "--- Finished with 2 error(s) ---" line with more than zero errors.
fn log_has_error(line: &str) -> bool {
    if line.contains("ERROR") || line.contains("FATAL") {
        return true;
    }
    line.split_once("Finished with ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|count| count.parse::<u32>().ok())
        .is_some_and(|count| count > 0)
}

/// True when the PC's last start reported an error.
pub(crate) fn pc_has_error(pc: &PcStatus) -> bool {
    log_has_error(&pc.last_log) || pc.problems.iter().any(|l| log_has_error(l))
}

fn pc_matches_filter(
    name: &str,
    status: Option<&PcStatus>,
    filter: PcFilter,
    search_lower: &str,
) -> bool {
    if !search_lower.is_empty() {
        let name_hit = contains_ignore_case(name, search_lower);
        let status_hit = status.is_some_and(|pc| {
            contains_ignore_case(&pc.ip, search_lower)
                || contains_ignore_case(&pc.last_log, search_lower)
        });
        if !name_hit && !status_hit {
            return false;
        }
    }
    match filter {
        PcFilter::All => true,
        PcFilter::Online => status.is_some_and(|pc| pc.online),
        PcFilter::Offline => status.is_some_and(|pc| !pc.online),
        PcFilter::Problems => status.is_some_and(pc_has_error),
    }
}

pub fn pcs(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let names = app.cfg.pc_names();
    // A smaller PC count in Settings must not leave PCs selected that no longer exist.
    app.pc_selected.retain(|n| names.contains(n));

    theme::page_header(
        ui,
        "Lab PCs",
        "The seating plan of the lab. Click PCs to select them; click one PC to see its details.",
    );
    auto_refresh_pcs(app, ui);
    pcs_summary(app, ui, &names, &shown_names(app, &names));
    ui.add_space(theme::space::S);
    let shown = pcs_filter_bar(app, ui, &names);
    ui.add_space(theme::space::M);
    pcs_toolbar(app, ui, busy, &names, &shown);

    if shown.is_empty() {
        theme::empty_state(
            ui,
            theme::icon::SEARCH,
            "No PCs match this filter. Choose All or clear the search box to see every seat.",
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            for name in &shown {
                let status = app.pcs.iter().find(|p| &p.name == name);
                let selected = app.pc_selected.contains(name);
                let tile = pc_tile(ui, name, status, selected);
                if tile.clicked() {
                    if selected {
                        app.pc_selected.remove(name);
                    } else {
                        app.pc_selected.insert(name.clone());
                    }
                }
                tile.context_menu(|ui| pc_menu(app, ui, busy, name, names.len()));
            }
        });
    }
    ui.add_space(theme::space::M);
    pcs_problems(app, ui);
}

/// Reads which PCs are on, their addresses and their last startup problems. Only reads.
fn status_task(app: &LabApp) -> PendingTask {
    let mut task = app.script_task("PC status", "Get-LabStatus.ps1", "");
    task.kind = TaskKind::Status;
    task
}

/// While the PCs page is open, the status is read again every minute in the background.
fn auto_refresh_pcs(app: &mut LabApp, ui: &Ui) {
    // Not before the settings exist, and not while the user is in the setup wizard.
    if app.saved_cfg.is_none() || app.pcs_auto_paused || app.runner.query_busy() {
        return;
    }
    let due = app
        .pcs_refreshed
        .is_none_or(|when| when.elapsed() >= crate::PCS_REFRESH);
    if due {
        let task = status_task(app);
        app.start_quiet(task);
    } else if let Some(when) = app.pcs_refreshed {
        ui.ctx()
            .request_repaint_after(crate::PCS_REFRESH.saturating_sub(when.elapsed()));
    }
}

/// Empties the student files folder on the selected PCs (typing DELETE confirms).
fn delete_files(app: &mut LabApp, selected: &[String], all: bool) {
    // All PCs: no names, which the script reads as every lab PC (also ones added later).
    let names: &[String] = if all { &[] } else { selected };
    let args = format!("{} -Confirm:$false", names_arg(names));
    let task = app.script_task("Delete student files", "Clear-LabStudentFiles.ps1", &args);
    let who = if all {
        "ALL lab PCs".to_string()
    } else {
        selected.join(", ")
    };
    let action = if all {
        format!("Delete files on all {} PCs", selected.len())
    } else {
        format!("Delete files on {} PC(s)", selected.len())
    };
    app.ask(
        "Permanently delete student files?",
        &action,
        &format!(
            "Everything in {} on {who} is deleted and cannot be recovered. Ask students to copy \
             what they need to Student Work first.",
            app.cfg.student_files
        ),
        Some("DELETE"),
        task,
    );
}

/// Filter switch (`All`, `On`, `Off`, `Problems`) and quick PC search; returns the visible names.
fn pcs_filter_bar(app: &mut LabApp, ui: &mut Ui, names: &[String]) -> Vec<String> {
    ui.horizontal_wrapped(|ui| {
        theme::choice(
            ui,
            &mut app.pcs_page.filter,
            &[
                (PcFilter::All, "All"),
                (PcFilter::Online, "On"),
                (PcFilter::Offline, "Off"),
                (PcFilter::Problems, "Problems"),
            ],
        );
        ui.add(
            theme::field(&mut app.pcs_page.search, 210.0)
                .hint_text(format!("{}  Find a PC or IP", theme::icon::SEARCH)),
        );
        let filtered =
            app.pcs_page.filter != PcFilter::All || !app.pcs_page.search.trim().is_empty();
        if filtered && theme::button(ui, true, "Show all") {
            app.pcs_page.filter = PcFilter::All;
            app.pcs_page.search.clear();
        }
    });
    shown_names(app, names)
}

/// The PCs the filter and the search let through, in seating order.
fn shown_names(app: &LabApp, names: &[String]) -> Vec<String> {
    let search_lower = app.pcs_page.search.trim().to_lowercase();
    names
        .iter()
        .filter(|name| {
            let status = app.pcs.iter().find(|p| &p.name == *name);
            pc_matches_filter(name, status, app.pcs_page.filter, &search_lower)
        })
        .cloned()
        .collect()
}

/// The PCs an action started now would reach: the selected ones the filter and search show.
pub fn pcs_action_targets(app: &LabApp) -> Vec<String> {
    shown_selected(app, &shown_names(app, &app.cfg.pc_names()))
}

/// The selected PCs that are on screen. Actions and details use only these, so a PC hidden
/// by the filter or the search is never restarted or emptied by mistake; it stays selected
/// and counts again once it is shown.
fn shown_selected(app: &LabApp, shown: &[String]) -> Vec<String> {
    app.pc_selected
        .iter()
        .filter(|n| shown.contains(n))
        .cloned()
        .collect()
}

/// The toolbar: actions on the left, the selected PC's details on the right. The details column
/// is always there with the same rows, so selecting a PC never moves the tiles below.
fn pcs_toolbar(app: &mut LabApp, ui: &mut Ui, busy: bool, names: &[String], shown: &[String]) {
    theme::panel(ui, |ui| {
        let gap = theme::space::L;
        let details = (ui.available_width() * 0.38).clamp(260.0, 420.0);
        let actions = (ui.available_width() - details - gap).max(200.0);
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            let left = ui.allocate_ui_with_layout(Vec2::new(actions, 0.0), layout, |ui| {
                ui.set_width(actions);
                pcs_toolbar_actions(app, ui, busy, names, shown);
            });
            ui.add_space(gap);
            let right = ui.allocate_ui_with_layout(Vec2::new(details, 0.0), layout, |ui| {
                ui.set_width(details);
                pc_details(app, ui, shown);
            });
            // A divider as tall as the taller column. Not ui.separator(): in a horizontal
            // layout it takes all the height left and the card grows to the window's bottom.
            let x = left.response.rect.right() + gap / 2.0;
            let top = left.response.rect.top();
            let bottom = left
                .response
                .rect
                .bottom()
                .max(right.response.rect.bottom());
            ui.painter()
                .vline(x, top..=bottom, Stroke::new(1.0, theme::LINE));
        });
    });
}

fn pcs_toolbar_actions(
    app: &mut LabApp,
    ui: &mut Ui,
    busy: bool,
    names: &[String],
    shown: &[String],
) {
    let selected = shown_selected(app, shown);
    ui.horizontal_wrapped(|ui| {
        if theme::primary_button(
            ui,
            !app.runner.query_busy(),
            &format!("{}  Refresh status", theme::icon::REFRESH),
        ) {
            app.start(status_task(app));
        }
        let label = if shown.len() < names.len() {
            format!("Select all shown ({})", shown.len())
        } else {
            "Select all".to_string()
        };
        if theme::button(ui, !shown.is_empty(), &label) {
            app.pc_selected.extend(shown.iter().cloned());
        }
        if theme::button(ui, !app.pc_selected.is_empty(), "Select none") {
            app.pc_selected.clear();
        }
        if theme::button(
            ui,
            !busy && !selected.is_empty(),
            &format!("{}  Power on", theme::icon::POWER),
        ) {
            let task = app.script_task("Power on PCs", "Start-LabPCs.ps1", &names_arg(&selected));
            app.start(task);
        }
        if theme::button(
            ui,
            !busy && !selected.is_empty(),
            &format!("{}  List local accounts", theme::icon::USERS),
        ) {
            let args = format!("-Mode List {}", names_arg(&selected));
            let task = app.script_task(
                "Local accounts",
                "Invoke-LabLocalAccounts.ps1",
                args.trim_end(),
            );
            app.start(task);
        }
        let apply = if selected.is_empty() {
            "Apply rules now on all PCs".to_string()
        } else {
            pcs_label("Apply rules now on", selected.len())
        };
        if theme::button_with_tip(
            ui,
            !busy,
            &format!("{}  {apply}", theme::icon::PROGRAMS),
            "PCs that are on pick up the lab's policies (websites, allowed programs, pen drive \
             block, wallpaper) now instead of within two hours. Nobody is signed out.",
        ) {
            let task = app.policy_refresh_task(Some(&selected));
            app.start(task);
        }
    });
    ui.add_space(theme::space::XS);
    pc_danger_actions(app, ui, busy, names, &selected);
    ui.add_space(theme::space::XS);
    theme::hint(
        ui,
        "Power on works for PCs that were switched on at least once since Refresh status \
         recorded their network card, with Wake-on-LAN on in their BIOS and a network cable.",
    );
}

/// Asks to make `targets` start in Lab Client (`on`) or with the Windows desktop again.
fn ask_client_start(app: &mut LabApp, on: bool, targets: &[String]) {
    let mode = if on { "On" } else { "Off" };
    let args = format!("-Mode {mode} {}", names_arg(targets));
    let mut task = app.script_task("Start in Lab Client", "Set-LabClientStart.ps1", &args);
    task.after = Some(crate::After::ClientStart);
    let (question, action, text) = if on {
        (
            "Start these PCs in Lab Client?",
            "Use Lab Client on",
            "From their next restart students see Lab Client's home screen instead of the Windows \
             desktop: buttons for the allowed programs, their files and Shut down. There is no \
             taskbar or Start menu. Administrators keep the normal desktop. Try it on one PC \
             first. To go back, choose Start with the desktop and restart the PC.",
        )
    } else {
        (
            "Start these PCs with the Windows desktop?",
            "Use the desktop on",
            "From their next restart students see the normal Windows desktop again, and Lab \
             Client runs next to the clock.",
        )
    };
    app.ask(
        question,
        &pcs_label(action, targets.len()),
        text,
        None,
        task,
    );
}

/// Asks to run one of `PC_ACTIONS` on `targets` (confirmed in the dialog first).
fn ask_pc_action(app: &mut LabApp, spec: &PcActionSpec, targets: &[String]) {
    let args = format!("-Action {} {}", spec.script_action, names_arg(targets));
    let title = format!("{} PCs", spec.verb);
    let task = app.script_task(&title, "Invoke-LabPcAction.ps1", args.trim_end());
    app.ask(
        spec.question,
        &pcs_label(spec.verb, targets.len()),
        spec.warning,
        None,
        task,
    );
}

/// The right-click menu of one PC tile: the same actions as the toolbar, for that PC only.
/// Every action that changes the PC still goes through the confirmation dialog.
fn pc_menu(app: &mut LabApp, ui: &mut Ui, busy: bool, name: &str, pc_count: usize) {
    let target = [name.to_string()];
    ui.set_min_width(220.0);
    ui.set_max_width(240.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.label(
        RichText::new(name)
            .font(theme::semibold(theme::text::SMALL))
            .color(theme::MUTED),
    );
    let mut chosen = false;
    if busy {
        theme::hint(ui, "Wait until the running task has finished.");
    } else {
        if kit::menu_item(ui, theme::icon::POWER, "Power on", false) {
            let task = app.script_task("Power on PCs", "Start-LabPCs.ps1", &names_arg(&target));
            app.start(task);
            chosen = true;
        }
        if kit::menu_item(ui, theme::icon::PROGRAMS, "Apply rules now", false) {
            let task = app.policy_refresh_task(Some(&target));
            app.start(task);
            chosen = true;
        }
        kit::menu_separator(ui);
        for spec in &PC_ACTIONS {
            if kit::menu_item(ui, spec.icon, spec.verb, true) {
                ask_pc_action(app, spec, &target);
                chosen = true;
            }
        }
        kit::menu_separator(ui);
        let back = app.pcs.iter().any(|p| p.name == name && p.client_start);
        let label = if back {
            "Start with the desktop"
        } else {
            "Start in Lab Client"
        };
        if kit::menu_item(ui, theme::icon::PRACTICAL, label, false) {
            ask_client_start(app, !back, &target);
            chosen = true;
        }
        if kit::menu_item(ui, theme::icon::REMOVE, "Delete student files", true) {
            delete_files(app, &target, pc_count == 1);
            chosen = true;
        }
    }
    if chosen {
        ui.close();
    }
}

/// Session and destructive actions on the selected PCs, after "With N selected:".
fn pc_danger_actions(
    app: &mut LabApp,
    ui: &mut Ui,
    busy: bool,
    names: &[String],
    selected: &[String],
) {
    ui.horizontal_wrapped(|ui| {
        let lead = match selected.len() {
            0 => "Select PCs for these:".to_string(),
            n => format!("With {n} selected:"),
        };
        ui.label(
            RichText::new(lead)
                .font(theme::semibold(theme::text::SMALL))
                .color(theme::MUTED),
        );
        let ready = !busy && !selected.is_empty();
        for spec in &PC_ACTIONS {
            let label = format!("{}  {}", spec.icon, spec.verb);
            if theme::danger_button(ui, ready, &label) {
                ask_pc_action(app, spec, selected);
            }
        }
        // With every selected PC in Lab Client already, the button is the way back.
        let in_client = |name: &String| app.pcs.iter().any(|p| &p.name == name && p.client_start);
        let back = !selected.is_empty() && selected.iter().all(in_client);
        let label = if back {
            format!("{}  Start with the desktop", theme::icon::PCS)
        } else {
            format!("{}  Start in Lab Client", theme::icon::PRACTICAL)
        };
        if theme::button_with_tip(
            ui,
            ready,
            &label,
            "Students see Lab Client's home screen instead of the Windows desktop, from the \
             PC's next restart. Select one or more PCs first.",
        ) {
            ask_client_start(app, !back, selected);
        }
        let all = selected.len() == names.len();
        if theme::danger_button(
            ui,
            ready,
            &format!("{}  Delete student files", theme::icon::REMOVE),
        ) {
            delete_files(app, selected, all);
        }
        if theme::danger_button(
            ui,
            ready,
            &format!("{}  Remove local accounts", theme::icon::USERS),
        ) {
            let args = format!("-Mode Remove {}", names_arg(selected));
            let task = app.script_task(
                "Remove local accounts",
                "Invoke-LabLocalAccounts.ps1",
                args.trim_end(),
            );
            app.ask(
                "Remove the extra local accounts?",
                &pcs_label("Remove accounts on", selected.len()),
                "Every local account except the built-in Administrator, Guest and the Windows \
                 system accounts is deleted, for example one made when Windows was installed. \
                 Their folders in C:\\Users stay. A PC without a LAPS Administrator password yet \
                 is skipped. Press List local accounts first to see what goes.",
                Some("DELETE"),
                task,
            );
        }
    });
}

fn pcs_summary(app: &LabApp, ui: &mut Ui, names: &[String], shown: &[String]) {
    if app.pcs.is_empty() {
        let text = if app.runner.query_kind_is(TaskKind::Status) {
            "Reading which PCs are switched on…"
        } else {
            "Press Refresh status to see which PCs are switched on."
        };
        theme::empty_state(ui, theme::icon::PCS, text);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let known: Vec<&PcStatus> = names
            .iter()
            .filter_map(|n| app.pcs.iter().find(|p| &p.name == n))
            .collect();
        let on = known.iter().filter(|p| p.online).count();
        let errors = known.iter().filter(|p| pc_has_error(p)).count();
        kit::stat_tile(ui, &on.to_string(), "on", Some(theme::Tone::Success));
        kit::stat_tile(ui, &(known.len() - on).to_string(), "off", None);
        kit::stat_tile(
            ui,
            &errors.to_string(),
            "startup error",
            (errors > 0).then_some(theme::Tone::Error),
        );
        if !app.pc_selected.is_empty() {
            let visible = shown_selected(app, shown).len();
            let hidden = app.pc_selected.len() - visible;
            let text = if hidden == 0 {
                format!("{visible} selected")
            } else {
                format!("{visible} selected, {hidden} hidden and left out")
            };
            theme::pill(ui, &text, theme::ACCENT, theme::ACCENT_SOFT);
        }
        if let Some(when) = app.pcs_refreshed {
            // Minutes only: the window redraws once a minute for it, not every second.
            let secs = when.elapsed().as_secs();
            let checked = if secs < 60 {
                "Checked less than a minute ago".to_string()
            } else {
                format!("Checked {} min ago", secs / 60)
            };
            theme::hint(ui, &checked);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(60 - secs % 60));
        }
    });
}

/// Height of the PC details title row: the height of a status pill.
const DETAILS_HEADER_HEIGHT: f32 = 38.0;

/// Everything known about the one selected PC, with its startup log one click away. The rows
/// are the same whether or not one PC is selected, and each is one line (the full text shows on
/// hover), so this column always has the same height.
fn pc_details(app: &mut LabApp, ui: &mut Ui, shown: &[String]) {
    let selected = shown_selected(app, shown);
    let name = match selected.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    };
    let status = name
        .as_ref()
        .and_then(|n| app.pcs.iter().find(|p| &p.name == n).cloned());
    let title = name.clone().unwrap_or_else(|| "PC details".to_string());
    ui.horizontal(|ui| {
        // As tall as the status pill, so the pill appearing does not push the tiles down.
        ui.set_min_height(DETAILS_HEADER_HEIGHT);
        ui.label(
            RichText::new(title)
                .font(theme::semibold(theme::text::SECTION))
                .color(theme::INK),
        );
        if let Some(pc) = &status {
            if pc_has_error(pc) {
                theme::pill(ui, "Error", theme::RED, theme::RED_SOFT);
            } else if pc.online {
                theme::pill(ui, "On", theme::GREEN, theme::GREEN_SOFT);
            } else {
                theme::pill(ui, "Off", theme::MUTED, theme::LINE);
            }
        }
    });
    for (label, value, color) in pc_detail_rows(name.as_deref(), selected.len(), status.as_ref()) {
        ui.horizontal(|ui| {
            let size = Vec2::new(90.0, ui.spacing().interact_size.y);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_size(size);
                ui.label(
                    RichText::new(label)
                        .color(theme::MUTED)
                        .size(theme::text::SMALL),
                );
            });
            ui.add(egui::Label::new(RichText::new(value).color(color)).truncate());
        });
    }
    ui.add_space(theme::space::XS);
    let one = name.is_some();
    let mut open_log = false;
    let mut show_password = false;
    ui.horizontal_wrapped(|ui| {
        open_log = theme::button(
            ui,
            one,
            &format!("{}  Open the startup log", theme::icon::LOG),
        );
        show_password = theme::button(
            ui,
            one && !app.runner.is_busy(),
            &format!("{}  Show the Administrator password", theme::icon::KEY),
        );
    });
    let Some(name) = name else { return };
    if show_password {
        let args = names_arg(std::slice::from_ref(&name));
        let task = app.script_task("Administrator password", "Get-LabAdminPassword.ps1", &args);
        app.start(task);
    }
    if open_log {
        let path = Path::new(&app.cfg.log_root).join(format!("{name}.log"));
        let text = match config::read_text(&path) {
            Ok(t) => {
                let lines: Vec<&str> = t.lines().collect();
                lines[lines.len().saturating_sub(400)..].join("\n")
            }
            Err(e) => e,
        };
        app.log_view = Some((format!("Startup log of {name}"), text));
    }
}

fn pc_detail_rows(
    name: Option<&str>,
    selected_count: usize,
    status: Option<&PcStatus>,
) -> [(&'static str, String, egui::Color32); 6] {
    let Some(pc) = status else {
        let empty = match (name, selected_count) {
            (Some(_), _) => "Not checked yet: press Refresh status.".to_string(),
            (None, 0) => "Click one PC to see its details here.".to_string(),
            (None, n) => format!("{n} selected. Pick one to see its details."),
        };
        let dash = "-".to_string();
        return [
            ("Status", empty, theme::MUTED),
            ("Address", dash.clone(), theme::MUTED),
            ("Starts in", dash.clone(), theme::MUTED),
            ("Last startup", dash.clone(), theme::MUTED),
            ("Updates", dash.clone(), theme::MUTED),
            ("Problems", dash, theme::MUTED),
        ];
    };
    let or_dash = |t: &str| {
        if t.is_empty() {
            "-".to_string()
        } else {
            t.to_string()
        }
    };
    let problems = match pc.problems.len() {
        0 => ("None".to_string(), theme::MUTED),
        1 => (pc.problems[0].clone(), theme::RED),
        n => (
            format!("{} (and {} more)", pc.problems[0], n - 1),
            theme::RED,
        ),
    };
    [
        (
            "Status",
            if pc.online {
                "On"
            } else {
                "Off or not reachable"
            }
            .to_string(),
            theme::INK,
        ),
        ("Address", or_dash(&pc.ip), theme::INK),
        (
            "Starts in",
            if pc.client_start {
                "Lab Client"
            } else {
                "Windows desktop"
            }
            .to_string(),
            theme::INK,
        ),
        ("Last startup", or_dash(&pc.last_log), theme::INK),
        ("Updates", or_dash(&pc.update_log), theme::INK),
        ("Problems", problems.0, problems.1),
    ]
}

/// One seat of the seating plan: name, on/off/error badge, selection check and fixed address.
fn pc_tile(ui: &mut Ui, name: &str, status: Option<&PcStatus>, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(128.0, 88.0), Sense::click());
    let error = status.is_some_and(pc_has_error);
    let online = status.is_some_and(|pc| pc.online);
    let (state, dot) = match status {
        Some(_) if error => ("Startup error", theme::RED),
        Some(_) if online => ("On", theme::GREEN),
        Some(_) => ("Off", kit::OFF),
        None => ("Not checked", theme::LINE_STRONG),
    };
    paint_pc_tile(
        ui.painter(),
        rect,
        name,
        status,
        selected,
        response.hovered(),
        error,
        online,
        state,
        dot,
    );
    let description = format!(
        "{name}, {state}{}",
        if error { ", startup error" } else { "" }
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, &description)
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let tip = pc_tile_tooltip(status);
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_pc_tile(
    painter: &egui::Painter,
    rect: egui::Rect,
    name: &str,
    status: Option<&PcStatus>,
    selected: bool,
    hovered: bool,
    error: bool,
    online: bool,
    state: &str,
    dot: egui::Color32,
) {
    let stroke = if selected {
        Stroke::new(2.0, theme::ACCENT)
    } else if error {
        Stroke::new(1.0, theme::RED.gamma_multiply(0.4))
    } else if hovered {
        Stroke::new(1.0, theme::LINE_STRONG)
    } else {
        Stroke::new(1.0, theme::LINE)
    };
    let fill = if selected {
        theme::ACCENT_SOFT
    } else if error {
        theme::RED_SOFT
    } else {
        theme::CARD
    };
    painter.rect(
        rect,
        CornerRadius::same(theme::radius::CARD),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let left = rect.left() + 14.0;
    if selected {
        let badge = egui::pos2(left + 8.0, rect.top() + 20.0);
        painter.circle_filled(badge, 9.5, theme::ACCENT);
        painter.text(
            badge,
            egui::Align2::CENTER_CENTER,
            theme::icon::CHECK,
            egui::FontId::proportional(theme::text::SMALL),
            theme::CARD,
        );
    } else {
        painter.text(
            egui::pos2(left, rect.top() + 20.0),
            egui::Align2::LEFT_CENTER,
            theme::icon::PCS,
            egui::FontId::proportional(theme::text::ICON),
            if online {
                theme::INK
            } else {
                theme::SIDE_MUTED
            },
        );
    }
    let badge_right = egui::pos2(rect.right() - 18.0, rect.top() + 20.0);
    if error {
        painter.text(
            badge_right,
            egui::Align2::CENTER_CENTER,
            theme::icon::WARNING,
            egui::FontId::proportional(theme::text::SECTION),
            theme::RED,
        );
    } else {
        if online {
            painter.circle_filled(badge_right, 8.5, theme::GREEN_SOFT);
        }
        painter.circle_filled(badge_right, 4.5, dot);
    }
    painter.text(
        egui::pos2(left, rect.top() + 48.0),
        egui::Align2::LEFT_CENTER,
        name,
        theme::semibold(theme::text::BODY),
        theme::INK,
    );
    let ip = status
        .map(|p| p.ip.as_str())
        .filter(|ip| !ip.is_empty() && !error);
    let (second, font) = match ip {
        Some(ip) => (ip, egui::FontId::monospace(theme::text::SMALL)),
        None => (state, egui::FontId::proportional(theme::text::SMALL)),
    };
    let color = if error { theme::RED } else { theme::MUTED };
    let room = rect.right() - 10.0 - left;
    let mut galley = painter.layout_no_wrap(second.to_owned(), font.clone(), color);
    if galley.size().x > room {
        let size = (font.size * room / galley.size().x).max(8.0);
        galley = painter.layout_no_wrap(
            second.to_owned(),
            egui::FontId::new(size, font.family),
            color,
        );
    }
    let top = rect.top() + 69.0 - galley.size().y / 2.0;
    painter.galley(egui::pos2(left, top), galley, color);
}

fn pc_tile_tooltip(status: Option<&PcStatus>) -> String {
    let Some(pc) = status else {
        return String::new();
    };
    let mut tip = Vec::new();
    if !pc.last_log.is_empty() {
        tip.push(format!("Last startup log line:\n{}", pc.last_log));
    }
    if !pc.problems.is_empty() {
        tip.push(format!(
            "Problems at the last start:\n{}",
            pc.problems.join("\n")
        ));
    }
    if !pc.update_log.is_empty() {
        tip.push(format!("Windows updates:\n{}", pc.update_log));
    }
    tip.join("\n\n")
}

fn pcs_problems(app: &LabApp, ui: &mut Ui) {
    let problems: Vec<&PcStatus> = app.pcs.iter().filter(|p| pc_has_error(p)).collect();
    if !problems.is_empty() {
        theme::card(
            ui,
            None,
            "Startup problems",
            "These PCs reported errors at their last start. Select a PC and open its startup log for details.",
            |ui| {
                egui::Grid::new("pc-problems")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for pc in &problems {
                            ui.label(
                                RichText::new(&pc.name).font(theme::semibold(theme::text::BODY)),
                            );
                            ui.vertical(|ui| {
                                let lines: Vec<&String> = if pc.problems.is_empty() {
                                    vec![&pc.last_log]
                                } else {
                                    pc.problems.iter().collect()
                                };
                                for line in lines {
                                    let color = if log_has_error(line) {
                                        theme::RED
                                    } else {
                                        theme::AMBER
                                    };
                                    ui.label(RichText::new(line.as_str()).color(color));
                                }
                            });
                            ui.end_row();
                        }
                    });
            },
        );
    }
    if !app.pcs.is_empty() {
        let updates = app.pcs.iter().any(|p| !p.update_log.is_empty());
        theme::disclosure(ui, "pc-log-lines", "Last log lines of every PC", |ui| {
            egui::Grid::new("pc-log-lines")
                .striped(true)
                .num_columns(if updates { 4 } else { 3 })
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    for header in ["PC", "Address", "Startup"] {
                        ui.label(RichText::new(header).strong());
                    }
                    if updates {
                        ui.label(RichText::new("Windows updates").strong());
                    }
                    ui.end_row();
                    for pc in &app.pcs {
                        ui.label(&pc.name);
                        ui.label(RichText::new(&pc.ip).color(theme::MUTED));
                        ui.label(&pc.last_log);
                        if updates {
                            ui.label(&pc.update_log);
                        }
                        ui.end_row();
                    }
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_errors_are_recognised() {
        assert!(log_has_error(
            "2026-12-11 08:00:05  ERROR    LibreOffice: not found"
        ));
        assert!(log_has_error(
            "2026-12-11 08:00:05  FATAL    lab.json missing"
        ));
        assert!(log_has_error(
            "2026-12-11 08:00:09  --- Finished with 2 error(s) ---"
        ));
        assert!(!log_has_error(
            "2026-12-11 08:00:09  --- Finished with 0 error(s) ---"
        ));
        assert!(!log_has_error("2026-12-11 08:00:06  OK       Java 21"));
        assert!(!log_has_error(""));
    }

    #[test]
    fn pc_status_reads_problems_and_updates() {
        let line = r#"[{"Name":"LAB-01","Online":false,"Ip":"192.168.10.101","LastLog":"2026-12-11 08:00:09  --- Finished with 1 error(s) ---","Problems":["2026-12-11 08:00:01  WARNING  could not look up LAB\\student","2026-12-11 08:00:05  ERROR    LibreOffice: Installer not found"],"UpdateLog":""},{"Name":"LAB-02","Online":true,"Ip":"192.168.10.102","LastLog":"2026-12-11 08:00:09  --- Finished with 0 error(s) ---","Problems":[],"UpdateLog":"2026-12-11 09:30:00  Install result code 2"},{"Name":"LAB-03","Online":false,"Ip":"192.168.10.103","LastLog":"","Problems":"2026-12-11 08:00:01  WARNING  only one"}]"#;
        let pcs: Vec<PcStatus> = serde_json::from_str(line).unwrap();
        assert!(pc_has_error(&pcs[0]));
        assert_eq!(pcs[0].problems.len(), 2);
        assert!(!pc_has_error(&pcs[1]));
        assert!(pcs[1].update_log.contains("result code 2"));
        assert_eq!(pcs[2].problems.len(), 1);
        assert!(!pc_has_error(&pcs[2]));
        let old: Vec<PcStatus> =
            serde_json::from_str(r#"[{"Name":"LAB-01","Online":true,"Ip":"x","LastLog":""}]"#)
                .unwrap();
        assert!(old[0].problems.is_empty());
    }

    #[test]
    fn pc_filter_matches_status_and_search() {
        let on = PcStatus {
            name: "LAB-01".into(),
            online: true,
            ip: "192.168.10.101".into(),
            last_log: "OK".into(),
            problems: Vec::new(),
            update_log: String::new(),
            client_start: false,
        };
        let err = PcStatus {
            name: "LAB-02".into(),
            online: false,
            ip: "192.168.10.102".into(),
            last_log: "ERROR installer missing".into(),
            problems: Vec::new(),
            update_log: String::new(),
            client_start: false,
        };
        assert!(pc_matches_filter("LAB-01", Some(&on), PcFilter::Online, ""));
        assert!(!pc_matches_filter(
            "LAB-01",
            Some(&on),
            PcFilter::Offline,
            ""
        ));
        assert!(pc_matches_filter(
            "LAB-02",
            Some(&err),
            PcFilter::Problems,
            ""
        ));
        assert!(pc_matches_filter(
            "LAB-01",
            Some(&on),
            PcFilter::All,
            "10.101"
        ));
        assert!(!pc_matches_filter(
            "LAB-01",
            Some(&on),
            PcFilter::All,
            "lab-09"
        ));
    }
}

//! The Allowed programs (AppLocker) tab: allowed folders, blocked Windows tools and Store apps.

use super::{
    contains_ignore_case, lists_problem, new_builtins_note, rapid_typing_stage, RapidTypingStage,
};
use crate::config::{self, AllowedPrograms};
use crate::runner::LineKind;
use crate::theme::{self, BarAction, Tone};
use crate::validate;
use crate::{After, LabApp};
use eframe::egui::Ui;

/// The folders and tools as (rule, is_folder, ticked) triples in a stable order, for change counts.
fn program_rules(p: &AllowedPrograms) -> Vec<(String, bool, bool)> {
    let mut rules: Vec<(String, bool, bool)> = p
        .allowed_program_folders
        .iter()
        .map(|f| (f.clone(), true, true))
        .chain(
            p.disabled_program_folders
                .iter()
                .map(|f| (f.clone(), true, false)),
        )
        .chain(
            p.blocked_windows_tools
                .iter()
                .map(|t| (t.clone(), false, true)),
        )
        .chain(
            p.disabled_windows_tools
                .iter()
                .map(|t| (t.clone(), false, false)),
        )
        .collect();
    rules.sort();
    rules
}

/// Changes between the saved allowed-programs lists and the ones on the page.
pub(crate) fn programs_changes(app: &LabApp) -> usize {
    match (&app.programs_saved, &app.programs) {
        (Some(saved), Some(now)) => {
            theme::change_count(&program_rules(saved), &program_rules(now))
                + usize::from(saved.block_store_apps != now.block_store_apps)
        }
        (None, Some(_)) => 1,
        _ => 0,
    }
}

pub fn programs(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::page_header(
        ui,
        "Programs students may open",
        "Students can open only programs in the allowed folders, plus what Windows itself needs. \
         Administrators are never restricted.",
    );
    if crate::exam::is_on() {
        theme::callout(
            ui,
            theme::Tone::Warning,
            "Exam mode is on. Applying the list here would replace the exam's program list. \
             Turn exam mode off on the Practical & exam page first.",
        );
        ui.add_space(theme::space::M);
    }
    lists_problem(app, ui);
    let Some(p) = app.programs.as_ref() else {
        return;
    };
    let labels = [
        format!(
            "Allowed folders ({} of {})",
            p.allowed_program_folders.len(),
            p.allowed_program_folders.len() + p.disabled_program_folders.len()
        ),
        format!("Blocked Windows tools ({})", p.blocked_windows_tools.len()),
        "Store apps".to_string(),
    ];
    programs_status_banners(app, ui);
    programs_mode_bar(app, ui, busy);
    theme::tabs(ui, &labels, &mut app.programs_tab);
    match app.programs_tab {
        0 => theme::card(
            ui,
            None,
            "Program folders students may open",
            "Ticked folders are allowed. Untick one to block it again without deleting it. \
             %PROGRAMFILES% means both Program Files folders; * = anything.",
            |ui| rule_list(app, ui, true),
        ),
        1 => theme::card(
            ui,
            None,
            "Windows tools students may not open",
            "Ticked tools are blocked. Untick one to let students open it.",
            |ui| rule_list(app, ui, false),
        ),
        _ => theme::card(
            ui,
            None,
            "Microsoft Store apps",
            "Store apps live outside the allowed folders, so they need a rule of their own.",
            |ui| {
                if let Some(p) = app.programs.as_mut() {
                    theme::TickRow {
                        name: "Block Microsoft Store apps",
                        note: "Calculator, Photos, Paint, Notepad, Terminal and others",
                        ..Default::default()
                    }
                    .show(ui, &mut p.block_store_apps);
                }
            },
        ),
    }
}

fn programs_status_banners(app: &mut LabApp, ui: &mut Ui) {
    let (tone, mode) = match app.progress.app_locker_mode.as_str() {
        "Enforce" => (
            Tone::Success,
            "Rules on the PCs: block. Students cannot open other programs.",
        ),
        "Audit" => (
            Tone::Warning,
            "Rules on the PCs: test only. Nothing is blocked; what would be blocked is logged.",
        ),
        _ => (
            Tone::Info,
            "Lab Manager has not applied these rules on this server yet.",
        ),
    };
    theme::callout(ui, tone, mode);
    ui.add_space(theme::space::S);
    if rapid_typing_stage(app) == RapidTypingStage::RulesMissing {
        theme::callout(
            ui,
            Tone::Warning,
            "RapidTyping was installed after the rules were last applied: apply them again so \
             students may start it.",
        );
        ui.add_space(theme::space::S);
    }
    new_builtins_note(ui, app.new_builtins.1, "program folders (unticked)");
}

fn programs_mode_bar(app: &mut LabApp, ui: &mut Ui, busy: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Apply as:");
        let modes = ["Test (only log)", "Block"];
        let chosen = Some(usize::from(app.programs_mode == "Enforce"));
        if let Some(i) = theme::segmented(ui, true, &modes, chosen) {
            app.programs_mode = if i == 1 { "Enforce" } else { "Audit" };
        }
    });
    theme::hint(
        ui,
        "Test first: on a lab PC signed in as admin, Event Viewer > Applications and Services \
         Logs > Microsoft > Windows > AppLocker shows what would be blocked (events 8003 and \
         8022). PCs use new rules after their next restart.",
    );
    ui.add_space(theme::space::S);
    let changes = programs_changes(app);
    let label = if changes > 0 {
        "Save and apply to the lab"
    } else {
        "Apply to the lab"
    };
    match theme::save_bar(ui, label, !busy, changes) {
        Some(BarAction::Save) => {
            if save_programs(app) {
                apply_programs(app);
            }
        }
        Some(BarAction::Undo) => {
            app.programs.clone_from(&app.programs_saved);
            app.new_builtins.1 = 0;
        }
        None => {}
    }
}

/// What a path typed into the add box becomes, or why it cannot be added.
fn check_new_rule(p: &AllowedPrograms, folders: bool, input: &str) -> Result<String, String> {
    let path = input.trim();
    if path.is_empty() {
        return Err(String::new());
    }
    if !validate::is_valid_applocker_path(path) {
        return Err(
            "Start with %PROGRAMFILES%\\, %WINDIR%\\, %SYSTEM32%\\, %OSDRIVE%\\ or %REMOVABLE%\\ \
             and name a folder or file."
                .into(),
        );
    }
    let (on, off) = if folders {
        (&p.allowed_program_folders, &p.disabled_program_folders)
    } else {
        (&p.blocked_windows_tools, &p.disabled_windows_tools)
    };
    if on.iter().any(|r| r.eq_ignore_ascii_case(path)) {
        return Err(format!("{path} is already in this list."));
    }
    if off.iter().any(|r| r.eq_ignore_ascii_case(path)) {
        return Err(format!(
            "{path} is in this list but unticked: tick it below."
        ));
    }
    Ok(if folders {
        format!("Students may open the programs in {path}.")
    } else {
        format!("Students may not open {path}.")
    })
}

/// The allowed folders (`folders`) or the blocked tools, ticked and unticked, in name order.
fn rule_list(app: &mut LabApp, ui: &mut Ui, folders: bool) {
    let Some(p) = app.programs.as_mut() else {
        return;
    };
    let check = check_new_rule(p, folders, &app.programs_input);
    let ok = check.as_deref().map_err(String::as_str);
    let hint = if folders {
        "Add a folder, e.g. %PROGRAMFILES%\\GeoGebra\\*"
    } else {
        "Add a tool, e.g. %SYSTEM32%\\notepad.exe"
    };
    if theme::add_box(ui, &mut app.programs_input, hint, ok) {
        let path = app.programs_input.trim().to_string();
        if folders {
            p.allowed_program_folders.push(path);
        } else {
            p.blocked_windows_tools.push(path);
        }
        app.programs_input.clear();
    }
    ui.add_space(theme::space::S);
    theme::search_box(ui, &mut app.programs_search);
    ui.add_space(theme::space::XS);
    let (on, off) = if folders {
        (
            &mut p.allowed_program_folders,
            &mut p.disabled_program_folders,
        )
    } else {
        (&mut p.blocked_windows_tools, &mut p.disabled_windows_tools)
    };
    rule_list_rows(on, off, &app.programs_search, ui);
}

fn rule_list_rows(on: &mut Vec<String>, off: &mut Vec<String>, raw_search: &str, ui: &mut Ui) {
    let mut rows: Vec<(String, bool)> = on
        .iter()
        .map(|r| (r.clone(), true))
        .chain(off.iter().map(|r| (r.clone(), false)))
        .collect();
    rows.sort_by_key(|(r, _)| r.to_lowercase());
    let search = raw_search.trim().to_lowercase();
    let mut shown = 0;
    let (mut flip, mut delete) = (None, None);
    for (rule, ticked) in &rows {
        if !contains_ignore_case(rule, &search) {
            continue;
        }
        shown += 1;
        let mut value = *ticked;
        let row = theme::TickRow {
            name: rule,
            mono: true,
            problem: (!validate::is_valid_applocker_path(rule)).then_some("not a valid rule"),
            remove: Some("Delete from this list"),
            ..Default::default()
        }
        .show(ui, &mut value);
        if row.toggled {
            flip = Some((rule.clone(), value));
        }
        if row.removed {
            delete = Some(rule.clone());
        }
    }
    if let Some((rule, ticked)) = flip {
        let (from, to) = if ticked {
            (&mut *off, &mut *on)
        } else {
            (&mut *on, &mut *off)
        };
        from.retain(|r| r != &rule);
        to.push(rule);
    }
    if let Some(rule) = delete {
        on.retain(|r| r != &rule);
        off.retain(|r| r != &rule);
    }
    if shown == 0 {
        theme::empty_state(
            ui,
            theme::icon::PROGRAMS,
            if search.is_empty() {
                "This list is empty. Add one above."
            } else {
                "Nothing in this list matches the search."
            },
        );
    }
}

/// Writes the rules in the mode chosen on the page; blocking is confirmed first.
fn apply_programs(app: &mut LabApp) {
    let mode = app.programs_mode;
    let title = if mode == "Enforce" {
        "Allowed programs: block"
    } else {
        "Allowed programs: test mode"
    };
    let mut task = app.script_task(
        title,
        "New-LabAppLockerPolicy.ps1",
        &format!("-Mode {mode}"),
    );
    task.after = Some(After::AppLocker(mode));
    if mode == "Enforce" {
        app.ask(
            "Really block everything else?",
            "Block other programs",
            "Test first (guide 13.1). PCs apply the rules at their next restart.",
            None,
            task,
        );
    } else {
        app.start(task);
    }
}

fn save_programs(app: &mut LabApp) -> bool {
    let Some(programs) = app.programs.clone() else {
        return false;
    };
    let bad: Vec<&str> = program_rules_iter(&programs)
        .filter(|p| !validate::is_valid_applocker_path(p))
        .map(String::as_str)
        .collect();
    if !bad.is_empty() {
        app.note(
            LineKind::Error,
            format!(
                "Not saved. Each line must start with %PROGRAMFILES%\\, %WINDIR%\\, %SYSTEM32%\\, \
                 %OSDRIVE%\\ or %REMOVABLE%\\ and name a folder or file: {}",
                bad.join(", ")
            ),
        );
        return false;
    }
    if programs.allowed_program_folders.is_empty() {
        app.note(
            LineKind::Error,
            "Not saved: at least one allowed program folder must be ticked.",
        );
        return false;
    }
    let path = app.cfg.config_dir().join("allowed-programs.json");
    match config::save_json(&path, &programs) {
        Ok(()) => {
            app.runner
                .note(LineKind::Info, format!("Saved {}.", path.display()));
            app.programs_saved = Some(programs);
            app.new_builtins.1 = 0;
            true
        }
        Err(e) => {
            app.note(LineKind::Error, e);
            false
        }
    }
}

/// Every folder and tool rule in the lists, ticked or not.
fn program_rules_iter(p: &AllowedPrograms) -> impl Iterator<Item = &String> {
    p.allowed_program_folders
        .iter()
        .chain(&p.disabled_program_folders)
        .chain(&p.blocked_windows_tools)
        .chain(&p.disabled_windows_tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_rules_are_checked_before_adding() {
        let programs: AllowedPrograms =
            serde_json::from_str(config::DEFAULT_PROGRAMS_JSON).unwrap();
        assert!(check_new_rule(&programs, true, "%PROGRAMFILES%\\GeoGebra\\*").is_ok());
        assert!(check_new_rule(&programs, true, "C:\\Games\\*").is_err());
        assert!(
            check_new_rule(&programs, true, "%programfiles%\\libreoffice\\*")
                .unwrap_err()
                .contains("already")
        );
        let off = programs.disabled_program_folders[0].clone();
        assert!(check_new_rule(&programs, true, &off)
            .unwrap_err()
            .contains("unticked"));
        let mut changed = programs.clone();
        let tool = changed.blocked_windows_tools.remove(0);
        changed.disabled_windows_tools.push(tool);
        assert_eq!(
            theme::change_count(&program_rules(&programs), &program_rules(&changed)),
            1
        );
    }
}

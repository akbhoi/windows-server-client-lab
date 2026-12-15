//! The Exam tab's own parts: the seat plan field, the exam-mode card (on/off, with the
//! programs the exam allows) and Export. The rest of the tab is the shared practical page.

use crate::client_link::ActivityKind;
use crate::exam::{self, ExamMode};
use crate::practical_page::{state, PracticalPage};
use crate::runner::ps_quote;
use crate::theme::{self, Tone};
use crate::{kit, After, LabApp, PendingTask};
use chrono::Local;
use eframe::egui::{self, RichText, Ui};

/// The program folders an exam may allow: the ticked allowed-programs list, without the ones
/// exam mode always allows and without Store apps.
pub fn program_choices(app: &LabApp) -> Vec<String> {
    let Some(programs) = &app.programs else {
        return Vec::new();
    };
    programs
        .allowed_program_folders
        .iter()
        .filter(|p| exam::is_program_folder(p))
        .filter(|p| {
            !exam::ALWAYS_ALLOWED
                .iter()
                .any(|a| a.eq_ignore_ascii_case(p))
        })
        .filter(|p| !p.to_ascii_lowercase().contains("windowsapps"))
        .cloned()
        .collect()
}

/// The seat plan field of the exam form.
pub fn exam_fields(ui: &mut Ui, page: &mut PracticalPage) {
    ui.add_space(theme::space::XS);
    crate::tabs::field_label(ui, "Seat plan (optional)");
    ui.add(
        egui::TextEdit::multiline(page.plan_text_mut())
            .desired_rows(4)
            .desired_width(theme::FIELD)
            .hint_text(
                "LAB-01 = 10 A-1\nLAB-02 = 10 A-2\n(or paste PC,class,roll lines from a CSV)",
            ),
    );
    theme::hint(
        ui,
        "Which class and roll number sits at each PC. Check-ins that do not match are shown in red.",
    );
}

/// Exam mode: what it does, whether it is on, and the switch.
pub fn mode_card(app: &mut LabApp, ui: &mut Ui) {
    let choices = program_choices(app);
    let mode = state(app, ActivityKind::Exam).exam_mode.clone();
    let explanation = "Closes the internet (Edge blocks every site), lets students start only \
                       the exam's programs, closes the Student Work share and restarts every lab \
                       PC. Turning it off puts the web filter and the allowed programs back as \
                       they were.";
    theme::card(ui, None, "Exam mode", explanation, |ui| match &mode {
        Some(mode) => {
            let since = mode
                .started
                .map(|t| t.format("%d %b %H:%M").to_string())
                .unwrap_or_default();
            if mode.applied {
                theme::callout(
                    ui,
                    Tone::Warning,
                    &format!("Exam mode is ON (since {since})."),
                );
            } else {
                theme::callout(
                    ui,
                    Tone::Error,
                    "Exam mode was started but did not finish (see the activity panel). Turn it \
                     on again, or turn it off to put everything back.",
                );
            }
            ui.label(
                RichText::new(format!("Programs allowed: {}", mode.programs.join(", ")))
                    .size(theme::text::SMALL)
                    .color(theme::MUTED),
            );
            ui.add_space(theme::space::S);
            ui.horizontal(|ui| {
                if !mode.applied && kit::exam_button(ui, true, "Turn exam mode on again") {
                    confirm_on(app, mode.programs.clone());
                }
                if theme::button(ui, true, "Turn exam mode off") {
                    turn_off(app, mode);
                }
            });
        }
        None => {
            let page = state(app, ActivityKind::Exam);
            let chosen = page.programs.get_or_insert_with(|| choices.clone());
            crate::tabs::field_label(ui, "Programs the exam allows");
            if choices.is_empty() {
                theme::hint(
                    ui,
                    "The allowed-programs list is empty or not read yet (Allowed programs page).",
                );
            }
            ui.horizontal_wrapped(|ui| {
                for folder in &choices {
                    let mut on = chosen.contains(folder);
                    if ui.checkbox(&mut on, folder_label(folder)).changed() {
                        if on {
                            chosen.push(folder.clone());
                        } else {
                            chosen.retain(|f| f != folder);
                        }
                    }
                }
            });
            theme::hint(
                ui,
                "Lab Client and Veyon always stay allowed. Office also needs \"Common Files\\microsoft shared\".",
            );
            ui.add_space(theme::space::S);
            let programs = chosen.clone();
            if kit::exam_button(ui, !programs.is_empty(), "Turn exam mode on") {
                confirm_on(app, programs);
            }
            theme::hint(
                ui,
                "Turn it on before the students sit down: the PCs restart (about two minutes).",
            );
        }
    });
    on_dialog(app, ui);
}

/// "%PROGRAMFILES%\LibreOffice\*" -> "LibreOffice".
fn folder_label(rule: &str) -> String {
    rule.split('\\')
        .nth(1)
        .unwrap_or(rule)
        .trim_end_matches('*')
        .to_string()
}

fn confirm_on(app: &mut LabApp, programs: Vec<String>) {
    let page = state(app, ActivityKind::Exam);
    page.programs = Some(programs);
    page.confirm_exam_mode = true;
}

/// The confirmation for "Turn exam mode on": it restarts every lab PC.
fn on_dialog(app: &mut LabApp, ui: &mut Ui) {
    if !state(app, ActivityKind::Exam).confirm_exam_mode {
        return;
    }
    let result = kit::Dialog::new(
        "exam-mode-on",
        "Turn exam mode on?",
        kit::DialogKind::Danger,
        "Turn on and restart the PCs",
    )
    .show(ui.ctx(), |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Every lab PC restarts now, closing open programs; unsaved work on them is \
                     lost. The internet and all programs except the exam's are closed for \
                     students until you turn exam mode off.",
                )
                .color(theme::INK),
            )
            .wrap(),
        );
    });
    match result {
        Some(kit::DialogResult::Confirm) => {
            state(app, ActivityKind::Exam).confirm_exam_mode = false;
            let programs = state(app, ActivityKind::Exam)
                .programs
                .clone()
                .unwrap_or_default();
            if let Err(e) = turn_on(app, programs) {
                state(app, ActivityKind::Exam).error = Some(e);
            }
        }
        Some(kit::DialogResult::Cancel) => {
            state(app, ActivityKind::Exam).confirm_exam_mode = false;
        }
        None => {}
    }
}

/// Saves the state first (so it can always be turned off again), then runs the switch.
fn turn_on(app: &mut LabApp, programs: Vec<String>) -> Result<(), String> {
    let body = exam::on_body(|name| app.script_path(name), &programs)?;
    let task = PendingTask {
        kind: crate::runner::TaskKind::Generic,
        title: "Exam mode on".into(),
        body,
        env: Vec::new(),
        after: Some(After::ExamMode(true)),
        setup_step: None,
    };
    if !app.can_start(&task) {
        return Err("Another task is running. Turn exam mode on when it has finished.".into());
    }
    // An earlier attempt that did not finish keeps the modes from before exam mode.
    let mode = match ExamMode::load()? {
        Some(mut earlier) => {
            earlier.programs = programs;
            earlier
        }
        None => ExamMode {
            started: Some(Local::now().naive_local()),
            applied: false,
            filter_before: app.progress.web_filter_mode.clone(),
            programs_before: app.progress.app_locker_mode.clone(),
            programs,
        },
    };
    mode.save()?;
    state(app, ActivityKind::Exam).refresh_soon();
    app.start(task);
    Ok(())
}

fn turn_off(app: &mut LabApp, mode: &ExamMode) {
    let task = PendingTask {
        kind: crate::runner::TaskKind::Generic,
        title: "Exam mode off".into(),
        body: exam::off_body(|name| app.script_path(name), mode),
        env: Vec::new(),
        after: Some(After::ExamMode(false)),
        setup_step: None,
    };
    app.ask(
        "Turn exam mode off?",
        "Turn exam mode off",
        "The internet, the programs and the Student Work share go back to how they were before \
         the exam. PCs that are on apply it within a minute.",
        None,
        task,
    );
}

/// After the switch ran without an error.
pub fn switched(app: &mut LabApp, on: bool) {
    let result = if on {
        match ExamMode::load() {
            Ok(Some(mut mode)) => {
                mode.applied = true;
                mode.save()
            }
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        }
    } else {
        ExamMode::remove()
    };
    if let Err(e) = result {
        state(app, ActivityKind::Exam).error = Some(e);
    }
    state(app, ActivityKind::Exam).refresh_soon();
}

/// One zip of an exam's collected folder, next to it.
pub fn export_task(folder: &str) -> PendingTask {
    let zip = format!("{}.zip", folder.trim_end_matches('\\'));
    PendingTask {
        kind: crate::runner::TaskKind::Generic,
        title: "Export the exam".into(),
        body: format!(
            "$source = {source}\n\
             $zip = {zip}\n\
             if (-not (Test-Path -LiteralPath $source)) {{ throw ('Nothing collected yet: {{0}} does not exist.' -f $source) }}\n\
             if (Test-Path -LiteralPath $zip) {{ Remove-Item -LiteralPath $zip -Force }}\n\
             Compress-Archive -Path (Join-Path $source '*') -DestinationPath $zip\n\
             Write-Output ('Exported to {{0}}' -f $zip)",
            source = ps_quote(folder),
            zip = ps_quote(&zip),
        ),
        env: Vec::new(),
        after: None,
        setup_step: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_labels_and_export() {
        assert_eq!(folder_label(r"%PROGRAMFILES%\LibreOffice\*"), "LibreOffice");
        assert_eq!(folder_label(r"%PROGRAMFILES%\NetBeans*\*"), "NetBeans");
        let task = export_task(r"D:\Exams\2026-27\Practical Exam");
        assert!(task
            .body
            .contains(r"$zip = 'D:\Exams\2026-27\Practical Exam.zip'"));
        assert!(task.body.contains("Compress-Archive"));
    }
}

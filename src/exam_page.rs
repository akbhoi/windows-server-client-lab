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

/// The program folders an exam may allow (see `exam::program_choices`).
pub fn program_choices(app: &LabApp) -> Vec<String> {
    app.programs
        .as_ref()
        .map(exam::program_choices)
        .unwrap_or_default()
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
pub(crate) fn folder_label(rule: &str) -> String {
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
    exam::prepare_on(
        &app.progress.web_filter_mode,
        &app.progress.app_locker_mode,
        programs,
        Local::now().naive_local(),
    )?;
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
    if let Err(e) = exam::finish_switch(on) {
        state(app, ActivityKind::Exam).error = Some(e);
    }
    state(app, ActivityKind::Exam).refresh_soon();
}

/// Zips a practical's or exam's collected folder: one zip of everything next to it, and one
/// zip per section in `<folder> - by section`. A student's folder is `<section>-<roll> <name>
/// (<PC>)` (`Get-LabPracticalWork.ps1`), so it belongs to the section its name starts with,
/// followed by `-` and the roll number. Each section zip also gets that section's rows of
/// `Students.csv` when the list is in the folder; folders of no listed section (nobody
/// checked in, earlier files) go to `Other.zip`.
pub fn export_task(
    folder: &str,
    kind: crate::client_link::ActivityKind,
    sections: &[String],
) -> PendingTask {
    let folder = folder.trim_end_matches('\\');
    let zip = format!("{folder}.zip");
    let by_section = format!("{folder} - by section");
    // Longest first, so "10 A" is tried before a section that is its prefix.
    let mut sections: Vec<&String> = sections.iter().collect();
    sections.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let list = sections
        .iter()
        .map(|s| ps_quote(s))
        .collect::<Vec<_>>()
        .join(", ");
    PendingTask {
        kind: crate::runner::TaskKind::Generic,
        title: format!("Export the {}", kind.noun()),
        body: format!(
            "$source = {source}\n\
             $zip = {zip}\n\
             $bySection = {by_section}\n\
             $sections = @({list})\n\
             if (-not (Test-Path -LiteralPath $source)) {{ throw ('Nothing collected yet: {{0}} does not exist.' -f $source) }}\n\
             if (Test-Path -LiteralPath $zip) {{ Remove-Item -LiteralPath $zip -Force }}\n\
             Compress-Archive -Path (Join-Path $source '*') -DestinationPath $zip\n\
             Write-Output ('Everything: {{0}}' -f $zip)\n\
             if (Test-Path -LiteralPath $bySection) {{ Remove-Item -LiteralPath $bySection -Recurse -Force }}\n\
             $null = New-Item -ItemType Directory -Path $bySection\n\
             $rows = @()\n\
             $list = Join-Path $source 'Students.csv'\n\
             if (Test-Path -LiteralPath $list) {{ $rows = @(Import-Csv -LiteralPath $list) }}\n\
             $left = New-Object System.Collections.ArrayList\n\
             foreach ($f in @(Get-ChildItem -LiteralPath $source -Directory)) {{ [void]$left.Add($f) }}\n\
             $groups = New-Object System.Collections.ArrayList\n\
             foreach ($section in $sections) {{\n\
             \x20   $prefix = $section + '-'\n\
             \x20   $mine = @($left | Where-Object {{ $_.Name.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -and $_.Name.Substring($prefix.Length) -match '^[0-9]+ ' }})\n\
             \x20   foreach ($f in $mine) {{ $left.Remove($f) }}\n\
             \x20   if ($mine.Count -gt 0) {{ [void]$groups.Add(@{{ Name = $section; Folders = $mine; Section = $section }}) }}\n\
             }}\n\
             if ($left.Count -gt 0) {{ [void]$groups.Add(@{{ Name = 'Other'; Folders = @($left); Section = '' }}) }}\n\
             foreach ($g in $groups) {{\n\
             \x20   $csv = $null\n\
             \x20   $target = Join-Path $bySection ('{{0}}.zip' -f $g.Name)\n\
             \x20   $paths = @($g.Folders | ForEach-Object {{ $_.FullName }})\n\
             \x20   $mineRows = @($rows | Where-Object {{ $_.Section -eq $g.Section }})\n\
             \x20   if ($g.Section -and $mineRows.Count -gt 0) {{\n\
             \x20       $csv = Join-Path $bySection ('{{0}} students.csv' -f $g.Name)\n\
             \x20       $mineRows | Export-Csv -LiteralPath $csv -NoTypeInformation -Encoding UTF8\n\
             \x20       $paths += $csv\n\
             \x20   }}\n\
             \x20   Compress-Archive -LiteralPath $paths -DestinationPath $target\n\
             \x20   if ($csv -and (Test-Path -LiteralPath $csv)) {{ Remove-Item -LiteralPath $csv -Force }}\n\
             \x20   Write-Output ('{{0}}: {{1}} student folder(s) in {{2}}' -f $g.Name, $g.Folders.Count, $target)\n\
             }}\n\
             if ($groups.Count -eq 0) {{ Write-Output 'No student folders to export by section.' }}",
            source = ps_quote(folder),
            zip = ps_quote(&zip),
            by_section = ps_quote(&by_section),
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
        let task = export_task(
            r"D:\Exams\2026-27\Practical Exam",
            crate::client_link::ActivityKind::Exam,
            &["9 A".to_string(), "10 A".to_string(), "1".to_string()],
        );
        assert_eq!(task.title, "Export the exam");
        assert!(task
            .body
            .contains(r"$zip = 'D:\Exams\2026-27\Practical Exam.zip'"));
        assert!(task.body.contains("Compress-Archive"));
        assert!(task
            .body
            .contains(r"$bySection = 'D:\Exams\2026-27\Practical Exam - by section'"));
        // Longest section first, so a short section never takes a longer one's folders.
        assert!(task.body.contains("$sections = @('10 A', '9 A', '1')"));
        assert!(task.body.is_ascii());
    }
}

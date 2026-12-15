//! Exam mode: one switch that locks the lab down for an exam and puts everything back after.
//!
//! On: the web filter lets nothing outside the lab through (`Set-LabWebFilter.ps1 -Mode
//! Exam`, with Edge blocking every site), students may start only the exam's programs
//! (`New-LabAppLockerPolicy.ps1 -ExamFolders`), the Student Work share is closed to students,
//! and every lab PC restarts so the new rules apply and open programs close. Off: the filter
//! and the program rules go back to the modes they had, the share opens, and the PCs refresh
//! their policies.
//!
//! The state is kept in `%ProgramData%\LabManager\exam-mode.json`, written before the switch
//! starts, so a failed or interrupted switch can always be turned off again, and the service
//! knows not to start scheduled updates.

use crate::config::{self, app_data_dir};
use crate::runner::ps_quote;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Program folders that stay allowed in exam mode whatever the exam allows: Lab Client (the
/// check-in and Submit) and Veyon (the teacher's screen control).
pub const ALWAYS_ALLOWED: [&str; 2] = [r"%PROGRAMFILES%\Lab Client\*", r"%PROGRAMFILES%\Veyon\*"];

/// How exam mode stands, and what to put back when it ends.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ExamMode {
    pub started: Option<NaiveDateTime>,
    /// The switch ran to the end without an error.
    pub applied: bool,
    /// The web filter mode before ("AllowList", "BlockList" or "Off").
    pub filter_before: String,
    /// The allowed-programs mode before ("Audit" or "Enforce"; empty when never applied).
    pub programs_before: String,
    /// The program folders the exam allows (AppLocker path rules).
    pub programs: Vec<String>,
}

pub fn path() -> PathBuf {
    app_data_dir().join("exam-mode.json")
}

impl ExamMode {
    /// The exam mode in force, or `None` when the lab is not in exam mode.
    pub fn load() -> Result<Option<Self>, String> {
        let path = path();
        if path.exists() {
            config::load_json(&path).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&path(), self)
    }

    pub fn remove() -> Result<(), String> {
        let path = path();
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
        }
        Ok(())
    }
}

/// True while the lab is in exam mode (read by the service before scheduled jobs). A file
/// that cannot be read counts as exam mode: better a skipped update than one during an exam.
pub fn is_on() -> bool {
    path().exists()
}

/// A program folder rule as the exam list may hold it: `%PROGRAMFILES%\...` and nothing that
/// could break out of the quotes or the XML.
pub fn is_program_folder(rule: &str) -> bool {
    let upper = rule.to_ascii_uppercase();
    (upper.starts_with("%PROGRAMFILES%\\") || upper.starts_with("%PROGRAMFILES(X86)%\\"))
        && rule.ends_with('*')
        && !rule.contains("..")
        && rule
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " %\\*()._-+".contains(c))
}

/// The program folders an exam may allow: the ticked allowed-programs list, without the ones
/// exam mode always allows and without Store apps.
pub fn program_choices(programs: &config::AllowedPrograms) -> Vec<String> {
    programs
        .allowed_program_folders
        .iter()
        .filter(|p| is_program_folder(p))
        .filter(|p| !ALWAYS_ALLOWED.iter().any(|a| a.eq_ignore_ascii_case(p)))
        .filter(|p| !p.to_ascii_lowercase().contains("windowsapps"))
        .cloned()
        .collect()
}

/// Saves the exam mode before the switch runs, so it can always be turned off again. An earlier
/// attempt that did not finish keeps the modes from before exam mode.
pub fn prepare_on(
    filter_before: &str,
    programs_before: &str,
    programs: Vec<String>,
    now: NaiveDateTime,
) -> Result<ExamMode, String> {
    let mode = match ExamMode::load()? {
        Some(mut earlier) => {
            earlier.programs = programs;
            earlier
        }
        None => ExamMode {
            started: Some(now),
            applied: false,
            filter_before: filter_before.to_string(),
            programs_before: programs_before.to_string(),
            programs,
        },
    };
    mode.save()?;
    Ok(mode)
}

/// After the switch ran without an error: on is marked applied, off removes the state.
pub fn finish_switch(on: bool) -> Result<(), String> {
    if on {
        match ExamMode::load()? {
            Some(mut mode) => {
                mode.applied = true;
                mode.save()
            }
            None => Ok(()),
        }
    } else {
        ExamMode::remove()
    }
}

/// The Edge step that matches a web filter mode.
fn edge_step(filter: &str) -> &'static str {
    if filter == "AllowList" {
        "EdgeAllowList"
    } else {
        "EdgeOpen"
    }
}

/// The task that turns exam mode on. `script` gives a script's path.
pub fn on_body(script: impl Fn(&str) -> String, programs: &[String]) -> Result<String, String> {
    if let Some(bad) = programs.iter().find(|p| !is_program_folder(p)) {
        return Err(format!("\"{bad}\" is not a program folder rule."));
    }
    let mut folders: Vec<String> = ALWAYS_ALLOWED.iter().map(|s| s.to_string()).collect();
    for p in programs {
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(p)) {
            folders.push(p.clone());
        }
    }
    let list = folders
        .iter()
        .map(|f| ps_quote(f))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        "Write-Output 'Exam mode: closing the internet ...'\n\
         & {filter} -Mode Exam\n\
         & {setup} -Step EdgeExam\n\
         Write-Output 'Exam mode: only the exam programs ...'\n\
         & {applocker} -Mode Enforce -ExamFolders {list}\n\
         Write-Output 'Exam mode: closing Student Work ...'\n\
         & {share} -Access Block\n\
         Write-Output 'Exam mode: restarting the lab PCs ...'\n\
         & {action} -Action Restart\n\
         Write-Output 'Exam mode is on.'",
        filter = ps_quote(&script("Set-LabWebFilter.ps1")),
        setup = ps_quote(&script("Invoke-LabSetup.ps1")),
        applocker = ps_quote(&script("New-LabAppLockerPolicy.ps1")),
        share = ps_quote(&script("Set-LabStudentWorkAccess.ps1")),
        action = ps_quote(&script("Invoke-LabPcAction.ps1")),
    ))
}

/// The task that turns exam mode off and puts back the modes in `mode`.
pub fn off_body(script: impl Fn(&str) -> String, mode: &ExamMode) -> String {
    let filter = match mode.filter_before.as_str() {
        "BlockList" => "BlockList",
        "Off" => "Off",
        _ => "AllowList",
    };
    // Rules that were never switched on come back in test mode, which blocks nothing.
    let programs = if mode.programs_before == "Enforce" {
        "Enforce"
    } else {
        "Audit"
    };
    format!(
        "Write-Output 'Exam mode off: opening Student Work ...'\n\
         & {share} -Access Allow\n\
         Write-Output 'Exam mode off: the web filter as before ({filter}) ...'\n\
         & {filter_script} -Mode {filter}\n\
         & {setup} -Step {edge}\n\
         Write-Output 'Exam mode off: the allowed programs as before ({programs}) ...'\n\
         & {applocker} -Mode {programs}\n\
         Write-Output 'Exam mode off: applying on the PCs that are on ...'\n\
         & {refresh}\n\
         Write-Output 'Exam mode is off.'",
        share = ps_quote(&script("Set-LabStudentWorkAccess.ps1")),
        filter_script = ps_quote(&script("Set-LabWebFilter.ps1")),
        setup = ps_quote(&script("Invoke-LabSetup.ps1")),
        edge = edge_step(filter),
        applocker = ps_quote(&script("New-LabAppLockerPolicy.ps1")),
        refresh = ps_quote(&script(crate::POLICY_REFRESH_SCRIPT)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str) -> String {
        format!(r"D:\Software\Scripts\{name}")
    }

    #[test]
    fn program_rules_are_checked() {
        assert!(is_program_folder(r"%PROGRAMFILES%\LibreOffice\*"));
        assert!(is_program_folder(r"%PROGRAMFILES%\NetBeans*\*"));
        assert!(is_program_folder(r"%PROGRAMFILES(X86)%\Notepad++\*"));
        assert!(!is_program_folder(r"C:\Users\*"));
        assert!(!is_program_folder(r"%PROGRAMFILES%\..\Windows\*"));
        assert!(!is_program_folder(r"%PROGRAMFILES%\x'; rm"));
        assert!(!is_program_folder(r"%PROGRAMFILES%\LibreOffice"));
    }

    #[test]
    fn on_and_off_put_the_lab_back() {
        let on = on_body(script, &[r"%PROGRAMFILES%\LibreOffice\*".into()]).unwrap();
        assert!(on.contains("-Mode Exam"));
        assert!(on.contains("-Step EdgeExam"));
        assert!(on.contains(
            r"-ExamFolders '%PROGRAMFILES%\Lab Client\*','%PROGRAMFILES%\Veyon\*','%PROGRAMFILES%\LibreOffice\*'"
        ));
        assert!(on.contains("-Access Block"));
        assert!(on.contains("-Action Restart"));
        assert!(on_body(script, &[r"C:\Temp\*".into()]).is_err());

        let mut mode = ExamMode {
            filter_before: "BlockList".into(),
            programs_before: "Enforce".into(),
            ..ExamMode::default()
        };
        let off = off_body(script, &mode);
        assert!(off.contains("-Mode BlockList"));
        assert!(off.contains("-Step EdgeOpen"));
        assert!(off.contains("New-LabAppLockerPolicy.ps1' -Mode Enforce"));
        assert!(off.contains("-Access Allow"));
        assert!(off.contains("Invoke-LabPolicyRefresh.ps1"));
        mode.filter_before.clear();
        mode.programs_before.clear();
        let off = off_body(script, &mode);
        assert!(off.contains("-Mode AllowList"));
        assert!(off.contains("-Step EdgeAllowList"));
        assert!(off.contains("New-LabAppLockerPolicy.ps1' -Mode Audit"));
        let json = serde_json::to_value(&mode).unwrap();
        for key in [
            "Started",
            "Applied",
            "FilterBefore",
            "ProgramsBefore",
            "Programs",
        ] {
            assert!(json.get(key).is_some(), "{key}");
        }
    }
}

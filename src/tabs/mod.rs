//! The tabs of Lab Manager and the helpers shared across setup, lists and settings.

mod maintenance;
pub(crate) mod pcs;
mod programs;
mod settings;
mod setup;
mod software;
mod updates;

pub use maintenance::maintenance;
pub use pcs::{pcs, pcs_action_targets, PcFilter, PcsPage};
pub use programs::programs;
pub(crate) use programs::programs_changes;
pub use settings::{
    pc_address_fields, save_settings, server_seat_field, settings, settings_problems,
};
pub(crate) use settings::{settings_grid, settings_row};
pub use setup::{join_command, step, step_title, STEP_COUNT};
pub(crate) use setup::{office, rapid_typing, rapid_typing_stage, RapidTypingStage};
pub(crate) use software::save_software;
pub use software::software;
pub use updates::{updates, UpdateRestart, UpdatesPage};

use crate::config::LabConfig;
use crate::runner::{ps_quote, LineKind, TaskKind};
use crate::theme::{self, Tone};
use crate::validate;
use crate::{After, LabApp, PendingTask};
use eframe::egui::{self, Ui, Vec2};
use std::path::Path;

/// Shown where the pen drive checkbox used to be: the block is always on now.
pub const USB_NOTE: &str =
    "Pen drives, phones in file transfer mode and CD/DVD drives are always blocked \
     for students.";

pub(crate) const LABEL_WIDTH: f32 = 230.0;

pub(crate) fn field_label(ui: &mut Ui, label: &str) {
    ui.allocate_ui_with_layout(
        Vec2::new(LABEL_WIDTH, 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(LABEL_WIDTH);
            ui.add(egui::Label::new(label).truncate());
        },
    );
}

pub(super) fn password_field(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.add(theme::field(value, theme::FIELD_SHORT).password(true));
    });
}

pub(super) fn text_field(ui: &mut Ui, label: &str, value: &mut String, width: f32) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.add(theme::field(value, width));
    });
}

/// Checks a new password typed twice. Returns the problem, if any.
pub(super) fn check_new_password(first: &str, second: &str) -> Option<String> {
    check_typed_twice(first, second, validate::password_problem)
}

/// The student password typed twice: only a minimum length, as the student group has its own
/// relaxed password policy.
pub(super) fn check_student_password(first: &str, second: &str) -> Option<String> {
    check_typed_twice(first, second, validate::student_password_problem)
}

fn check_typed_twice(
    first: &str,
    second: &str,
    rule: fn(&str) -> Option<&'static str>,
) -> Option<String> {
    if first != second {
        return Some("the two passwords are not the same".into());
    }
    rule(first).map(|p| format!("the password needs {p}"))
}

pub(super) fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

pub(super) fn names_arg(names: &[String]) -> String {
    if names.is_empty() {
        String::new()
    } else {
        format!(
            "-ComputerName {}",
            names
                .iter()
                .map(|n| ps_quote(n))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

pub(crate) fn plain_task(title: &str, body: String) -> PendingTask {
    PendingTask {
        kind: TaskKind::Generic,
        title: title.to_string(),
        body,
        env: Vec::new(),
        after: None,
        setup_step: None,
    }
}

/// Shows why the lists could not be read, with a way to try again.
pub(crate) fn lists_problem(app: &mut LabApp, ui: &mut Ui) {
    let dir = app.cfg.config_dir();
    if !dir.is_dir() {
        theme::callout(
            ui,
            Tone::Info,
            &format!(
                "The lists are kept in {}, which setup step 5 (Folders, shares and scripts) creates. Run that step first.",
                dir.display()
            ),
        );
        ui.add_space(theme::space::XS);
        if theme::button(ui, true, "Open the setup wizard") {
            app.open_wizard();
        }
        return;
    }
    if let Some(err) = app.lists_error.clone() {
        theme::callout(ui, Tone::Error, &err);
        ui.add_space(theme::space::XS);
        if theme::button(ui, true, "Read the lists again") {
            app.reload_lists();
        }
        ui.add_space(theme::space::S);
    }
}

/// Says that built-in entries were added to a list saved by an older Lab Manager.
pub(super) fn new_builtins_note(ui: &mut Ui, count: usize, what: &str) {
    if count == 0 {
        return;
    }
    theme::callout(
        ui,
        Tone::Info,
        &format!(
            "This version of Lab Manager suggests {count} more {what}. They are in the lists \
             below but not saved yet: check the ticks, then save to keep them, or undo."
        ),
    );
    ui.add_space(theme::space::S);
}

/// Opens a file or folder in Windows Explorer (or its default program). A missing path is
/// reported in the console: Explorer would otherwise open some other folder without a word.
pub(crate) fn open_path(app: &mut LabApp, path: &Path) {
    if !path.exists() {
        app.note(LineKind::Error, format!("{} is missing.", path.display()));
        return;
    }
    if let Err(e) = std::process::Command::new("explorer.exe").arg(path).spawn() {
        app.note(
            LineKind::Error,
            format!("Could not open {}: {e}", path.display()),
        );
    }
}

/// Opens an existing folder in Windows Explorer, noting an error if it does not exist yet.
pub(crate) fn open_in_explorer(app: &mut LabApp, path: &str) {
    let dir = Path::new(path);
    if !dir.is_dir() {
        app.note(LineKind::Error, format!("{path} does not exist yet."));
        return;
    }
    open_path(app, dir);
}

/// Opens a web address in the default browser.
pub(crate) fn open_url(app: &mut LabApp, url: &str) {
    if let Err(e) = std::process::Command::new("explorer.exe").arg(url).spawn() {
        app.note(LineKind::Error, format!("Could not open {url}: {e}"));
    }
}

/// Opens the JoinPC folder on the share, copying the scripts and settings first if it is missing.
pub(super) fn open_join_kit(app: &mut LabApp) {
    if !app
        .cfg
        .join_kit_dir()
        .join(crate::config::JOIN_KIT_LAUNCHER)
        .is_file()
    {
        app.deploy_to_share();
    }
    let path = app.cfg.join_kit_dir().to_string_lossy().into_owned();
    open_in_explorer(app, &path);
}

/// Sets the DNS filter mode and the matching Edge policy in one task, so they never disagree.
pub(crate) fn filter_task(
    app: &LabApp,
    title: &str,
    mode: &'static str,
    edge_step: &str,
) -> PendingTask {
    let body = format!(
        "& {} -Mode {mode}\n& {} -Step {edge_step}",
        ps_quote(&app.script_path("Set-LabWebFilter.ps1")),
        ps_quote(&app.script_path("Invoke-LabSetup.ps1"))
    );
    let mut task = plain_task(title, body);
    task.after = Some(After::WebFilter(mode));
    task
}

/// Turns the web filter back on in the mode the lab used before it was switched off: the
/// allow-list, unless the block-list was turned on last.
pub(crate) fn filter_back_on_task(app: &LabApp) -> PendingTask {
    if app.progress.web_filter_mode == "BlockList" {
        filter_task(app, "Web filter: block-list", "BlockList", "EdgeOpen")
    } else {
        filter_task(app, "Web filter: allow-list", "AllowList", "EdgeAllowList")
    }
}

/// Lists the last line of every PC's Windows Update log. Only reads.
pub(crate) fn update_progress_body(cfg: &LabConfig) -> String {
    let logs = Path::new(&cfg.log_root)
        .join("*-WindowsUpdate.log")
        .to_string_lossy()
        .into_owned();
    format!(
        "Get-ChildItem -Path {} | Sort-Object Name | ForEach-Object {{ '{{0}}: {{1}}' -f $_.BaseName, (Get-Content -LiteralPath $_.FullName -Tail 1) }}",
        ps_quote(&logs)
    )
}

/// True when `haystack` contains `needle`, ignoring ASCII case, without allocating: the
/// search boxes run this for every row on every frame.
pub(crate) fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_ignore_case_matches_like_lowercase_contains() {
        assert!(contains_ignore_case("LAB-07", "lab-0"));
        assert!(contains_ignore_case("192.168.10.107", "10.10"));
        assert!(contains_ignore_case("anything", ""));
        assert!(!contains_ignore_case("LAB-07", "lab-08"));
        assert!(!contains_ignore_case("ab", "abc"));
    }

    #[test]
    fn names_argument() {
        assert_eq!(names_arg(&[]), "");
        assert_eq!(
            names_arg(&["LAB-01".into(), "LAB-02".into()]),
            "-ComputerName 'LAB-01','LAB-02'"
        );
    }

    #[test]
    fn new_password_checks() {
        assert!(check_new_password("Lab#Seat2026", "Lab#Seat2026").is_none());
        assert!(check_new_password("Lab#Seat2026", "Lab#Seat2027").is_some());
        assert!(check_new_password("abc", "abc").is_some());
        assert!(check_student_password("password", "password").is_none());
        assert!(check_student_password("password", "Password").is_some());
    }
}

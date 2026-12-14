//! The Help page: the setup guide and the other files the installer puts next to the exe
//! (`<install folder>\Docs`, `<install folder>\Scripts`), and short answers to everyday
//! questions that point to the right page.

use crate::config;
use crate::runner::LineKind;
use crate::theme::{self, Tone};
use crate::{LabApp, Tab};
use eframe::egui::{self, Ui};
use std::path::{Path, PathBuf};

pub const GUIDE_PDF: &str = "Computer Lab Setup Guide.pdf";
pub const GUIDE_DOCX: &str = "Computer Lab Setup Guide.docx";
pub const RELEASE_NOTES: &str = "Release notes.txt";

/// The folder Lab Manager runs from (`C:\Program Files\Lab Manager` when installed).
fn install_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Opens a file with its usual program, or a folder in File Explorer.
fn open(app: &mut LabApp, path: &Path) {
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

/// Everyday questions: (question, answer, page that does it).
fn how_to(software_root: &str) -> [(&'static str, String, Option<Tab>); 8] {
    [
        (
            "Update a program on the PCs",
            "Software page: select the program, click \"Update: choose the new installer...\" \
             and pick the new .msi or .exe. Each PC updates at its next restart."
                .into(),
            Some(Tab::Software),
        ),
        (
            "Add a new program",
            "Software page: Add program, then \"Choose the installer file...\", tick the program \
             in the list and save. Then tick its folder (or add it) on the Allowed programs page."
                .into(),
            Some(Tab::Software),
        ),
        (
            "Let students open a website",
            "Websites page: add it to the allowed list (or tick it if it is there) and apply."
                .into(),
            Some(Tab::Websites),
        ),
        (
            "Change the desktop picture",
            "Wallpaper page: choose a picture and apply it to all PCs.".into(),
            Some(Tab::Wallpaper),
        ),
        (
            "Let students print",
            "Printers page: plug the printer into the server and install its software, then choose \
             it and click \"Share with the lab PCs\". Each PC adds it at its next restart."
                .into(),
            Some(Tab::Printers),
        ),
        (
            "Run your own script on the PCs",
            "Custom scripts page: add the .ps1, .cmd or .bat file and the files it needs, then \
             run it once on the PCs that are switched on."
                .into(),
            Some(Tab::CustomScripts),
        ),
        (
            "Add or replace a lab PC",
            format!(
                "On that PC, sign in as its local administrator and run \"{}\" from \
                 {software_root}\\JoinPC. The PCs page shows it after its restart.",
                config::JOIN_KIT_LAUNCHER
            ),
            Some(Tab::Pcs),
        ),
        (
            "Update Lab Manager itself",
            "Run the new LabManager-Setup.exe on the server. Settings, lists and installers \
             are kept."
                .into(),
            None,
        ),
    ]
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Help",
        "The setup guide, the scripts that do the work, and quick answers to everyday questions.",
    );
    let dir = install_dir().unwrap_or_default();
    let docs = dir.join("Docs");
    let scripts = dir.join("Scripts");
    let have_docs = docs.join(GUIDE_PDF).is_file();

    theme::card(
        ui,
        None,
        "Setup guide",
        "Every step Lab Manager does, explained, with the manual method and what to check.",
        |ui| {
            if !have_docs {
                theme::callout(
                    ui,
                    Tone::Warning,
                    &format!(
                        "The help files are not in {}. Install Lab Manager with \
                         LabManager-Setup.exe to get them.",
                        docs.display()
                    ),
                );
            }
            let mut target = None;
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, have_docs, "Open the setup guide (PDF)") {
                    target = Some(docs.join(GUIDE_PDF));
                }
                if theme::button(ui, have_docs, "Open it in Word or LibreOffice") {
                    target = Some(docs.join(GUIDE_DOCX));
                }
                if theme::button(ui, have_docs, "What's new in this version") {
                    target = Some(docs.join(RELEASE_NOTES));
                }
            });
            if let Some(path) = target {
                open(app, &path);
            }
        },
    );
    ui.add_space(theme::space::S);

    theme::card(ui, None, "How do I...", "", |ui| {
        let mut go = None;
        for (question, answer, tab) in how_to(&app.cfg.software_root) {
            ui.add_space(theme::space::S);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(question).strong());
                if let Some(tab) = tab {
                    if crate::theme::button(ui, true, "Go there") {
                        go = Some(tab);
                    }
                }
            });
            theme::hint(ui, &answer);
        }
        if let Some(tab) = go {
            app.show_tab(tab);
        }
    });
    ui.add_space(theme::space::S);

    theme::card(
        ui,
        None,
        "Files",
        "The PowerShell scripts are here for reading or running by hand. Lab Manager itself \
         always uses the copies built into it, so it never runs an outdated script.",
        |ui| {
            let mut target = None;
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, scripts.is_dir(), "Open the scripts folder") {
                    target = Some(scripts.clone());
                }
                if theme::button(ui, true, "Open the Software share") {
                    target = Some(PathBuf::from(&app.cfg.software_root));
                }
                if theme::button(ui, true, "Open the settings folder") {
                    target = config::app_settings_path().parent().map(Path::to_path_buf);
                }
            });
            if let Some(path) = target {
                open(app, &path);
            }
            theme::hint(
                ui,
                &format!(
                    "Lab Manager {} is in {}.",
                    env!("CARGO_PKG_VERSION"),
                    dir.display()
                ),
            );
        },
    );
    ui.add_space(theme::space::S);

    theme::card(
        ui,
        None,
        "Troubleshooting",
        "Lab Manager copies its scripts and settings to the share at every start. Do it again \
         here if a file on the share was deleted or changed by hand.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if theme::button(ui, true, "Copy scripts and settings to the share again") {
                    app.deploy_to_share();
                    app.reload_lists();
                }
                if theme::button(ui, true, "Open the logs folder") {
                    let path = app.cfg.log_root.clone();
                    crate::tabs::open_in_explorer(app, &path);
                }
            });
        },
    );
}

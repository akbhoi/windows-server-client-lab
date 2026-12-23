//! The Help page: the setup guide and the other files the installer puts next to the exe
//! (`<install folder>\Docs`, `<install folder>\Scripts`), and short answers to everyday
//! questions that point to the right page.

use crate::config;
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

/// Everyday questions: (question, answer, page that does it).
fn how_to(software_root: &str) -> [(&'static str, String, Option<Tab>); 11] {
    [
        (
            "Choose what the lab PCs show",
            "Class page, \"What the lab PCs show\": School screen (the school's name and logo, the \
             usual choice when no class runs), Class (buttons for the programs, websites and files) \
             or Windows desktop. A practical or an exam started below it comes first on the PCs \
             taking part. The name, the logo and the websites are in Settings."
                .into(),
            Some(Tab::Practical),
        ),
        (
            "Never show the Windows desktop when a PC starts",
            "PCs page: select one PC, press \"Start in Lab Client\" and restart it. Try it there \
             before you choose the others. \"Start with the desktop\" goes back. Without this the \
             desktop is seen for a moment at sign-in, before Lab Client covers it."
                .into(),
            Some(Tab::Pcs),
        ),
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
            "Install Windows updates every month",
            "Updates page: tick \"Start Windows updates by themselves once a month\", choose the \
             day and time and save. The Lab Manager service starts them, also when nobody is \
             signed in."
                .into(),
            Some(Tab::Updates),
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
    guide_card(app, ui, &dir.join("Docs"));
    ui.add_space(theme::space::S);
    how_to_card(app, ui);
    ui.add_space(theme::space::S);
    files_card(app, ui, &dir);
    ui.add_space(theme::space::S);
    troubleshooting_card(app, ui);
}

fn guide_card(app: &mut LabApp, ui: &mut Ui, docs: &Path) {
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
                crate::tabs::open_path(app, &path);
            }
        },
    );
}

fn how_to_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "How do I...",
        "Short answers to everyday tasks, with a button that opens the right page.",
        |ui| {
            let mut go = None;
            let items = how_to(&app.cfg.software_root);
            let go_label = format!("Go there {}", theme::icon::NEXT);
            for (idx, (question, answer, tab)) in items.into_iter().enumerate() {
                if idx > 0 {
                    ui.add_space(theme::space::XS);
                    ui.separator();
                    ui.add_space(theme::space::XS);
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(question)
                            .font(theme::semibold(theme::text::BODY))
                            .color(theme::INK),
                    );
                    if let Some(tab) = tab {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::button(ui, true, &go_label) {
                                go = Some(tab);
                            }
                        });
                    }
                });
                theme::hint(ui, &answer);
            }
            if let Some(tab) = go {
                app.show_tab(tab);
            }
        },
    );
}

fn files_card(app: &mut LabApp, ui: &mut Ui, dir: &Path) {
    let scripts = dir.join("Scripts");
    theme::card(
        ui,
        None,
        "Files",
        "The PowerShell scripts are here for reading or running by hand. Lab Manager itself \
         always uses the copies built into it, so it never runs an outdated script.",
        |ui| {
            let mut target = None;
            ui.horizontal_wrapped(|ui| {
                let scripts_label = format!("{} Open the scripts folder", theme::icon::FOLDER);
                if theme::button(ui, scripts.is_dir(), &scripts_label) {
                    target = Some(scripts.clone());
                }
                let share_label = format!("{} Open the Software share", theme::icon::FOLDER);
                if theme::button(ui, true, &share_label) {
                    target = Some(PathBuf::from(&app.cfg.software_root));
                }
                let cfg_label = format!("{} Open the settings folder", theme::icon::FOLDER);
                if theme::button(ui, true, &cfg_label) {
                    target = config::app_settings_path().parent().map(Path::to_path_buf);
                }
            });
            if let Some(path) = target {
                crate::tabs::open_path(app, &path);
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
}

fn troubleshooting_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Troubleshooting",
        "Lab Manager copies its scripts and settings to the share at every start. Do it again \
         here if a file on the share was deleted or changed by hand.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let copy_label = format!(
                    "{} Copy scripts and settings to the share again",
                    theme::icon::REFRESH
                );
                if theme::button(ui, true, &copy_label) {
                    app.deploy_to_share();
                    app.reload_lists();
                }
                let logs_label = format!("{} Open the logs folder", theme::icon::FOLDER);
                if theme::button(ui, true, &logs_label) {
                    let path = app.cfg.log_root.clone();
                    crate::tabs::open_in_explorer(app, &path);
                }
            });
        },
    );
}

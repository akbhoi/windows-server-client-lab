//! Choosing installer files instead of copying them by hand: the teacher picks an .msi or
//! .exe (or a program's .zip, such as Apache NetBeans), `Import-LabInstaller.ps1` copies it into the Software share under the name the
//! software list expects and reads its version, and the result updates the list (Lowest
//! version, and the name fields for a new program), so the PCs update at their next restart.

use crate::config::{self, AppEntry, SoftwareList};
use crate::runner::{ps_quote, LineKind, TaskKind};
use crate::theme;
use crate::validate::is_share_relative_path;
use crate::LabApp;
use eframe::egui::{self, Ui};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The last line of Import-LabInstaller.ps1's output.
pub const RESULT_PREFIX: &str = "LABINSTALLER:";
/// The name "Add program" gives a new entry; replaced by the installer's product name.
pub const NEW_PROGRAM: &str = "New program";
const MSI_SILENT: &str = "/qn /norestart";

/// What Import-LabInstaller.ps1 reports.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Imported {
    pub file: String,
    pub version: String,
    pub product_name: String,
    pub kind: String,
}

/// The software-list entry a running import is for.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportTarget {
    pub index: usize,
    pub name: String,
}

pub fn parse_result(output: &[String]) -> Result<Imported, String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.starts_with(RESULT_PREFIX))
        .ok_or("the result line is missing")?;
    serde_json::from_str(&line[RESULT_PREFIX.len()..]).map_err(|e| e.to_string())
}

/// The Windows Open dialog for an .msi or .exe installer, or a program's .zip.
pub fn pick_installer(title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Installer (.msi, .exe, .zip)", &["msi", "exe", "zip"])
            .pick_file()
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// A folder name for a new program: its name, or the first word of the installer's file
/// name when the entry still has the "New program" name (LibreOffice_25.2.msi -> LibreOffice).
fn folder_for(name: &str, source: &Path) -> String {
    let name = name.trim();
    let base = if name.is_empty() || name == NEW_PROGRAM {
        source
            .file_stem()
            .map(|s| {
                s.to_string_lossy()
                    .chars()
                    .take_while(char::is_ascii_alphabetic)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        name.to_string()
    };
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        "Programs".into()
    } else {
        clean.to_string()
    }
}

/// Where in the Software share the chosen installer goes: the entry's own "Installer file"
/// (so the PCs keep finding it), with the extension changed if an .exe is replaced by an
/// .msi or the other way round; for a new program, `<folder>\<file name>`.
pub fn destination(entry: &AppEntry, source: &Path) -> Result<String, String> {
    let source_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = extension(&source_name);
    if ext != "msi" && ext != "exe" && ext != "zip" {
        return Err(format!(
            "{source_name}: choose an .msi or .exe installer, or a .zip."
        ));
    }
    let current = entry.file.trim();
    if current.is_empty() {
        return Ok(format!(
            "{}\\{source_name}",
            folder_for(&entry.name, source)
        ));
    }
    if !is_share_relative_path(current) {
        return Err(format!(
            "\"{current}\" is not a path inside the Software share. Correct the Installer file \
             field (for example LibreOffice\\libreoffice.msi) or clear it, then choose again."
        ));
    }
    if extension(current) == ext {
        return Ok(current.to_string());
    }
    let stem_end = current
        .rfind('.')
        .filter(|&dot| !current[dot..].contains(['\\', '/']));
    Ok(match stem_end {
        Some(dot) => format!("{}.{ext}", &current[..dot]),
        None => format!("{current}.{ext}"),
    })
}

/// "LibreOffice 25.2.1.2 (x64)" -> "LibreOffice": trailing words with digits are versions
/// or platforms, which change with every update. The first word is always kept.
pub fn base_name(product: &str) -> String {
    let mut words: Vec<&str> = product.split_whitespace().collect();
    while words.len() > 1
        && words
            .last()
            .is_some_and(|w| w.chars().any(|c| c.is_ascii_digit()))
    {
        words.pop();
    }
    words.join(" ")
}

/// The default folder a .zip is unpacked into: Program Files\<its folder on the share>
/// (`NetBeans\netbeans-bin.zip` -> `%ProgramFiles%\NetBeans`), which matches the usual
/// Allowed programs rule for that program.
fn zip_folder(file: &str) -> String {
    let folder = file
        .split(['\\', '/'])
        .find(|p| !p.is_empty() && !p.contains('.'))
        .unwrap_or("Programs");
    format!("%ProgramFiles%\\{folder}")
}

/// True when the install options already name a folder directly in Program Files, as the
/// startup script needs for a .zip.
fn is_zip_folder(args: &str) -> bool {
    // The startup script accepts / for \ and a trailing slash (GetFullPath, TrimEnd).
    let normalized = args.replace('/', "\\");
    let rest = normalized
        .trim()
        .trim_matches('"')
        .strip_prefix("%ProgramFiles%\\")
        .unwrap_or("")
        .trim_end_matches('\\');
    !rest.is_empty() && !rest.contains(['\\', '%', '"'])
}

/// Asks for an installer and copies it into the share for the program at `index`.
/// `with_folder` also copies everything next to it (installers that need their own files).
pub fn choose_and_import(app: &mut LabApp, index: usize, with_folder: bool) {
    let Some(entry) = app
        .software
        .as_ref()
        .and_then(|l| l.apps.get(index))
        .cloned()
    else {
        return;
    };
    let title = if with_folder {
        format!(
            "{}: choose the installer (its whole folder is copied)",
            entry.name
        )
    } else {
        format!("{}: choose the installer", entry.name)
    };
    let Some(source) = pick_installer(&title) else {
        return;
    };
    let file = match destination(&entry, &source) {
        Ok(file) => file,
        Err(e) => {
            app.note(LineKind::Error, e);
            return;
        }
    };
    if !entry.file.trim().is_empty() && file != entry.file.trim() {
        app.note(
            LineKind::Warning,
            format!(
                "{}: the installer type changed, so the file becomes {file}. Check the silent \
                 install options: .msi and .exe installers take different ones.",
                entry.name
            ),
        );
    }
    let mut args = format!(
        "-Source {} -Destination {}",
        ps_quote(&source.to_string_lossy()),
        ps_quote(&file)
    );
    if with_folder {
        args.push_str(" -WithFolder");
    }
    let mut task = app.script_task(
        &format!("Copy the {} installer to the share", entry.name),
        "Import-LabInstaller.ps1",
        &args,
    );
    task.kind = TaskKind::Installer;
    app.importing = Some(ImportTarget {
        index,
        name: entry.name,
    });
    app.start(task);
}

/// Fills the entry in from what the import found. Returns the messages for the output panel.
pub fn apply(entry: &mut AppEntry, imported: &Imported) -> Vec<(LineKind, String)> {
    let mut notes = Vec::new();
    entry.file.clone_from(&imported.file);
    let product = base_name(&imported.product_name);
    let is_new = entry.name.trim().is_empty() || entry.name == NEW_PROGRAM;
    if is_new && !product.is_empty() {
        entry.name.clone_from(&product);
    }
    if entry.match_pattern.trim().is_empty() && !product.is_empty() {
        entry.match_pattern = format!("{product}*");
    }
    if entry.args.trim().is_empty() && imported.kind == "msi" {
        entry.args = MSI_SILENT.into();
    }
    if imported.kind == "zip" && !is_zip_folder(&entry.args) {
        // A .zip is unpacked by the startup script into the folder in the options, directly in
        // Program Files; installer switches left from an .exe or .msi make no sense for it.
        entry.args = zip_folder(&entry.file);
        notes.push((
            LineKind::Info,
            format!(
                "{}: the PCs unpack this .zip into {} (Silent install options) and list it in \
                 Installed apps as \"{}\". Its folder must be allowed on the Allowed programs page.",
                entry.name, entry.args, entry.name
            ),
        ));
    }
    if imported.version.is_empty() {
        notes.push((
            LineKind::Warning,
            format!(
                "{}: the installer has no version number. Type the version shown in Settings > \
                 Apps > Installed apps into Lowest version.",
                entry.name
            ),
        ));
    } else {
        entry.version.clone_from(&imported.version);
        notes.push((
            LineKind::Success,
            format!(
                "{}: version {} is on the share. Lowest version is now {}, so every PC with an \
                 older version installs it at its next restart.",
                entry.name, imported.version, imported.version
            ),
        ));
    }
    if imported.kind == "exe" {
        notes.push((
            LineKind::Info,
            format!(
                "{}: for an .exe, check on one PC that Settings > Apps > Installed apps shows the \
                 same version ({}). If it shows another number, type that one into Lowest version \
                 and save, or the PCs reinstall it at every start.",
                entry.name, imported.version
            ),
        ));
        if entry.args.trim().is_empty() {
            notes.push((
                LineKind::Warning,
                format!(
                    "{}: type the silent install options for this .exe (see the program's \
                     documentation), then save.",
                    entry.name
                ),
            ));
        }
    }
    if !entry.enabled {
        notes.push((
            LineKind::Info,
            format!(
                "{} is paused: tick it in the list and save to install it on the PCs.",
                entry.name
            ),
        ));
    }
    notes
}

/// Called when Import-LabInstaller.ps1 has finished successfully.
pub fn finished(app: &mut LabApp, target: &ImportTarget, output: &[String]) {
    let imported = match parse_result(output) {
        Ok(imported) => imported,
        Err(e) => {
            app.note(
                LineKind::Error,
                format!("Could not read the installer details: {e}"),
            );
            return;
        }
    };
    let Some(list) = app.software.as_mut() else {
        return;
    };
    // The list may have been edited while the file was copied: find the entry again.
    let index = if list
        .apps
        .get(target.index)
        .is_some_and(|e| e.name == target.name)
    {
        Some(target.index)
    } else {
        list.apps.iter().position(|e| e.name == target.name)
    };
    let Some(entry) = index.and_then(|i| list.apps.get_mut(i)) else {
        app.note(
            LineKind::Warning,
            format!(
                "\"{}\" is no longer in the software list; the installer was copied to {}.",
                target.name, imported.file
            ),
        );
        return;
    };
    for (kind, text) in apply(entry, &imported) {
        app.note(kind, text);
    }
    crate::tabs::save_software(app);
}

/// One line about the installer on the share: whether it is there, its size and age.
#[allow(clippy::cast_precision_loss)]
pub fn file_state(root: &str, file: &str) -> (bool, String) {
    if file.trim().is_empty() {
        return (false, "No installer chosen yet.".into());
    }
    let path = Path::new(root).join(file);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {
            let size = meta.len() as f64 / (1024.0 * 1024.0);
            let age = meta
                .modified()
                .ok()
                .and_then(|m| SystemTime::now().duration_since(m).ok())
                .map(|d| match d.as_secs() / 86_400 {
                    0 => "copied today".to_string(),
                    1 => "copied yesterday".to_string(),
                    days => format!("copied {days} days ago"),
                })
                .unwrap_or_default();
            (true, format!("{} ({size:.1} MB, {age})", file.trim()))
        }
        _ => (false, format!("Missing: {}", file.trim())),
    }
}

/// The "Installer on the share" box of the Software page, for the selected program.
pub fn share_box(app: &mut LabApp, ui: &mut Ui, index: usize) {
    let Some(entry) = app.software.as_ref().and_then(|l| l.apps.get(index)) else {
        return;
    };
    let (present, text) = file_state(&app.cfg.software_root, &entry.file);
    let busy = app.runner.is_busy();
    let (one, folder) = if present {
        (
            format!(
                "{} Update: choose the new installer...",
                theme::icon::UPLOAD
            ),
            format!("{} Update with its folder...", theme::icon::FOLDER),
        )
    } else {
        (
            format!("{} Choose the installer file...", theme::icon::UPLOAD),
            format!("{} Choose it with its folder...", theme::icon::FOLDER),
        )
    };
    let mut clicked = None;
    ui.add_space(theme::space::S);
    theme::card(ui, None, "Installer on the share", "", |ui| {
        theme::status_line(ui, present, &text);
        ui.add_space(theme::space::XS);
        ui.horizontal_wrapped(|ui| {
            if theme::primary_button(ui, !busy, &one) {
                clicked = Some(false);
            }
            if theme::button(ui, !busy, &folder) {
                clicked = Some(true);
            }
        });
        theme::hint(
            ui,
            "Lab Manager copies the file into the share with the right name, keeps the old one \
             in the Previous folder, sets Lowest version and saves the list. Use \"with its \
             folder\" for installers that need the other files next to them (for example Office).",
        );
    });
    if let Some(with_folder) = clicked {
        choose_and_import(app, index, with_folder);
    }
}

/// Setup step 5: every installer in the software list, with a button to copy it in.
pub fn checklist(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let defaults;
    let (list, editable): (&SoftwareList, bool) = match &app.software {
        Some(list) => (list, true),
        None => {
            defaults = serde_json::from_str::<SoftwareList>(config::DEFAULT_SOFTWARE_JSON)
                .unwrap_or_default();
            (&defaults, false)
        }
    };
    let rows: Vec<(usize, String, bool, String)> = list
        .apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.enabled)
        .map(|(i, a)| {
            let (present, text) = file_state(&app.cfg.software_root, &a.file);
            (i, a.name.clone(), present, text)
        })
        .collect();
    let mut chosen = None;
    egui::Grid::new("installer-checklist")
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            for (i, name, present, text) in &rows {
                theme::status_line(ui, *present, &format!("{name}: {text}"));
                let label = if *present { "Update..." } else { "Choose..." };
                if theme::button(ui, editable && !busy, label) {
                    chosen = Some(*i);
                }
                ui.end_row();
            }
        });
    if editable {
        theme::hint(
            ui,
            "Choose... copies an installer you downloaded into the share with the right name. \
             For installers that need their other files, use the Software page (\"with its folder\").",
        );
    } else {
        theme::hint(ui, "Run step 5 first; then choose the installers here.");
    }
    if let Some(index) = chosen {
        choose_and_import(app, index, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, file: &str) -> AppEntry {
        AppEntry {
            name: name.into(),
            file: file.into(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_the_result_line() {
        let output = vec![
            "Copying ...".to_string(),
            r#"LABINSTALLER:{"File":"LibreOffice\\libreoffice.msi","Version":"25.2.1.2","ProductName":"LibreOffice 25.2.1.2","Kind":"msi"}"#.to_string(),
        ];
        let imported = parse_result(&output).unwrap();
        assert_eq!(imported.file, r"LibreOffice\libreoffice.msi");
        assert_eq!(imported.version, "25.2.1.2");
        assert_eq!(imported.kind, "msi");
        assert!(parse_result(&["no result".to_string()]).is_err());
    }

    #[test]
    fn destination_keeps_the_expected_name() {
        // Built with the native separator: on Linux a backslash is part of the file name.
        let chosen = |file: &str| Path::new("Downloads").join(file);
        let source = &chosen("LibreOffice_25.2.1_Win_x86-64.msi");
        let existing = entry("LibreOffice", r"LibreOffice\libreoffice.msi");
        assert_eq!(
            destination(&existing, source).unwrap(),
            r"LibreOffice\libreoffice.msi"
        );
        let new = entry(NEW_PROGRAM, "");
        assert_eq!(
            destination(&new, source).unwrap(),
            r"LibreOffice\LibreOffice_25.2.1_Win_x86-64.msi"
        );
        let named = entry("Notepad++", "");
        assert_eq!(
            destination(&named, &chosen("npp.8.7.Installer.x64.exe")).unwrap(),
            r"Notepad\npp.8.7.Installer.x64.exe"
        );
        let exe_now = entry("NetBeans", r"NetBeans\netbeans-setup.exe");
        assert_eq!(
            destination(&exe_now, &chosen("netbeans.msi")).unwrap(),
            r"NetBeans\netbeans-setup.msi"
        );
        assert!(destination(&existing, &chosen("readme.txt")).is_err());
        assert!(destination(&entry("X", r"..\x.msi"), source).is_err());
        assert_eq!(
            destination(&exe_now, &chosen("netbeans-29-bin.zip")).unwrap(),
            r"NetBeans\netbeans-setup.zip"
        );
        assert!(destination(&exe_now, &chosen("netbeans.tar.gz")).is_err());
        assert!(destination(&entry("X", r"C:\x.msi"), source).is_err());
    }

    #[test]
    fn new_programs_are_filled_from_the_msi() {
        let mut new = entry(NEW_PROGRAM, "");
        let imported = Imported {
            file: r"Java\temurin.msi".into(),
            version: "21.0.5.11".into(),
            product_name: "Eclipse Temurin JDK with Hotspot 21.0.5+11 (x64)".into(),
            kind: "msi".into(),
        };
        apply(&mut new, &imported);
        assert_eq!(new.name, "Eclipse Temurin JDK with Hotspot");
        assert_eq!(new.match_pattern, "Eclipse Temurin JDK with Hotspot*");
        assert_eq!(new.args, MSI_SILENT);
        assert_eq!(new.version, "21.0.5.11");
        assert_eq!(new.file, r"Java\temurin.msi");

        let mut existing = AppEntry {
            name: "LibreOffice".into(),
            match_pattern: "LibreOffice*".into(),
            args: "/qn ALLUSERS=1".into(),
            version: "24.8".into(),
            ..entry("", r"LibreOffice\libreoffice.msi")
        };
        apply(
            &mut existing,
            &Imported {
                file: r"LibreOffice\libreoffice.msi".into(),
                version: "25.2.1.2".into(),
                product_name: "LibreOffice 25.2.1.2".into(),
                kind: "msi".into(),
            },
        );
        assert_eq!(existing.name, "LibreOffice");
        assert_eq!(existing.args, "/qn ALLUSERS=1");
        assert_eq!(existing.version, "25.2.1.2");
        assert_eq!(base_name("7-Zip 24.08 (x64)"), "7-Zip");
    }

    #[test]
    fn zip_entries_get_a_program_files_folder() {
        let mut netbeans = entry("Apache NetBeans", r"NetBeans\netbeans-setup.zip");
        netbeans.args = "--silent --javahome \"{JAVA_HOME}\"".into();
        let notes = apply(
            &mut netbeans,
            &Imported {
                file: r"NetBeans\netbeans-setup.zip".into(),
                version: "29".into(),
                product_name: String::new(),
                kind: "zip".into(),
            },
        );
        assert_eq!(netbeans.args, r"%ProgramFiles%\NetBeans");
        assert_eq!(netbeans.version, "29");
        assert_eq!(netbeans.name, "Apache NetBeans");
        assert!(notes.iter().any(|(_, n)| n.contains("unpack")));
        assert!(is_zip_folder(r"%ProgramFiles%\NetBeans"));
        assert!(is_zip_folder(r#""%ProgramFiles%\NetBeans""#));
        assert!(is_zip_folder(r"%ProgramFiles%\NetBeans\"));
        assert!(is_zip_folder(r"%ProgramFiles%/NetBeans"));
        assert!(is_zip_folder(r"%ProgramFiles%/NetBeans/"));
        assert!(!is_zip_folder(r"%ProgramFiles%\"));
        assert!(!is_zip_folder(r"%ProgramFiles%\A\B"));
        assert!(!is_zip_folder(r"C:\Tools"));
        assert!(!is_zip_folder("/qn /norestart"));
        assert_eq!(zip_folder("Tools/x.zip"), r"%ProgramFiles%\Tools");
    }
}

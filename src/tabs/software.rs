//! The Software tab: programs to install, programs to remove and Windows Store apps to remove.

use super::{lists_problem, new_builtins_note, office, rapid_typing};
use crate::config::{self, AppEntry, RemoveEntry, WindowsAppEntry};
use crate::runner::LineKind;
use crate::theme::{self, BarAction, Tone};
use crate::validate;
use crate::{installers, LabApp, Tab};
use eframe::egui::{self, RichText, Ui};

pub fn software(app: &mut LabApp, ui: &mut Ui) {
    theme::page_header(
        ui,
        "Software on the lab PCs",
        "Each PC checks these lists at every start and installs, updates or removes programs from \
         the Software share.",
    );
    lists_problem(app, ui);
    let Some(list) = app.software.as_ref() else {
        return;
    };
    let labels = [
        format!("Programs to install ({})", list.apps.len()),
        format!("Programs to remove ({})", list.remove.len()),
        format!("Windows apps to remove ({})", list.windows_apps.len()),
    ];
    new_builtins_note(
        ui,
        app.new_builtins.0,
        "programs and Windows apps to remove",
    );
    let changes = software_changes(app);
    match theme::save_bar(ui, "Save the software list", changes > 0, changes) {
        Some(BarAction::Save) => save_software(app),
        Some(BarAction::Undo) => {
            app.software.clone_from(&app.software_saved);
            app.new_builtins.0 = 0;
        }
        None => {}
    }
    theme::tabs(ui, &labels, &mut app.software_tab);
    theme::two_columns(ui, |ui, column| match (app.software_tab, column) {
        (0, 0) => install_list(app, ui),
        (0, _) => {
            install_details(app, ui);
            let selected = app.software_selected;
            installers::share_box(app, ui, selected);
        }
        (1, 0) => remove_list(app, ui),
        (1, _) => remove_details(app, ui),
        (_, 0) => windows_apps_list(app, ui),
        _ => windows_app_details(app, ui),
    });
    ui.horizontal_wrapped(|ui| {
        theme::hint(
            ui,
            "Each PC installs, updates and removes programs at its next restart.",
        );
        if theme::button(ui, true, "Restart PCs on the PCs page") {
            app.switch_tab(Tab::Pcs);
        }
    });
    ui.add_space(theme::space::M);
    office(app, ui);
    rapid_typing(app, ui);
}

/// Changes between the saved software list and the one on the page.
pub(crate) fn software_changes(app: &LabApp) -> usize {
    match (&app.software_saved, &app.software) {
        (Some(saved), Some(now)) => {
            theme::change_count(&saved.apps, &now.apps)
                + theme::change_count(&saved.remove, &now.remove)
                + theme::change_count(&saved.windows_apps, &now.windows_apps)
        }
        (None, Some(_)) => 1,
        _ => 0,
    }
}

fn install_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Installed on every PC, in this order",
        "Untick a program to pause it: the PCs then leave it as it is. Click a row to edit it.",
        |ui| {
            for (i, entry) in list.apps.iter_mut().enumerate() {
                let version = match entry.version.trim() {
                    "" | "0" => "any version".to_string(),
                    v => format!("{v} or newer"),
                };
                let row = theme::TickRow {
                    name: &entry.name,
                    note: &version,
                    selectable: true,
                    selected: app.software_selected == i,
                    ..Default::default()
                }
                .show(ui, &mut entry.enabled);
                if row.clicked || row.toggled {
                    app.software_selected = i;
                }
            }
            ui.add_space(theme::space::S);
            install_list_buttons(list, &mut app.software_selected, ui);
            theme::hint(
                ui,
                "Deleting a program here also adds it to Programs to remove, so the PCs uninstall it.",
            );
        },
    );
}

fn install_list_buttons(list: &mut config::SoftwareList, selected: &mut usize, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if theme::button(ui, true, &format!("{} Add program", theme::icon::ADD)) {
            list.apps.push(AppEntry {
                name: installers::NEW_PROGRAM.into(),
                enabled: false,
                version: "0".into(),
                ..Default::default()
            });
            *selected = list.apps.len() - 1;
        }
        let i = *selected;
        let has = i < list.apps.len();
        if theme::button(ui, has && i > 0, "Move up") {
            list.apps.swap(i, i - 1);
            *selected -= 1;
        }
        if theme::button(ui, has && i + 1 < list.apps.len(), "Move down") {
            list.apps.swap(i, i + 1);
            *selected += 1;
        }
        if theme::button(ui, has, "Delete (PCs uninstall it)") {
            let removed = list.apps.remove(i);
            let pattern = removed.match_pattern.trim();
            if !pattern.is_empty()
                && pattern != "*"
                && !list
                    .remove
                    .iter()
                    .any(|r| r.match_pattern == removed.match_pattern)
            {
                list.remove.push(RemoveEntry {
                    name: removed.name,
                    enabled: true,
                    match_pattern: removed.match_pattern,
                    ..Default::default()
                });
            }
            *selected = i.saturating_sub(1);
        }
    });
}

/// A label and a field in a details grid.
fn grid_field(ui: &mut Ui, label: &str, value: &mut String, tip: &str) -> egui::Response {
    ui.label(label);
    let mut response = ui.add(theme::field(value, theme::FIELD_SHORT + 20.0));
    if !tip.is_empty() {
        response = response.on_hover_text(tip);
    }
    ui.end_row();
    response
}

fn details_grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([10.0, 7.0])
        .min_col_width(170.0)
        .show(ui, add);
}

/// The editor for the selected program to install.
fn install_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.apps.get_mut(app.software_selected) else {
            theme::hint(ui, "Select a program on the left to edit it.");
            return;
        };
        details_grid(ui, "app-edit", |ui| {
            grid_field(ui, "Name", &mut entry.name, "");
            grid_field(
                ui,
                "Lowest version",
                &mut entry.version,
                "0 = any version. PCs with an older version update at their next restart. \
                 Choosing an installer below fills this in.",
            );
            grid_field(
                ui,
                "Installer file",
                &mut entry.file,
                "Path inside the Software share, e.g. Java\\temurin-jdk25.msi",
            );
        });
        theme::disclosure(
            ui,
            "app-edit-advanced",
            "Advanced: how it is installed and recognised",
            |ui| {
                details_grid(ui, "app-edit-advanced-grid", |ui| {
                    grid_field(
                        ui,
                        "Name in Installed apps",
                        &mut entry.match_pattern,
                        "Pattern for the name in Settings > Apps > Installed apps. * = anything.",
                    );
                    grid_field(ui, "Silent install options", &mut entry.args, "");
                    grid_field(ui, "Run afterwards", &mut entry.after_file, "");
                    grid_field(ui, "with options", &mut entry.after_args, "");
                });
                theme::hint(
                    ui,
                    "{SHARE} = the Software share, {JAVA_HOME} = the Java folder; \
                     %ProgramFiles% and similar are filled in on each PC.",
                );
            },
        );
        if entry.match_pattern.contains("Temurin") {
            theme::hint(
                ui,
                "Java: download the Eclipse Temurin JDK .msi for Windows x64 from adoptium.net \
                 (version 25, LTS), then choose it under \"Installer on the share\".",
            );
        }
        ui.add_space(theme::space::S);
        theme::callout(
            ui,
            Tone::Info,
            "New program? Also allow its folder on the Allowed programs page, or students cannot \
             open it.",
        );
    });
}

/// What a name typed into the remove list's add box becomes, or why it cannot be added.
fn check_new_removal(list: &config::SoftwareList, input: &str) -> Result<String, String> {
    let name = input.trim();
    if name.is_empty() {
        return Err(String::new());
    }
    if name.chars().all(|c| c == '*') {
        return Err("Type a program's name, not only *.".into());
    }
    if let Some(r) = list
        .remove
        .iter()
        .find(|r| r.match_pattern.eq_ignore_ascii_case(name))
    {
        return Err(format!("{} is already in this list.", r.name));
    }
    Ok(format!(
        "Removes every program called \"{name}\" in Settings > Apps > Installed apps. Use * for \
         any text, e.g. Adobe Acrobat*."
    ))
}

fn remove_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Removed from every PC",
        "Untick a program to keep it on the PCs without deleting it from this list.",
        |ui| {
            let check = check_new_removal(list, &app.software_remove_input);
            let ok = check.as_deref().map_err(String::as_str);
            let hint = "Name in Installed apps, e.g. Google Chrome";
            if theme::add_box(ui, &mut app.software_remove_input, hint, ok) {
                let name = app.software_remove_input.trim().to_string();
                list.remove.push(RemoveEntry {
                    name: name.trim_end_matches('*').trim().to_string(),
                    enabled: true,
                    match_pattern: name,
                    ..Default::default()
                });
                app.software_remove_input.clear();
                app.software_remove_selected = list.remove.len() - 1;
            }
            ui.add_space(theme::space::S);
            remove_list_rows(list, &mut app.software_remove_selected, ui);
        },
    );
}

fn remove_list_rows(list: &mut config::SoftwareList, selected: &mut usize, ui: &mut Ui) {
    let config::SoftwareList { apps, remove, .. } = list;
    let mut delete = None;
    for (i, entry) in remove.iter_mut().enumerate() {
        let conflict = entry.enabled
            && apps.iter().any(|a| {
                a.enabled && config::patterns_overlap(&a.match_pattern, &entry.match_pattern)
            });
        let note = if entry.features.is_empty() {
            entry.match_pattern.clone()
        } else {
            format!("{}  + Windows features", entry.match_pattern)
        };
        let row = theme::TickRow {
            name: &entry.name,
            note: &note,
            selectable: true,
            selected: *selected == i,
            problem: conflict.then_some("also in Programs to install"),
            remove: Some("Delete from this list (the PCs then leave the program alone)"),
            ..Default::default()
        }
        .show(ui, &mut entry.enabled);
        if row.clicked || row.toggled {
            *selected = i;
        }
        if row.removed {
            delete = Some(i);
        }
    }
    for entry in remove.iter().filter(|r| !r.enabled) {
        if let Some(app_entry) = apps
            .iter()
            .find(|a| a.enabled && config::patterns_overlap(&a.match_pattern, &entry.match_pattern))
        {
            theme::hint(
                ui,
                &format!(
                    "{} can only be ticked once \"{}\" is no longer installed: change or \
                     untick it in Programs to install first.",
                    entry.name, app_entry.name
                ),
            );
        }
    }
    if let Some(i) = delete {
        remove.remove(i);
        *selected = (*selected).min(remove.len().saturating_sub(1));
    }
    if remove.is_empty() {
        theme::empty_state(
            ui,
            theme::icon::SOFTWARE,
            "Nothing is removed from the PCs. Add a program above.",
        );
    }
}

/// The editor for the selected program to remove.
fn remove_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.remove.get_mut(app.software_remove_selected) else {
            theme::hint(ui, "Select a program on the left to edit it.");
            return;
        };
        let mut features = entry.features.join(", ");
        details_grid(ui, "remove-edit", |ui| {
            grid_field(ui, "Name", &mut entry.name, "");
            grid_field(
                ui,
                "Name in Installed apps",
                &mut entry.match_pattern,
                "Pattern for the name in Settings > Apps > Installed apps. * = anything.",
            );
            grid_field(
                ui,
                "Uninstall options",
                &mut entry.uninstall_args,
                "Only for an .exe uninstaller without a silent mode of its own, e.g. \
                 --force-uninstall for Google Chrome. .msi programs need none.",
            );
            if grid_field(
                ui,
                "Windows features to turn off",
                &mut features,
                "Names as Get-WindowsOptionalFeature shows them, separated by commas.",
            )
            .changed()
            {
                entry.features = validate::split_list(&features);
            }
        });
        if !entry.features.is_empty() {
            theme::hint(
                ui,
                "The PCs turn these Windows features off once, when they are on; the change \
                 finishes at the PC's next restart.",
            );
        }
        if entry
            .features
            .iter()
            .any(|f| f.eq_ignore_ascii_case("VirtualMachinePlatform"))
        {
            ui.add_space(theme::space::S);
            theme::callout(
                ui,
                Tone::Warning,
                "VirtualMachinePlatform is also used by Windows Sandbox, Android apps and other \
                 virtual machines: turning it off stops those too.",
            );
        }
    });
}

/// What a package name typed into the Windows apps add box becomes, or why it cannot be added.
fn check_new_windows_app(list: &config::SoftwareList, input: &str) -> Result<String, String> {
    let name = input.trim();
    if name.is_empty() {
        return Err(String::new());
    }
    if !validate::is_windows_app_name(name) {
        return Err(
            "Type the package name as Get-AppxPackage shows it, e.g. Microsoft.BingNews \
             (letters, digits, . - _ and * only)."
                .into(),
        );
    }
    if config::is_kept_windows_app(name) {
        return Err("The lab needs this app: it is always kept.".into());
    }
    if let Some(w) = list
        .windows_apps
        .iter()
        .find(|w| w.packages.iter().any(|p| config::patterns_overlap(p, name)))
    {
        return Err(format!("Already covered by \"{}\".", w.name));
    }
    Ok(format!(
        "Removes the Store app \"{name}\" for every user and from new profiles. * = any text."
    ))
}

/// The muted text after a Windows apps entry: its first name and how many more.
fn windows_app_note(entry: &WindowsAppEntry) -> String {
    let names: Vec<&str> = entry
        .packages
        .iter()
        .chain(&entry.capabilities)
        .chain(&entry.features)
        .map(String::as_str)
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, rest @ ..] => format!("{first} + {} more", rest.len()),
    }
}

fn windows_apps_list(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(
        ui,
        None,
        "Windows apps removed from every PC",
        "Apps that come with Windows and the lab does not need. Untick a line to keep those \
         apps on the PCs.",
        |ui| {
            let check = check_new_windows_app(list, &app.software_winapp_input);
            let ok = check.as_deref().map_err(String::as_str);
            let hint = "Store app package name, e.g. Microsoft.BingNews";
            if theme::add_box(ui, &mut app.software_winapp_input, hint, ok) {
                let name = app.software_winapp_input.trim().to_string();
                list.windows_apps.push(WindowsAppEntry {
                    name: name.clone(),
                    enabled: true,
                    packages: vec![name],
                    ..Default::default()
                });
                app.software_winapp_input.clear();
                app.software_winapp_selected = list.windows_apps.len() - 1;
            }
            ui.add_space(theme::space::S);
            let mut delete = None;
            for (i, entry) in list.windows_apps.iter_mut().enumerate() {
                let note = windows_app_note(entry);
                let row = theme::TickRow {
                    name: &entry.name,
                    note: &note,
                    selectable: true,
                    selected: app.software_winapp_selected == i,
                    remove: Some("Delete from this list (the PCs then leave these apps alone)"),
                    ..Default::default()
                }
                .show(ui, &mut entry.enabled);
                if row.clicked || row.toggled {
                    app.software_winapp_selected = i;
                }
                if row.removed {
                    delete = Some(i);
                }
            }
            if let Some(i) = delete {
                list.windows_apps.remove(i);
                app.software_winapp_selected = app
                    .software_winapp_selected
                    .min(list.windows_apps.len().saturating_sub(1));
            }
            if list.windows_apps.is_empty() {
                theme::empty_state(
                    ui,
                    theme::icon::SOFTWARE,
                    "No Windows apps are removed. Add a package name above.",
                );
            }
        },
    );
}

/// The editor for the selected Windows apps entry, and the apps the lab always keeps.
fn windows_app_details(app: &mut LabApp, ui: &mut Ui) {
    let Some(list) = app.software.as_mut() else {
        return;
    };
    theme::card(ui, None, "Details", "", |ui| {
        let Some(entry) = list.windows_apps.get_mut(app.software_winapp_selected) else {
            theme::hint(ui, "Select a line on the left to edit it.");
            return;
        };
        windows_app_editor(entry, ui);
    });
    ui.add_space(theme::space::S);
    theme::callout(
        ui,
        Tone::Warning,
        "Unticking a line later stops the removal but does not bring the apps back: the Store is \
         closed on the lab PCs, so a removed app has to be reinstalled by hand.",
    );
    ui.add_space(theme::space::S);
    kept_windows_apps_card(ui);
}

fn windows_app_editor(entry: &mut WindowsAppEntry, ui: &mut Ui) {
    let mut packages = entry.packages.join(", ");
    let mut capabilities = entry.capabilities.join(", ");
    let mut features = entry.features.join(", ");
    details_grid(ui, "winapp-edit", |ui| {
        grid_field(ui, "Name", &mut entry.name, "");
        if grid_field(
            ui,
            "Store apps",
            &mut packages,
            "Package names as Get-AppxPackage shows them (Name), separated by commas. \
             * = any text.",
        )
        .changed()
        {
            entry.packages = validate::split_list(&packages);
        }
        if grid_field(
            ui,
            "Optional features",
            &mut capabilities,
            "Names as Get-WindowsCapability shows them, without the ~~~~ part, separated by \
             commas (Settings > System > Optional features).",
        )
        .changed()
        {
            entry.capabilities = validate::split_list(&capabilities);
        }
        if grid_field(
            ui,
            "Windows features to turn off",
            &mut features,
            "Names as Get-WindowsOptionalFeature shows them, separated by commas.",
        )
        .changed()
        {
            entry.features = validate::split_list(&features);
        }
    });
    let all: Vec<&str> = entry
        .packages
        .iter()
        .chain(&entry.capabilities)
        .chain(&entry.features)
        .map(String::as_str)
        .collect();
    if all.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for name in &all {
                ui.label(
                    RichText::new(*name)
                        .monospace()
                        .color(theme::MUTED)
                        .size(theme::text::SMALL),
                );
            }
        });
        ui.add_space(theme::space::S);
    }
    if entry.one_drive {
        theme::hint(
            ui,
            "OneDrive: the PCs also uninstall the copy in Program Files, stop new profiles \
             (the student's) installing it at sign-in, and turn it off by policy, so a copy \
             an administrator already has stops syncing.",
        );
        ui.add_space(theme::space::S);
    }
    theme::hint(
        ui,
        "Store apps are removed for every user and from new profiles, so a reset student \
         profile does not get them back. Optional features and Windows features finish at \
         the PC's next restart.",
    );
}

fn kept_windows_apps_card(ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Always kept",
        "The lab needs these, so the PCs never remove them, even if a line above names them. \
         Lab software (MySQL Workbench, NetBeans, Java, RapidTyping, Veyon, LibreOffice), \
         PowerShell, remote management (WinRM), printing and Print to PDF are not Store apps \
         and are not touched either.",
        |ui| {
            for (package, what) in config::KEPT_WINDOWS_APPS {
                ui.horizontal_wrapped(|ui| {
                    ui.label(*what);
                    ui.label(
                        RichText::new(*package)
                            .monospace()
                            .color(theme::MUTED)
                            .size(theme::text::SMALL),
                    );
                });
            }
        },
    );
}

fn software_problem(list: &config::SoftwareList) -> Option<String> {
    apps_problem(&list.apps)
        .or_else(|| removals_problem(&list.apps, &list.remove))
        .or_else(|| windows_apps_problem(&list.windows_apps))
}

fn apps_problem(apps: &[AppEntry]) -> Option<String> {
    for entry in apps {
        if entry.name.trim().is_empty()
            || entry.match_pattern.trim().is_empty()
            || entry.file.trim().is_empty()
        {
            return Some(format!(
                "\"{}\": name, name pattern and installer file are all needed. Not saved.",
                entry.name
            ));
        }
        if !validate::is_share_relative_path(entry.file.trim()) {
            return Some(format!(
                "\"{}\": the installer file must be a path inside the Software share, for example \
                 LibreOffice\\libreoffice.msi. Not saved.",
                entry.name
            ));
        }
    }
    None
}

fn removals_problem(apps: &[AppEntry], remove: &[RemoveEntry]) -> Option<String> {
    for entry in remove {
        let pattern = entry.match_pattern.trim();
        if pattern.is_empty() || pattern.chars().all(|c| c == '*') {
            return Some(
                "Every program to remove needs a specific name pattern (not empty, not just *). Not saved."
                    .into(),
            );
        }
        if entry
            .features
            .iter()
            .any(|f| !validate::is_simple_name(f, 100))
        {
            return Some(format!(
                "\"{}\": a Windows feature name has letters, digits, - and _ only. Not saved.",
                entry.name
            ));
        }
        if !entry.enabled {
            continue;
        }
        if let Some(app_entry) = apps
            .iter()
            .find(|a| a.enabled && config::patterns_overlap(&a.match_pattern, pattern))
        {
            return Some(format!(
                "\"{}\" would be installed and removed at every start (it is in both lists). \
                 Untick it in one of them. Not saved.",
                app_entry.name
            ));
        }
    }
    None
}

fn windows_apps_problem(windows_apps: &[WindowsAppEntry]) -> Option<String> {
    for entry in windows_apps {
        if entry.name.trim().is_empty() {
            return Some("Every line of Windows apps to remove needs a name. Not saved.".into());
        }
        if entry.packages.is_empty()
            && entry.capabilities.is_empty()
            && entry.features.is_empty()
            && !entry.one_drive
        {
            return Some(format!(
                "\"{}\": name at least one Store app, optional feature or Windows feature. Not saved.",
                entry.name
            ));
        }
        if let Some(bad) = entry
            .packages
            .iter()
            .chain(&entry.capabilities)
            .find(|n| !validate::is_windows_app_name(n))
        {
            return Some(format!(
                "\"{}\": \"{bad}\" is not a package or optional feature name (letters, digits, \
                 . - _ and * only). Not saved.",
                entry.name
            ));
        }
        if let Some(kept) = entry
            .packages
            .iter()
            .find(|p| config::is_kept_windows_app(p))
        {
            return Some(format!(
                "\"{}\": {kept} would remove an app the lab always keeps. Not saved.",
                entry.name
            ));
        }
        if entry
            .features
            .iter()
            .any(|f| !validate::is_simple_name(f, 100))
        {
            return Some(format!(
                "\"{}\": a Windows feature name has letters, digits and - only. Not saved.",
                entry.name
            ));
        }
    }
    None
}

pub(crate) fn save_software(app: &mut LabApp) {
    let Some(list) = app.software.as_ref() else {
        return;
    };
    if let Some(problem) = software_problem(list) {
        app.note(LineKind::Error, problem);
        return;
    }
    let path = app.cfg.config_dir().join("software.json");
    match config::save_json(&path, list) {
        Ok(()) => {
            app.software_saved = Some(list.clone());
            app.new_builtins.0 = 0;
            app.note(
                LineKind::Success,
                format!(
                    "Software list saved to {}. PCs apply it at their next restart.",
                    path.display()
                ),
            );
        }
        Err(e) => app.note(LineKind::Error, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_list_contradictions_are_refused() {
        let mut list: config::SoftwareList =
            serde_json::from_str(config::DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software_problem(&list).is_none());
        let first = list.apps[0].clone();
        list.remove.push(RemoveEntry {
            name: first.name,
            enabled: true,
            match_pattern: first.match_pattern,
            ..Default::default()
        });
        assert!(software_problem(&list).is_some());
        list.remove.last_mut().unwrap().enabled = false;
        assert!(software_problem(&list).is_none());
        let jdk = list
            .apps
            .iter()
            .position(|a| a.name.contains("Java"))
            .unwrap();
        list.apps[jdk].match_pattern = "Eclipse Temurin JDK*21*".into();
        assert!(software_problem(&list).unwrap().contains("Java"));
        list.apps[jdk].enabled = false;
        assert!(software_problem(&list).is_none());
        list.remove[0].features = vec!["Bad name; rm".into()];
        assert!(software_problem(&list).is_some());
    }

    #[test]
    fn windows_apps_list_is_checked() {
        let mut list: config::SoftwareList =
            serde_json::from_str(config::DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software_problem(&list).is_none());
        assert!(check_new_windows_app(&list, "Microsoft.MicrosoftPCManager").is_ok());
        assert!(check_new_windows_app(&list, "Microsoft.WindowsCalculator").is_err());
        assert!(check_new_windows_app(&list, "Microsoft.BingNews").is_err());
        assert!(check_new_windows_app(&list, "king.com.CandyCrushSaga").is_err());
        assert!(check_new_windows_app(&list, "Bing News").is_err());
        assert!(check_new_windows_app(&list, "").is_err());
        list.windows_apps[0]
            .packages
            .push("Microsoft.SecHealthUI".into());
        assert!(software_problem(&list).unwrap().contains("always keeps"));
        list.windows_apps[0].packages.pop();
        list.windows_apps[0].packages.push("Microsoft.*".into());
        assert!(software_problem(&list).is_some());
        list.windows_apps[0].packages.pop();
        list.windows_apps[0]
            .capabilities
            .push("Bad name; rm".into());
        assert!(software_problem(&list).is_some());
        list.windows_apps[0].capabilities.pop();
        let empty = WindowsAppEntry {
            name: "Nothing".into(),
            enabled: true,
            ..Default::default()
        };
        list.windows_apps.push(empty);
        assert!(software_problem(&list).unwrap().contains("Nothing"));
        list.windows_apps.pop();
        assert!(software_problem(&list).is_none());
        assert_eq!(
            windows_app_note(&list.windows_apps[0]),
            "Microsoft.BingNews + 8 more"
        );
    }
}

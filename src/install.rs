//! Installs Lab Manager like other Windows software: the exe goes to
//! `%ProgramFiles%\Lab Manager`, with a shortcut on the admin's desktop and in the Start menu.

use crate::runner::{ps_quote, TaskKind};
use crate::{After, PendingTask};
use std::fs;
use std::path::{Path, PathBuf};

const FOLDER: &str = "Lab Manager";
const EXE_NAME: &str = "lab-manager.exe";
const SHORTCUT: &str = "Lab Manager.lnk";

/// `C:\Program Files\Lab Manager\lab-manager.exe` (from %ProgramFiles%).
pub fn target_exe() -> PathBuf {
    let base = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    base.join(FOLDER).join(EXE_NAME)
}

pub fn is_installed() -> bool {
    target_exe().is_file()
}

/// True when both paths name the same existing file (Windows paths ignore case).
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase(),
        _ => false,
    }
}

/// Copies the running exe to Program Files (replacing an older copy). Returns what was done.
pub fn copy_exe() -> Result<String, String> {
    let current =
        std::env::current_exe().map_err(|e| format!("cannot find the running program: {e}"))?;
    copy_exe_to(&current, &target_exe())
}

fn copy_exe_to(current: &Path, target: &Path) -> Result<String, String> {
    if same_file(current, target) {
        return Ok(format!(
            "Lab Manager already runs from {}",
            target.display()
        ));
    }
    let dir = target
        .parent()
        .ok_or_else(|| format!("{} has no folder", target.display()))?;
    fs::create_dir_all(dir).map_err(|e| {
        format!(
            "cannot create {}: {e}. Start Lab Manager as administrator.",
            dir.display()
        )
    })?;
    // Copy next to the target first, so a failed copy never leaves a broken exe behind.
    let tmp = target.with_extension("exe.new");
    fs::copy(current, &tmp).map_err(|e| format!("cannot copy to {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, target) {
        let cleanup = fs::remove_file(&tmp)
            .err()
            .map(|c| format!(" ({} was left behind: {c})", tmp.display()))
            .unwrap_or_default();
        return Err(format!(
            "cannot replace {}: {e}. Close any other Lab Manager window and try again.{cleanup}",
            target.display()
        ));
    }
    Ok(format!("Lab Manager copied to {}", target.display()))
}

/// The current user's desktop shortcut, if the desktop is in the usual place.
fn desktop_shortcut() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Desktop").join(SHORTCUT))
}

/// True when Lab Manager is installed but this user's desktop has no shortcut yet (for
/// example the first time the domain Administrator or the admin account opens it).
pub fn desktop_shortcut_missing() -> bool {
    is_installed()
        && !public_desktop_shortcut().is_some_and(|path| path.exists())
        && desktop_shortcut().is_some_and(|path| !path.exists())
}

/// The all-users desktop shortcut that LabManager-Setup.exe / the .msi creates.
fn public_desktop_shortcut() -> Option<PathBuf> {
    std::env::var_os("PUBLIC").map(|public| PathBuf::from(public).join("Desktop").join(SHORTCUT))
}

/// A task that creates the shortcuts to the installed exe. `start_menu` adds the all-users
/// Start menu entry, which needs administrator rights.
pub fn shortcut_task(start_menu: bool) -> PendingTask {
    let target = target_exe();
    let folders = if start_menu {
        "@([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('CommonPrograms'))"
    } else {
        "@([Environment]::GetFolderPath('Desktop'))"
    };
    let body = format!(
        "$target = {target}\n\
         $shell = New-Object -ComObject WScript.Shell\n\
         foreach ($folder in {folders}) {{\n\
         \x20   $path = Join-Path $folder {name}\n\
         \x20   $link = $shell.CreateShortcut($path)\n\
         \x20   $link.TargetPath = $target\n\
         \x20   $link.WorkingDirectory = Split-Path -Parent $target\n\
         \x20   $link.Description = 'Set up and manage the computer lab'\n\
         \x20   $link.Save()\n\
         \x20   Write-Output ('Shortcut created: {{0}}' -f $path)\n\
         }}",
        target = ps_quote(&target.to_string_lossy()),
        name = ps_quote(SHORTCUT),
    );
    PendingTask {
        kind: TaskKind::Generic,
        title: if start_menu {
            "Create the Lab Manager shortcuts".into()
        } else {
            "Create the desktop shortcut".into()
        },
        body,
        env: Vec::new(),
        after: start_menu.then_some(After::ShortcutsCreated),
        setup_step: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_in_program_files() {
        let target = target_exe();
        assert!(target.ends_with(Path::new("Lab Manager").join("lab-manager.exe")));
    }

    #[test]
    fn copy_replaces_and_skips_itself() {
        let dir = std::env::temp_dir().join(format!("labmanager-install-{}", std::process::id()));
        let source = dir.join("source.exe");
        let target = dir
            .join("Program Files")
            .join("Lab Manager")
            .join("lab-manager.exe");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&source, b"new").unwrap();
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"old").unwrap();

        let done = copy_exe_to(&source, &target).unwrap();
        assert!(done.contains("copied"));
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!target.with_extension("exe.new").exists());

        let again = copy_exe_to(&target, &target).unwrap();
        assert!(again.contains("already runs"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shortcut_task_quotes_the_target() {
        let task = shortcut_task(true);
        assert!(task.body.contains("CommonPrograms"));
        assert!(task.body.contains("'Lab Manager.lnk'"));
        assert_eq!(task.after, Some(After::ShortcutsCreated));
        assert!(!shortcut_task(false).body.contains("CommonPrograms"));
    }
}

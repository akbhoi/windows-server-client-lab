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
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from);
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
    let target = target_exe();
    let mut done = copy_exe_to(&current, &target)?;
    // Lab Client goes along, so the share copy (config::deploy) comes from Program Files too.
    let client = current.with_file_name(crate::config::LAB_CLIENT_EXE);
    let client_target = target.with_file_name(crate::config::LAB_CLIENT_EXE);
    if client.is_file() && !same_file(&client, &client_target) {
        fs::copy(&client, &client_target)
            .map_err(|e| format!("cannot copy to {}: {e}", client_target.display()))?;
        done.push_str(" with Lab Client");
    }
    Ok(done)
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
        let cleanup = fs::remove_file(&tmp).err().map_or_else(String::new, |c| {
            format!(" ({} was left behind: {c})", tmp.display())
        });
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
    let mut body = format!(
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
    if start_menu {
        body.push('\n');
        body.push_str(&service_body(&target));
    }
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

/// Registers (or points at `target`) and starts the background service "LabManager", the
/// same as the setup program does. PowerShell 5.1's Set-Service cannot change the program
/// path, so an existing service is changed through CIM.
fn service_body(target: &Path) -> String {
    format!(
        "$bin = '\"{{0}}\" --service' -f {target}\n\
         $existing = @(Get-CimInstance -ClassName Win32_Service | Where-Object {{ $_.Name -eq {name} }})\n\
         if ($existing.Count -eq 0) {{\n\
         \x20   $null = New-Service -Name {name} -BinaryPathName $bin -DisplayName {display} \
         -Description 'Runs the scheduled Lab Manager jobs, such as the monthly Windows updates.' \
         -StartupType Automatic\n\
         \x20   Write-Output 'Lab Manager service installed.'\n\
         }} elseif ($existing[0].PathName -ne $bin -or $existing[0].StartMode -ne 'Auto') {{\n\
         \x20   $result = Invoke-CimMethod -InputObject $existing[0] -MethodName Change \
         -Arguments @{{ PathName = $bin; StartMode = 'Automatic' }}\n\
         \x20   if ($result.ReturnValue -ne 0) {{ throw ('The Lab Manager service could not be changed (code {{0}}).' -f $result.ReturnValue) }}\n\
         \x20   Write-Output 'Lab Manager service now runs the installed copy.'\n\
         }}\n\
         Start-Service -Name {name}\n\
         Write-Output 'Lab Manager service running.'",
        target = ps_quote(&target.to_string_lossy()),
        name = ps_quote(crate::service::SERVICE_NAME),
        display = ps_quote(crate::service::SERVICE_DISPLAY_NAME),
    )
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
        // Installing also sets up the background service; the per-user shortcut does not.
        assert!(task.body.contains("New-Service -Name 'LabManager'"));
        assert!(task.body.contains("$bin = '\"{0}\" --service' -f '"));
        assert!(!shortcut_task(false).body.contains("New-Service"));
    }
}

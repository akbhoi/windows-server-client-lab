//! Lab settings and the editable lists, stored as JSON / text files.
//!
//! * The app's own copy of the settings lives in `%ProgramData%\LabManager\lab.json`.
//! * The scripts and the lab PCs read `<SoftwareRoot>\Config\*` (written by the app).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct LabConfig {
    pub server_name: String,
    pub server_ip: String,
    pub gateway: String,
    pub network_prefix: String,
    pub domain: String,
    pub net_bios: String,
    pub time_zone: String,
    pub dns_forwarders: Vec<String>,
    /// Second server address for AdGuard Home (Install-LabAdGuard.ps1). Missing in lab.json
    /// files from before 1.3.0: filled in by `fill_missing`.
    #[serde(default, rename = "AdGuardIp")]
    pub adguard_ip: String,
    pub pc_prefix: String,
    pub pc_count: u32,
    pub pc_ip_offset: u32,
    /// PCs whose address is not "one after another": PC number ("7") -> address. Read by
    /// Get-LabPcIp in LabCommon.ps1. Missing in lab.json files from before 1.5.0.
    #[serde(default)]
    pub pc_addresses: BTreeMap<String, String>,
    /// The server is also a student seat (students may sign in on it). False = a dedicated
    /// server. Missing in lab.json files from before 1.5.0, which meant true.
    #[serde(default = "yes")]
    pub server_is_student_seat: bool,
    pub filter_subnets: Vec<String>,
    pub admin_user: String,
    pub student_user: String,
    /// The locked-mode account (`LAB\exam`): its whole desktop is Lab Client. The startup
    /// script signs the PC in with it while a locked practical or exam runs. Missing in
    /// lab.json files from before 2.3.0.
    #[serde(default = "default_exam_user")]
    pub exam_user: String,
    pub student_group: String,
    pub student_files: String,
    pub software_root: String,
    pub student_work_root: String,
    pub log_root: String,
    pub home_page: String,
    pub reset_student_profile: bool,
    pub block_usb_storage: bool,
    pub class_folders: Vec<String>,
    /// The classes and sections students choose from when they check in with Lab Client
    /// ("9 A"). Missing in lab.json files from before 1.15.0: filled in by `fill_missing`.
    #[serde(default)]
    pub sections: Vec<String>,
    /// How many students each section has ("9 A" -> 42): Lab Client offers roll numbers 1 to
    /// this. Only student counts are kept, never names: roll numbers change during the year.
    /// A section missing here offers 1 to `client_link::MAX_ROLL`.
    #[serde(default)]
    pub class_sizes: BTreeMap<String, u8>,
}

fn default_exam_user() -> String {
    "exam".into()
}

fn yes() -> bool {
    true
}

impl Default for LabConfig {
    fn default() -> Self {
        serde_json::from_str(DEFAULT_LAB_JSON).expect("embedded lab.json is valid")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct AppEntry {
    pub name: String,
    pub enabled: bool,
    #[serde(rename = "Match")]
    pub match_pattern: String,
    pub version: String,
    pub file: String,
    pub args: String,
    #[serde(default)]
    pub after_file: String,
    #[serde(default)]
    pub after_args: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct RemoveEntry {
    pub name: String,
    /// Unticked: kept in the list, but the PCs leave the program alone. Lists saved before
    /// this field existed have every entry on.
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(rename = "Match")]
    pub match_pattern: String,
    #[serde(default)]
    pub uninstall_args: String,
    /// Windows optional features the PCs turn off as well (e.g. the two WSL needs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

/// A group of Windows' own apps, optional parts (capabilities) and features that the PCs
/// take off (`Remove-LabWindowsApps` in Invoke-LabStartup.ps1). Store apps are removed for
/// every user and deprovisioned, so a new or reset student profile does not get them back.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct WindowsAppEntry {
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Store app package names as `Get-AppxPackage` shows them (`Name`); `*` = any text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<String>,
    /// Optional parts as `Get-WindowsCapability` shows them, without the `~~~~…` version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// Windows optional features (Get-WindowsOptionalFeature), turned off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// OneDrive is not (only) a Store app: the PCs also uninstall the per-machine copy, take
    /// its first-sign-in setup out of the Default profile and turn it off by policy
    /// (`Remove-LabOneDrive`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub one_drive: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct SoftwareList {
    pub apps: Vec<AppEntry>,
    #[serde(default)]
    pub remove: Vec<RemoveEntry>,
    #[serde(default)]
    pub windows_apps: Vec<WindowsAppEntry>,
}

/// Windows apps the lab needs: the startup script never removes these, whatever the list
/// says (`$KeptWindowsApps` in Invoke-LabStartup.ps1 holds the same patterns; a test checks).
/// Frameworks and apps Windows marks as not removable are skipped as well.
pub const KEPT_WINDOWS_APPS: &[(&str, &str)] = &[
    ("Microsoft.SecHealthUI", "Windows Security"),
    (
        "Microsoft.WindowsStore",
        "Microsoft Store (closed to students by policy; updates the apps below)",
    ),
    ("Microsoft.StorePurchaseApp", "Store purchase service"),
    ("Microsoft.DesktopAppInstaller", "App Installer (winget)"),
    ("Microsoft.Winget.Source", "winget package list"),
    ("Microsoft.MicrosoftEdge*", "Microsoft Edge"),
    ("Microsoft.WindowsCalculator", "Calculator"),
    ("Microsoft.WindowsNotepad", "Notepad"),
    ("Microsoft.Paint", "Paint"),
    ("Microsoft.ScreenSketch", "Snipping Tool"),
    ("Microsoft.Windows.Photos", "Photos"),
    ("Microsoft.WindowsTerminal", "Terminal"),
    (
        "Microsoft.*Extension*",
        "picture, video and audio formats (HEIF, HEVC, WebP, AV1, …)",
    ),
    (
        "Microsoft.ApplicationCompatibilityEnhancements",
        "app compatibility fixes",
    ),
    ("Microsoft.VCLibs*", "framework used by other apps"),
    ("Microsoft.UI.Xaml*", "framework used by other apps"),
    ("Microsoft.NET.Native*", "framework used by other apps"),
    (
        "Microsoft.WindowsAppRuntime*",
        "framework used by other apps",
    ),
    (
        "Microsoft.LanguageExperiencePack*",
        "Windows display language",
    ),
];

/// True when a Store app package name (or pattern) is one the lab keeps.
pub fn is_kept_windows_app(package: &str) -> bool {
    let p = package.trim().to_lowercase();
    KEPT_WINDOWS_APPS
        .iter()
        .any(|(kept, _)| patterns_overlap(kept, &p))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct AllowedPrograms {
    pub allowed_program_folders: Vec<String>,
    /// Unticked folders: kept for the list on the page, not allowed (the AppLocker script
    /// reads only `AllowedProgramFolders`).
    #[serde(default)]
    pub disabled_program_folders: Vec<String>,
    pub blocked_windows_tools: Vec<String>,
    /// Unticked tools: kept for the list on the page, not blocked.
    #[serde(default)]
    pub disabled_windows_tools: Vec<String>,
    pub block_store_apps: bool,
}

/// True when a name in Installed apps could match both patterns (`*` = anything), so one list
/// would install what the other removes. Each pattern is tried against the other with its
/// wildcards left out: "Eclipse Temurin JDK*21*" and "Eclipse Temurin JDK with Hotspot 21.*"
/// overlap.
pub fn patterns_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    if a.is_empty() || b.is_empty() {
        return false;
    }
    wildcard_match(&a, &b.replace('*', "")) || wildcard_match(&b, &a.replace('*', ""))
}

/// `*` matches any text, like PowerShell's -like (without ? and []).
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || text.len() < first.len() + last.len() || !text.ends_with(last) {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        let Some(i) = rest.find(part) else {
            return false;
        };
        rest = &rest[i + part.len()..];
    }
    true
}

/// PowerShell's `ConvertTo-Json` turns a one-item list into a single value and an empty
/// one into `null`; this accepts `null`, one item, or an array.
pub(crate) fn one_or_many<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany<T> {
        One(T),
        Many(Vec<T>),
    }
    Ok(match Option::<OneOrMany<T>>::deserialize(de)? {
        None => Vec::new(),
        Some(OneOrMany::One(item)) => vec![item],
        Some(OneOrMany::Many(items)) => items,
    })
}

/// The built-in removals a list saved by an older Lab Manager does not have yet. They are
/// offered ticked, unless they would remove a program the list still installs.
pub fn missing_removals(list: &SoftwareList) -> Vec<RemoveEntry> {
    let Ok(defaults) = serde_json::from_str::<SoftwareList>(DEFAULT_SOFTWARE_JSON) else {
        return Vec::new();
    };
    defaults
        .remove
        .into_iter()
        .filter(|d| {
            !list.remove.iter().any(|r| {
                r.match_pattern.eq_ignore_ascii_case(&d.match_pattern)
                    || r.name.eq_ignore_ascii_case(&d.name)
            })
        })
        .map(|mut d| {
            d.enabled = !list
                .apps
                .iter()
                .any(|a| a.enabled && patterns_overlap(&a.match_pattern, &d.match_pattern));
            d
        })
        .collect()
}

/// The built-in Windows app removals a list saved by an older Lab Manager does not have yet,
/// with their built-in ticks.
pub fn missing_windows_apps(list: &SoftwareList) -> Vec<WindowsAppEntry> {
    let Ok(defaults) = serde_json::from_str::<SoftwareList>(DEFAULT_SOFTWARE_JSON) else {
        return Vec::new();
    };
    defaults
        .windows_apps
        .into_iter()
        .filter(|d| {
            !list
                .windows_apps
                .iter()
                .any(|w| w.name.eq_ignore_ascii_case(&d.name))
        })
        .collect()
}

/// The built-in suggestions (program folders, unticked) a list saved by an older Lab Manager
/// does not show yet.
pub fn missing_folder_suggestions(programs: &AllowedPrograms) -> Vec<String> {
    let Ok(defaults) = serde_json::from_str::<AllowedPrograms>(DEFAULT_PROGRAMS_JSON) else {
        return Vec::new();
    };
    let known = |f: &String| {
        programs
            .allowed_program_folders
            .iter()
            .chain(&programs.disabled_program_folders)
            .any(|k| k.eq_ignore_ascii_case(f))
    };
    defaults
        .disabled_program_folders
        .into_iter()
        .filter(|f| !known(f))
        .collect()
}

pub const DEFAULT_LAB_JSON: &str = include_str!("../config/lab.json");
pub const DEFAULT_SOFTWARE_JSON: &str = include_str!("../config/software.json");
pub const DEFAULT_PROGRAMS_JSON: &str = include_str!("../config/allowed-programs.json");
pub const DEFAULT_ALLOWED_SITES: &str = include_str!("../config/AllowedSites.txt");
pub const DEFAULT_BLOCKED_SITES: &str = include_str!("../config/BlockedSites.txt");

/// Password of every seat's MySQL login (labNN). Students type it when Workbench asks; Workbench
/// never saves it. Same value as `$LabMySqlSeatPassword` in LabCommon.ps1.
pub const MYSQL_SEAT_PASSWORD: &str = "password";

/// Scripts shipped inside the exe and copied to `<SoftwareRoot>\Scripts`.
pub const SCRIPTS: &[(&str, &str)] = &[
    ("LabCommon.ps1", include_str!("../scripts/LabCommon.ps1")),
    (
        "Invoke-LabSetup.ps1",
        include_str!("../scripts/Invoke-LabSetup.ps1"),
    ),
    (
        "Invoke-LabStartup.ps1",
        include_str!("../scripts/Invoke-LabStartup.ps1"),
    ),
    (
        "New-LabAppLockerPolicy.ps1",
        include_str!("../scripts/New-LabAppLockerPolicy.ps1"),
    ),
    (
        "Set-LabWebFilter.ps1",
        include_str!("../scripts/Set-LabWebFilter.ps1"),
    ),
    (
        "Clear-LabStudentFiles.ps1",
        include_str!("../scripts/Clear-LabStudentFiles.ps1"),
    ),
    (
        "Start-LabWindowsUpdate.ps1",
        include_str!("../scripts/Start-LabWindowsUpdate.ps1"),
    ),
    ("Join-LabPC.ps1", include_str!("../scripts/Join-LabPC.ps1")),
    (
        "Start-LabJoinServer.ps1",
        include_str!("../scripts/Start-LabJoinServer.ps1"),
    ),
    (
        "Invoke-LabJoinServer.ps1",
        include_str!("../scripts/Invoke-LabJoinServer.ps1"),
    ),
    (
        "Set-LabWallpaper.ps1",
        include_str!("../scripts/Set-LabWallpaper.ps1"),
    ),
    (
        "Set-LabPrinter.ps1",
        include_str!("../scripts/Set-LabPrinter.ps1"),
    ),
    (
        "Invoke-LabCustomScript.ps1",
        include_str!("../scripts/Invoke-LabCustomScript.ps1"),
    ),
    (
        "Install-LabAdGuard.ps1",
        include_str!("../scripts/Install-LabAdGuard.ps1"),
    ),
    (
        "Import-LabInstaller.ps1",
        include_str!("../scripts/Import-LabInstaller.ps1"),
    ),
    (
        "New-LabMySqlUsers.ps1",
        include_str!("../scripts/New-LabMySqlUsers.ps1"),
    ),
    (
        "Get-LabStatus.ps1",
        include_str!("../scripts/Get-LabStatus.ps1"),
    ),
    (
        "Get-LabSetupState.ps1",
        include_str!("../scripts/Get-LabSetupState.ps1"),
    ),
    (
        "Invoke-LabPcAction.ps1",
        include_str!("../scripts/Invoke-LabPcAction.ps1"),
    ),
    (
        "Invoke-LabPolicyRefresh.ps1",
        include_str!("../scripts/Invoke-LabPolicyRefresh.ps1"),
    ),
    (
        "Get-LabPracticalWork.ps1",
        include_str!("../scripts/Get-LabPracticalWork.ps1"),
    ),
    (
        "Send-LabPracticalWork.ps1",
        include_str!("../scripts/Send-LabPracticalWork.ps1"),
    ),
    (
        "Set-LabStudentWorkAccess.ps1",
        include_str!("../scripts/Set-LabStudentWorkAccess.ps1"),
    ),
    (
        "Backup-LabSettings.ps1",
        include_str!("../scripts/Backup-LabSettings.ps1"),
    ),
    (
        "Restore-LabSettings.ps1",
        include_str!("../scripts/Restore-LabSettings.ps1"),
    ),
    (
        "Start-LabPCs.ps1",
        include_str!("../scripts/Start-LabPCs.ps1"),
    ),
    (
        "Get-LabAdminPassword.ps1",
        include_str!("../scripts/Get-LabAdminPassword.ps1"),
    ),
    (
        "Invoke-LabLocalAccounts.ps1",
        include_str!("../scripts/Invoke-LabLocalAccounts.ps1"),
    ),
    (
        "Install-LabTunnel.ps1",
        include_str!("../scripts/Install-LabTunnel.ps1"),
    ),
];

/// The scripts in the join kit (`<SoftwareRoot>\JoinPC`), run by hand on each student PC.
const JOIN_KIT_SCRIPTS: [&str; 2] = ["LabCommon.ps1", "Join-LabPC.ps1"];

/// Double-clicked on each student PC: runs Join-LabPC.ps1 from the kit next to it.
const JOIN_KIT_CMD: &str = "@echo off\r\n\
rem Gives this PC its fixed lab address and lab name, and joins it to the lab domain.\r\n\
powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0Scripts\\Join-LabPC.ps1\"\r\n\
pause\r\n";

/// Name of the launcher in the join kit.
pub const JOIN_KIT_LAUNCHER: &str = "Join this PC.cmd";

/// The app's own folder, `%ProgramData%\LabManager`.
pub fn app_data_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("LabManager")
}

/// Where the app keeps its own copy of lab.json.
pub fn app_settings_path() -> PathBuf {
    app_data_dir().join("lab.json")
}

impl LabConfig {
    pub fn scripts_dir(&self) -> PathBuf {
        Path::new(&self.software_root).join("Scripts")
    }
    pub fn config_dir(&self) -> PathBuf {
        Path::new(&self.software_root).join("Config")
    }
    pub fn script(&self, name: &str) -> String {
        self.scripts_dir().join(name).to_string_lossy().into_owned()
    }
    pub fn pc_names(&self) -> Vec<String> {
        (1..=self.pc_count)
            .map(|n| format!("{}{:02}", self.pc_prefix, n))
            .collect()
    }
    /// The address PC `number` gets when it is not changed in the table: one after another.
    pub fn default_pc_ip(&self, number: u32) -> String {
        format!("{}{}", self.network_prefix, self.pc_ip_offset + number)
    }
    /// The fixed address of PC `number` (same rule as Get-LabPcIp in LabCommon.ps1).
    pub fn pc_ip(&self, number: u32) -> String {
        match self.pc_addresses.get(&number.to_string()) {
            Some(address) if !address.trim().is_empty() => address.trim().to_string(),
            _ => self.default_pc_ip(number),
        }
    }
    /// The PCs' addresses in a sentence: "192.168.10.101 to 192.168.10.139", plus every PC
    /// whose address was changed.
    pub fn pc_ip_summary(&self) -> String {
        let changed: Vec<String> = (1..=self.pc_count)
            .filter(|&n| self.pc_ip(n) != self.default_pc_ip(n))
            .map(|n| format!("{}{n:02} = {}", self.pc_prefix, self.pc_ip(n)))
            .collect();
        let range = format!(
            "{} to {}",
            self.default_pc_ip(1),
            self.default_pc_ip(self.pc_count)
        );
        if changed.is_empty() {
            range
        } else {
            format!("{range} (changed: {})", changed.join(", "))
        }
    }
    /// Seats with a MySQL database: the PCs, plus the server when students use it too.
    pub fn seat_count(&self) -> u32 {
        self.pc_count + u32::from(self.server_is_student_seat)
    }
    /// Forgets changed addresses of PCs that no longer exist and those equal to the default.
    pub fn tidy_pc_addresses(&mut self) {
        let defaults: BTreeMap<String, String> = (1..=self.pc_count)
            .map(|n| (n.to_string(), self.default_pc_ip(n)))
            .collect();
        self.pc_addresses.retain(|number, address| {
            *address = address.trim().to_string();
            defaults
                .get(number)
                .is_some_and(|default| default != address)
        });
    }
    /// Folder on the server for the RapidTyping classroom install, shared as RapidTyping: on the
    /// drive of the software share. Same rule as Get-LabRapidTypingFolder in LabCommon.ps1.
    pub fn rapid_typing_dir(&self) -> String {
        let drive = self.software_root.get(..2).unwrap_or("D:");
        format!(r"{drive}\RapidTyping")
    }
    /// The teacher's own scripts (Custom scripts page), one folder each: on the same drive as
    /// the software share but not shared, e.g. `D:\LabScripts`. Same rule as
    /// Get-LabCustomScriptsFolder in LabCommon.ps1.
    pub fn custom_scripts_dir(&self) -> PathBuf {
        let drive = self.software_root.get(..2).unwrap_or("D:");
        PathBuf::from(format!(r"{drive}\LabScripts"))
    }
    /// RapidTyping.exe in the classroom install; Invoke-LabSetup.ps1 -Step RapidTyping and the
    /// allowed-programs rules look for this file.
    pub fn rapid_typing_exe(&self) -> PathBuf {
        Path::new(&self.rapid_typing_dir()).join("RapidTyping.exe")
    }
    /// The folder with everything a student PC needs to join the lab (see Join-LabPC.ps1).
    pub fn join_kit_dir(&self) -> PathBuf {
        Path::new(&self.software_root).join("JoinPC")
    }

    /// Writes the join kit: the launcher, the scripts it needs and a copy of lab.json, laid
    /// out like the share (Scripts\ next to Config\) so the scripts find their settings.
    /// Always overwritten: nothing in it is edited by hand.
    pub fn write_join_kit(&self, lab_json: &str) -> Result<PathBuf, String> {
        let kit = self.join_kit_dir();
        write_text(&kit.join(JOIN_KIT_LAUNCHER), JOIN_KIT_CMD)?;
        for (name, text) in SCRIPTS.iter().filter(|(n, _)| JOIN_KIT_SCRIPTS.contains(n)) {
            write_text(&kit.join("Scripts").join(name), &format!("\u{feff}{text}"))?;
        }
        let settings = kit.join("Config").join("lab.json");
        write_text(&settings, lab_json)?;
        Ok(settings)
    }

    /// Settings added in later versions get a value that fits the rest of the file.
    pub fn fill_missing(&mut self) {
        if self.adguard_ip.trim().is_empty() {
            self.adguard_ip = format!("{}11", self.network_prefix);
        }
        if self.sections.is_empty() {
            self.sections = Self::default().sections;
        }
    }

    /// Drops the class sizes of sections that are no longer in the list.
    pub fn tidy_class_sizes(&mut self) {
        let sections = &self.sections;
        self.class_sizes.retain(|s, _| sections.contains(s));
    }

    /// The roll numbers offered for `section`: 1 to this.
    pub fn roll_count(&self, section: &str) -> u8 {
        crate::client_link::roll_count(&self.class_sizes, section)
    }

    /// Loads the app's copy, or the built-in defaults if there is none yet.
    pub fn load_or_default() -> Result<(Self, bool), String> {
        let path = app_settings_path();
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Self>(strip_bom(&text))
                .map(|mut cfg| {
                    cfg.fill_missing();
                    (cfg, true)
                })
                .map_err(|e| format!("{} is not valid: {e}", path.display())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((Self::default(), false)),
            Err(err) => Err(format!("cannot read {}: {err}", path.display())),
        }
    }

    /// Saves the app's copy and, if the share folder exists, Config\lab.json for the scripts.
    pub fn save(&self) -> Result<Vec<PathBuf>, String> {
        self.save_to(&app_settings_path())
    }

    /// Saves `lab.json` to `own` and, if the share folder exists, `Config\lab.json` and `JoinPC`.
    pub fn save_to(&self, own: &Path) -> Result<Vec<PathBuf>, String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let mut written = Vec::new();
        write_text(own, &json)?;
        written.push(own.to_path_buf());
        if Path::new(&self.software_root).is_dir() {
            let shared = self.config_dir().join("lab.json");
            write_text(&shared, &json)?;
            written.push(shared);
            written.push(self.write_join_kit(&json)?);
        }
        Ok(written)
    }
}

pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Writes a file, unless it already holds exactly this text: the app rewrites every script
/// and the JoinPC kit at each start and save, and skipping unchanged files saves the disk
/// writes (and the virus scan of each new .ps1) that made the start slower.
pub fn write_text(path: &Path, text: &str) -> Result<(), String> {
    // A missing or unreadable file is simply written below.
    if fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    // Write to a temporary file first so a crash never leaves a half-written list behind.
    let tmp = path.with_extension("tmp-labmanager");
    fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

pub fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map(|t| strip_bom(&t).to_string())
        .map_err(|e| format!("cannot read {}: {e}", path.display()))
}

pub fn load_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let text = read_text(path)?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_text(path, &json)
}

/// Copies the scripts (always, they belong to the app) and the default lists (only where
/// no list exists yet, so your edits are never overwritten) to the share.
pub fn deploy(cfg: &LabConfig) -> Result<Vec<String>, String> {
    deploy_to(cfg, &app_settings_path())
}

/// Like [`deploy`], writing the app's private `lab.json` copy to `own_settings`.
pub fn deploy_to(cfg: &LabConfig, own_settings: &Path) -> Result<Vec<String>, String> {
    let root = Path::new(&cfg.software_root);
    if !root.is_dir() {
        return Err(format!(
            "{} does not exist yet. Run the setup step \"Folders and shares\" first.",
            root.display()
        ));
    }
    let mut report = Vec::new();
    for (name, text) in SCRIPTS {
        // UTF-8 with BOM so that Windows PowerShell 5.1 never misreads the file.
        let with_bom = format!("\u{feff}{text}");
        write_text(&cfg.scripts_dir().join(name), &with_bom)?;
    }
    report.push(format!(
        "{} scripts copied to {}",
        SCRIPTS.len(),
        cfg.scripts_dir().display()
    ));
    let defaults: [(&str, &str); 4] = [
        ("software.json", DEFAULT_SOFTWARE_JSON),
        ("allowed-programs.json", DEFAULT_PROGRAMS_JSON),
        ("AllowedSites.txt", DEFAULT_ALLOWED_SITES),
        ("BlockedSites.txt", DEFAULT_BLOCKED_SITES),
    ];
    for (name, text) in defaults {
        let path = cfg.config_dir().join(name);
        if path.exists() {
            report.push(format!("{name} kept (already exists)"));
        } else {
            write_text(&path, text)?;
            report.push(format!("{name} created"));
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    match exe_dir {
        Some(dir) => report.push(copy_lab_client(&dir, root)?),
        None => report.push("Lab Client not copied: the app's own folder is not known".into()),
    }
    let saved = cfg.save_to(own_settings)?;
    report.push(format!(
        "settings saved to {}",
        saved
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(" and ")
    ));
    Ok(report)
}

/// The Lab Client program, next to lab-manager.exe and in `<SoftwareRoot>\LabClient`.
pub const LAB_CLIENT_EXE: &str = "lab-client.exe";

/// Copies Lab Client from the app's folder to `<software_root>\LabClient`, where each PC's
/// startup script installs it from. Copies only when the file differs.
pub fn copy_lab_client(exe_dir: &Path, software_root: &Path) -> Result<String, String> {
    let source = exe_dir.join(LAB_CLIENT_EXE);
    if !source.is_file() {
        return Ok(format!(
            "{LAB_CLIENT_EXE} is not next to Lab Manager: the PCs keep the Lab Client they have"
        ));
    }
    let target = software_root.join("LabClient").join(LAB_CLIENT_EXE);
    let new = fs::read(&source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    if fs::read(&target).is_ok_and(|old| old == new) {
        return Ok("Lab Client on the share is up to date".into());
    }
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    fs::write(&target, new).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    Ok(format!(
        "Lab Client copied to {} (PCs install it at their next restart)",
        target.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_client_is_copied_only_when_it_changed() {
        let base = std::env::temp_dir().join(format!("labmanager-client-{}", std::process::id()));
        let (exe_dir, root) = (base.join("app"), base.join("Software"));
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&root).unwrap();
        assert!(copy_lab_client(&exe_dir, &root).unwrap().contains("keep"));
        fs::write(exe_dir.join(LAB_CLIENT_EXE), b"v1").unwrap();
        assert!(copy_lab_client(&exe_dir, &root).unwrap().contains("copied"));
        assert!(copy_lab_client(&exe_dir, &root)
            .unwrap()
            .contains("up to date"));
        fs::write(exe_dir.join(LAB_CLIENT_EXE), b"v2").unwrap();
        assert!(copy_lab_client(&exe_dir, &root).unwrap().contains("copied"));
        let copied = fs::read(root.join("LabClient").join(LAB_CLIENT_EXE)).unwrap();
        assert_eq!(copied, b"v2");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn write_text_skips_identical_files_and_replaces_changed_ones() {
        let dir = std::env::temp_dir().join(format!("labmanager-write-{}", std::process::id()));
        let path = dir.join("Scripts").join("a.ps1");
        write_text(&path, "one").unwrap();
        let first = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_text(&path, "one").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), first);
        write_text(&path, "one, changed").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one, changed");
        // A shorter text is not mistaken for the same file.
        write_text(&path, "one").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn embedded_defaults_parse() {
        let cfg = LabConfig::default();
        assert_eq!(cfg.server_name, "SERVER01");
        assert_eq!(cfg.pc_count, 39);
        let software: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software.apps.iter().any(|a| a.name.contains("NetBeans")));
        assert!(software
            .apps
            .iter()
            .any(|a| a.name.contains("Office") && !a.enabled));
        let programs: AllowedPrograms = serde_json::from_str(DEFAULT_PROGRAMS_JSON).unwrap();
        assert!(programs.block_store_apps);
        assert!(programs
            .allowed_program_folders
            .iter()
            .any(|f| f.contains("LibreOffice")));
    }

    #[test]
    fn mysql_seat_password_matches_the_scripts() {
        let common = SCRIPTS
            .iter()
            .find(|(name, _)| *name == "LabCommon.ps1")
            .unwrap()
            .1;
        assert!(common.contains(&format!("$LabMySqlSeatPassword = '{MYSQL_SEAT_PASSWORD}'")));
    }

    #[test]
    fn rapid_typing_folder_is_on_the_software_drive() {
        let mut cfg = LabConfig::default();
        assert_eq!(cfg.rapid_typing_dir(), r"D:\RapidTyping");
        cfg.software_root = r"E:\Lab\Software".into();
        assert_eq!(cfg.rapid_typing_dir(), r"E:\RapidTyping");
        assert_eq!(cfg.custom_scripts_dir(), PathBuf::from(r"E:\LabScripts"));
    }

    #[test]
    fn default_lists_install_java_25_and_remove_the_rest() {
        let software: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        let java = software
            .apps
            .iter()
            .find(|a| a.name.contains("Java"))
            .unwrap();
        assert!(java.enabled && java.match_pattern.contains("25") && java.file.contains("25"));
        let names: Vec<&str> = software.remove.iter().map(|r| r.name.as_str()).collect();
        for wanted in ["Google Chrome", "Adobe Acrobat Reader", "JDK 21", "WSL"] {
            assert!(names.iter().any(|n| n.contains(wanted)), "missing {wanted}");
        }
        assert!(software.remove.iter().all(|r| r.enabled));
        let wsl = software
            .remove
            .iter()
            .find(|r| r.name.contains("WSL"))
            .unwrap();
        assert_eq!(
            wsl.features,
            [
                "Microsoft-Windows-Subsystem-Linux",
                "VirtualMachinePlatform"
            ]
        );
        // Nothing the default list removes is also installed by it.
        for r in &software.remove {
            assert!(
                !software
                    .apps
                    .iter()
                    .any(|a| a.enabled && patterns_overlap(&a.match_pattern, &r.match_pattern)),
                "{} is installed and removed",
                r.name
            );
        }
        let programs: AllowedPrograms = serde_json::from_str(DEFAULT_PROGRAMS_JSON).unwrap();
        assert!(!programs.disabled_program_folders.is_empty());
        assert!(programs
            .disabled_program_folders
            .iter()
            .chain(&programs.allowed_program_folders)
            .all(|p| crate::validate::is_valid_applocker_path(p)));
    }

    #[test]
    fn lists_from_older_versions_load_with_everything_on() {
        let software: SoftwareList = serde_json::from_str(
            r#"{"Apps":[],"Remove":[{"Name":"Chrome","Match":"Google Chrome","UninstallArgs":""}]}"#,
        )
        .unwrap();
        assert!(software.remove[0].enabled);
        assert!(software.remove[0].features.is_empty());
        // No Features key is written for an entry without features.
        assert!(!serde_json::to_string(&software)
            .unwrap()
            .contains("Features"));
        let programs: AllowedPrograms = serde_json::from_str(
            r#"{"AllowedProgramFolders":["%PROGRAMFILES%\\A\\*"],"BlockedWindowsTools":[],"BlockStoreApps":true}"#,
        )
        .unwrap();
        assert!(programs.disabled_program_folders.is_empty());
        assert!(programs.disabled_windows_tools.is_empty());
        // A tick switched off survives saving and reading again.
        let mut off = software.clone();
        off.remove[0].enabled = false;
        let back: SoftwareList =
            serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!back.remove[0].enabled);
    }

    #[test]
    fn default_windows_apps_keep_what_the_lab_needs() {
        let software: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(software.windows_apps.len() > 10);
        let text = serde_json::to_string(&software).unwrap();
        for key in ["\"WindowsApps\"", "\"Packages\"", "\"Capabilities\""] {
            assert!(text.contains(key), "missing {key}");
        }
        let packages: Vec<&str> = software
            .windows_apps
            .iter()
            .flat_map(|w| w.packages.iter().map(String::as_str))
            .collect();
        for wanted in [
            "Microsoft.BingNews",
            "Microsoft.GamingApp",
            "Clipchamp.Clipchamp",
            "MSTeams",
        ] {
            assert!(packages.contains(&wanted), "{wanted} not removed");
        }
        for p in &packages {
            assert!(
                !is_kept_windows_app(p),
                "{p} is removed but the lab keeps it"
            );
        }
        let one_drive: Vec<&WindowsAppEntry> = software
            .windows_apps
            .iter()
            .filter(|w| w.one_drive)
            .collect();
        assert_eq!(one_drive.len(), 1);
        assert!(one_drive[0].enabled);
        assert!(text.contains("\"OneDrive\":true"));
        for w in &software.windows_apps {
            assert!(
                !(w.packages.is_empty()
                    && w.capabilities.is_empty()
                    && w.features.is_empty()
                    && !w.one_drive),
                "{} removes nothing",
                w.name
            );
        }
        // Media Player stays unless the teacher ticks it.
        let media = software
            .windows_apps
            .iter()
            .find(|w| w.packages.iter().any(|p| p == "Microsoft.ZuneMusic"))
            .unwrap();
        assert!(!media.enabled);
        // The lab's own tools are kept, also when typed as a pattern.
        for kept in [
            "Microsoft.WindowsCalculator",
            "microsoft.secHealthUI",
            "Microsoft.HEVCVideoExtension",
            "Microsoft.*",
        ] {
            assert!(is_kept_windows_app(kept), "{kept}");
        }
    }

    #[test]
    fn startup_script_keeps_the_same_windows_apps() {
        let startup = SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabStartup.ps1")
            .unwrap()
            .1;
        let start = startup.find("$KeptWindowsApps = @(").expect("keep list");
        let block = &startup[start..start + startup[start..].find(')').unwrap()];
        for (pattern, _) in KEPT_WINDOWS_APPS {
            assert!(
                block.contains(&format!("'{pattern}'")),
                "{pattern} missing from $KeptWindowsApps"
            );
        }
        assert_eq!(block.matches('\'').count(), KEPT_WINDOWS_APPS.len() * 2);
        assert!(startup.contains(".WindowsApps"));
        assert!(startup.contains("Remove-LabOneDrive"));
        for key in ["'Packages'", "'Capabilities'", "'Features'", "'OneDrive'"] {
            assert!(startup.contains(key), "{key}");
        }
    }

    #[test]
    fn older_lists_get_the_built_in_windows_apps_unsaved() {
        let defaults: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(missing_windows_apps(&defaults).is_empty());
        // A list from before Lab Manager had this list: all of them, with their own ticks.
        let old: SoftwareList = serde_json::from_str(r#"{"Apps":[],"Remove":[]}"#).unwrap();
        assert!(old.windows_apps.is_empty());
        let missing = missing_windows_apps(&old);
        assert_eq!(missing, defaults.windows_apps);
        // An entry the teacher kept (unticked) is not offered again.
        let mut kept = defaults.clone();
        kept.windows_apps[0].enabled = false;
        let name = kept.windows_apps[0].name.clone();
        kept.windows_apps.retain(|w| w.name == name);
        assert!(missing_windows_apps(&kept).iter().all(|w| w.name != name));
    }

    #[test]
    fn overlapping_name_patterns() {
        assert!(patterns_overlap(
            "Eclipse Temurin JDK*21*",
            "Eclipse Temurin JDK with Hotspot 21.*"
        ));
        assert!(patterns_overlap("Google Chrome", "google chrome"));
        assert!(patterns_overlap("Adobe Acrobat*", "Adobe Acrobat (64-bit)"));
        assert!(!patterns_overlap(
            "Eclipse Temurin JDK with Hotspot 25.*",
            "Eclipse Temurin JDK with Hotspot 21.*"
        ));
        assert!(!patterns_overlap("LibreOffice*", "Google Chrome"));
        assert!(!patterns_overlap("", "Google Chrome"));
    }

    #[test]
    fn older_lists_get_the_new_built_in_entries_unsaved() {
        let mut old: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        old.remove.clear();
        // A lab that still installs Java 21: its removal is offered unticked.
        old.apps[1].match_pattern = "Eclipse Temurin JDK*21*".into();
        let missing = missing_removals(&old);
        assert_eq!(missing.len(), 5);
        let jdk21 = missing.iter().find(|r| r.name.contains("21")).unwrap();
        assert!(!jdk21.enabled);
        assert!(missing
            .iter()
            .filter(|r| !r.name.contains("21"))
            .all(|r| r.enabled));
        let defaults: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        assert!(missing_removals(&defaults).is_empty());

        // A lab whose Workbench entry still matches every version (it installed Workbench 26):
        // removing Workbench 26 is offered unticked, as it overlaps that entry.
        let mut wide: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        wide.remove.retain(|r| r.match_pattern != "MySQL Workbench");
        let workbench = wide
            .apps
            .iter_mut()
            .find(|a| a.name == "MySQL Workbench")
            .unwrap();
        workbench.match_pattern = "MySQL Workbench*".into();
        let offered = missing_removals(&wide);
        assert_eq!(offered.len(), 1);
        assert!(!offered[0].enabled);

        let mut programs: AllowedPrograms = serde_json::from_str(DEFAULT_PROGRAMS_JSON).unwrap();
        assert!(missing_folder_suggestions(&programs).is_empty());
        let python = programs.disabled_program_folders.remove(0);
        programs.disabled_program_folders.clear();
        programs.allowed_program_folders.push(python.clone());
        let suggested = missing_folder_suggestions(&programs);
        assert!(!suggested.is_empty() && !suggested.contains(&python));
    }

    #[test]
    fn json_keys_match_powershell_names() {
        // The scripts read these exact property names.
        let software: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        let text = serde_json::to_string(&software).unwrap();
        for key in [
            "\"Apps\"",
            "\"Remove\"",
            "\"Match\"",
            "\"AfterFile\"",
            "\"AfterArgs\"",
            "\"Enabled\"",
        ] {
            assert!(text.contains(key), "missing {key}");
        }
        for key in ["\"UninstallArgs\"", "\"Features\""] {
            assert!(text.contains(key), "missing {key}");
        }
        let programs: AllowedPrograms = serde_json::from_str(DEFAULT_PROGRAMS_JSON).unwrap();
        let text = serde_json::to_string(&programs).unwrap();
        for key in [
            "\"AllowedProgramFolders\"",
            "\"DisabledProgramFolders\"",
            "\"BlockedWindowsTools\"",
            "\"DisabledWindowsTools\"",
            "\"BlockStoreApps\"",
        ] {
            assert!(text.contains(key), "missing {key}");
        }
        // printers.json: written by Set-LabPrinter.ps1, read by the startup script.
        let share = SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Set-LabPrinter.ps1")
            .unwrap()
            .1;
        let startup = SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabStartup.ps1")
            .unwrap()
            .1;
        for key in ["ShareName", "Enabled", "Default", "DriverName", "DriverInf"] {
            assert!(
                share.contains(&format!("{key} =")),
                "Set-LabPrinter.ps1: {key}"
            );
            assert!(
                startup.contains(&format!(".{key}")),
                "Invoke-LabStartup.ps1: {key}"
            );
        }
        assert!(share.contains("Printers = @("));
        assert!(startup.contains(".Printers"));
        let lab = serde_json::to_string(&LabConfig::default()).unwrap();
        for key in [
            "\"NetBios\"",
            "\"AdGuardIp\"",
            "\"PcPrefix\"",
            "\"FilterSubnets\"",
            "\"StudentFiles\"",
            "\"ResetStudentProfile\"",
            "\"PcAddresses\"",
            "\"ServerIsStudentSeat\"",
            "\"ExamUser\"",
        ] {
            assert!(lab.contains(key), "missing {key}");
        }
        // Locked mode: the setup and startup scripts read the exam account's name.
        let setup = SCRIPTS
            .iter()
            .find(|(n, _)| *n == "Invoke-LabSetup.ps1")
            .unwrap()
            .1;
        let common = SCRIPTS
            .iter()
            .find(|(n, _)| *n == "LabCommon.ps1")
            .unwrap()
            .1;
        assert!(
            common.contains("Properties['ExamUser']"),
            "LabCommon.ps1: ExamUser"
        );
        assert!(setup.contains("Get-LabExamUser"), "Invoke-LabSetup.ps1");
        assert!(startup.contains("Get-LabExamUser"), "Invoke-LabStartup.ps1");
        // An older lab.json without it gets the default account.
        let old = DEFAULT_LAB_JSON.replacen("\"ExamUser\": \"exam\",", "", 1);
        let cfg: LabConfig = serde_json::from_str(&old).unwrap();
        assert_eq!(cfg.exam_user, "exam");
    }

    #[test]
    fn pc_names_and_ips() {
        let cfg = LabConfig::default();
        let names = cfg.pc_names();
        assert_eq!(names.first().unwrap(), "LAB-01");
        assert_eq!(names.last().unwrap(), "LAB-39");
        assert_eq!(cfg.pc_ip(7), "192.168.10.107");
    }

    #[test]
    fn no_dhcp_left() {
        // The lab has no DHCP server: the PCs get fixed addresses from Join-LabPC.ps1.
        assert!(SCRIPTS.iter().all(|(name, _)| !name.contains("Dhcp")));
        assert!(!DEFAULT_LAB_JSON.contains("Dhcp"));
        // An older lab.json with the DHCP keys still loads.
        let old = DEFAULT_LAB_JSON.replacen('{', "{\"DhcpStart\": \"192.168.10.100\",", 1);
        let cfg: LabConfig = serde_json::from_str(&old).unwrap();
        assert_eq!(cfg, LabConfig::default());
    }

    #[test]
    fn pc_addresses_and_seats() {
        let mut cfg = LabConfig::default();
        assert_eq!(cfg.pc_ip(7), "192.168.10.107");
        assert_eq!(cfg.seat_count(), 40);
        cfg.pc_addresses
            .insert("7".into(), " 192.168.10.200 ".into());
        cfg.pc_addresses.insert("8".into(), "192.168.10.108".into());
        cfg.pc_addresses
            .insert("50".into(), "192.168.10.250".into());
        assert_eq!(cfg.pc_ip(7), "192.168.10.200");
        assert_eq!(cfg.pc_ip(9), "192.168.10.109");
        assert_eq!(
            cfg.pc_ip_summary(),
            "192.168.10.101 to 192.168.10.139 (changed: LAB-07 = 192.168.10.200)"
        );
        cfg.tidy_pc_addresses();
        assert_eq!(cfg.pc_addresses.len(), 1, "{:?}", cfg.pc_addresses);
        cfg.server_is_student_seat = false;
        assert_eq!(cfg.seat_count(), 39);
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(text.contains("\"PcAddresses\":{\"7\":\"192.168.10.200\"}"));
    }

    #[test]
    fn settings_from_before_1_5_keep_the_server_seat() {
        let old = DEFAULT_LAB_JSON.replace("\"ServerIsStudentSeat\": true,", "");
        assert!(!old.contains("ServerIsStudentSeat"));
        let cfg: LabConfig = serde_json::from_str(&old).unwrap();
        assert!(cfg.server_is_student_seat);
        assert!(cfg.pc_addresses.is_empty());
    }

    #[test]
    fn old_settings_get_an_adguard_address() {
        let old = DEFAULT_LAB_JSON
            .replace("\"AdGuardIp\": \"192.168.10.11\",", "")
            .replace("192.168.10.", "10.0.5.");
        let mut cfg: LabConfig = serde_json::from_str(&old).unwrap();
        assert_eq!(cfg.adguard_ip, "");
        cfg.fill_missing();
        assert_eq!(cfg.adguard_ip, "10.0.5.11");
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(text.contains("\"AdGuardIp\":\"10.0.5.11\""));
    }

    #[test]
    fn join_kit_is_complete() {
        let dir = std::env::temp_dir().join(format!("labmanager-kit-{}", std::process::id()));
        let cfg = LabConfig {
            software_root: dir.to_string_lossy().into_owned(),
            ..LabConfig::default()
        };
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let settings = cfg.write_join_kit(&json).unwrap();
        let kit = cfg.join_kit_dir();
        assert_eq!(settings, kit.join("Config").join("lab.json"));
        let launcher = fs::read_to_string(kit.join(JOIN_KIT_LAUNCHER)).unwrap();
        assert!(launcher.contains("%~dp0Scripts\\Join-LabPC.ps1"));
        assert!(launcher.contains("\r\n"));
        for name in JOIN_KIT_SCRIPTS {
            let text = fs::read_to_string(kit.join("Scripts").join(name)).unwrap();
            assert!(text.starts_with('\u{feff}'), "{name} needs a BOM");
        }
        let back: LabConfig = load_json(&settings).unwrap();
        assert_eq!(back, cfg);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_script_is_ascii() {
        // Windows PowerShell 5.1 is picky about encodings; keep the scripts plain ASCII.
        for (name, text) in SCRIPTS {
            assert!(text.is_ascii(), "{name} contains non-ASCII characters");
        }
    }

    /// The names of a script's own parameters that carry a `[ValidateSet(...)]`, and where
    /// the script body after its `param(...)` block starts.
    fn validate_set_params(text: &str) -> (Vec<String>, usize) {
        let Some(start) = text.find("\nparam(") else {
            return (Vec::new(), 0);
        };
        let len = text[start..].find("\n)").unwrap_or(text.len() - start);
        let block = &text[start..start + len];
        let names = block
            .lines()
            .filter(|l| l.contains("[ValidateSet("))
            .filter_map(|l| {
                // The parameter's own name is the first `$` after the attribute; a later
                // `$` could be in a default value or a comment.
                let attr = &l[l.find("[ValidateSet(")?..];
                let name: String = attr[attr.find('$')? + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                (!name.is_empty()).then_some(name)
            })
            .collect();
        (names, start + len)
    }

    /// Whether `body` (lowercase) assigns to the variable `$var` (lowercase): `$var = ...` or
    /// `$var=...`, but not `$variable = ...` or a comparison `$var == ...`. The scripts are
    /// plain ASCII (`scripts_are_ascii`), so byte offsets are character offsets.
    fn assigns_to(body: &str, var: &str) -> bool {
        let needle = format!("${var}");
        body.match_indices(&needle).any(|(i, _)| {
            let rest = &body[i + needle.len()..];
            let whole_name = !rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let rest = rest.trim_start_matches([' ', '\t']);
            whole_name && rest.starts_with('=') && !rest.starts_with("==")
        })
    }

    #[test]
    fn no_script_assigns_to_a_validated_parameter() {
        // PowerShell variable names ignore case, so `$mode = 'Unknown'` assigns to a
        // `[ValidateSet(...)] $Mode` parameter and fails ("cannot be validated").
        for (name, text) in SCRIPTS {
            let (params, body) = validate_set_params(text);
            let lower = text[body..].to_ascii_lowercase();
            for param in params {
                assert!(
                    !assigns_to(&lower, &param.to_ascii_lowercase()),
                    "{name} assigns to its parameter ${param}"
                );
            }
        }
    }

    #[test]
    fn validated_parameters_are_found() {
        let text = "x\nparam(\n    [Parameter(Mandatory)][ValidateSet('A', 'B')][string]$Mode,\n    [ValidateSet('X')][string]$Kind = $env:LAB_KIND, # $comment\n    [string]$Name\n)\n$mode = 'C'\n";
        let (params, body) = validate_set_params(text);
        assert_eq!(params, ["Mode", "Kind"]);
        assert!(text[body..].starts_with("\n)\n$mode"));
    }

    #[test]
    fn assignments_to_a_variable_are_found() {
        assert!(assigns_to("$mode = 'c'", "mode"));
        assert!(assigns_to("x\n$mode='c'", "mode"));
        assert!(assigns_to("$mode\t= 'c'", "mode"));
        assert!(!assigns_to("$model = 'c'", "mode"));
        assert!(!assigns_to("$mode_x = 'c'", "mode"));
        assert!(!assigns_to("if ($mode == 'c') {}", "mode"));
        assert!(!assigns_to("switch ($mode) {}", "mode"));
    }

    #[test]
    fn write_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("labmanager-test-{}", std::process::id()));
        let path = dir.join("x").join("software.json");
        let software: SoftwareList = serde_json::from_str(DEFAULT_SOFTWARE_JSON).unwrap();
        save_json(&path, &software).unwrap();
        let back: SoftwareList = load_json(&path).unwrap();
        assert_eq!(back, software);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_or_many_accepts_null_single_and_array() {
        #[derive(Deserialize)]
        struct Sample {
            #[serde(default, deserialize_with = "one_or_many")]
            items: Vec<String>,
        }
        let empty: Sample = serde_json::from_str(r#"{"items":null}"#).unwrap();
        assert!(empty.items.is_empty());
        let one: Sample = serde_json::from_str(r#"{"items":"LAB-01"}"#).unwrap();
        assert_eq!(one.items, vec!["LAB-01"]);
        let many: Sample = serde_json::from_str(r#"{"items":["LAB-01","LAB-02"]}"#).unwrap();
        assert_eq!(many.items, vec!["LAB-01", "LAB-02"]);
    }
}

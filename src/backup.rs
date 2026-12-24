//! Backup and restore in one file (Backup page).
//!
//! A backup is a zip of the lab's settings, lists, custom scripts, wallpaper and the parts only
//! the server can read (`Backup-LabSettings.ps1`: Group Policy, Veyon key, AdGuard Home), encrypted
//! with a password in the age format (scrypt, ChaCha20-Poly1305). Other age tools can open it
//! too (`age -d`). The password stays in the app: it is never given to PowerShell.
//!
//! Zip layout: `manifest.json`, `App/` (the app's lab.json, setup progress and practical
//! records), `Config/` (the
//! share's Config folder), `LabScripts/`, `Wallpaper/wallpaper.jpg`, `LabClient/logo.png`,
//! `Server/` (from the script).

use crate::config::{self, LabConfig};
use age::secrecy::SecretString;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

/// File extension of a backup file.
pub const EXTENSION: &str = "labbackup";
/// Backups kept in the backup folder; older ones are deleted after a new one is made.
pub const KEEP: usize = 8;
/// Shortest backup password.
pub const MIN_PASSWORD: usize = 12;
/// Version of the zip layout; a newer one is refused instead of half-restored.
const FORMAT: u32 = 1;
/// Largest backup file the app opens (the zip is held in memory).
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// What a backup holds and where it comes from: `manifest.json` in the zip.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Manifest {
    pub format: u32,
    pub app_version: String,
    pub server_name: String,
    /// Local time on the server, `YYYY-MM-DD HH:MM`.
    pub created: String,
    /// Server parts that were there: GroupPolicy, VeyonKey, VeyonConfig, AdGuard.
    #[serde(default)]
    pub parts: Vec<String>,
    /// From the setup progress, to re-apply the same modes: AllowList, BlockList, Off or "".
    #[serde(default)]
    pub web_filter_mode: String,
    /// Audit, Enforce or "".
    #[serde(default)]
    pub app_locker_mode: String,
    #[serde(default)]
    pub steps_done: Vec<u8>,
    /// Center, Stretch, Fit, Fill or "" (no lab wallpaper).
    #[serde(default)]
    pub wallpaper_style: String,
}

/// `server-info.json`, written by Backup-LabSettings.ps1.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ServerInfo {
    server_name: String,
    created: String,
    file_stamp: String,
    #[serde(default)]
    parts: Option<Vec<String>>,
    #[serde(default)]
    wallpaper_style: String,
}

/// One file in the backup, by its name in the zip (`/` separated).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

/// The backup folder on the server: `<drive of SoftwareRoot>\Backups`, Administrators only.
/// Same rule as Get-LabBackupFolder in LabCommon.ps1.
pub fn backups_dir(cfg: &LabConfig) -> PathBuf {
    let drive = cfg.software_root.get(..2).unwrap_or("D:");
    PathBuf::from(format!(r"{drive}\Backups"))
}

/// Why a new backup password cannot be used, if it cannot.
pub fn password_problem(password: &str, again: &str) -> Option<&'static str> {
    if password.chars().count() < MIN_PASSWORD {
        Some("The backup password needs at least 12 characters.")
    } else if password != again {
        Some("The two passwords are not the same.")
    } else {
        None
    }
}

/// A zip name that stays inside the folder it is unpacked to: relative, no `..`, no drive,
/// no backslash, no empty part.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('\\')
        && !name.contains(':')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Packs `entries` into a zip and encrypts it with `password`. `work_factor` (scrypt log2 N)
/// is only set by tests; the default takes about a second on the machine that packs.
pub fn pack(entries: &[Entry], password: &str, work_factor: Option<u8>) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for entry in entries {
        if !safe_name(&entry.name) {
            return Err(format!("Unsafe file name in the backup: {}", entry.name));
        }
        zip.start_file(entry.name.as_str(), options)
            .and_then(|()| {
                zip.write_all(&entry.data)
                    .map_err(zip::result::ZipError::from)
            })
            .map_err(|e| format!("Could not add {} to the backup: {e}", entry.name))?;
    }
    let plain = zip
        .finish()
        .map_err(|e| format!("Could not finish the backup: {e}"))?
        .into_inner();

    let mut recipient = age::scrypt::Recipient::new(SecretString::from(password.to_owned()));
    if let Some(log_n) = work_factor {
        recipient.set_work_factor(log_n);
    }
    let encryptor = age::Encryptor::with_recipients(std::iter::once(&recipient as _))
        .map_err(|e| format!("Could not encrypt the backup: {e}"))?;
    let mut out = Vec::with_capacity(plain.len() + 1024);
    let mut writer = encryptor
        .wrap_output(&mut out)
        .map_err(|e| format!("Could not encrypt the backup: {e}"))?;
    writer
        .write_all(&plain)
        .and_then(|()| writer.finish().map(|_| ()))
        .map_err(|e| format!("Could not encrypt the backup: {e}"))?;
    Ok(out)
}

/// Decrypts a backup with `password` and reads every file in it.
pub fn unpack(bytes: &[u8], password: &str) -> Result<Vec<Entry>, String> {
    let decryptor = age::Decryptor::new_buffered(bytes)
        .map_err(|e| format!("This is not a Lab Manager backup file: {e}"))?;
    if !decryptor.is_scrypt() {
        return Err(
            "This file is not protected with a password, so it is not a Lab Manager backup.".into(),
        );
    }
    let identity = age::scrypt::Identity::new(SecretString::from(password.to_owned()));
    let mut reader = decryptor
        .decrypt(std::iter::once(&identity as _))
        .map_err(|e| match e {
            age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => {
                "Wrong backup password.".to_string()
            }
            other => format!("Could not open the backup: {other}"),
        })?;
    let mut plain = Vec::new();
    reader
        .read_to_end(&mut plain)
        .map_err(|e| format!("The backup file is damaged: {e}"))?;

    let mut archive = zip::ZipArchive::new(Cursor::new(plain))
        .map_err(|e| format!("The backup file is damaged: {e}"))?;
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("The backup file is damaged: {e}"))?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .name()
            .map_err(|e| format!("The backup file is damaged: {e}"))?
            .into_owned();
        if !safe_name(&name) {
            return Err(format!("The backup holds an unsafe file name: {name}"));
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data)
            .map_err(|e| format!("Could not read {name} from the backup: {e}"))?;
        entries.push(Entry { name, data });
    }
    Ok(entries)
}

/// The manifest of an unpacked backup; refuses a format newer than this app knows.
pub fn manifest_of(entries: &[Entry]) -> Result<Manifest, String> {
    let entry = entries
        .iter()
        .find(|e| e.name == "manifest.json")
        .ok_or("The backup has no manifest.json: it was not made by Lab Manager.")?;
    let text = String::from_utf8_lossy(&entry.data);
    let manifest: Manifest = serde_json::from_str(config::strip_bom(&text))
        .map_err(|e| format!("The backup's manifest.json is not valid: {e}"))?;
    if manifest.format > FORMAT {
        return Err(format!(
            "This backup was made by a newer Lab Manager ({}). Update Lab Manager first.",
            manifest.app_version
        ));
    }
    Ok(manifest)
}

/// The settings saved in the backup (the app's own lab.json).
pub fn settings_of(entries: &[Entry]) -> Result<LabConfig, String> {
    let entry = entries
        .iter()
        .find(|e| e.name == "App/lab.json")
        .ok_or("The backup has no Lab Manager settings.")?;
    let text = String::from_utf8_lossy(&entry.data);
    let mut cfg: LabConfig = serde_json::from_str(config::strip_bom(&text))
        .map_err(|e| format!("The settings in the backup are not valid: {e}"))?;
    cfg.fill_missing();
    Ok(cfg)
}

/// Every file under `dir`, named `prefix/relative/path`. A missing folder adds nothing.
fn add_tree(entries: &mut Vec<Entry>, dir: &Path, prefix: &str) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let listing = fs::read_dir(&folder)
            .map_err(|e| format!("Could not read {}: {e}", folder.display()))?;
        for item in listing {
            let item = item.map_err(|e| format!("Could not read {}: {e}", folder.display()))?;
            let path = item.path();
            let kind = item
                .file_type()
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(dir)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let parts: Vec<String> = relative
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                add_file(entries, &path, &format!("{prefix}/{}", parts.join("/")))?;
            }
        }
    }
    Ok(())
}

/// A consistent copy of the practical records (`App/practicals.db`), if there are any. The
/// service may be writing to them, so they are copied by SQLite, not read as a file.
fn add_records(entries: &mut Vec<Entry>, db: &Path, staging: &Path) -> Result<(), String> {
    if !db.is_file() {
        return Ok(());
    }
    // Next to the staging folder, not in it: everything in there is packed as Server/.
    let copy = staging.with_extension("practicals.db");
    let result = crate::history::History::open(db)
        .and_then(|history| history.snapshot_to(&copy))
        .and_then(|()| add_file(entries, &copy, "App/practicals.db"));
    let removed = match fs::remove_file(&copy) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "Could not delete {} ({e}); delete it by hand.",
            copy.display()
        )),
        _ => Ok(()),
    };
    result.and(removed)
}

/// One file, if it exists.
fn add_file(entries: &mut Vec<Entry>, path: &Path, name: &str) -> Result<(), String> {
    match fs::read(path) {
        Ok(data) => {
            entries.push(Entry {
                name: name.to_string(),
                data,
            });
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

/// What the app adds to the server parts gathered in `staging`: its settings and setup progress,
/// the share's Config folder, the custom scripts and the wallpaper. Returns the entries
/// (manifest first) and the file name for the backup.
pub fn collect(
    cfg: &LabConfig,
    settings_path: &Path,
    progress: Option<(&Path, &crate::wizard::SetupProgress)>,
    staging: &Path,
) -> Result<(Vec<Entry>, String), String> {
    let info_path = staging.join("server-info.json");
    let info_text = config::read_text(&info_path)?;
    let info: ServerInfo = serde_json::from_str(&info_text)
        .map_err(|e| format!("{} is not valid: {e}", info_path.display()))?;

    let mut entries = Vec::new();
    add_file(&mut entries, settings_path, "App/lab.json")?;
    if let Some((path, _)) = progress {
        add_file(&mut entries, path, "App/setup-progress.json")?;
    }
    add_records(&mut entries, &crate::history::db_path(), staging)?;
    add_tree(&mut entries, &cfg.config_dir(), "Config")?;
    add_tree(&mut entries, &cfg.custom_scripts_dir(), "LabScripts")?;
    add_file(
        &mut entries,
        &crate::wallpaper::shared_file(cfg),
        "Wallpaper/wallpaper.jpg",
    )?;
    add_file(
        &mut entries,
        &crate::logo::shared_file(cfg),
        "LabClient/logo.png",
    )?;
    add_tree(&mut entries, staging, "Server")?;

    let (web_filter_mode, app_locker_mode, steps_done) = match progress {
        Some((_, p)) => (
            p.web_filter_mode.clone(),
            p.app_locker_mode.clone(),
            p.steps_done.iter().copied().collect(),
        ),
        None => Default::default(),
    };
    let manifest = Manifest {
        format: FORMAT,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        server_name: info.server_name.clone(),
        created: info.created,
        parts: info.parts.unwrap_or_default(),
        web_filter_mode,
        app_locker_mode,
        steps_done,
        wallpaper_style: info.wallpaper_style,
    };
    let json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    entries.insert(
        0,
        Entry {
            name: "manifest.json".into(),
            data: json,
        },
    );
    let name = file_name(&info.server_name, &info.file_stamp);
    Ok((entries, name))
}

/// Adds the app's files to the server parts in `staging`, encrypts everything into a new file
/// in the backup folder, deletes older backups beyond [`KEEP`], and always deletes `staging`
/// (it holds unencrypted settings). Returns the file and how many old ones were deleted.
pub fn save_and_clean(
    cfg: &LabConfig,
    settings_path: &Path,
    progress: Option<(&Path, &crate::wizard::SetupProgress)>,
    staging: &Path,
    password: &str,
) -> Result<(PathBuf, usize), String> {
    let result = (|| {
        let (entries, name) = collect(cfg, settings_path, progress, staging)?;
        let packed = pack(&entries, password, None)?;
        let dir = backups_dir(cfg);
        let file = dir.join(name);
        let tmp = file.with_extension("tmp-labmanager");
        fs::write(&tmp, &packed)
            .and_then(|()| fs::rename(&tmp, &file))
            .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
        let pruned = prune(&dir, KEEP)?.len();
        Ok((file, pruned))
    })();
    let cleanup = fs::remove_dir_all(staging).map_err(|e| {
        format!(
            "Could not delete {} ({e}). Delete it by hand: it holds unencrypted settings.",
            staging.display()
        )
    });
    result.and_then(|saved| cleanup.map(|()| saved))
}

/// `LabBackup SERVER01 2026-12-15 1042.labbackup`; anything but letters, digits, `-` and spaces
/// is left out, so the name is always a plain file name.
pub fn file_name(server: &str, stamp: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ' ')
            .collect::<String>()
            .trim()
            .to_string()
    };
    format!("LabBackup {} {}.{EXTENSION}", clean(server), clean(stamp))
}

/// Writes the unpacked files under `dir` (which must not exist yet).
pub fn write_entries(entries: &[Entry], dir: &Path) -> Result<(), String> {
    if dir.exists() {
        return Err(format!("{} already exists.", dir.display()));
    }
    for entry in entries {
        if !safe_name(&entry.name) {
            return Err(format!("Unsafe file name in the backup: {}", entry.name));
        }
        let path = entry
            .name
            .split('/')
            .fold(dir.to_path_buf(), |p, part| p.join(part));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        fs::write(&path, &entry.data)
            .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Backup files in `dir`, newest first.
pub fn list(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let Ok(listing) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<_> = listing
        .filter_map(Result::ok)
        .filter_map(|item| {
            let path = item.path();
            let meta = item.metadata().ok()?;
            let is_backup = meta.is_file()
                && path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION));
            is_backup.then(|| {
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                (path, meta.len(), modified)
            })
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.2));
    files
}

/// Deletes the oldest backups beyond `keep`; returns the deleted files.
pub fn prune(dir: &Path, keep: usize) -> Result<Vec<PathBuf>, String> {
    let mut deleted = Vec::new();
    for (path, _, _) in list(dir).into_iter().skip(keep) {
        fs::remove_file(&path).map_err(|e| format!("Could not delete {}: {e}", path.display()))?;
        deleted.push(path);
    }
    Ok(deleted)
}

/// Reads a backup file, refusing one too large to be a Lab Manager backup.
pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(format!(
            "{} is {} MB, too large for a Lab Manager backup.",
            path.display(),
            size / (1024 * 1024)
        ));
    }
    fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, data: &str) -> Entry {
        Entry {
            name: name.into(),
            data: data.as_bytes().to_vec(),
        }
    }

    fn sample() -> Vec<Entry> {
        let manifest = Manifest {
            format: FORMAT,
            app_version: "1.13.0".into(),
            server_name: "SERVER01".into(),
            created: "2026-12-15 10:42".into(),
            parts: vec!["GroupPolicy".into(), "VeyonKey".into()],
            web_filter_mode: "AllowList".into(),
            app_locker_mode: "Enforce".into(),
            steps_done: vec![1, 2, 8],
            wallpaper_style: "Fill".into(),
        };
        vec![
            Entry {
                name: "manifest.json".into(),
                data: serde_json::to_vec(&manifest).unwrap(),
            },
            Entry {
                name: "App/lab.json".into(),
                data: serde_json::to_vec(&LabConfig::default()).unwrap(),
            },
            entry("Config/AllowedSites.txt", "example.com\n"),
            entry(
                "Server/Veyon/teacher_private_key.pem",
                "-----BEGIN PRIVATE KEY-----",
            ),
        ]
    }

    #[test]
    fn pack_and_unpack_round_trip() {
        let packed = pack(&sample(), "correct horse battery", Some(4)).unwrap();
        assert!(packed.starts_with(b"age-encryption.org/v1"));
        // The private key is not readable in the file.
        assert!(!packed
            .windows(b"PRIVATE KEY".len())
            .any(|w| w == b"PRIVATE KEY"));
        let entries = unpack(&packed, "correct horse battery").unwrap();
        assert_eq!(entries, sample());
        let manifest = manifest_of(&entries).unwrap();
        assert_eq!(manifest.server_name, "SERVER01");
        assert_eq!(manifest.steps_done, [1, 2, 8]);
        assert_eq!(settings_of(&entries).unwrap(), LabConfig::default());
    }

    #[test]
    fn wrong_password_and_damaged_files_are_refused() {
        let packed = pack(&sample(), "correct horse battery", Some(4)).unwrap();
        assert_eq!(
            unpack(&packed, "wrong password here").unwrap_err(),
            "Wrong backup password."
        );
        assert!(unpack(b"not a backup", "correct horse battery").is_err());
        let mut cut = packed.clone();
        cut.truncate(packed.len() - 20);
        assert!(unpack(&cut, "correct horse battery").is_err());
    }

    #[test]
    fn unsafe_names_are_refused() {
        for bad in ["../x", "/etc/x", "a//b", r"a\b", "C:/x", "a/./b", ""] {
            assert!(!safe_name(bad), "{bad}");
            assert!(pack(&[entry(bad, "x")], "correct horse battery", Some(4)).is_err());
        }
        assert!(safe_name("Config/Lists/AllowedSites.txt"));
    }

    #[test]
    fn newer_formats_are_refused() {
        let mut entries = sample();
        entries[0].data =
            br#"{"Format":2,"AppVersion":"9.0.0","ServerName":"S","Created":"x"}"#.to_vec();
        assert!(manifest_of(&entries)
            .unwrap_err()
            .contains("newer Lab Manager"));
        assert!(manifest_of(&entries[1..]).is_err());
    }

    #[test]
    fn passwords_and_file_names() {
        assert!(password_problem("short", "short").is_some());
        assert!(password_problem("twelve chars", "twelve charz").is_some());
        assert_eq!(password_problem("twelve chars", "twelve chars"), None);
        assert_eq!(
            file_name("SERVER01", "2026-12-15 1042"),
            "LabBackup SERVER01 2026-12-15 1042.labbackup"
        );
        assert_eq!(
            file_name(r"..\evil", "2026/12/15"),
            "LabBackup evil 20261215.labbackup"
        );
    }

    #[test]
    fn practical_records_are_copied_by_sqlite() {
        let root = std::env::temp_dir().join(format!("lab-backup-records-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let staging = root.join(".staging-1");
        fs::create_dir_all(&staging).unwrap();
        let mut entries = Vec::new();
        add_records(&mut entries, &root.join("none.db"), &staging).unwrap();
        assert!(entries.is_empty());
        let db = root.join("practicals.db");
        drop(crate::history::History::open(&db).unwrap());
        add_records(&mut entries, &db, &staging).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "App/practicals.db");
        assert!(entries[0].data.starts_with(b"SQLite format 3"));
        // The copy is not left behind, and nothing was put in the staging folder.
        assert!(!root.join(".staging-1.practicals.db").exists());
        assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn collect_write_list_and_prune() {
        let root = std::env::temp_dir().join(format!("lab-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cfg = LabConfig {
            software_root: root.join("Software").to_string_lossy().into_owned(),
            ..LabConfig::default()
        };
        fs::create_dir_all(cfg.config_dir().join("Lists")).unwrap();
        fs::write(cfg.config_dir().join("lab.json"), "{}").unwrap();
        fs::write(cfg.config_dir().join("Lists").join("a.txt"), "a").unwrap();
        let staging = root.join("staging");
        fs::create_dir_all(staging.join("Veyon")).unwrap();
        fs::write(staging.join("Veyon").join("k.pem"), "key").unwrap();
        fs::write(
            staging.join("server-info.json"),
            "\u{feff}{\"ServerName\":\"SERVER01\",\"Created\":\"2026-12-15 10:42\",\"FileStamp\":\"2026-12-15 1042\",\"Parts\":null,\"WallpaperStyle\":\"\"}",
        )
        .unwrap();
        let settings = root.join("app-lab.json");
        fs::write(&settings, "{}").unwrap();

        let (entries, name) = collect(&cfg, &settings, None, &staging).unwrap();
        assert_eq!(name, "LabBackup SERVER01 2026-12-15 1042.labbackup");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names[0], "manifest.json");
        for expected in [
            "App/lab.json",
            "Config/lab.json",
            "Config/Lists/a.txt",
            "Server/Veyon/k.pem",
            "Server/server-info.json",
        ] {
            assert!(names.contains(&expected), "{expected} in {names:?}");
        }
        assert!(manifest_of(&entries).unwrap().parts.is_empty());

        let out = root.join("restore");
        write_entries(&entries, &out).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("Server/Veyon/k.pem")).unwrap(),
            "key"
        );
        assert!(write_entries(&entries, &out).is_err());

        let backups = root.join("Backups");
        fs::create_dir_all(&backups).unwrap();
        for n in 0..10 {
            fs::write(backups.join(format!("b{n}.{EXTENSION}")), "x").unwrap();
        }
        fs::write(backups.join("notes.txt"), "x").unwrap();
        assert_eq!(list(&backups).len(), 10);
        assert_eq!(prune(&backups, KEEP).unwrap().len(), 2);
        assert_eq!(list(&backups).len(), KEEP);
        assert!(backups.join("notes.txt").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}

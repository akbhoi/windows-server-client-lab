//! The teacher's own Office Deployment Tool configuration file (Software page, Office card).
//!
//! By default `Invoke-LabSetup.ps1 -Step Office` writes a built-in configuration (Office LTSC
//! 2024 Professional Plus, 64-bit, English). A teacher can choose their own file instead, for
//! example one made with the Office Customization Tool (config.office.com). The app checks it
//! and keeps a copy as `<SoftwareRoot>\Config\OfficeConfiguration.xml`, so backups include it.
//! The script then uses that copy instead of the built-in one, with `SourcePath` set to the
//! share, and writes it as `Office\configuration.xml` (the file the PCs install from).

use crate::config::LabConfig;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The copy in the share's Config folder. Same name as in Invoke-LabSetup.ps1 (Invoke-Office).
pub const FILE_NAME: &str = "OfficeConfiguration.xml";
/// ODT files are a few kilobytes; anything much bigger is the wrong file.
const MAX_BYTES: u64 = 256 * 1024;
/// The product of the built-in configuration, which the Software list's entry matches.
const BUILT_IN_PRODUCT: &str = "ProPlus2024Volume";

/// What a valid configuration file installs, and what the teacher should check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Product IDs, e.g. ProPlus2021Volume.
    pub products: Vec<String>,
    /// Things that work but may not be what the teacher wants.
    pub warnings: Vec<String>,
}

/// Where the app keeps the teacher's configuration file.
pub fn custom_file(cfg: &LabConfig) -> PathBuf {
    cfg.config_dir().join(FILE_NAME)
}

/// Checks the text of an Office Deployment Tool configuration: well-formed XML (no DTD), a
/// `<Configuration>` root with an `<Add>` that has at least one `<Product ID="...">`.
pub fn check(text: &str) -> Result<Summary, String> {
    let doc =
        roxmltree::Document::parse(text).map_err(|e| format!("The file is not valid XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "Configuration" || root.tag_name().namespace().is_some() {
        return Err(format!(
            "The file's main element must be <Configuration>, not <{}>. Is this an Office \
             Deployment Tool configuration file?",
            root.tag_name().name()
        ));
    }
    let adds: Vec<_> = root.children().filter(|n| n.has_tag_name("Add")).collect();
    if adds.is_empty() {
        return Err(
            "The file has no <Add> element, so it would install nothing. Make the file with \
             the Office Customization Tool (config.office.com) and choose it again."
                .to_string(),
        );
    }
    let mut summary = Summary::default();
    for add in &adds {
        for product in add.children().filter(|n| n.has_tag_name("Product")) {
            match product.attribute("ID").map(str::trim) {
                Some(id) if !id.is_empty() => summary.products.push(id.to_string()),
                _ => return Err("A <Product> element has no ID.".to_string()),
            }
        }
    }
    if summary.products.is_empty() {
        return Err(
            "The <Add> element has no <Product ID=\"...\">, so it would install nothing."
                .to_string(),
        );
    }

    let display = root.children().find(|n| n.has_tag_name("Display"));
    let silent = display.is_some_and(|d| {
        d.attribute("Level")
            .is_some_and(|level| level.eq_ignore_ascii_case("None"))
            && d.attribute("AcceptEULA")
                .is_some_and(|accept| accept.eq_ignore_ascii_case("TRUE"))
    });
    if !silent {
        summary.warnings.push(
            "The file does not set <Display Level=\"None\" AcceptEULA=\"TRUE\" />, so Office \
             setup may wait for someone to click on each PC when it installs at startup."
                .to_string(),
        );
    }
    if !summary.products.iter().any(|p| p == BUILT_IN_PRODUCT) {
        summary.warnings.push(
            "This is not Office LTSC 2024 Professional Plus. On the Software page, change the \
             Microsoft Office entry's \"Name in Installed apps\" to the name this Office shows \
             there, or the PCs will install it again at every start."
                .to_string(),
        );
    }
    Ok(summary)
}

/// Reads and checks a configuration file: at most `MAX_BYTES`, UTF-8 (a BOM is allowed).
pub fn read_and_check(path: &Path) -> Result<(String, Summary), String> {
    let file =
        fs::File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!(
            "{} is bigger than {} KB: it is not an Office configuration file.",
            path.display(),
            MAX_BYTES / 1024
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        format!(
            "{} is not saved as UTF-8 text. Save it as UTF-8 and choose it again.",
            path.display()
        )
    })?;
    let text = crate::config::strip_bom(&text).to_string();
    let summary = check(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((text, summary))
}

/// Checks `source` and copies it to the Config folder, replacing any earlier one.
pub fn use_file(cfg: &LabConfig, source: &Path) -> Result<Summary, String> {
    let (text, summary) = read_and_check(source)?;
    let target = custom_file(cfg);
    let dir = cfg.config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    // Write next to the target first, so a half-written file is never used.
    let temp = target.with_extension("tmp");
    if let Err(e) = fs::write(&temp, text.as_bytes()) {
        // The temporary file may not exist; nothing else to clean up.
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not save {}: {e}", target.display()));
    }
    fs::rename(&temp, &target).map_err(|e| {
        // Leave nothing half-done behind; the rename error is the one to report.
        let _ = fs::remove_file(&temp);
        format!("Could not save {}: {e}", target.display())
    })?;
    Ok(summary)
}

/// Removes the copy, so the built-in configuration is used again. The original stays.
pub fn stop_using(cfg: &LabConfig) -> Result<(), String> {
    let target = custom_file(cfg);
    match fs::remove_file(&target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not delete {}: {e}", target.display())),
    }
}

/// The configuration in use: `None` for the built-in one, otherwise the check of the copy
/// (a copy can be edited by hand or restored from a backup, so it is checked again).
pub fn status(cfg: &LabConfig) -> Option<Result<Summary, String>> {
    let path = custom_file(cfg);
    path.is_file()
        .then(|| read_and_check(&path).map(|(_, summary)| summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"<Configuration>
  <Add OfficeClientEdition="64" Channel="PerpetualVL2021">
    <Product ID="ProPlus2021Volume"><Language ID="en-us" /></Product>
    <Product ID="VisioPro2021Volume"><Language ID="en-us" /></Product>
  </Add>
  <Display Level="None" AcceptEULA="TRUE" />
</Configuration>"#;

    #[test]
    fn good_files_list_their_products() {
        let summary = check(GOOD).unwrap();
        assert_eq!(
            summary.products,
            ["ProPlus2021Volume", "VisioPro2021Volume"]
        );
        // Not the built-in product: the Software entry's name must be checked.
        assert_eq!(summary.warnings.len(), 1);
        assert!(summary.warnings[0].contains("Name in Installed apps"));

        let built_in = r#"<?xml version="1.0" encoding="utf-8"?>
<Configuration><Add><Product ID="ProPlus2024Volume" /></Add>
<Display Level="none" AcceptEULA="true" /></Configuration>"#;
        assert_eq!(check(built_in).unwrap().warnings, Vec::<String>::new());
    }

    #[test]
    fn visible_setup_is_a_warning() {
        let text = GOOD.replace("Level=\"None\"", "Level=\"Full\"");
        assert!(check(&text).unwrap().warnings[0].contains("Display Level"));
        let text = GOOD.replace(" AcceptEULA=\"TRUE\"", "");
        assert!(check(&text).unwrap().warnings[0].contains("AcceptEULA"));
        let text =
            r#"<Configuration><Add><Product ID="ProPlus2024Volume" /></Add></Configuration>"#;
        assert_eq!(check(text).unwrap().warnings.len(), 1);
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(check("not xml").unwrap_err().contains("not valid XML"));
        assert!(check("<Configuration><Add>").is_err());
        assert!(check("<Settings />")
            .unwrap_err()
            .contains("<Configuration>"));
        assert!(check("<Configuration />").unwrap_err().contains("<Add>"));
        assert!(check("<Configuration><Add /></Configuration>")
            .unwrap_err()
            .contains("Product"));
        assert!(
            check(r#"<Configuration><Add><Product ID=" " /></Add></Configuration>"#)
                .unwrap_err()
                .contains("no ID")
        );
        let namespaced =
            r#"<x:Configuration xmlns:x="urn:x"><Add><Product ID="A" /></Add></x:Configuration>"#;
        assert!(check(namespaced).is_err());
        // No DTDs (entity expansion).
        let dtd = r#"<!DOCTYPE Configuration [<!ENTITY a "aaaa">]><Configuration><Add><Product ID="&a;" /></Add></Configuration>"#;
        assert!(check(dtd).is_err());
    }

    #[test]
    fn use_read_and_stop_using() {
        let root = std::env::temp_dir().join(format!("lab-office-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let cfg = LabConfig {
            software_root: root.join("Software").to_string_lossy().into_owned(),
            ..LabConfig::default()
        };
        assert_eq!(status(&cfg), None);

        let source = root.join("mine.xml");
        fs::write(&source, format!("\u{feff}{GOOD}")).unwrap();
        let summary = use_file(&cfg, &source).unwrap();
        assert_eq!(summary.products.len(), 2);
        assert_eq!(status(&cfg), Some(Ok(summary)));
        // Saved without the BOM, otherwise unchanged.
        assert_eq!(fs::read_to_string(custom_file(&cfg)).unwrap(), GOOD);

        // A bad file leaves the copy in use alone.
        let bad = root.join("bad.xml");
        fs::write(&bad, "<Configuration />").unwrap();
        assert!(use_file(&cfg, &bad).is_err());
        assert!(matches!(status(&cfg), Some(Ok(_))));

        fs::write(&bad, [0xff, 0xfe, 0x3c, 0x00]).unwrap();
        assert!(read_and_check(&bad).unwrap_err().contains("UTF-8"));
        fs::write(&bad, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(read_and_check(&bad).unwrap_err().contains("bigger"));

        // Edited by hand into something broken: reported, not hidden.
        fs::write(custom_file(&cfg), "<Configuration>").unwrap();
        assert!(matches!(status(&cfg), Some(Err(_))));

        stop_using(&cfg).unwrap();
        assert_eq!(status(&cfg), None);
        stop_using(&cfg).unwrap();
        assert!(source.is_file());
        fs::remove_dir_all(&root).unwrap();
    }
}

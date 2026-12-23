//! The school's logo on Lab Client's school screen: chosen in Settings, converted to
//! `<SoftwareRoot>\LabClient\logo.png`, and copied to each PC by the startup script
//! (`Update-LabHome`).

use crate::config::LabConfig;
use image::imageops::FilterType;
use image::ImageFormat;
use std::fs;
use std::path::{Path, PathBuf};

/// Bigger logos are scaled down: it fills at most half of a screen.
const MAX_SIDE: u32 = 1200;

pub fn shared_file(cfg: &LabConfig) -> PathBuf {
    Path::new(&cfg.software_root)
        .join("LabClient")
        .join("logo.png")
}

/// Converts a JPG, PNG or BMP picture to the PNG file `target`; a transparent background stays.
pub fn save(source: &Path, target: &Path) -> Result<(), String> {
    let picture = image::open(source).map_err(|e| {
        format!(
            "{} could not be read as a JPG, PNG or BMP picture: {e}",
            source.display()
        )
    })?;
    let picture = if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE {
        picture.resize(MAX_SIDE, MAX_SIDE, FilterType::Lanczos3)
    } else {
        picture
    };
    let problem = |e: String| format!("Could not save {}: {e}", target.display());
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(|e| problem(e.to_string()))?;
    }
    // Written next to the target first, so a half-written file never reaches the PCs.
    let temp = target.with_extension("tmp");
    picture
        .to_rgba8()
        .save_with_format(&temp, ImageFormat::Png)
        .map_err(|e| problem(e.to_string()))?;
    fs::rename(&temp, target).map_err(|e| problem(e.to_string()))
}

pub fn remove(cfg: &LabConfig) -> Result<(), String> {
    let file = shared_file(cfg);
    fs::remove_file(&file).map_err(|e| format!("Could not remove {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logo_is_saved_as_a_small_png() {
        let dir = std::env::temp_dir().join(format!("lab-logo-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.bmp");
        image::RgbImage::new(MAX_SIDE * 2, 100)
            .save(&source)
            .unwrap();
        let cfg = LabConfig {
            software_root: dir.join("Software").to_string_lossy().into_owned(),
            ..LabConfig::default()
        };
        let target = shared_file(&cfg);
        save(&source, &target).unwrap();
        let saved = image::open(&target).unwrap();
        assert_eq!((saved.width(), saved.height()), (MAX_SIDE, 50));
        assert!(save(&target.with_extension("txt"), &target).is_err());
        remove(&cfg).unwrap();
        assert!(!target.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}

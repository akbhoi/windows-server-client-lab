//! The Wallpaper page: one desktop picture for every lab PC and the student seat on the server.
//!
//! The app converts the chosen picture to `<SoftwareRoot>\Wallpaper\wallpaper.jpg`;
//! `Set-LabWallpaper.ps1` sets the Desktop Wallpaper policy for students, and the startup
//! script copies the picture to each PC before anyone signs in.

use crate::config::LabConfig;
use crate::runner::LineKind;
use crate::theme::{self, Tone};
use crate::LabApp;
use eframe::egui::{self, Ui, Vec2};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Bigger pictures are scaled down: this keeps the file small enough to copy to 40 PCs.
const MAX_SIDE: u32 = 3840;
const PREVIEW: Vec2 = Vec2::new(480.0, 270.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
}

impl Style {
    const ALL: [Style; 4] = [Style::Fill, Style::Fit, Style::Stretch, Style::Center];

    /// The value of Set-LabWallpaper.ps1 -Style.
    fn arg(self) -> &'static str {
        match self {
            Style::Fill => "Fill",
            Style::Fit => "Fit",
            Style::Stretch => "Stretch",
            Style::Center => "Center",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Style::Fill => "Fill the screen",
            Style::Fit => "Fit (whole picture)",
            Style::Stretch => "Stretch",
            Style::Center => "Centre",
        }
    }
}

struct Preview {
    source: PathBuf,
    texture: egui::TextureHandle,
    width: u32,
    height: u32,
}

#[derive(Default)]
pub struct WallpaperPage {
    path: String,
    style: Style,
    preview: Option<Preview>,
}

/// Where the app puts the converted picture; the share makes it `\\<server>\Software\Wallpaper`.
pub fn shared_file(cfg: &LabConfig) -> PathBuf {
    Path::new(&cfg.software_root)
        .join("Wallpaper")
        .join("wallpaper.jpg")
}

/// Converts a JPG, PNG or BMP picture to a JPEG file, scaled down to at most `MAX_SIDE`
/// pixels on each side. Returns the size of the saved picture.
pub fn convert_to_jpeg(source: &Path, target: &Path) -> Result<(u32, u32), String> {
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
    let rgb = picture.to_rgb8();
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    // Write next to the target first, so a half-written file never reaches the PCs.
    let temp = target.with_extension("tmp");
    let write = |path: &Path| -> Result<(), String> {
        let file = File::create(path).map_err(|e| e.to_string())?;
        let mut out = BufWriter::new(file);
        JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&rgb)
            .map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())
    };
    if let Err(e) = write(&temp) {
        // The temporary file may not exist; nothing else to clean up.
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not save {}: {e}", target.display()));
    }
    fs::rename(&temp, target).map_err(|e| format!("Could not save {}: {e}", target.display()))?;
    Ok((rgb.width(), rgb.height()))
}

fn load_preview(app: &mut LabApp, ctx: &egui::Context) {
    let path = PathBuf::from(app.wallpaper.path.trim().trim_matches('"'));
    app.wallpaper.preview = None;
    if path.as_os_str().is_empty() {
        return;
    }
    match image::open(&path) {
        Ok(picture) => {
            let (width, height) = (picture.width(), picture.height());
            let small = picture
                .thumbnail(PREVIEW.x as u32, PREVIEW.y as u32)
                .to_rgba8();
            let size = [small.width() as usize, small.height() as usize];
            let texture = ctx.load_texture(
                "wallpaper-preview",
                egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw()),
                egui::TextureOptions::LINEAR,
            );
            app.wallpaper.preview = Some(Preview {
                source: path,
                texture,
                width,
                height,
            });
        }
        Err(e) => app.note(
            LineKind::Error,
            format!(
                "{} could not be read as a JPG, PNG or BMP picture: {e}",
                path.display()
            ),
        ),
    }
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    theme::page_header(
        ui,
        "Wallpaper",
        if app.cfg.server_is_student_seat {
            "One desktop picture for every lab PC and the student seat on the server. Students \
             cannot change it. A PC shows a new picture after its next restart."
        } else {
            "One desktop picture for every lab PC. Students cannot change it. A PC shows a new \
             picture after its next restart."
        },
    );
    let dropped = ui
        .ctx()
        .input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
    if let Some(path) = dropped {
        app.wallpaper.path = path.display().to_string();
        let ctx = ui.ctx().clone();
        load_preview(app, &ctx);
    }
    if !Path::new(&app.cfg.software_root).is_dir() {
        theme::callout(
            ui,
            Tone::Warning,
            &format!(
                "Run setup step 5 (Folders and shares) first: the picture is shared to the PCs from {}.",
                app.cfg.software_root
            ),
        );
        return;
    }

    theme::card(
        ui,
        None,
        "Choose a picture",
        "A JPG, PNG or BMP file. Drag it onto this window, or type its full path and click Show. \
         Pictures larger than 4K are scaled down.",
        |ui| {
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut app.wallpaper.path)
                        .hint_text("C:\\Users\\Public\\Pictures\\school.jpg")
                        .desired_width(520.0),
                );
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if theme::button(ui, true, "Show") || enter {
                    let ctx = ui.ctx().clone();
                    load_preview(app, &ctx);
                }
            });
            ui.add_space(8.0);
            match &app.wallpaper.preview {
                Some(preview) => {
                    ui.add(
                        egui::Image::new(&preview.texture)
                            .max_size(PREVIEW)
                            .corner_radius(4.0),
                    );
                    theme::hint(
                        ui,
                        &format!("{} x {} pixels", preview.width, preview.height),
                    );
                }
                None => theme::hint(ui, "No picture chosen yet."),
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                crate::tabs::field_label(ui, "How it fits the screen:");
                for style in Style::ALL {
                    ui.radio_value(&mut app.wallpaper.style, style, style.label());
                }
            });
        },
    );

    let shared = shared_file(&app.cfg);
    let is_set = shared.is_file();
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let ready = app.wallpaper.preview.is_some();
        if theme::primary_button(ui, !busy && ready, "Use this picture on every PC") {
            apply(app, &shared);
        }
        if theme::danger_button(ui, !busy && is_set, "Use the Windows default") {
            let task = app.script_task(
                "Wallpaper: Windows default",
                "Set-LabWallpaper.ps1",
                "-Remove",
            );
            app.ask(
                "Go back to the Windows default wallpaper?",
                "The lab picture is removed from the server, and the PCs show the Windows \
                 default after their next restart. Students still cannot change the wallpaper.",
                None,
                task,
            );
        }
    });
    ui.add_space(6.0);
    let status = if is_set {
        format!("A lab wallpaper is set: {}", shared.display())
    } else {
        "No lab wallpaper is set: the PCs show the Windows default.".to_string()
    };
    theme::hint(ui, &status);
}

fn apply(app: &mut LabApp, shared: &Path) {
    let Some(preview) = &app.wallpaper.preview else {
        return;
    };
    let source = preview.source.clone();
    match convert_to_jpeg(&source, shared) {
        Ok((width, height)) => {
            app.note(
                LineKind::Info,
                format!(
                    "Picture saved as {} ({width} x {height}).",
                    shared.display()
                ),
            );
            let args = format!("-Style {}", app.wallpaper.style.arg());
            let task = app.script_task("Wallpaper: set", "Set-LabWallpaper.ps1", &args);
            app.start(task);
        }
        Err(e) => app.note(LineKind::Error, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lab-wallpaper-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn png_becomes_jpeg() {
        let dir = scratch("png");
        let source = dir.join("in.png");
        image::RgbaImage::from_pixel(64, 36, image::Rgba([20, 120, 200, 255]))
            .save(&source)
            .unwrap();
        let target = dir.join("Wallpaper").join("wallpaper.jpg");
        assert_eq!(convert_to_jpeg(&source, &target), Ok((64, 36)));
        let bytes = fs::read(&target).unwrap();
        assert_eq!(&bytes[..3], &[0xFF, 0xD8, 0xFF]);
        assert!(!target.with_extension("tmp").exists());
        // Saving again replaces the picture.
        assert_eq!(convert_to_jpeg(&source, &target), Ok((64, 36)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn big_pictures_are_scaled_down() {
        let dir = scratch("big");
        let source = dir.join("wide.bmp");
        image::RgbImage::new(MAX_SIDE * 2, 100)
            .save(&source)
            .unwrap();
        let target = dir.join("wallpaper.jpg");
        assert_eq!(convert_to_jpeg(&source, &target), Ok((MAX_SIDE, 50)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn non_pictures_are_refused() {
        let dir = scratch("bad");
        let source = dir.join("notes.png");
        fs::write(&source, b"not a picture").unwrap();
        let target = dir.join("wallpaper.jpg");
        assert!(convert_to_jpeg(&source, &target).is_err());
        assert!(!target.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}

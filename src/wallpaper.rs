//! The Wallpaper page: one desktop picture for every lab PC and the student seat on the server.
//!
//! The teacher chooses a picture with the Windows Open dialog (or drops it on the window).
//! The app converts it to `<SoftwareRoot>\Wallpaper\wallpaper.jpg`, which the Software share
//! serves as `\\<server>\Software\Wallpaper\wallpaper.jpg`; `Set-LabWallpaper.ps1` sets the
//! Desktop Wallpaper policy for students, and the startup script copies the shared picture to
//! each PC before anyone signs in.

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
use std::sync::mpsc::{self, Receiver, TryRecvError};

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

/// What a background picture job sends back.
enum JobResult {
    Preview(PathBuf, Result<(egui::ColorImage, u32, u32), String>),
    Saved(Result<(u32, u32), String>),
}

/// Reading, scaling and saving a large picture takes a second or more: it runs on its own
/// thread so the window keeps responding.
struct Job {
    what: &'static str,
    rx: Receiver<JobResult>,
}

#[derive(Default)]
pub struct WallpaperPage {
    style: Style,
    preview: Option<Preview>,
    job: Option<Job>,
}

fn spawn_job(
    app: &mut LabApp,
    what: &'static str,
    work: impl FnOnce() -> JobResult + Send + 'static,
) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The page may have been closed; then nobody needs the result.
        let _ = tx.send(work());
    });
    app.wallpaper.job = Some(Job { what, rx });
}

/// Collects the result of a finished picture job. Called every frame.
pub fn poll(app: &mut LabApp, ctx: &egui::Context) {
    let Some(job) = &app.wallpaper.job else {
        return;
    };
    let result = match job.rx.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Err(TryRecvError::Disconnected) => {
            app.wallpaper.job = None;
            app.note(LineKind::Error, "The picture could not be processed.");
            return;
        }
    };
    app.wallpaper.job = None;
    match result {
        JobResult::Preview(source, Ok((small, width, height))) => {
            let texture =
                ctx.load_texture("wallpaper-preview", small, egui::TextureOptions::LINEAR);
            app.wallpaper.preview = Some(Preview {
                source,
                texture,
                width,
                height,
            });
        }
        JobResult::Preview(_, Err(e)) | JobResult::Saved(Err(e)) => app.note(LineKind::Error, e),
        JobResult::Saved(Ok((width, height))) => {
            app.note(
                LineKind::Info,
                format!(
                    "Picture copied to the server share as {} ({width} x {height}).",
                    share_path(&app.cfg)
                ),
            );
            let args = format!("-Style {}", app.wallpaper.style.arg());
            let task = app.script_task("Wallpaper: set", "Set-LabWallpaper.ps1", &args);
            app.start(task);
        }
    }
}

/// Where the app puts the converted picture; the share makes it `\\<server>\Software\Wallpaper`.
pub fn shared_file(cfg: &LabConfig) -> PathBuf {
    Path::new(&cfg.software_root)
        .join("Wallpaper")
        .join("wallpaper.jpg")
}

/// The same file as the lab PCs see it, through the Software share.
pub fn share_path(cfg: &LabConfig) -> String {
    format!(r"\\{}\Software\Wallpaper\wallpaper.jpg", cfg.server_name)
}

/// The Windows Open dialog for a JPG, PNG or BMP picture.
pub(crate) fn pick_picture(title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Picture (.jpg, .png, .bmp)", &["jpg", "jpeg", "png", "bmp"])
            .pick_file()
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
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

fn load_preview(app: &mut LabApp, path: PathBuf) {
    app.wallpaper.preview = None;
    spawn_job(app, "Reading the picture", move || {
        let result = read_preview(&path);
        JobResult::Preview(path, result)
    });
}

/// Reads a picture and makes the small preview image of it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn read_preview(path: &Path) -> Result<(egui::ColorImage, u32, u32), String> {
    let picture = image::open(path).map_err(|e| {
        format!(
            "{} could not be read as a JPG, PNG or BMP picture: {e}",
            path.display()
        )
    })?;
    let (width, height) = (picture.width(), picture.height());
    let small = picture
        .thumbnail(PREVIEW.x as u32, PREVIEW.y as u32)
        .to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Ok((
        egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw()),
        width,
        height,
    ))
}

pub fn page(app: &mut LabApp, ui: &mut Ui) {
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
    if let (Some(path), None) = (dropped, &app.wallpaper.job) {
        load_preview(app, path);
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
    choose_picture_card(app, ui);
    wallpaper_actions(app, ui);
}

fn choose_picture_card(app: &mut LabApp, ui: &mut Ui) {
    theme::card(
        ui,
        None,
        "Choose a picture",
        "A JPG, PNG or BMP file: click Choose a picture, or drag it onto this window. Pictures \
         larger than 4K are scaled down. The app copies it to the server share, so every PC \
         reads the same file.",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let idle = app.wallpaper.job.is_none();
                let label = format!("{} Choose a picture...", theme::icon::WALLPAPER);
                if theme::button(ui, idle, &label) {
                    if let Some(path) = pick_picture("Choose the wallpaper picture") {
                        load_preview(app, path);
                    }
                }
                if let Some(preview) = &app.wallpaper.preview {
                    theme::hint(ui, &preview.source.display().to_string());
                }
            });
            ui.add_space(theme::space::S);
            if let Some(job) = &app.wallpaper.job {
                ui.horizontal(|ui| {
                    theme::busy_mark(ui, theme::ACCENT);
                    ui.label(egui::RichText::new(format!("{}…", job.what)).color(theme::ACCENT));
                });
            }
            match &app.wallpaper.preview {
                Some(preview) => {
                    ui.add(
                        egui::Image::new(&preview.texture)
                            .max_size(PREVIEW)
                            .corner_radius(6.0),
                    );
                    theme::hint(
                        ui,
                        &format!("{} x {} pixels", preview.width, preview.height),
                    );
                }
                None => theme::hint(ui, "No picture chosen yet."),
            }
            ui.add_space(theme::space::S);
            ui.horizontal_wrapped(|ui| {
                crate::tabs::field_label(ui, "How it fits the screen:");
                let options = Style::ALL.map(|style| (style, style.label()));
                theme::choice(ui, &mut app.wallpaper.style, &options);
            });
        },
    );
}

fn wallpaper_actions(app: &mut LabApp, ui: &mut Ui) {
    let busy = app.runner.is_busy();
    let shared = shared_file(&app.cfg);
    let is_set = shared.is_file();
    ui.add_space(theme::space::XS);
    ui.horizontal_wrapped(|ui| {
        let ready = app.wallpaper.preview.is_some() && app.wallpaper.job.is_none();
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
                "Use the Windows default",
                "The lab picture is removed from the server, and the PCs show the Windows \
                 default after their next restart. Students still cannot change the wallpaper.",
                None,
                task,
            );
        }
    });
    ui.add_space(theme::space::S);
    let status = if is_set {
        format!(
            "A lab wallpaper is set: {} (on the server: {})",
            share_path(&app.cfg),
            shared.display()
        )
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
    let target = shared.to_path_buf();
    spawn_job(app, "Saving the picture for the PCs", move || {
        JobResult::Saved(convert_to_jpeg(&source, &target))
    });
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
    fn share_path_is_the_software_share() {
        let cfg = LabConfig {
            server_name: "SERVER01".into(),
            ..LabConfig::default()
        };
        assert_eq!(
            share_path(&cfg),
            r"\\SERVER01\Software\Wallpaper\wallpaper.jpg"
        );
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

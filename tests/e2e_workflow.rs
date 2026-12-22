//! End-to-end integration tests for Lab Manager:
//! 1. Headless UI rendering across all 17 wizard pages and all 10 sidebar tabs (plus sub-tabs,
//!    filters, modals, log window and activity console) at both 1260x880 and minimum 960x640.
//! 2. Config deploy, list editing, dirty-dot tracking, save, undo and non-destructive redeploy.
//! 3. PowerShell JSON protocol state-machine transitions (`LABDETECT:`, `LABCHECK:`,
//!    `LABSTATUS:`, `LABFILTER:`, `LABPRINTERS:`, `LABINSTALLER:`) and failure handling.
//! 4. Live Windows PowerShell 5.1 `Runner` execution (secret env isolation, CLIXML warning/error
//!    decoding, concurrent `Exclusive` + `ReadOnly` slots, and AST parsing of deployed scripts).

use eframe::egui;
use lab_manager::config::{self, AppEntry, LabConfig};
use lab_manager::custom_scripts;
use lab_manager::installers::{self, ImportTarget};
use lab_manager::printers::{PrintJob, Printer, ServerPrinters};
use lab_manager::runner::{FinishedTask, LineKind, TaskKind};
use lab_manager::tabs::{self, PcFilter};
use lab_manager::wallpaper;
use lab_manager::websites;
use lab_manager::wizard::{self, SetupProgress};
use lab_manager::{After, LabApp, PcStatus, PendingTask, Tab};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("lab-manager-e2e-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create e2e scratch dir");
        Self { path }
    }

    fn app_settings(&self) -> PathBuf {
        self.path.join("AppData").join("lab.json")
    }

    fn lab_config(&self) -> LabConfig {
        let software = self.path.join("Software");
        let work = self.path.join("StudentWork");
        let logs = self.path.join("Logs");
        fs::create_dir_all(&software).expect("create software root");
        fs::create_dir_all(&work).expect("create student work root");
        fs::create_dir_all(&logs).expect("create logs root");
        LabConfig {
            software_root: software.to_string_lossy().into_owned(),
            student_work_root: work.to_string_lossy().into_owned(),
            log_root: logs.to_string_lossy().into_owned(),
            ..LabConfig::default()
        }
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn next_frame_time() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STEP: AtomicU64 = AtomicU64::new(1);
    STEP.fetch_add(1, Ordering::Relaxed) as f64 * 0.25
}

fn run_frame(ctx: &egui::Context, app: &mut LabApp, size: [f32; 2]) -> egui::FullOutput {
    run_frame_with_input(
        ctx,
        app,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size[0], size[1]),
            )),
            time: Some(next_frame_time()),
            ..Default::default()
        },
    )
}

fn run_frame_with_input(
    ctx: &egui::Context,
    app: &mut LabApp,
    mut raw: egui::RawInput,
) -> egui::FullOutput {
    if raw.time.is_none() {
        raw.time = Some(next_frame_time());
    }
    let mut out = ctx.run_ui(raw, |ui| {
        app.render_ui(ui, Some(0.002));
    });
    // Headless test has no GPU backend to consume uploaded font/image deltas.
    out.textures_delta.clear();
    out
}

fn sample_pcs() -> Vec<PcStatus> {
    vec![
        PcStatus {
            name: "LAB-01".into(),
            online: true,
            ip: "192.168.10.101".into(),
            last_log: "2026-12-14 08:15 Startup complete (0 errors)".into(),
            problems: Vec::new(),
            update_log: "Up to date".into(),
            client_start: false,
        },
        PcStatus {
            name: "LAB-02".into(),
            online: true,
            ip: "192.168.10.102".into(),
            last_log: "2026-12-14 08:16 LibreOffice installer missing".into(),
            problems: vec!["ERROR: LibreOffice installer was not found on share".into()],
            update_log: "Installing 1 of 2 updates".into(),
            client_start: false,
        },
        PcStatus {
            name: "LAB-03".into(),
            online: false,
            ip: "192.168.10.103".into(),
            last_log: String::new(),
            problems: Vec::new(),
            update_log: String::new(),
            client_start: false,
        },
        PcStatus {
            name: "SERVER01".into(),
            online: true,
            ip: "192.168.10.10".into(),
            last_log: "2026-12-14 08:00 Domain controller ready".into(),
            problems: Vec::new(),
            update_log: String::new(),
            client_start: false,
        },
    ]
}

fn sample_printers() -> ServerPrinters {
    ServerPrinters {
        server: "SERVER01".into(),
        printers: vec![
            Printer {
                name: "HP LaserJet Pro".into(),
                status: "Normal".into(),
                connection: "USB cable".into(),
                driver_name: "HP Universal Printing PCL 6".into(),
                driver_version: 4,
                driver_ready: true,
                driver_note: String::new(),
                shared: true,
                share_name: "LabPrinter".into(),
                students_can_print: true,
                on_lab_pcs: true,
                default: true,
                jobs: vec![PrintJob {
                    id: 12,
                    document: "Worksheet_Class_10.pdf".into(),
                    pc: "LAB-01".into(),
                    pages: 4,
                    job_status: "Printing".into(),
                    submitted: "09:30".into(),
                }],
            },
            Printer {
                name: "Brother HL-L2320D".into(),
                status: "PaperOut".into(),
                connection: "USB cable".into(),
                driver_name: "Brother Laser Type1".into(),
                driver_version: 3,
                driver_ready: false,
                driver_note: "Install the 64-bit package from Brother first.".into(),
                shared: false,
                share_name: String::new(),
                students_can_print: false,
                on_lab_pcs: false,
                default: false,
                jobs: Vec::new(),
            },
        ],
    }
}

#[test]
fn e2e_headless_ui_renders_all_wizard_pages_and_tabs_across_viewports() {
    let scratch = ScratchDir::new("ui");
    let cfg = scratch.lab_config();
    config::deploy_to(&cfg, &scratch.app_settings()).expect("deploy default files");

    // Seed a custom script and wallpaper file inside the isolated scratch directory.
    let script_src = scratch.path.join("Map Library Drive.ps1");
    fs::write(&script_src, "Write-Output 'Mapped'\r\n").expect("write sample custom script");
    let helper_src = scratch.path.join("library.ini");
    fs::write(&helper_src, "share=library\r\n").expect("write helper file");
    let custom_root = scratch.path.join("LabScripts");
    // Created here, not by add_script: on Windows a folder add_script creates is locked to
    // Administrators and SYSTEM, which an unelevated test process cannot read back (the app
    // itself always runs elevated). An existing folder is used as it is.
    fs::create_dir_all(&custom_root).expect("create custom scripts folder");
    let script_name =
        custom_scripts::add_script(&custom_root, &script_src).expect("add custom script");
    custom_scripts::add_files(&custom_root, &script_name, &[helper_src]).expect("add helper");
    let loaded_custom = custom_scripts::list(&custom_root).expect("list custom scripts");

    let png_src = scratch.path.join("sample.png");
    image::RgbaImage::from_pixel(320, 180, image::Rgba([37, 99, 235, 255]))
        .save(&png_src)
        .expect("save sample png");
    let wall_dst = wallpaper::shared_file(&cfg);
    assert_eq!(
        wallpaper::convert_to_jpeg(&png_src, &wall_dst),
        Ok((320, 180))
    );

    let ctx = egui::Context::default();
    let mut progress = SetupProgress::default();
    for check in wizard::welcome_checks(&cfg) {
        progress.checks.insert(check.id.to_string());
    }
    progress.steps_done.extend([1, 2, 3, 5]);
    progress.web_filter_mode = "AllowList".into();

    let mut app = LabApp::new_headless(&ctx, cfg, true, progress);
    app.reload_lists();
    app.custom_scripts.set_scripts(loaded_custom);
    app.pcs = sample_pcs();
    app.pcs_refreshed = Some(Instant::now());
    app.pc_selected.insert("LAB-01".into());
    app.pc_selected.insert("LAB-02".into());
    app.printers.state = Some(sample_printers());
    app.printers.refreshed = Some(Instant::now());
    // Prevent background auto-queries during deterministic UI layout passes.
    app.websites.checked = true;
    app.phone.asked_status = true;

    for viewport in [[1260.0, 880.0], [960.0, 640.0]] {
        // 1. Render all 17 wizard pages.
        app.wizard.open = true;
        for page_idx in 0..wizard::PAGE_COUNT {
            app.progress.page = page_idx;
            let out = run_frame(&ctx, &mut app, viewport);
            assert!(
                !out.shapes.is_empty(),
                "wizard page {page_idx} produced no shapes at {viewport:?}"
            );
        }

        // 2. Render all 11 main tabs + sub-tabs, filters, modals and console states.
        app.wizard.open = false;
        let all_tabs = [
            Tab::Pcs,
            Tab::Practical,
            Tab::Software,
            Tab::Programs,
            Tab::Websites,
            Tab::Wallpaper,
            Tab::Printers,
            Tab::CustomScripts,
            Tab::Updates,
            Tab::Maintenance,
            Tab::Backup,
            Tab::Settings,
            Tab::Phone,
            Tab::Help,
        ];
        for tab in all_tabs {
            app.tab = tab;
            let out = run_frame(&ctx, &mut app, viewport);
            assert!(
                !out.shapes.is_empty(),
                "tab {tab:?} produced no shapes at {viewport:?}"
            );
        }

        // Exercise PCs filter modes, search, and startup log viewer modal.
        app.tab = Tab::Pcs;
        for filter in [
            PcFilter::All,
            PcFilter::Online,
            PcFilter::Offline,
            PcFilter::Problems,
        ] {
            app.pcs_page.filter = filter;
            let out = run_frame(&ctx, &mut app, viewport);
            assert!(!out.shapes.is_empty());
        }
        // A filter that hides a selected PC keeps it selected (selections add up across
        // searches), but actions only reach the PCs on screen.
        app.pc_selected = ["LAB-01", "LAB-02"]
            .iter()
            .map(|n| (*n).to_string())
            .collect();
        app.pcs_page.filter = PcFilter::Problems;
        let _ = run_frame(&ctx, &mut app, viewport);
        assert_eq!(app.pc_selected.len(), 2, "a hidden PC lost its selection");
        assert_eq!(
            tabs::pcs_action_targets(&app),
            vec!["LAB-02".to_string()],
            "an action would reach a PC hidden by the filter"
        );
        app.pc_selected.clear();
        app.pcs_page.filter = PcFilter::All;
        app.pcs_page.search = "102".into();
        let _ = run_frame(&ctx, &mut app, viewport);
        app.pcs_page.search = "no-such-seat".into();
        let _ = run_frame(&ctx, &mut app, viewport);
        app.pcs_page.search.clear();

        // Exercise Software sub-tabs (install, remove, Windows apps).
        app.tab = Tab::Software;
        for sub in 0..3 {
            app.software_tab = sub;
            let _ = run_frame(&ctx, &mut app, viewport);
        }

        // Exercise Allowed Programs sub-tabs (folders, publishers, student files).
        app.tab = Tab::Programs;
        for sub in 0..3 {
            app.programs_tab = sub;
            let _ = run_frame(&ctx, &mut app, viewport);
        }

        // Exercise Websites global filter-off banner, console open/collapsed, log window & confirm modal.
        app.tab = Tab::Websites;
        app.filter_live = Some("Off".into());
        app.console_open = true;
        app.note(LineKind::Error, "Sample error line for console rendering");
        app.log_view = Some((
            "LAB-02 — last startup log".into(),
            "Line 1\nERROR: Missing MSI".into(),
        ));
        app.ask(
            "Delete every student file?",
            "Delete student files",
            "Every file in C:\\StudentFiles is permanently deleted.",
            Some("DELETE"),
            PendingTask {
                kind: TaskKind::Generic,
                title: "No-op test".into(),
                body: String::new(),
                env: Vec::new(),
                after: None,
                setup_step: None,
            },
        );
        let out = run_frame(&ctx, &mut app, viewport);
        assert!(!out.shapes.is_empty());

        // Press Escape to dismiss both the Confirm dialog and the startup log viewer window.
        let esc_input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(viewport[0], viewport[1]),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = run_frame_with_input(&ctx, &mut app, esc_input());
        assert!(
            app.confirm.is_none(),
            "Escape should cancel the confirmation modal"
        );
        assert!(
            app.log_view.is_none(),
            "Escape should close the log viewer window"
        );

        // Reset overlay state, then verify every tab settles to true 0% CPU idle sleep
        // (no 60 FPS repaint loop; Tab::Pcs may schedule its 15 s status poll).
        app.flashes.clear();
        app.console_open = false;
        app.filter_live = Some("AllowList".into());
        app.pcs_refreshed = Some(Instant::now());
        for tab in all_tabs {
            app.tab = tab;
            for _ in 0..3 {
                let _ = run_frame(&ctx, &mut app, viewport);
            }
            let idle = run_frame(&ctx, &mut app, viewport);
            let delay = idle
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::MAX, |v| v.repaint_delay);
            assert!(
                delay >= Duration::from_secs(5),
                "steady-state idle UI on {tab:?} requested rapid repaint ({delay:?}), causes: {:?}",
                ctx.repaint_causes()
            );
        }
        assert!(
            !app.runner.is_busy() && !app.runner.query_busy(),
            "UI layout pass must not leave background PowerShell tasks running"
        );
    }
}

#[test]
fn e2e_list_and_settings_edit_save_undo_and_deploy_lifecycle() {
    let scratch = ScratchDir::new("lifecycle");
    // Before step 5 creates the Software folder, deploy must refuse to invent a stray tree.
    let missing_cfg = LabConfig {
        software_root: scratch
            .path
            .join("MissingShare")
            .to_string_lossy()
            .into_owned(),
        ..LabConfig::default()
    };
    assert!(config::deploy_to(&missing_cfg, &scratch.app_settings()).is_err());

    let cfg = scratch.lab_config();
    config::deploy_to(&cfg, &scratch.app_settings()).expect("initial deploy");

    // Verify deployed layout: 22 scripts, 5 config files, and JoinPC kit layout.
    for (name, _) in config::SCRIPTS {
        assert!(
            cfg.scripts_dir().join(name).is_file(),
            "missing deployed script {name}"
        );
    }
    let join_dir = cfg.join_kit_dir();
    assert!(join_dir.join(config::JOIN_KIT_LAUNCHER).is_file());
    assert!(join_dir.join("Scripts").join("Join-LabPC.ps1").is_file());
    assert!(join_dir.join("Scripts").join("LabCommon.ps1").is_file());
    assert!(join_dir.join("Config").join("lab.json").is_file());

    let ctx = egui::Context::default();
    let progress = SetupProgress {
        finished: true,
        web_filter_mode: "AllowList".into(),
        ..SetupProgress::default()
    };
    let mut app = LabApp::new_headless(&ctx, cfg.clone(), true, progress);
    app.reload_lists();
    assert!(app.lists_error.is_none());
    assert!(!app.tab_unsaved(Tab::Software));
    assert!(!app.tab_unsaved(Tab::Programs));
    assert!(!app.tab_unsaved(Tab::Websites));
    assert!(!app.tab_unsaved(Tab::Settings));

    // 1. Websites edit -> unsaved dot -> save -> disk persistence -> non-destructive redeploy.
    let new_domain = websites::check_new_site(&app.allowed_sites, "https://docs.python.org/3/")
        .expect("clean pasted URL");
    assert_eq!(new_domain, "docs.python.org");
    websites::add_site(&mut app.allowed_sites, &new_domain);
    assert!(app.tab_unsaved(Tab::Websites));
    assert!(app.lists_unsaved());
    assert!(websites::save_sites(&mut app));
    assert!(!app.tab_unsaved(Tab::Websites));

    let saved_allowed =
        fs::read_to_string(cfg.config_dir().join("AllowedSites.txt")).expect("read AllowedSites");
    assert!(saved_allowed.contains("\ndocs.python.org\n"));

    // Redeploy must NOT overwrite the teacher's edited AllowedSites.txt.
    config::deploy_to(&cfg, &scratch.app_settings()).expect("redeploy");
    let after_redeploy = fs::read_to_string(cfg.config_dir().join("AllowedSites.txt"))
        .expect("read AllowedSites after redeploy");
    assert!(after_redeploy.contains("\ndocs.python.org\n"));

    // 2. Software edit -> unsaved dot -> undo restores clean state.
    app.software.as_mut().unwrap().apps[0].enabled = false;
    assert!(app.tab_unsaved(Tab::Software));
    app.software.clone_from(&app.software_saved);
    assert!(!app.tab_unsaved(Tab::Software));

    // 3. Settings edit -> validation catches errors -> undo restores saved settings.
    // Compared with the problems before the edit: off Windows the scratch folders are not
    // "D:\Folder" paths, which the settings check reports too.
    let before = tabs::settings_problems(&app);
    app.cfg.server_ip = "not-an-ip".into();
    assert!(app.tab_unsaved(Tab::Settings));
    assert!(tabs::settings_problems(&app).len() > before.len());
    app.undo_settings();
    assert!(!app.tab_unsaved(Tab::Settings));
    assert_eq!(tabs::settings_problems(&app), before);
    #[cfg(windows)]
    assert!(before.is_empty());
}

#[test]
fn e2e_protocol_handlers_and_state_machine() {
    let scratch = ScratchDir::new("protocol");
    let cfg = scratch.lab_config();
    config::deploy_to(&cfg, &scratch.app_settings()).expect("deploy");

    let ctx = egui::Context::default();
    let progress_file = scratch.path.join("setup-progress.json");
    let mut app = LabApp::new_headless(&ctx, cfg.clone(), true, SetupProgress::default());
    app.set_progress_path(progress_file.clone());
    app.reload_lists();

    // 1. LABDETECT: picks connected adapter and populates detected state.
    app.finished(FinishedTask {
        kind: TaskKind::Detect,
        title: "Detect".into(),
        success: true,
        read_only: true,
        quiet: false,
        output: vec![
            r#"LABDETECT:{"ComputerName":"WIN-NEW","TimeZone":"India Standard Time","Adapters":[{"Name":"Wi-Fi","Status":"Disconnected","Ip":"","PrefixLength":0,"Gateway":""},{"Name":"Ethernet","Status":"Up","Ip":"192.168.10.10","PrefixLength":24,"Gateway":"192.168.10.1"}],"TimeZones":[{"Id":"India Standard Time","Name":"(UTC+05:30) Chennai, Kolkata, Mumbai, New Delhi"}]}"#.into(),
        ],
        last_error: None,
    });
    assert_eq!(app.adapter, "Ethernet");
    // The shipped default time zone (UTC) gives way to the server's own.
    assert_eq!(app.cfg.time_zone, "India Standard Time");
    assert_eq!(
        app.wizard.detected.as_ref().unwrap().computer_name,
        "WIN-NEW"
    );

    // 2. LABCHECK: marks completed steps and warns about single-string OutsideOu from PS 5.1.
    app.finished(FinishedTask {
        kind: TaskKind::Check,
        title: "Check".into(),
        success: true,
        read_only: true,
        quiet: false,
        output: vec![
            r#"LABCHECK:{"Steps":[{"Step":1,"Done":true,"Detail":"SERVER01"},{"Step":5,"Done":true,"Detail":"shares ready"}],"OutsideOu":"LAB-09"}"#.into(),
        ],
        last_error: None,
    });
    assert!(app.progress.steps_done.contains(&1));
    assert!(app.progress.steps_done.contains(&5));
    assert_eq!(
        app.wizard.checked.as_ref().unwrap().outside_ou,
        vec!["LAB-09".to_string()]
    );

    // 3. LABSTATUS: deserializes both single-string and array Problems from PS 5.1.
    app.finished(FinishedTask {
        kind: TaskKind::Status,
        title: "Status".into(),
        success: true,
        read_only: true,
        quiet: false,
        output: vec![
            r#"LABSTATUS:[{"Name":"LAB-01","Online":true,"Ip":"192.168.10.101","LastLog":"ok","Problems":null},{"Name":"LAB-02","Online":true,"Ip":"192.168.10.102","LastLog":"warn","Problems":"WARNING: Slow share"}]"#.into(),
        ],
        last_error: None,
    });
    assert_eq!(app.pcs.len(), 2);
    assert_eq!(app.pcs[1].problems, vec!["WARNING: Slow share".to_string()]);

    // 4. LABFILTER: Off triggers global filter_is_off(); WebFilter("AllowList") clears it.
    app.finished(FinishedTask {
        kind: TaskKind::Filter,
        title: "Web filter: status".into(),
        success: true,
        read_only: true,
        quiet: false,
        output: vec![
            "Web filter is OFF".into(),
            r#"LABFILTER:{"Mode":"Off","Count":0}"#.into(),
        ],
        last_error: None,
    });
    assert!(app.filter_is_off());

    app.after = Some(After::WebFilter("AllowList"));
    app.finished(FinishedTask {
        kind: TaskKind::Generic,
        title: "Web filter: allow-list".into(),
        success: true,
        read_only: false,
        quiet: false,
        output: vec!["Applied allow-list".into()],
        last_error: None,
    });
    assert!(!app.filter_is_off());
    assert_eq!(app.progress.web_filter_mode, "AllowList");

    // 5. LABPRINTERS: single-object PS 5.1 output deserializes cleanly.
    app.finished(FinishedTask {
        kind: TaskKind::Printers,
        title: "Read the printers".into(),
        success: true,
        read_only: true,
        quiet: true,
        output: vec![
            r#"LABPRINTERS:{"Server":"SERVER01","Printers":{"Name":"USB Laser","Status":"Normal","Connection":"USB cable","DriverName":"PCL6","DriverVersion":4,"DriverReady":true,"DriverNote":"","Shared":true,"ShareName":"LabPrinter","StudentsCanPrint":true,"OnLabPcs":true,"Default":true,"Jobs":null}}"#.into(),
        ],
        last_error: None,
    });
    assert_eq!(app.printers.state.as_ref().unwrap().printers.len(), 1);

    // 6. LABINSTALLER: fills in a new software entry and saves software.json on disk.
    let new_idx = {
        let list = app.software.as_mut().unwrap();
        list.apps.push(AppEntry {
            name: installers::NEW_PROGRAM.into(),
            enabled: true,
            ..AppEntry::default()
        });
        list.apps.len() - 1
    };
    app.importing = Some(ImportTarget {
        index: new_idx,
        name: installers::NEW_PROGRAM.into(),
    });
    app.finished(FinishedTask {
        kind: TaskKind::Installer,
        title: "Import installer".into(),
        success: true,
        read_only: false,
        quiet: false,
        output: vec![
            r#"LABINSTALLER:{"File":"Blender\\blender.msi","Version":"4.3.2","ProductName":"Blender 4.3.2 (x64)","Kind":"msi"}"#.into(),
        ],
        last_error: None,
    });
    let added = &app.software.as_ref().unwrap().apps[new_idx];
    assert_eq!(added.name, "Blender");
    assert_eq!(added.match_pattern, "Blender*");
    assert_eq!(added.version, "4.3.2");
    assert_eq!(added.args, "/qn /norestart");
    assert!(!app.tab_unsaved(Tab::Software));

    // 7. Task failure opens the activity console and records failed_step.
    app.console_open = false;
    app.running_step = Some(6);
    app.finished(FinishedTask {
        kind: TaskKind::Generic,
        title: "Step 6: MySQL".into(),
        success: false,
        read_only: false,
        quiet: false,
        output: Vec::new(),
        last_error: Some("ERROR: MySQL service did not start".into()),
    });
    assert!(app.console_open);
    assert_eq!(app.wizard.failed_step, Some(6));

    // Verify setup-progress.json persisted cleanly in the isolated scratch directory without secrets.
    let persisted = SetupProgress::load_from(&progress_file)
        .expect("read progress")
        .expect("progress file written");
    assert_eq!(persisted.adapter, "Ethernet");
    assert!(persisted.steps_done.contains(&1));
    assert!(persisted.steps_done.contains(&5));
    assert_eq!(persisted.web_filter_mode, "AllowList");
}

#[cfg(windows)]
#[test]
fn e2e_live_powershell_runner_secrets_streams_and_all_scripts_ast() {
    use lab_manager::runner::{ps_quote, Runner, Slot};
    use std::path::Path;

    let scratch = ScratchDir::new("powershell");
    let cfg = scratch.lab_config();
    config::deploy_to(&cfg, &scratch.app_settings()).expect("deploy scripts");

    // 1. Concurrent Exclusive + ReadOnly tasks, env secret isolation, and CLIXML stream decoding.
    let mut runner = Runner::default();
    let secret = "S3cr3t!Pass#2026";
    let exclusive_body = "\
        if ($env:LAB_E2E_SECRET -ne 'S3cr3t!Pass#2026') { throw 'secret mismatch' }\n\
        Write-Warning 'Sample warning from PS'\n\
        Write-Output ('SECRET_LEN=' + $env:LAB_E2E_SECRET.Length)";
    assert!(runner.start(
        TaskKind::Generic,
        "Verify secret and streams",
        exclusive_body,
        &[("LAB_E2E_SECRET".into(), secret.into())],
        Slot::Exclusive,
    ));
    assert!(runner.is_busy());

    // A ReadOnly query may run concurrently while Exclusive is busy.
    assert!(runner.start(
        TaskKind::Query,
        "Concurrent read-only check",
        "Write-Output 'READ_ONLY_OK'",
        &[],
        Slot::ReadOnly { quiet: false },
    ));
    assert!(runner.query_busy());

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut completed = Vec::new();
    while completed.len() < 2 && Instant::now() < deadline {
        completed.extend(runner.poll());
        if completed.len() < 2 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    assert_eq!(completed.len(), 2, "both tasks should finish within 20s");
    for task in &completed {
        assert!(
            task.success,
            "task {} failed: {:?}",
            task.title, task.last_error
        );
    }
    assert!(completed
        .iter()
        .any(|t| t.output.iter().any(|l| l.trim() == "SECRET_LEN=16")));
    assert!(completed
        .iter()
        .any(|t| t.output.iter().any(|l| l.trim() == "READ_ONLY_OK")));
    assert!(
        runner
            .log
            .iter()
            .any(|l| matches!(l.kind, LineKind::Warning) && l.text.contains("Sample warning")),
        "expected Write-Warning to decode as LineKind::Warning"
    );

    // 2. Parse every deployed .ps1 (with UTF-8 BOM, as deployed on the server) + JoinPC + installer
    //    using Windows PowerShell 5.1's AST parser.
    let scripts_dir = ps_quote(&cfg.scripts_dir().to_string_lossy());
    let join_script = ps_quote(
        &cfg.join_kit_dir()
            .join("Scripts")
            .join("Join-LabPC.ps1")
            .to_string_lossy(),
    );
    let installer_script = ps_quote(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("installer")
            .join("build.ps1")
            .to_string_lossy(),
    );
    let ast_body = format!(
        "$files = @(Get-ChildItem -LiteralPath {scripts_dir} -Filter '*.ps1' | ForEach-Object {{ $_.FullName }})\n\
         $files += {join_script}\n\
         $files += {installer_script}\n\
         $bad = @()\n\
         foreach ($f in $files) {{\n\
             $errs = $null\n\
             [void][System.Management.Automation.Language.Parser]::ParseFile($f, [ref]$null, [ref]$errs)\n\
             if ($errs) {{ foreach ($e in $errs) {{ $bad += ('{{0}}: {{1}}' -f $f, $e.Message) }} }}\n\
         }}\n\
         if ($bad.Count -gt 0) {{ throw ($bad -join '; ') }}\n\
         Write-Output ('PARSED_OK=' + $files.Count)"
    );
    assert!(runner.start(
        TaskKind::Query,
        "Parse all PowerShell scripts",
        &ast_body,
        &[],
        Slot::ReadOnly { quiet: false },
    ));
    let mut ast_done = None;
    let deadline = Instant::now() + Duration::from_secs(20);
    while ast_done.is_none() && Instant::now() < deadline {
        ast_done = runner.poll().into_iter().next();
        if ast_done.is_none() {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let ast_done = ast_done.expect("AST parse task finished");
    assert!(
        ast_done.success,
        "PowerShell 5.1 AST parse failed: {:?}",
        ast_done.last_error
    );
    let expected = format!("PARSED_OK={}", config::SCRIPTS.len() + 2);
    assert!(
        ast_done.output.iter().any(|l| l.trim() == expected),
        "unexpected AST output: {:?}",
        ast_done.output
    );
}

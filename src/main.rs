#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Lab Manager executable. Everything lives in the library crate (`src/lib.rs`), so that
//! `cargo test` builds a test program without the "run as administrator" manifest that
//! `build.rs` embeds into this executable.

fn main() -> std::process::ExitCode {
    let mode = std::env::args().nth(1);
    let service = match mode.as_deref() {
        Some("--service") => lab_manager::service::run_service(),
        Some("--service-console") => lab_manager::service::run_console(),
        _ => {
            return match lab_manager::run() {
                Ok(()) => std::process::ExitCode::SUCCESS,
                // run() has already shown the error.
                Err(_) => std::process::ExitCode::FAILURE,
            };
        }
    };
    match service {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if let Err(log) = lab_manager::service::log_activity(&e) {
                eprintln!("(activity log: {log})");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

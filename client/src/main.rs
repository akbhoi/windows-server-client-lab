#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Lab Client executable. Everything lives in the library (`client/src/lib.rs`).

fn main() -> std::process::ExitCode {
    match lab_client::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Lab Client: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

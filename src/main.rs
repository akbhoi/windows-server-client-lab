#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Lab Manager executable. Everything lives in the library crate (`src/lib.rs`), so that
//! `cargo test` builds a test program without the "run as administrator" manifest that
//! `build.rs` embeds into this executable.

fn main() -> eframe::Result {
    lab_manager::run()
}

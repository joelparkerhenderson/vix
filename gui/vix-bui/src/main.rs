//! `vix-bui`: the Vix desktop GUI on BUI (Blender's UI as a library).
//!
//! The binary: everything happens in [`vix_bui::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the BUI (Blender's UI) front end; see [`vix_bui::run`].
fn main() -> std::process::ExitCode {
    vix_bui::run()
}

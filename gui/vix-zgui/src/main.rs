//! `vix-zgui`: the Vix desktop GUI on zgui.
//!
//! The binary: everything happens in [`vix_zgui::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the zgui front end; see [`vix_zgui::run`].
fn main() -> std::process::ExitCode {
    vix_zgui::run()
}

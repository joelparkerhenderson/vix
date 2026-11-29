//! `vix-egui`: the Vix desktop GUI on egui (eframe).
//!
//! The binary: everything happens in [`vix_egui::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the egui (eframe) front end; see [`vix_egui::run`].
fn main() -> eframe::Result {
    vix_egui::run()
}

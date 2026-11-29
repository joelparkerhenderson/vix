//! `vix-gpui`: the Vix desktop GUI on GPUI (GPUI Kit).
//!
//! The binary: everything happens in [`vix_gpui::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the GPUI (GPUI Kit) front end; see [`vix_gpui::run`].
fn main() {
    vix_gpui::run();
}

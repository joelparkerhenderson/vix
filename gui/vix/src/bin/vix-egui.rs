//! The `vix-egui` command (feature `egui`): Vix in a native window on
//! egui (eframe). The same program as the `vix-egui` binary of the
//! `vix-egui` package: both call [`vix_egui::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the egui (eframe) front end; see [`vix_egui::run`].
fn main() -> impl std::process::Termination {
    vix_egui::run()
}

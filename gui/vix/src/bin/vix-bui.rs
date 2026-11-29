//! The `vix-bui` command (feature `bui`): Vix in a native window on
//! BUI (Blender's UI). The same program as the `vix-bui` binary of the
//! `vix-bui` package: both call [`vix_bui::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the BUI (Blender's UI) front end; see [`vix_bui::run`].
fn main() -> impl std::process::Termination {
    vix_bui::run()
}

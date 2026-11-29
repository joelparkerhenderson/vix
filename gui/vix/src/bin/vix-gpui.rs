//! The `vix-gpui` command (feature `gpui`): Vix in a native window on
//! GPUI (GPUI Kit). The same program as the `vix-gpui` binary of the
//! `vix-gpui` package: both call [`vix_gpui::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the GPUI (GPUI Kit) front end; see [`vix_gpui::run`].
fn main() {
    vix_gpui::run();
}

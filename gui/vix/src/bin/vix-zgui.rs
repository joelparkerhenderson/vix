//! The `vix-zgui` command (feature `zgui`): Vix in a native window on
//! zgui. The same program as the `vix-zgui` binary of the
//! `vix-zgui` package: both call [`vix_zgui::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the zgui front end; see [`vix_zgui::run`].
fn main() -> impl std::process::Termination {
    vix_zgui::run()
}

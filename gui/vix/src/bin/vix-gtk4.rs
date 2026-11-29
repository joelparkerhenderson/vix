//! The `vix-gtk4` command (feature `gtk4`): Vix in a native window on
//! GTK 4 (gtk4-rs). The same program as the `vix-gtk4` binary of the
//! `vix-gtk4` package: both call [`vix_gtk4::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the GTK 4 (gtk4-rs) front end; see [`vix_gtk4::run`].
fn main() -> impl std::process::Termination {
    vix_gtk4::run()
}

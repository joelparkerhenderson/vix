//! `vix-gtk4`: the Vix desktop GUI on GTK 4 (gtk4-rs).
//!
//! The binary: everything happens in [`vix_gtk4::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the GTK 4 (gtk4-rs) front end; see [`vix_gtk4::run`].
fn main() -> gtk4::glib::ExitCode {
    vix_gtk4::run()
}

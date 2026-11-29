//! `vix-slint`: the Vix desktop GUI on Slint.
//!
//! The binary: everything happens in [`vix_slint::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the Slint front end; see [`vix_slint::run`].
fn main() -> std::process::ExitCode {
    vix_slint::run()
}

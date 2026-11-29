//! The `vix-slint` command (feature `slint`): Vix in a native window on
//! Slint. The same program as the `vix-slint` binary of the
//! `vix-slint` package: both call [`vix_slint::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the Slint front end; see [`vix_slint::run`].
fn main() -> impl std::process::Termination {
    vix_slint::run()
}

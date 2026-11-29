//! `vix-iced`: the Vix desktop GUI on iced.
//!
//! The binary: everything happens in [`vix_iced::run`] (`src/lib.rs`),
//! which the crates.io umbrella package `vix` calls too (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the iced front end; see [`vix_iced::run`].
fn main() -> iced::Result {
    vix_iced::run()
}

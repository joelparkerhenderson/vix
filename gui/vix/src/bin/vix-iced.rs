//! The `vix-iced` command (feature `iced`): Vix in a native window on
//! iced. The same program as the `vix-iced` binary of the
//! `vix-iced` package: both call [`vix_iced::run`] and nothing else (T883).

// A release build on Windows is a GUI app: no console window opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Run the iced front end; see [`vix_iced::run`].
fn main() -> impl std::process::Termination {
    vix_iced::run()
}

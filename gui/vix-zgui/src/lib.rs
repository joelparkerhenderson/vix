//! `vix-zgui`: the Vix desktop GUI on zgui.
//!
//! The *whole* Vix `App` — every panel, overlay, picker and dock — in a native
//! window on macOS, Windows and Linux (Wayland and X11), with all of its own
//! GUI code (no library shared with the other front ends): the App's
//! unchanged `ui::draw` renders into an in-memory cell grid, which one zgui
//! custom element paints as quads and shaped glyph runs (`paint`);
//! keystrokes, IME commits, the mouse and (on macOS) the native menu bar feed
//! back into the same `App::on_key` / `App::on_mouse` / `App::run_action` the
//! terminal uses (`keys`, `model`, `view`, `menus`). See `gui/spec/index.md`
//! and `gui/vix-zgui/spec/index.md`.

// `t!` is used only by `menu_tree`.
#[cfg_attr(any(target_os = "macos", test), macro_use)]
extern crate vix_i18n;
vix_i18n::surface!();

mod font_choice;
mod grid;
mod key_rules;
mod keys;
// Only the macOS native menu bar reads the menu tree (its tests run everywhere).
#[cfg(any(target_os = "macos", test))]
mod menu_tree;
#[cfg(target_os = "macos")]
mod menus;
mod model;
mod paint;
mod render;
mod startup;
mod view;

#[cfg(test)]
mod headless;

use clap::Parser;
use vix::cli::Cli;

use crate::model::Model;

/// Whether the window starts dark: `VIX_GUI_THEME=light` selects light.
/// zgui 0.1 reports the desktop's preference only once a window is open,
/// after the App (and its theme) must already exist.
fn dark_appearance() -> bool {
    !std::env::var("VIX_GUI_THEME").is_ok_and(|v| v.eq_ignore_ascii_case("light"))
}

/// Parse the command line, load settings and the initial files through
/// `startup::load`, then run the zgui window with the `App` inside `Model`.
///
/// The working directory becomes the workspace root (falling back to `.`).
///
/// The whole `vix-zgui` program (T883): this package's `vix-zgui` binary
/// and the `vix-zgui` binary of the crates.io umbrella package `vix`
/// (`cargo install vix --features zgui`) are each a `main` that only calls
/// it. Call it once per process, from `main`.
#[must_use = "the exit status: return it from `main`"]
pub fn run() -> std::process::ExitCode {
    // First, as in the terminal binary (T942): `--help`, `-h` and a bad
    // argument print and exit inside `Cli::parse`, and `--version` (`-V`)
    // prints and exits here, before the login shell, settings, the display or
    // a window.
    let cli = Cli::parse();
    if let Some(text) = cli.version_text("vix-zgui", env!("CARGO_PKG_VERSION")) {
        println!("{text}");
        return std::process::ExitCode::SUCCESS;
    }
    // Started from the Dock or a launcher: take the login shell's PATH.
    vix::reexec_with_login_shell_path();
    // A panic from here on leaves a local, scrubbed crash report.
    startup::install_crash_reporting();
    let loaded = startup::load(&cli);
    let dark = dark_appearance();
    let (app, title) = match startup::start(&cli, loaded, dark) {
        Ok(started) => started,
        Err(e) => {
            eprintln!("vix-zgui: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match view::run(Model::new(app, dark), title) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vix-zgui: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

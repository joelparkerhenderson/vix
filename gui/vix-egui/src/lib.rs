//! `vix-egui`: the Vix desktop GUI on egui (eframe).
//!
//! The *whole* Vix `App` — every panel, overlay, picker and dock — in a native
//! window on macOS, Windows and Linux, with all of its own GUI code (no
//! library shared with the other front ends): the App's unchanged `ui::draw`
//! renders into an in-memory cell grid, which this front end paints with egui
//! (`view`);
//! keystrokes, IME commits, the mouse and (on macOS) the native menu bar feed
//! back into the same `App::on_key` / `App::on_mouse` / `App::run_action` the
//! terminal uses. See `gui/spec/index.md`.

// `t!` is used only by `menu_tree` (and the tests).
#[cfg_attr(any(target_os = "macos", test), macro_use)]
extern crate vix_i18n;
vix_i18n::surface!();

mod font_choice;
mod fonts;
mod grid;
mod key_rules;
mod keys;
// Only the macOS native menu bar reads the menu tree (its tests run everywhere).
#[cfg(any(target_os = "macos", test))]
mod menu_tree;
#[cfg(target_os = "macos")]
mod menus;
mod render;
#[cfg(feature = "screenshot")]
mod screenshot;
mod startup;
mod view;

#[cfg(test)]
mod qualification;

use clap::Parser;
use eframe::egui::{Theme, ViewportBuilder};
use vix::cli::Cli;

use crate::view::VixEgui;

/// Parse the command line, load settings and the initial files through
/// `startup::load`, then run the egui window with the `App` inside `VixEgui`.
///
/// The working directory becomes the workspace root (falling back to `.`).
///
/// The whole `vix-egui` program (T883): this package's `vix-egui` binary
/// and the `vix-egui` binary of the crates.io umbrella package `vix`
/// (`cargo install vix --features egui`) are each a `main` that only calls
/// it. Call it once per process, from `main`.
///
/// # Errors
///
/// Returns the toolkit's error when its event loop or window could not start.
#[must_use = "the exit status: return it from `main`"]
pub fn run() -> eframe::Result {
    // First, as in the terminal binary (T942): `--help`, `-h` and a bad
    // argument print and exit inside `Cli::parse`, and `--version` (`-V`)
    // prints and exits here, before the login shell, settings, the display or
    // a window.
    let cli = Cli::parse();
    if let Some(text) = cli.version_text("vix-egui", env!("CARGO_PKG_VERSION")) {
        println!("{text}");
        return Ok(());
    }
    // Started from the Dock or a launcher: take the login shell's PATH.
    vix::reexec_with_login_shell_path();
    // A panic from here on leaves a local, scrubbed crash report.
    startup::install_crash_reporting();
    let loaded = startup::load(&cli);
    startup::synthetic_panic_if_asked();
    let root = cli.root_dir();

    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_title(startup::window_title(&root)),
        // Vix binds Ctrl/Cmd+X/C/V itself (and keeps its own clipboard
        // history), so they must arrive as plain key presses, not as egui's
        // Cut/Copy/Paste events.
        clipboard_shortcuts: false,
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Vix",
        options,
        Box::new(move |cc| {
            let dark = cc.egui_ctx.system_theme().unwrap_or(Theme::Dark) == Theme::Dark;
            let (app, _) = startup::start(&cli, loaded, dark)?;
            let mut window = VixEgui::new(cc, app, dark);
            // Same deferral as the terminal binary (T122): the git
            // subprocesses run once the window exists.
            window.refresh_git();
            Ok(Box::new(window))
        }),
    )
}

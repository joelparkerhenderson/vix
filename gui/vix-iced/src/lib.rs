//! `vix-iced`: the Vix desktop GUI on iced.
//!
//! The *whole* Vix `App` — every panel, overlay, picker and dock — in a native
//! window on macOS, Windows and Linux, with all of its own GUI code (no
//! library shared with the other front ends): the App's unchanged `ui::draw`
//! renders into an in-memory cell grid, which this front end paints on an
//! iced `canvas` (`paint`); keystrokes, IME commits, the mouse and (on macOS)
//! the native menu bar feed back into the same `App::on_key` /
//! `App::on_mouse` / `App::run_action` the terminal uses. See
//! `gui/spec/index.md`.

// `t!` is used only by `menu_tree`.
#[cfg_attr(any(target_os = "macos", test), macro_use)]
extern crate vix_i18n;
vix_i18n::surface!();

mod font_choice;
mod fonts;
mod grid;
mod ime;
mod key_rules;
mod keys;
// Only the macOS native menu bar reads the menu tree (its tests run everywhere).
#[cfg(any(target_os = "macos", test))]
mod menu_tree;
#[cfg(target_os = "macos")]
mod menus;
mod paint;
mod render;
#[cfg(feature = "screenshot")]
mod screenshot;
mod startup;
mod view;

use std::cell::Cell;

use clap::Parser;
use vix::cli::Cli;

use crate::view::VixIced;

/// Parse the command line, load settings and the initial files through
/// `startup::load`, then run the iced application.
///
/// The whole `vix-iced` program (T883): this package's `vix-iced` binary
/// and the `vix-iced` binary of the crates.io umbrella package `vix`
/// (`cargo install vix --features iced`) are each a `main` that only calls
/// it. Call it once per process, from `main`.
///
/// # Errors
///
/// Returns the toolkit's error when its event loop or window could not start.
#[must_use = "the exit status: return it from `main`"]
pub fn run() -> iced::Result {
    // First, as in the terminal binary (T942): `--help`, `-h` and a bad
    // argument print and exit inside `Cli::parse`, and `--version` (`-V`)
    // prints and exits here, before the login shell, settings, the display or
    // a window.
    let cli = Cli::parse();
    if let Some(text) = cli.version_text("vix-iced", env!("CARGO_PKG_VERSION")) {
        println!("{text}");
        return Ok(());
    }
    // Started from the Dock or a launcher: take the login shell's PATH.
    vix::reexec_with_login_shell_path();
    // A panic from here on leaves a local, scrubbed crash report.
    startup::install_crash_reporting();
    let loaded = startup::load(&cli);
    let root = cli.root_dir();
    let title = startup::window_title(&root);
    // iced's boot function is `Fn`, but the command line and settings are
    // used once: hand them over through a cell the first call empties (a
    // second call, which iced never makes, would read them afresh).
    let pending = Cell::new(Some((cli, loaded)));
    iced::application(
        move || {
            let (cli, loaded) = pending.take().unwrap_or_else(|| {
                let cli = Cli::parse();
                let loaded = startup::load(&cli);
                (cli, loaded)
            });
            VixIced::boot(cli, loaded, title.clone())
        },
        VixIced::update,
        VixIced::view,
    )
    .title(VixIced::title)
    .theme(VixIced::theme)
    .subscription(VixIced::subscription)
    .window_size((1200.0, 800.0))
    // The close button runs Vix's own quit flow instead (see `view`).
    .exit_on_close_request(false)
    .run()
}

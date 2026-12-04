//! `vix-gpui`: the Vix desktop GUI on GPUI (GPUI Kit).
//!
//! The *whole* Vix `App` — every panel, overlay, picker and dock — in a
//! native, GPU-rendered window on macOS, Windows and Linux. The App's
//! unchanged `ui::draw` renders into an in-memory cell grid
//! (`crate::grid`), which the window paints with a monospace font
//! (`paint`); keys, mouse and the native menu bar (`menus`) feed straight back
//! into the same `App::on_key` / `App::on_mouse` / `App::run_action` the
//! terminal front end uses. See `gui/spec/index.md`.

#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

mod font_choice;
mod grid;
mod key_rules;
mod keys;
mod menu_tree;
mod menus;
mod paint;
mod render;
mod startup;
mod view;

use clap::Parser;
use gpui_kit::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use vix::cli::Cli;

use crate::view::VixView;

/// Parse the command line, load settings and the initial files through
/// `startup::load`, then run the gpui application, which opens the window
/// holding the `App`.
///
/// The whole `vix-gpui` program (T883): this package's `vix-gpui` binary
/// and the `vix-gpui` binary of the crates.io umbrella package `vix`
/// (`cargo install vix --features gpui`) are each a `main` that only calls
/// it. Call it once per process, from `main`.
pub fn run() {
    // First, as in the terminal binary (T942): `--help`, `-h` and a bad
    // argument print and exit inside `Cli::parse`, and `--version` (`-V`)
    // prints and exits here, before the login shell, settings, the display or
    // a window.
    let cli = Cli::parse();
    if let Some(text) = cli.version_text("vix-gpui", env!("CARGO_PKG_VERSION")) {
        println!("{text}");
        return;
    }
    // Started from the Dock or a launcher: take the login shell's PATH.
    vix::reexec_with_login_shell_path();
    // A panic from here on leaves a local, scrubbed crash report.
    startup::install_crash_reporting();
    let loaded = startup::load(&cli);

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let dark = matches!(
            cx.window_appearance(),
            gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark
        );
        let (app, title) = match startup::start(&cli, loaded, dark) {
            Ok(started) => started,
            Err(e) => {
                eprintln!("vix-gpui: {e}");
                cx.quit();
                return;
            }
        };

        // Built after `App::new`, which registers the theme names and the
        // build's action filter the menu model reads.
        cx.set_menus(menus::native_menus());

        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| VixView::new(app, window, cx))
        });
        match opened {
            // Same deferral as the terminal binary (T122): the git
            // subprocesses run after the window is up, not before.
            Ok((_, view)) => view.update(cx, VixView::refresh_git),
            Err(e) => {
                eprintln!("vix-gpui: could not open a window: {e}");
                cx.quit();
            }
        }
        cx.activate(true);
    });
}

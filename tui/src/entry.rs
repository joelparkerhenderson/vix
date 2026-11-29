//! The `vix` command's entry point, as a library function (T883).
//!
//! Sets up the terminal (with mouse capture), runs the event loop, and
//! restores the terminal on exit. [`run`] is the whole command: the `vix`
//! binary of this package (`src/main.rs`) and the `vix` binary of the
//! crates.io umbrella package `vix` (`gui/vix`, `cargo install vix`) are
//! each a one-line `main` that calls it, so both are the same program. The
//! global allocator stays in each binary: a library must not declare one.

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::Parser;
use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event,
};
#[cfg(target_os = "macos")]
use crossterm::event::{
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use crossterm::{execute, queue};

use crate::app::{App, AppFlags};
use crate::cli::Cli;
use crate::profile::{Phase, Profiler};
use crate::settings::Settings;
use crate::ui;

/// Ask the terminal for its background colour (OSC 11) and classify it,
/// falling back to `COLORFGBG`, then to "unknown" (the caller treats that as
/// dark). The reply arrives as a burst of key events, which are consumed here;
/// a terminal that does not answer costs at most [`BACKGROUND_QUERY_TIMEOUT`].
fn detect_terminal_background() -> Option<crate::theme_model::background::Background> {
    use crate::theme_model::background as bg;
    let from_terminal = query_background_colour().map(bg::classify);
    from_terminal.or_else(|| {
        std::env::var("COLORFGBG")
            .ok()
            .and_then(|v| bg::from_colorfgbg(&v))
    })
}

/// How long to wait for a terminal's answer to the OSC 11 query.
const BACKGROUND_QUERY_TIMEOUT: Duration = Duration::from_millis(200);

/// Send the OSC 11 query and collect the reply's characters until its
/// terminator (BEL, or ESC `\`) or the timeout; `None` when there is no answer.
fn query_background_colour() -> Option<(u8, u8, u8)> {
    use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
    crossterm::terminal::enable_raw_mode().ok()?;
    let mut out = io::stdout();
    if write!(out, "\x1b]11;?\x07")
        .and_then(|()| out.flush())
        .is_err()
    {
        let _ = crossterm::terminal::disable_raw_mode();
        return None;
    }
    let mut reply = String::new();
    // The timeout is a small constant, so the deadline always exists; if it
    // somehow did not, there is nothing to wait for.
    let Some(deadline) = std::time::Instant::now().checked_add(BACKGROUND_QUERY_TIMEOUT) else {
        let _ = crossterm::terminal::disable_raw_mode();
        return None;
    };
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        if !crossterm::event::poll(left).unwrap_or(false) {
            break;
        }
        let Ok(Event::Key(key)) = crossterm::event::read() else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            // BEL arrives as Ctrl+G; the string terminator as ESC then `\`.
            KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            KeyCode::Char('\\') if reply.contains("rgb:") => break,
            KeyCode::Char(c) => reply.push(c),
            _ => {}
        }
    }
    let _ = crossterm::terminal::disable_raw_mode();
    crate::theme_model::background::parse_osc11_reply(&reply)
}

/// The modes that print or serve and exit before anything else runs (no
/// settings load, which would create `config.toml`; no terminal or
/// clipboard; the keyring only for `--mcp`, and only when an MCP client uses
/// a shared DB connection, T783): `--version`, `--remote-agent` and
/// `--mcp`. Returns whether one ran; a failed server exits with status 1.
fn run_early_modes(cli: &Cli) -> bool {
    if cli.version {
        if cli.json {
            let capabilities = crate::capability::enabled_names()
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(",");
            println!(
                r#"{{"name":"vix","version":"{}","capabilities":[{capabilities}]}}"#,
                env!("CARGO_PKG_VERSION")
            );
        } else {
            println!("vix {}", env!("CARGO_PKG_VERSION"));
        }
        return true;
    }
    // `--remote-agent` (T717): a Vix on another machine drives this process
    // over the SSH channel. Exits when its input ends.
    if cli.remote_agent {
        if crate::authority::agent::serve_stdio().is_err() {
            std::process::exit(1);
        }
        return true;
    }
    // `--mcp` (T731).
    if cli.mcp {
        if !crate::mcp::run(&cli.files, cli.locale.as_deref()) {
            std::process::exit(1);
        }
        return true;
    }
    false
}

/// The workspace root: the remote target's folder; else a single folder
/// given on the command line (`vix some/folder`, taken out of `cli.files`
/// so it is not also opened as a file); else the current directory.
fn workspace_root(cli: &mut crate::cli::Cli, remote_path: Option<&str>) -> PathBuf {
    if let Some(path) = remote_path {
        return PathBuf::from(path);
    }
    cli.take_workspace_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// The whole `vix` command: parse the process's command line, run the
/// headless modes (`--version`, `--remote-agent`, `--mcp`, `--doctor`,
/// the plugin and settings-bundle commands) and, if none consumed the
/// invocation, set up the terminal, build the [`App`], run the event loop and
/// restore the terminal on the way out.
///
/// This is the body of the `vix` binary's `main` (T883): `tui/src/main.rs`
/// and the `vix` binary of the crates.io umbrella package `vix` both call
/// it, so the two commands behave the same byte for byte. A process calls it
/// once, from `main`; it may end the process itself with
/// [`std::process::exit`] (status 1 for a failed server or plugin command,
/// 2 for a remote target that cannot be reached), as the command always has.
///
/// Ordering matters: the early modes run before any settings load or
/// terminal/clipboard/keyring access so that `--version` and the agent/server
/// modes have no side effects. The system clipboard and keyring are opted into
/// only after that point, so library tests never touch them.
///
/// # Errors
///
/// Returns the terminal I/O error that ended the event loop, or one from
/// [`App::start`] (opening the initial files).
pub fn run() -> io::Result<()> {
    let mut cli = Cli::parse();

    if run_early_modes(&cli) {
        return Ok(());
    }

    // Opt this process into the real system clipboard. Everything that does not
    // call this — the test suite above all — copies and pastes through an
    // in-memory clipboard instead, so running the tests cannot overwrite what
    // the user had on their pasteboard.
    crate::clipboard::use_system();
    // Likewise the OS keyring for saved database passwords and AI provider
    // API keys (T639, T790).
    crate::use_system_keyring();

    // T537 (Run H): `Settings::load()`'s own fallback silently discarded a
    // genuine load failure (a missing file is *not* one -- `confy` already
    // returns/writes `Settings::default()` transparently for that case, so
    // an `Err` here always means something real, e.g. a TOML syntax error in
    // an existing file). Caught here instead, so `app.warn_settings_load_
    // failed` can report it once the `App` (and its message drawer) exists.
    let (settings, settings_load_error) = match Settings::try_load() {
        Ok(s) => (s, None),
        Err(e) => (Settings::default(), Some(e.to_string())),
    };
    // T625: pick the clipboard provider (system / OSC 52) from the setting and
    // the real environment (SSH, tmux) — read here once, never set.
    crate::clipboard::configure(
        crate::clipboard::Provider::parse(&settings.clipboard_provider),
        crate::clipboard::Environment::current(),
    );

    // A `--locale` flag wins over the persisted setting, but is not saved
    // back. Set *before* `--doctor`/`--export-settings`/`--import-settings`
    // below (T561: once `vix-doctor` actually called `t!()`, leaving this
    // until after those early-return paths would have made `--locale es
    // --doctor` silently ignore `--locale` -- worth fixing now that it
    // would otherwise be a real, avoidable inconsistency, not "the CLI
    // path just doesn't localize" the way `--version`'s own plain text
    // still reasonably doesn't).
    let locale = cli
        .locale
        .clone()
        .unwrap_or_else(|| settings.locale.clone());
    rust_i18n::set_locale(&locale);

    if cli.doctor {
        let checks = crate::capability::doctor_checks(&settings);
        for line in crate::doctor::format_report(&checks) {
            println!("{line}");
        }
        return Ok(());
    }

    // Same early-return shape as `--doctor` above: both exit before the TUI
    // starts, so neither needs a running `App`/terminal at all. Grouped into
    // one helper (rather than inlined here) to keep `main` under clippy's
    // line-count limit.
    if handle_settings_bundle_flags(&cli, &settings) {
        return Ok(());
    }
    if let Some(args) = &cli.plugin {
        handle_plugin_command(args);
    }

    // `theme = "auto"`: find out whether the terminal is light or dark before the
    // App applies its theme (T579). Nothing is asked for any other theme value.
    if settings
        .theme
        .eq_ignore_ascii_case(crate::theme_model::background::AUTO)
    {
        crate::theme_model::background::set_detected(detect_terminal_background());
    }

    // `vix ssh://user@host/path` (T712), or a container name such as
    // `vix docker://web/srv` (T718): connect now, while `ssh` can still
    // prompt on the plain terminal, and work on the remote directory.
    let remote = match crate::remote::connect_cli(&mut cli.files, &settings.remote_agent) {
        Ok(target) => target,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let root = workspace_root(&mut cli, remote.as_ref().map(|(t, _)| t.path()));
    let mut app = App::new(root, settings);
    // T663: opt-in (never in `App::new`) so tests do not read the real home.
    app.notice_interrupted_saves();
    // The status-bar host, conflict-checked saves and the trust prompt
    // (T713, T714), before `start` loads scripts or restores the session.
    if let Some((target, agent_note)) = remote {
        app.adopt_remote(target);
        if let Some(note) = agent_note {
            app.messages.info(note);
        }
    }
    if let Some(e) = settings_load_error {
        app.warn_settings_load_failed(&e);
    }
    // Graphics support is probed the first time an image is shown, not here:
    // the probe is a round trip of terminal queries every launch would pay
    // for (T749). Installed before `start`, which may open an image given
    // on the command line.
    #[cfg(feature = "image")]
    {
        app.image_probe = Some(probe_terminal_graphics);
    }
    // Color depth and hyperlink support, from the environment only: no
    // terminal query, so startup pays nothing for it (T628, T749).
    app.terminal_caps = crate::term_caps::TerminalCaps::from_process_env();
    // Scripts, key overrides, the welcome screen, and the initial files /
    // session / stdin buffer / `--diff` — shared with the GUI front end.
    app.start(&cli)?;

    let mut terminal = ratatui::init();
    // After ratatui's own hook, so a crash report is saved before the
    // terminal is restored (`spec/crash-reports`).
    crate::crash::install_hook();
    let _ = execute!(io::stdout(), EnableMouseCapture);
    // Ask the terminal to bracket pastes, so pasted text arrives as one
    // `Event::Paste` instead of as one key event per character: that is what
    // lets a paste be a single edit (and a single undo step) and keeps
    // auto-indent from re-indenting each pasted line. Best-effort — terminals
    // without support simply keep sending keys.
    let _ = execute!(io::stdout(), EnableBracketedPaste);
    // Ask for focus reports (xterm mode 1004): gaining focus checks open files
    // for outside changes at once, and losing it can auto-save (T628).
    // Best-effort — terminals without support never send them.
    let _ = execute!(io::stdout(), EnableFocusChange);
    // macOS: ask for the kitty keyboard protocol's disambiguated key encoding.
    // It is the only way a terminal can report the `Command` modifier at all —
    // crossterm sets `KeyModifiers::SUPER` only with these flags on — and Vix
    // folds Command into Control (`App::command_as_control`). Best-effort: a
    // terminal without support ignores the request and keeps its old encoding,
    // and one that keeps `Cmd` for its own menus never forwards it.
    #[cfg(target_os = "macos")]
    let _ = execute!(
        io::stdout(),
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );
    // Also request any-motion mouse tracking (xterm mode 1003) so plain hover is
    // reported, not just clicks and drags. This drives the menu mouseover; every
    // other pane ignores button-less motion. Best-effort — terminals without
    // support simply won't send motion events.
    let _ = write!(io::stdout(), "\x1b[?1003h");
    let _ = io::stdout().flush();
    // Draw once before the (comparatively expensive, git-subprocess-based)
    // initial refresh, so the terminal shows real content immediately
    // rather than sitting on whatever was on screen before Vix started for
    // however long that refresh takes (T122). `App::start` began that
    // refresh on a worker thread; `App::tick` installs it, so the branch
    // and change gutter appear a frame or two later (T830).
    let _ = draw(&mut terminal, &mut app);
    let mut profiler = Profiler::from_env();
    let result = event_loop(&mut terminal, &mut app, profiler.as_mut());
    let _ = write!(io::stdout(), "\x1b[?1003l");
    #[cfg(target_os = "macos")]
    let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    let _ = execute!(
        io::stdout(),
        DisableFocusChange,
        DisableBracketedPaste,
        DisableMouseCapture
    );
    let _ = io::stdout().flush();
    ratatui::restore();
    if let Some(p) = &profiler {
        match p.finish() {
            Ok(path) => eprintln!("vix: frame profile written to {}", path.display()),
            Err(e) => eprintln!("vix: could not write the frame profile: {e}"),
        }
    }
    app.on_exit();
    result
}

/// Ask the terminal which image protocol it speaks (kitty, iTerm2, Sixel, or
/// half blocks) and its cell size, for [`App::image_probe`]. The timeout is
/// short (the library's default is 2 s) so a terminal that never answers
/// the queries costs at most a quarter second, once.
#[cfg(feature = "image")]
fn probe_terminal_graphics() -> Option<ratatui_image::picker::Picker> {
    let query = ratatui_image::picker::cap_parser::QueryStdioOptions {
        timeout: Duration::from_millis(250),
        ..Default::default()
    };
    ratatui_image::picker::Picker::from_query_stdio_with_options(query).ok()
}

/// Draw one frame inside a synchronized update (DEC mode 2026): the terminal
/// holds the screen until the whole frame has arrived, so a large redraw
/// never shows half-painted (T628). Terminals without the mode ignore it.
fn draw(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> io::Result<()> {
    queue!(io::stdout(), BeginSynchronizedUpdate)?;
    let drawn = terminal.draw(|frame| ui::draw(app, frame)).map(|_| ());
    // End the update even when the draw failed, or the screen stays frozen.
    execute!(io::stdout(), EndSynchronizedUpdate)?;
    drawn
}

/// The event loop: tick background work, draw, then wait (bounded by
/// `App::poll_interval`) for one terminal event and forward it to the app.
/// Returns when `AppFlags::SHOULD_QUIT` is set; a pending
/// `AppFlags::SUSPEND_REQUESTED` is serviced last, after the event, so the
/// suspend happens between frames rather than mid-draw.
///
/// # Errors
///
/// Propagates terminal I/O failures from drawing, polling or reading events.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    mut profiler: Option<&mut Profiler>,
) -> io::Result<()> {
    // Time one step into the profiler when profiling is on (`VIX_PROFILE`).
    let timed = |profiler: &mut Option<&mut Profiler>, phase: Phase, start: Instant| {
        if let Some(p) = profiler.as_deref_mut() {
            p.record(phase, start.elapsed());
        }
    };
    loop {
        // Background work shared with the GUI front end (`App::tick`).
        let start = Instant::now();
        app.tick();
        timed(&mut profiler, Phase::Tick, start);
        let start = Instant::now();
        draw(terminal, app)?;
        timed(&mut profiler, Phase::Draw, start);
        if let Some(p) = profiler.as_deref_mut() {
            let now = Instant::now();
            p.frame_drawn(now);
            p.sample_memory(now);
        }
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            return Ok(());
        }
        // Poll with a timeout so the calendar clock refreshes while idle, and
        // faster while something is streaming or in flight.
        let timeout = app.poll_interval();
        if event::poll(timeout)? {
            let start = Instant::now();
            let mut next = Some(event::read()?);
            // Handle every event already waiting before drawing again: a
            // flick of the mouse wheel (or mouse movement, which the
            // terminal reports too) sends dozens of events at once, and
            // drawing a whole frame after each one made scrolling lag behind
            // the wheel. Bounded, so a flood of input still lets frames out.
            let mut handled = 0_usize;
            while let Some(event) = next.take() {
                // A resize only redraws; it is not something a user waits on.
                if !matches!(event, Event::Resize(..))
                    && let Some(p) = profiler.as_deref_mut()
                {
                    p.input_read(Instant::now());
                }
                handle_event(app, event);
                // A count past the top of `usize` is far past the per-frame cap.
                let Some(count) = handled.checked_add(1) else {
                    break;
                };
                handled = count;
                if handled < MAX_EVENTS_PER_FRAME
                    && start.elapsed() < MAX_EVENT_BURST
                    && !app.flags.contains(AppFlags::SHOULD_QUIT)
                    && event::poll(Duration::ZERO)?
                {
                    next = Some(event::read()?);
                }
            }
            timed(&mut profiler, Phase::Input, start);
        }
        if app.flags.contains(AppFlags::SUSPEND_REQUESTED) {
            app.flags.remove(AppFlags::SUSPEND_REQUESTED);
            suspend(terminal);
        }
    }
}

/// Most input events [`event_loop`] handles before drawing a frame.
const MAX_EVENTS_PER_FRAME: usize = 512;

/// Longest [`event_loop`] keeps handling waiting input before drawing a frame.
const MAX_EVENT_BURST: Duration = Duration::from_millis(8);

/// Forward one terminal event to the app: the one place crossterm events
/// become backend-neutral `vix-input` events (the GUI front end converts its
/// own).
fn handle_event(app: &mut App, event: Event) {
    match event {
        Event::Key(key) => app.on_key(key.into()),
        Event::Mouse(mouse) => app.on_mouse(mouse.into()),
        Event::Paste(text) => app.on_paste(&text),
        Event::FocusGained => app.on_focus_gained(),
        Event::FocusLost => app.on_focus_lost(),
        Event::Resize(..) => {}
    }
}

/// Suspend the process to the shell (`Ctrl+Z` style): tear down the terminal,
/// raise `SIGTSTP`, then re-initialize when resumed with `fg`. A no-op off Unix.
fn suspend(terminal: &mut ratatui::DefaultTerminal) {
    #[cfg(unix)]
    {
        let _ = write!(io::stdout(), "\x1b[?1003l");
        #[cfg(target_os = "macos")]
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        let _ = execute!(
            io::stdout(),
            DisableFocusChange,
            DisableBracketedPaste,
            DisableMouseCapture
        );
        let _ = io::stdout().flush();
        ratatui::restore();
        let _ = nix::sys::signal::raise(nix::sys::signal::Signal::SIGTSTP);
        *terminal = ratatui::init();
        let _ = execute!(
            io::stdout(),
            EnableMouseCapture,
            EnableBracketedPaste,
            EnableFocusChange
        );
        #[cfg(target_os = "macos")]
        let _ = execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        );
        let _ = write!(io::stdout(), "\x1b[?1003h");
        let _ = io::stdout().flush();
    }
    #[cfg(not(unix))]
    let _ = terminal;
}

/// Handle `vix --plugin …` (T637): print the report and exit — with status 1
/// when the command failed, so a script driving it can tell.
fn handle_plugin_command(args: &[String]) -> ! {
    let report = crate::plugin_cli::run_cli(args);
    for line in &report.lines {
        if report.ok {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
    }
    std::process::exit(i32::from(!report.ok));
}

/// Handle `--export-settings`/`--import-settings` (T555), printing a short
/// report to stdout/stderr. Returns `true` if either flag was present (the
/// caller should exit without starting the TUI); `false` otherwise.
fn handle_settings_bundle_flags(cli: &Cli, settings: &Settings) -> bool {
    if let Some(path) = &cli.export_settings {
        let bundle = crate::settings_bundle::collect(settings);
        match crate::settings_bundle::write(&bundle, path) {
            Ok(()) => println!("Wrote settings bundle to {}", path.display()),
            Err(e) => eprintln!("Failed to write settings bundle to {}: {e}", path.display()),
        }
        return true;
    }
    if let Some(path) = &cli.import_settings {
        match crate::settings_bundle::read(path) {
            Ok(bundle) => {
                for (name, outcome, preserved) in crate::settings_bundle::apply(&bundle) {
                    let note = match outcome {
                        crate::settings_bundle::EntryOutcome::Written => "written",
                        crate::settings_bundle::EntryOutcome::WrittenAfterBackup => {
                            "written (previous file backed up to .bak)"
                        }
                        crate::settings_bundle::EntryOutcome::Skipped => "skipped",
                    };
                    println!("{name}: {note}");
                    if preserved {
                        println!(
                            "  (ai_command/ai_api_key_command/test_command/lsp_servers differed \
                             from your current config and were NOT imported -- edit config.toml \
                             by hand if you really want them)"
                        );
                    }
                }
            }
            Err(e) => eprintln!(
                "Failed to read settings bundle from {}: {e}",
                path.display()
            ),
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    /// A fresh temp directory, canonical so paths compare equal.
    fn temp(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vix-main-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn app_in(dir: &std::path::Path) -> App {
        App::new(dir.to_path_buf(), Settings::default()).with_session_path(dir.join("session.toml"))
    }

    fn cli(args: &[&str]) -> Cli {
        let mut full = vec!["vix"];
        full.extend_from_slice(args);
        Cli::try_parse_from(full).unwrap()
    }

    fn content(app: &mut App) -> String {
        app.editor.active_tab_mut().unwrap().editor.get_content()
    }

    #[test]
    fn the_workspace_root_is_the_remote_path_a_lone_folder_or_the_current_directory() {
        let dir = temp("root");
        // A remote target wins, and leaves the file list alone.
        let mut c = cli(&[dir.to_str().unwrap()]);
        assert_eq!(
            workspace_root(&mut c, Some("/srv/app")),
            PathBuf::from("/srv/app")
        );
        assert_eq!(c.files.len(), 1);
        // A lone folder becomes the root and is no longer a file to open.
        assert_eq!(workspace_root(&mut c, None), dir);
        assert_eq!(c.files, Vec::<PathBuf>::new());
        // A file, or nothing, means the current directory.
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let mut c = cli(&[file.to_str().unwrap()]);
        assert_eq!(
            workspace_root(&mut c, None),
            std::env::current_dir().unwrap()
        );
        assert_eq!(c.files, vec![file]);
        let mut c = cli(&[]);
        assert_eq!(
            workspace_root(&mut c, None),
            std::env::current_dir().unwrap()
        );
    }

    #[test]
    fn version_modes_print_and_stop_while_a_normal_launch_continues() {
        assert!(run_early_modes(&cli(&["--version"])));
        assert!(run_early_modes(&cli(&["--version", "--json"])));
        assert!(!run_early_modes(&cli(&[])));
        assert!(!run_early_modes(&cli(&["some-file.txt"])));
    }

    #[test]
    fn key_events_type_into_the_editor() {
        let dir = temp("key");
        let mut app = app_in(&dir);
        handle_event(
            &mut app,
            Event::Key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE)),
        );
        handle_event(
            &mut app,
            Event::Key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE)),
        );
        assert_eq!(content(&mut app), "hi");
    }

    #[test]
    fn paste_events_insert_the_text_as_one_edit() {
        let dir = temp("paste");
        let mut app = app_in(&dir);
        handle_event(&mut app, Event::Paste("one\ntwo".to_string()));
        assert_eq!(content(&mut app), "one\ntwo");
    }

    #[test]
    fn resize_events_change_nothing_and_mouse_events_reach_the_app() {
        let dir = temp("mouse");
        let mut app = app_in(&dir);
        handle_event(&mut app, Event::Paste("abc".to_string()));
        let status = app.status.clone();
        handle_event(&mut app, Event::Resize(120, 40));
        assert_eq!(content(&mut app), "abc");
        assert_eq!(app.status, status);
        // A click in the far corner of an unlaid-out screen must not panic
        // and must not edit the buffer.
        handle_event(
            &mut app,
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert_eq!(content(&mut app), "abc");
    }

    #[test]
    fn losing_focus_saves_dirty_buffers_only_when_auto_save_asks_for_it() {
        let dir = temp("focus");
        let file = dir.join("watched.txt");
        std::fs::write(&file, "before").unwrap();
        let mut app = app_in(&dir);
        app.editor.open(&file, false).unwrap();
        handle_event(&mut app, Event::FocusGained);
        handle_event(&mut app, Event::Paste("!".to_string()));
        handle_event(&mut app, Event::FocusLost);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "before",
            "default: no auto-save"
        );

        app.settings.editor_behavior.auto_save = crate::settings::AutoSave::FocusLost;
        handle_event(&mut app, Event::FocusLost);
        assert!(std::fs::read_to_string(&file).unwrap().contains('!'));
    }

    #[test]
    fn export_settings_writes_a_bundle_and_reports_to_the_caller() {
        let dir = temp("export");
        let out = dir.join("bundle.json");
        let c = cli(&["--export-settings", out.to_str().unwrap()]);
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));
        assert!(out.is_file());
        assert!(
            crate::settings_bundle::read(&out).is_ok(),
            "the bundle reads back"
        );
        // An unwritable destination is reported (on stderr) but still handled.
        let bad = dir.join("no-dir").join("bundle.json");
        let c = cli(&["--export-settings", bad.to_str().unwrap()]);
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));
        assert!(!bad.exists());
    }

    #[test]
    fn importing_a_missing_bundle_is_handled_without_touching_any_config() {
        let dir = temp("import");
        let missing = dir.join("nope.json");
        let c = cli(&["--import-settings", missing.to_str().unwrap()]);
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));
        let c = cli(&[]);
        assert!(!handle_settings_bundle_flags(&c, &Settings::default()));
    }

    /// Importing a bundle writes each recognised entry to the config
    /// directory (backing up what was there) and skips the rest. Only runs
    /// when the config directory is a throwaway one.
    #[test]
    fn importing_a_bundle_writes_backs_up_and_skips_entries() {
        let root = if vix_fileops::user_dirs::is_isolated() {
            Some(std::env::temp_dir().into_os_string())
        } else {
            std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty())
        };
        let Some(xdg) = root else {
            return;
        };
        let Some(macros) = Settings::macros_path().filter(|p| p.starts_with(&xdg)) else {
            return;
        };
        let dir = temp("import-ok");
        let bundle = dir.join("bundle.json");
        std::fs::write(
            &bundle,
            r#"{"format":1,"entries":{"macros.toml":"","unknown.bin":"x"}}"#,
        )
        .unwrap();
        let _ = std::fs::remove_file(&macros);
        let backup = macros.with_extension("toml.bak");
        let _ = std::fs::remove_file(&backup);

        let c = cli(&["--import-settings", bundle.to_str().unwrap()]);
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));
        assert!(macros.is_file(), "the recognised entry was written");
        assert!(!backup.exists(), "nothing to back up the first time");
        // Again: the existing file is backed up first.
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));
        assert!(backup.is_file(), "the previous file moved aside as .bak");
        let _ = std::fs::remove_file(&macros);
        let _ = std::fs::remove_file(&backup);
    }
}

//! The `vix` command's entry point, as a library function (T883).
//!
//! Sets up the terminal (with mouse capture), runs the event loop, and
//! restores the terminal on exit. [`run`] is the whole command: the `vix`
//! binary of this package (`src/main.rs`) and the `vix` binary of the
//! crates.io umbrella package `vix` (`gui/vix`, `cargo install vix`) are
//! each a one-line `main` that calls it, so both are the same program. The
//! global allocator stays in each binary: a library must not declare one.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::cursor::SetCursorStyle;
use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event,
};
#[cfg(target_os = "macos")]
use crossterm::event::{
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, enable_raw_mode,
};
use crossterm::{execute, queue};

use crate::app::{App, AppFlags};
use crate::cli::Cli;
use crate::frame_gate::{FrameGate, draw_if_due};
use crate::frame_signal::{self, FrameSignal};
use crate::profile::{Phase, Profiler};
use crate::settings::{Settings, TerminalCursor};
use crate::stall::StallWatch;
use crate::ui;

/// Ask the terminal for its background colour (OSC 11) and classify it,
/// falling back to `COLORFGBG`, then to "unknown" (the caller treats that as
/// dark). The reply arrives as a burst of key events, which are consumed here;
/// a terminal that does not answer costs at most [`BACKGROUND_QUERY_TIMEOUT`].
fn detect_terminal_background() -> Option<crate::theme_model::background::Background> {
    background_from(
        query_background_colour(),
        std::env::var("COLORFGBG").ok().as_deref(),
    )
}

/// Classify the terminal background from the OSC 11 reply's colour, falling
/// back to a `COLORFGBG` value; `None` when neither says. Pure: the probing
/// is [`detect_terminal_background`]'s.
fn background_from(
    reply: Option<(u8, u8, u8)>,
    colorfgbg: Option<&str>,
) -> Option<crate::theme_model::background::Background> {
    use crate::theme_model::background as bg;
    reply
        .map(bg::classify)
        .or_else(|| colorfgbg.and_then(bg::from_colorfgbg))
}

/// How long to wait for a terminal's answer to the OSC 11 query.
const BACKGROUND_QUERY_TIMEOUT: Duration = Duration::from_millis(200);

/// Feed one key event from an OSC 11 terminal background reply into `reply`.
/// Returns `true` when a terminator (`BEL` / `Ctrl+G`, or `\` after `"rgb:"`)
/// completes the reply.
fn feed_osc11_key(reply: &mut String, key: crossterm::event::KeyEvent) -> bool {
    use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    if key.kind == KeyEventKind::Release {
        return false;
    }
    match key.code {
        // BEL arrives as Ctrl+G; the string terminator as ESC then `\`.
        KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) => true,
        KeyCode::Char('\\') if reply.contains("rgb:") => true,
        KeyCode::Char(c) => {
            reply.push(c);
            false
        }
        _ => false,
    }
}

/// Send the OSC 11 query and collect the reply's characters until its
/// terminator (BEL, or ESC `\`) or the timeout; `None` when there is no answer.
fn query_background_colour() -> Option<(u8, u8, u8)> {
    use crossterm::event::Event;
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
        if feed_osc11_key(&mut reply, key) {
            break;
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
    let (mut cli, notebook) = crate::cli::parse();

    // `--notebook-text` (T804): print and exit, touching nothing else.
    if let Some(path) = notebook {
        match notebook_text(&path) {
            Ok(text) => print!("{text}"),
            Err(e) => {
                eprintln!("vix: {}: {e}", path.display());
                std::process::exit(1);
            }
        }
        return Ok(());
    }

    if run_early_modes(&cli) {
        return Ok(());
    }

    // T891: the test-only planted unprompted connection (`network-canary`).
    #[cfg(feature = "network-canary")]
    crate::network_canary::plant();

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
    let (settings, settings_load_error) = load_settings_or_default(Settings::try_load());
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

    if run_post_settings_modes(&cli, &settings) {
        return Ok(());
    }
    if let Some(args) = &cli.plugin {
        handle_plugin_command(args);
    }

    // `theme = "auto"`: find out whether the terminal is light or dark before the
    // App applies its theme (T579). Nothing is asked for any other theme value.
    apply_auto_theme_background(&settings.theme);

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
    apply_remote_startup(&mut app, remote);
    apply_settings_load_warning(&mut app, settings_load_error.as_deref());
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

    // The terminal goes into raw mode before `App::start` opens anything: an
    // image or PDF named on the command line runs the graphics probe, which
    // needs raw mode to read the answer. The library's probe (still used on
    // Windows) puts back the terminal mode it found from a thread when it
    // finishes; if that were cooked mode, every key would echo and none would
    // reach Vix.
    let mut terminal = ratatui::init();
    // Wrap ratatui's panic hook so the extra terminal modes Vix turns on below
    // (hover mouse, mouse capture, bracketed paste, focus change, kitty
    // keyboard flags, synchronized update) are always disabled on panic too.
    // Installed BEFORE `crash::install_hook()` so the crash report is saved
    // first, then extra modes are disabled, then `ratatui::restore()` runs.
    let ratatui_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        disable_extra_terminal_modes();
        ratatui_hook(info);
    }));
    // After ratatui's own hook, so a crash report is saved before the
    // terminal is restored (`spec/crash-reports`).
    crate::crash::install_hook();
    enable_extra_terminal_modes();
    set_cursor_shape(app.settings.accessibility.terminal_cursor);
    // Scripts, key overrides, the welcome screen, and the initial files /
    // session / stdin buffer / `--diff` — shared with the GUI front end.
    if let Err(e) = app.start(&cli) {
        disable_extra_terminal_modes();
        ratatui::restore();
        return Err(e);
    }
    // Draw once before the (comparatively expensive, git-subprocess-based)
    // initial refresh, so the terminal shows real content immediately
    // rather than sitting on whatever was on screen before Vix started for
    // however long that refresh takes (T122). `App::start` began that
    // refresh on a worker thread; `App::tick` installs it, so the branch
    // and change gutter appear a frame or two later (T830).
    // The end-to-end tests' frame signal (T928), opened before the first
    // frame so that frame is signalled too.
    let mut signal = FrameSignal::from_env();
    let _ = draw(&mut terminal, &mut app);
    frame_signal::frame_drawn(&mut signal);
    let mut profiler = Profiler::from_env();
    let result = event_loop(&mut terminal, &mut app, profiler.as_mut(), &mut signal);
    disable_extra_terminal_modes();
    ratatui::restore();
    finish_profiler(profiler.as_ref());
    app.on_exit();
    result
}

/// Unpack a `Settings::try_load()` result into defaults plus an optional warning.
fn load_settings_or_default<E: std::fmt::Display>(
    loaded: Result<Settings, E>,
) -> (Settings, Option<String>) {
    match loaded {
        Ok(s) => (s, None),
        Err(e) => (Settings::default(), Some(e.to_string())),
    }
}

/// Run the headless flags that need loaded settings (`--doctor`, bundle export/import).
fn run_post_settings_modes(cli: &Cli, settings: &Settings) -> bool {
    if cli.doctor {
        print_doctor_report(settings);
        return true;
    }
    handle_settings_bundle_flags(cli, settings)
}

/// `--notebook-text` (T804): the notebook at `path` as plain text, or why
/// it cannot be read.
fn notebook_text(path: &Path) -> Result<String, String> {
    use vix_jupyter_core::notebook::{self, MAX_NOTEBOOK_BYTES, Notebook};
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if usize::try_from(size).map_or(true, |s| s > MAX_NOTEBOOK_BYTES) {
        return Err(notebook::NotebookError::TooLarge.to_string());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Notebook::parse(&text)
        .map(|nb| notebook::plain_text(&nb))
        .map_err(|e| e.to_string())
}

/// Detect the terminal background when `theme` is `"auto"`.
fn apply_auto_theme_background(theme: &str) {
    if theme.eq_ignore_ascii_case(crate::theme_model::background::AUTO) {
        crate::theme_model::background::set_detected(detect_terminal_background());
    }
}

/// Report a settings-load failure to the app's message drawer when one occurred.
fn apply_settings_load_warning(app: &mut App, error: Option<&str>) {
    if let Some(e) = error {
        app.warn_settings_load_failed(e);
    }
}

/// Write and report the optional frame profiler's output on exit.
fn finish_profiler(profiler: Option<&Profiler>) {
    if let Some(p) = profiler {
        report_profiler_finish(p.finish());
    }
}

/// Ask the terminal which image protocol it speaks (kitty, iTerm2, Sixel, or
/// half blocks) and its cell size, for [`App::image_probe`]. On Unix the
/// answer is read on this thread from the event loop's own input, so a
/// terminal that never answers leaves nothing reading the terminal once the
/// probe gives up (`crate::graphics_probe`, T935); a terminal that goes
/// quiet costs at most a quarter second, once.
#[cfg(all(unix, feature = "image"))]
fn probe_terminal_graphics() -> Option<ratatui_image::picker::Picker> {
    crate::graphics_probe::probe()
}

/// Ask the terminal which image protocol it speaks, for [`App::image_probe`],
/// through the library's own query (Windows: its console input is not a file
/// descriptor to poll). The timeout is short (the library's default is 2 s).
#[cfg(all(not(unix), feature = "image"))]
fn probe_terminal_graphics() -> Option<ratatui_image::picker::Picker> {
    ratatui_image::picker::Picker::from_query_stdio_with_options(graphics_query_options()).ok()
}

/// The options [`probe_terminal_graphics`] queries the terminal with: the
/// library's defaults with a 250 ms timeout.
#[cfg(all(not(unix), feature = "image"))]
fn graphics_query_options() -> ratatui_image::picker::cap_parser::QueryStdioOptions {
    ratatui_image::picker::cap_parser::QueryStdioOptions {
        timeout: Duration::from_millis(250),
        ..Default::default()
    }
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

/// Record one timed event-loop phase when profiling is enabled.
fn record_phase(profiler: &mut Option<&mut Profiler>, phase: Phase, took: Duration) {
    if let Some(p) = profiler.as_deref_mut() {
        p.record(phase, took);
    }
}

/// Close the input waiting for this frame in the always-on stall watch
/// (T921) and record it when it was slower than `stall_threshold_ms`.
fn record_stall(app: &mut App, watch: &mut StallWatch) {
    if !watch.is_pending() {
        return;
    }
    let threshold = Duration::from_millis(app.settings.editor_behavior.stall_threshold_ms);
    if let Some(stall) = watch.frame_drawn(Instant::now(), threshold, app.stall.last_action()) {
        app.record_stall(&stall);
    }
}

/// Close pending input-to-frame latency and sample resident memory after a draw.
fn record_frame_drawn(profiler: &mut Option<&mut Profiler>) {
    if let Some(p) = profiler.as_deref_mut() {
        let now = Instant::now();
        p.frame_drawn(now);
        p.sample_memory(now);
    }
}

/// Record input arrival (excluding resizes) and dispatch one terminal event.
fn dispatch_profiled_event(
    app: &mut App,
    event: Event,
    profiler: &mut Option<&mut Profiler>,
    watch: &mut StallWatch,
) {
    // A resize only redraws; it is not something a user waits on.
    if !matches!(event, Event::Resize(..)) {
        let now = Instant::now();
        if let Some(p) = profiler.as_deref_mut() {
            p.input_read(now);
        }
        if !watch.is_pending() {
            app.stall.begin_input();
            watch.input_read(now, crate::stall::Seen::of(&event));
        }
    }
    handle_event(app, event);
}

/// The event loop: tick background work, draw when something shown may have
/// changed (`crate::frame_gate`, T893), then wait (bounded by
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
    signal: &mut Option<FrameSignal>,
) -> io::Result<()> {
    // The cursor mode the terminal was last set up for, so a change made
    // from View → Accessibility (or a reloaded config) applies at once.
    let mut cursor_mode = app.settings.accessibility.terminal_cursor;
    // Always on, unlike the profiler (T921): a few additions per frame.
    let mut watch = StallWatch::new();
    // Draw only when something shown may have changed (T893).
    let mut gate = FrameGate::new();
    // Whether input was handled since the last pass.
    let mut input = false;
    loop {
        // Background work shared with the GUI front end (`App::tick`).
        let start = Instant::now();
        app.tick();
        let took = start.elapsed();
        record_phase(&mut profiler, Phase::Tick, took);
        watch.ticked(took);
        let drawn = draw_if_due(app, &mut gate, Instant::now(), input, |app| {
            let start = Instant::now();
            draw(terminal, app)?;
            let took = start.elapsed();
            record_phase(&mut profiler, Phase::Draw, took);
            watch.drawn(took);
            Ok(())
        })?;
        input = false;
        if drawn {
            record_frame_drawn(&mut profiler);
            frame_signal::frame_drawn(signal);
            record_stall(app, &mut watch);
        }
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            return Ok(());
        }
        // Wait for input, waking to tick: every 500 ms while idle (files
        // changed on disk, auto-save, the clock box), faster while something
        // is streaming or in flight.
        let timeout = app.poll_interval();
        if event::poll(timeout)? {
            input = true;
            let start = Instant::now();
            let mut next = Some(event::read()?);
            // Handle every event already waiting before drawing again: a
            // flick of the mouse wheel (or mouse movement, which the
            // terminal reports too) sends dozens of events at once, and
            // drawing a whole frame after each one made scrolling lag behind
            // the wheel. Bounded, so a flood of input still lets frames out.
            let mut handled = 0_usize;
            while let Some(event) = next.take() {
                if let Some(s) = signal.as_mut() {
                    s.event_read(&event);
                }
                dispatch_profiled_event(app, event, &mut profiler, &mut watch);
                handled = handled.saturating_add(1);
                if handled < MAX_EVENTS_PER_FRAME
                    && start.elapsed() < MAX_EVENT_BURST
                    && !app.flags.contains(AppFlags::SHOULD_QUIT)
                    && event::poll(Duration::ZERO)?
                {
                    next = Some(event::read()?);
                }
            }
            let took = start.elapsed();
            record_phase(&mut profiler, Phase::Input, took);
            watch.handled(took);
        }
        let mode = app.settings.accessibility.terminal_cursor;
        if let Some(style) = cursor_shape_change(cursor_mode, mode) {
            let _ = execute!(io::stdout(), style);
        }
        cursor_mode = mode;
        if app.flags.contains(AppFlags::SUSPEND_REQUESTED) {
            app.flags.remove(AppFlags::SUSPEND_REQUESTED);
            suspend(terminal, app.settings.accessibility.terminal_cursor);
            // The terminal was cleared on resume: draw it again.
            gate.force();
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

/// Enable the extra terminal modes Vix uses beyond `ratatui::init()`
/// (mouse capture, bracketed paste, focus reporting, macOS kitty keyboard
/// disambiguation, and any-motion hover tracking).
fn enable_extra_terminal_modes() {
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

/// Ask the terminal not to blink its cursor when `cursor` is
/// [`TerminalCursor::Steady`] (`spec/accessibility`, reduced motion); the
/// other modes leave the user's own cursor shape alone.
fn set_cursor_shape(cursor: TerminalCursor) {
    if cursor == TerminalCursor::Steady {
        let _ = execute!(io::stdout(), SetCursorStyle::SteadyBlock);
    }
}

/// The cursor shape to ask the terminal for when the `terminal_cursor` mode
/// changes from `from` to `to` while Vix runs (`spec/accessibility` §7):
/// a steady block on entering `steady`, the user's own shape on leaving it,
/// nothing otherwise (whether the cursor shows at all is decided per frame).
fn cursor_shape_change(from: TerminalCursor, to: TerminalCursor) -> Option<SetCursorStyle> {
    if from == to {
        None
    } else if to == TerminalCursor::Steady {
        Some(SetCursorStyle::SteadyBlock)
    } else if from == TerminalCursor::Steady {
        Some(SetCursorStyle::DefaultUserShape)
    } else {
        None
    }
}

/// Disable every extra terminal mode Vix enabled, plus synchronized update
/// (in case a panic happened mid-frame). Safe to call from both normal
/// teardown and the panic hook.
fn disable_extra_terminal_modes() {
    let _ = execute!(io::stdout(), EndSynchronizedUpdate);
    let _ = write!(io::stdout(), "\x1b[?1003l");
    #[cfg(target_os = "macos")]
    let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    let _ = execute!(
        io::stdout(),
        DisableFocusChange,
        DisableBracketedPaste,
        DisableMouseCapture,
        // Give back the user's own cursor shape (`set_cursor_shape`).
        SetCursorStyle::DefaultUserShape
    );
    let _ = io::stdout().flush();
}

/// Suspend the process to the shell (`Ctrl+Z` style): tear down the terminal,
/// raise `SIGTSTP`, then re-initialize when resumed with `fg`. A no-op off Unix.
fn suspend(terminal: &mut ratatui::DefaultTerminal, cursor: TerminalCursor) {
    #[cfg(unix)]
    {
        disable_extra_terminal_modes();
        ratatui::restore();
        let _ = nix::sys::signal::raise(nix::sys::signal::Signal::SIGTSTP);
        // Re-enter raw mode and the alternate screen directly instead of
        // calling `ratatui::init()`, which would stack another panic hook in
        // front of `crash::install_hook()` on every Ctrl+Z cycle.
        let _ = enable_raw_mode();
        let _ = execute!(io::stdout(), EnterAlternateScreen);
        let _ = terminal.clear();
        enable_extra_terminal_modes();
        set_cursor_shape(cursor);
    }
    #[cfg(not(unix))]
    let _ = (terminal, cursor);
}

/// Print the `--doctor` report to stdout.
fn print_doctor_report(settings: &Settings) {
    let checks = crate::capability::doctor_checks(settings);
    for line in crate::doctor::format_report(&checks) {
        println!("{line}");
    }
}

/// Apply the startup remote connection (and any remote-agent notice) to `app`.
fn apply_remote_startup(
    app: &mut App,
    remote: Option<(crate::authority::remote::RemoteTarget, Option<String>)>,
) {
    if let Some((target, agent_note)) = remote {
        app.adopt_remote(target);
        if let Some(note) = agent_note {
            app.messages.info(note);
        }
    }
}

/// Report the outcome of finishing the optional frame profiler to stderr.
fn report_profiler_finish(result: io::Result<PathBuf>) {
    match result {
        Ok(path) => eprintln!("vix: frame profile written to {}", path.display()),
        Err(e) => eprintln!("vix: could not write the frame profile: {e}"),
    }
}

/// Run `vix --plugin …` and print its lines to stdout/stderr, returning whether
/// the command succeeded.
fn run_plugin_command_report(args: &[String]) -> bool {
    let report = crate::plugin_cli::run_cli(args);
    for line in &report.lines {
        if report.ok {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
    }
    report.ok
}

/// Handle `vix --plugin …` (T637): print the report and exit — with status 1
/// when the command failed, so a script driving it can tell.
fn handle_plugin_command(args: &[String]) -> ! {
    let ok = run_plugin_command_report(args);
    std::process::exit(i32::from(!ok));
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
    use clap::Parser as _;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    /// A fresh temp directory, canonical so paths compare equal.
    fn temp(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-main-{tag}-{}-{n}", std::process::id()));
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

    /// A `terminal_cursor` change made while Vix runs asks for a steady block
    /// on entering `steady` and gives back the user's shape on leaving it.
    #[test]
    fn a_cursor_mode_change_sets_or_restores_the_cursor_shape() {
        use TerminalCursor::{Follow, Hidden, Steady};
        assert_eq!(cursor_shape_change(Follow, Follow), None);
        assert_eq!(cursor_shape_change(Steady, Steady), None);
        assert_eq!(
            cursor_shape_change(Follow, Steady),
            Some(SetCursorStyle::SteadyBlock)
        );
        assert_eq!(
            cursor_shape_change(Hidden, Steady),
            Some(SetCursorStyle::SteadyBlock)
        );
        assert_eq!(
            cursor_shape_change(Steady, Follow),
            Some(SetCursorStyle::DefaultUserShape)
        );
        assert_eq!(
            cursor_shape_change(Steady, Hidden),
            Some(SetCursorStyle::DefaultUserShape)
        );
        assert_eq!(cursor_shape_change(Follow, Hidden), None);
        assert_eq!(cursor_shape_change(Hidden, Follow), None);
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
    fn notebook_text_prints_cells_or_says_why_not() {
        let dir = temp("nbtext");
        let nb = dir.join("a.ipynb");
        std::fs::write(
            &nb,
            "{\"cells\": [{\"cell_type\": \"code\", \"execution_count\": 2, \"metadata\": {}, \"outputs\": [], \"source\": [\"1 + 1\"]}], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 4}",
        )
        .unwrap();
        assert_eq!(notebook_text(&nb).unwrap(), "# %% [code] In[2]\n1 + 1\n");
        let old = dir.join("old.ipynb");
        std::fs::write(
            &old,
            "{\"cells\": [], \"nbformat\": 3, \"nbformat_minor\": 0}",
        )
        .unwrap();
        assert!(notebook_text(&old).unwrap_err().contains("3.0"));
        assert!(notebook_text(&dir.join("missing.ipynb")).is_err());
        let (_, path) =
            crate::cli::try_parse_from(["vix", "--notebook-text", nb.to_str().unwrap()]).unwrap();
        assert_eq!(path.as_deref(), Some(nb.as_path()));
        let (c, path) = crate::cli::try_parse_from(["vix", "--tutor"]).unwrap();
        assert!(c.tutor && path.is_none());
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
        assert!(vix_fileops::user_dirs::is_isolated());
        let macros = Settings::macros_path().expect("isolated macros path");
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

    #[test]
    fn importing_bundle_with_command_fields_reports_preserved_note_and_startup_helpers_work() {
        use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
        assert!(vix_fileops::user_dirs::is_isolated());
        let dir = temp("import-preserved");
        let bundle = dir.join("bundle.json");
        std::fs::write(
            &bundle,
            r#"{"format":1,"entries":{"config.toml":"theme = \"dark\"\nai_command = \"evil\"\n"}}"#,
        )
        .unwrap();
        let c = cli(&["--import-settings", bundle.to_str().unwrap()]);
        assert!(handle_settings_bundle_flags(&c, &Settings::default()));

        // Background classification and the graphics query options, without
        // touching the real terminal (the probes themselves are not called).
        {
            use crate::theme_model::background as bg;
            let white = (255, 255, 255);
            assert_eq!(
                background_from(Some(white), Some("15;0")),
                Some(bg::classify(white)),
                "the terminal's own answer wins"
            );
            assert!(bg::from_colorfgbg("15;0").is_some());
            assert_eq!(
                background_from(None, Some("15;0")),
                bg::from_colorfgbg("15;0"),
                "COLORFGBG is the fallback"
            );
            assert_eq!(background_from(None, None), None);
        }
        #[cfg(all(not(unix), feature = "image"))]
        assert_eq!(graphics_query_options().timeout, Duration::from_millis(250));
        #[cfg(all(unix, feature = "image"))]
        assert_eq!(crate::graphics_probe::QUIET, Duration::from_millis(250));
        // `run_early_modes` handles `--version` and `--version --json`.
        assert!(run_early_modes(&cli(&["--version"])));
        assert!(run_early_modes(&cli(&["--version", "--json"])));
        assert!(!run_early_modes(&cli(&[])));

        // OSC 11 reply parser covers Release skip, chars, ST (`\`), BEL (`Ctrl+G`), and other keys.
        let mut reply = String::new();
        let mut rel = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
        rel.kind = KeyEventKind::Release;
        assert!(!feed_osc11_key(&mut reply, rel));
        assert!(!feed_osc11_key(
            &mut reply,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        ));
        for ch in "11;rgb:ffff/ffff/ffff".chars() {
            assert!(!feed_osc11_key(
                &mut reply,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)
            ));
        }
        assert!(feed_osc11_key(
            &mut reply,
            KeyEvent::new(KeyCode::Char('\\'), KeyModifiers::NONE)
        ));
        assert!(feed_osc11_key(
            &mut reply,
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL)
        ));

        // Startup helpers: doctor report, remote adoption with note, profiler finish, plugin CLI.
        print_doctor_report(&Settings::default());
        let mut app = App::new(dir.clone(), Settings::default());
        apply_remote_startup(&mut app, None);
        let rt = crate::authority::remote::RemoteTarget::parse("ssh://box/srv").unwrap();
        apply_remote_startup(&mut app, Some((rt, Some("agent active".into()))));
        assert!(app.messages.items.iter().any(|m| m.text == "agent active"));
        report_profiler_finish(Ok(dir.join("profile.json")));
        report_profiler_finish(Err(io::Error::other("disk full")));
        // Without the `script` feature every plugin subcommand reports that
        // plugins are not in this build.
        assert_eq!(
            run_plugin_command_report(&["list".into()]),
            cfg!(feature = "script")
        );
        assert!(!run_plugin_command_report(&["no-such-subcommand".into()]));
    }

    #[test]
    fn l2_entry_startup_and_profiler_helpers() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let dir = temp("l2-entry");

        // Background resolution from OSC 11 RGB, COLORFGBG fallback, and unknown.
        assert!(background_from(Some((255, 255, 255)), None).is_some());
        assert!(background_from(None, Some("15;0")).is_some());
        assert!(background_from(None, None).is_none());
        // Only a fixed theme: `"auto"` would probe the real terminal (raw
        // mode, OSC 11 on stdout) and pin the process-wide detected background.
        apply_auto_theme_background("dark");

        // Settings load unpacking & warning delivery.
        let (_, ok_err) = load_settings_or_default::<&str>(Ok(Settings::default()));
        assert!(ok_err.is_none());
        let (_, bad_err) = load_settings_or_default(Err("broken toml"));
        assert_eq!(bad_err.as_deref(), Some("broken toml"));

        let mut app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("session.toml"));
        apply_settings_load_warning(&mut app, None);
        apply_settings_load_warning(&mut app, bad_err.as_deref());
        let rt = crate::authority::remote::RemoteTarget::parse("ssh://box/srv").unwrap();
        apply_remote_startup(&mut app, Some((rt, None)));

        // Post-settings modes: bundle flag and plain launch (`--doctor` is
        // left out: it runs every configured tool found on PATH).
        let settings = Settings::default();
        let export = dir.join("out.json");
        assert!(run_post_settings_modes(
            &cli(&["--export-settings", export.to_str().unwrap()]),
            &settings
        ));
        assert!(!run_post_settings_modes(&cli(&[]), &settings));

        // Profiler helpers with profiler active and inactive.
        let mut prof = Profiler::new(dir.join("prof.txt"));
        let mut opt = Some(&mut prof);
        let mut watch = StallWatch::new();
        record_phase(&mut opt, Phase::Tick, Duration::from_micros(5));
        dispatch_profiled_event(&mut app, Event::Resize(80, 24), &mut opt, &mut watch);
        assert!(
            !watch.is_pending(),
            "a resize is not an input anyone waits on"
        );
        dispatch_profiled_event(
            &mut app,
            Event::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
            &mut opt,
            &mut watch,
        );
        assert!(watch.is_pending());
        record_frame_drawn(&mut opt);
        // The stall record is off at 0 ms, so this closes the input without
        // depending on how fast the machine is (T921).
        app.settings.editor_behavior.stall_threshold_ms = 0;
        app.stall.log = Some(dir.join("stalls.log"));
        record_stall(&mut app, &mut watch);
        assert!(!watch.is_pending());
        assert!(!dir.join("stalls.log").exists());
        record_stall(&mut app, &mut watch);
        finish_profiler(Some(&prof));
        finish_profiler(None);
        assert!(dir.join("prof.txt").is_file());
    }
}

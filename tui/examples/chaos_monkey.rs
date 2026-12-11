//! A seeded "chaos monkey" for the real `App` (T575): long random streams of
//! key, mouse, paste and resize events driven into the app on a `TestBackend`,
//! each iteration under a watchdog, so a panic or a hang is reported with the
//! seed and the last events and can be replayed exactly.
//!
//! `fuzz/` covers parsers and `tests/integration` covers scripted flows; this
//! covers what neither does — whatever sequence of input a person might produce.
//!
//! ```text
//! cargo run --release --example chaos_monkey -- --iterations 200 --events 400
//! cargo run --release --example chaos_monkey -- --seed 1234 --iterations 1   # replay
//! ```
//!
//! Options: `--seed N` (first iteration's seed; default from the clock, always
//! printed), `--iterations N` (default 50), `--events N` per iteration (default
//! 300), `--timeout SECS` per iteration (default 20), `--last N` events kept for
//! the report (default 40), `--slow MS` (print each event that took MS
//! milliseconds or more, with its input and draw times, to find what makes a
//! slow iteration slow), `--rtl 1` (Arabic UI with bidi reordering and the mirrored
//! layout forced on), `--churn 1` (change the workspace from outside while the
//! app runs, see below). Iteration `i` uses seed `seed + i`, so the seed
//! printed for a failure replays it with `--iterations 1` (and the same flags;
//! the report prints the whole command, `--events` included).
//!
//! With `--churn 1` (T831), before about one event in 25 the driver changes the
//! workspace the way another process would: it rewrites a file with generated
//! contents (empty, CRLF, a byte-order mark, one 10,000+ character line,
//! thousands of lines, invalid UTF-8 with a NUL, no final newline, random
//! Unicode), appends to one, deletes one, renames one, replaces one with a
//! directory, or deletes a directory, giving each write a new modification
//! time; then it has the app look for outside changes at once
//! ([`App::check_file_changes`], the throttle-free form of the event loop's
//! poll), so clean buffers reload and dirty ones warn mid-stream. The churn
//! draws from its own generator, so a seed's key and mouse stream is the same
//! with or without it.
//!
//! The run re-executes itself in a sandbox: an empty `PATH` (so no random
//! command line can start `sh`, `git` or anything else), and a throwaway `HOME`
//! and config directory (so saved settings, themes and the trash never touch the
//! real ones). The clipboard is the in-memory one the library uses by default.
//! For a network-free run, wrap it: `unshare -rn cargo run --example chaos_monkey`.
//!
//! Exit status: 0 clean, 1 an iteration panicked, 2 an iteration hung.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use vix::app::{App, AppFlags};
use vix::settings::Settings;
use vix_input::{
    KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};

/// Marks the sandboxed child process.
const SANDBOX_VAR: &str = "VIX_CHAOS_SANDBOX";

/// Command-line options.
struct Options {
    seed: u64,
    iterations: u64,
    events: usize,
    timeout: Duration,
    last: usize,
    /// Report every event slower than this (`--slow MS`).
    slow: Option<Duration>,
}

fn parse_options() -> Options {
    let mut o = Options {
        seed: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| u64::try_from(d.as_nanos()).unwrap_or(1)),
        iterations: 50,
        events: 300,
        timeout: Duration::from_secs(20),
        last: 40,
        slow: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().and_then(|v| v.parse::<u64>().ok());
        match (flag.as_str(), value) {
            ("--seed", Some(v)) => o.seed = v,
            ("--iterations", Some(v)) => o.iterations = v,
            ("--events", Some(v)) => o.events = usize::try_from(v).unwrap_or(300),
            ("--timeout", Some(v)) => o.timeout = Duration::from_secs(v),
            ("--last", Some(v)) => o.last = usize::try_from(v).unwrap_or(40),
            ("--slow", Some(v)) => o.slow = Some(Duration::from_millis(v)),
            ("--rtl", Some(v)) => RTL.store(v != 0, Ordering::Relaxed),
            ("--churn", Some(v)) => CHURN.store(v != 0, Ordering::Relaxed),
            _ => {
                eprintln!(
                    "usage: chaos_monkey [--seed N] [--iterations N] [--events N] [--timeout SECS] [--last N] [--slow MS] [--rtl 1] [--churn 1]"
                );
                std::process::exit(64);
            }
        }
    }
    o
}

/// A small deterministic generator (xorshift64*), so a seed replays exactly and
/// no `rand` dependency is needed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Mix the seed so small consecutive seeds give unrelated streams.
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..n` (`n > 0`).
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// One generated input.
#[derive(Debug, Clone)]
enum Input {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    Resize(u16, u16),
}

const NAMED_KEYS: &[KeyCode] = &[
    KeyCode::Enter,
    KeyCode::Esc,
    KeyCode::Esc,
    KeyCode::Tab,
    KeyCode::BackTab,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::Insert,
];

const PASTES: &[&str] = &[
    "hello",
    "line one\nline two\n\nline four",
    "\t\ttabbed\r\ncrlf",
    "héllo wörld — ünïcode ✓ 日本語 🦀",
    "",
    "   ",
    "((([[[{{{",
    "a,b,c\n1,2,3\n",
    "# heading\n- [ ] todo\n",
];

fn key(code: KeyCode, modifiers: KeyModifiers) -> Input {
    Input::Key(KeyEvent {
        code,
        modifiers,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    })
}

fn random_char(rng: &mut Rng) -> char {
    const ALPHABET: &[u8] =
        b"abcdefghijklmnopqrstuvwxyz ABCXYZ0123456789.,;:/\\'\"()[]{}<>-_=+*&^%$#@!?~`|";
    if rng.below(40) == 0 {
        return *rng.pick(&['é', 'ß', '日', '🦀', '\u{200d}', '\u{0301}']);
    }
    char::from(*rng.pick(ALPHABET))
}

/// Generate the next input, weighted toward menu chords and overlay open/close.
fn next_input(rng: &mut Rng, width: u16, height: u16) -> Input {
    match rng.below(100) {
        // Plain typing.
        0..=29 => key(KeyCode::Char(random_char(rng)), KeyModifiers::NONE),
        // Navigation and editing keys; Esc is listed twice on purpose.
        30..=54 => key(*rng.pick(NAMED_KEYS), KeyModifiers::NONE),
        // Control chords.
        55..=69 => key(
            KeyCode::Char(char::from(b'a' + u8::try_from(rng.below(26)).unwrap_or(0))),
            KeyModifiers::CONTROL,
        ),
        // Alt+letter: menu mnemonics, which open the menu bar and its submenus.
        70..=79 => key(
            KeyCode::Char(char::from(b'a' + u8::try_from(rng.below(26)).unwrap_or(0))),
            KeyModifiers::ALT,
        ),
        // Shifted and combined navigation.
        80..=83 => key(
            *rng.pick(NAMED_KEYS),
            *rng.pick(&[
                KeyModifiers::SHIFT,
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ]),
        ),
        84 => key(
            KeyCode::F(u8::try_from(1 + rng.below(12)).unwrap_or(1)),
            KeyModifiers::NONE,
        ),
        // Mouse: clicks, drags, scrolls and hover anywhere on screen.
        85..=96 => {
            let button = *rng.pick(&[MouseButton::Left, MouseButton::Left, MouseButton::Right]);
            let kind = match rng.below(6) {
                0 => MouseEventKind::Down(button),
                1 => MouseEventKind::Up(button),
                2 => MouseEventKind::Drag(button),
                3 => MouseEventKind::ScrollUp,
                4 => MouseEventKind::ScrollDown,
                _ => MouseEventKind::Moved,
            };
            Input::Mouse(MouseEvent {
                kind,
                column: u16::try_from(rng.below(usize::from(width) + 2)).unwrap_or(0),
                row: u16::try_from(rng.below(usize::from(height) + 2)).unwrap_or(0),
                modifiers: KeyModifiers::NONE,
            })
        }
        97..=98 => Input::Paste((*rng.pick(PASTES)).to_string()),
        _ => Input::Resize(
            u16::try_from(1 + rng.below(160)).unwrap_or(80),
            u16::try_from(1 + rng.below(60)).unwrap_or(24),
        ),
    }
}

/// A short, human-readable form of an input for the report.
fn describe(input: &Input) -> String {
    match input {
        Input::Key(k) => format!("key {:?} {:?}", k.code, k.modifiers),
        Input::Mouse(m) => format!("mouse {:?} at ({}, {})", m.kind, m.column, m.row),
        Input::Paste(t) => format!("paste {t:?}"),
        Input::Resize(w, h) => format!("resize {w}x{h}"),
    }
}

/// A small workspace with a few kinds of file, so file-specific features have
/// something to act on.
fn make_workspace(root: &Path) {
    let files: &[(&str, &str)] = &[
        ("notes.txt", "alpha\nbeta\ngamma\n\ndelta epsilon\n"),
        ("main.rs", "fn main() {\n    println!(\"hi\");\n}\n"),
        (
            "README.md",
            "# Title\n\nSome *text* and a [link](x).\n\n- one\n- two\n",
        ),
        ("data.csv", "name,qty\napple,3\npear,5\n"),
        ("sub/nested.txt", "nested file\n"),
        (".gitignore", "target/\n"),
    ];
    for (name, body) in files {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, body);
    }
}

/// `--churn 1`: change the workspace from outside between events (T831).
static CHURN: AtomicBool = AtomicBool::new(false);

/// The paths the churn touches: the workspace's files and two new ones.
const CHURN_PATHS: &[&str] = &[
    "notes.txt",
    "main.rs",
    "README.md",
    "data.csv",
    "sub/nested.txt",
    "new.txt",
    "sub/deeper/new.rs",
];

/// Generated contents of the shapes an outside writer leaves behind.
fn churn_contents(rng: &mut Rng) -> Vec<u8> {
    match rng.below(9) {
        0 => Vec::new(),
        1 => "one\r\ntwo\r\nthree\r\n"
            .repeat(1 + rng.below(50))
            .into_bytes(),
        2 => {
            let mut bytes = b"\xEF\xBB\xBF".to_vec();
            bytes.extend_from_slice("byte-order mark \u{2713}\n".as_bytes());
            bytes
        }
        3 => "x".repeat(10_000 + rng.below(20_000)).into_bytes(),
        4 => (0..2_000 + rng.below(4_000))
            .fold(String::new(), |mut text, n| {
                let _ = writeln!(text, "line {n}");
                text
            })
            .into_bytes(),
        5 => vec![0xff, 0xfe, 0x00, b'a', 0x80, b'\n'],
        6 => b"no newline at the end".to_vec(),
        7 => (0..=rng.below(400))
            .map(|_| random_char(rng))
            .collect::<String>()
            .into_bytes(),
        _ => b"short\n".to_vec(),
    }
}

/// Write `bytes` to `path` and give it modification time `stamp` seconds
/// after 2001, so every write is a change whatever the clock's resolution.
fn churn_write(path: &Path, bytes: &[u8], stamp: u64) {
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, bytes);
    touch(path, stamp);
}

/// Set `path`'s modification time to `stamp` seconds after 2001.
fn touch(path: &Path, stamp: u64) {
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + stamp);
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(time);
    }
}

/// Change the workspace under `root` once, as another process would, and
/// say what changed. `stamp` counts the writes, for their modification times.
fn churn(rng: &mut Rng, root: &Path, stamp: &mut u64) -> String {
    *stamp += 1;
    let name = *rng.pick(CHURN_PATHS);
    let path = root.join(name);
    match rng.below(10) {
        0..=4 => {
            let bytes = churn_contents(rng);
            churn_write(&path, &bytes, *stamp);
            format!("churn: write {name} ({} bytes)", bytes.len())
        }
        5 => {
            let mut bytes = std::fs::read(&path).unwrap_or_default();
            bytes.extend_from_slice(b"appended\n");
            churn_write(&path, &bytes, *stamp);
            format!("churn: append to {name}")
        }
        6 => {
            let _ = std::fs::remove_file(&path);
            format!("churn: delete {name}")
        }
        7 => {
            let to = *rng.pick(CHURN_PATHS);
            if let Some(parent) = root.join(to).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::rename(&path, root.join(to));
            touch(&root.join(to), *stamp);
            format!("churn: rename {name} to {to}")
        }
        8 => {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::create_dir_all(&path);
            format!("churn: replace {name} with a directory")
        }
        _ => {
            let _ = std::fs::remove_dir_all(root.join("sub"));
            "churn: delete sub/".to_string()
        }
    }
}

/// Seed mix for the churn's own generator, so turning `--churn` on leaves
/// the input stream of a seed unchanged.
const CHURN_SEED_MIX: u64 = 0xC4A0_5C4A_05C4_A05C;

/// `--rtl 1`: run in Arabic with the bidi pass and mirrored layout forced on.
static RTL: AtomicBool = AtomicBool::new(false);

fn new_app(root: &Path, session: &Path) -> App {
    let mut settings = Settings::default();
    if RTL.load(Ordering::Relaxed) {
        settings.locale = "ar".into();
        settings.bidi = "on".into();
        settings.mirror_layout = "on".into();
        rust_i18n::set_locale("ar");
    }
    let mut app = App::new(root.to_path_buf(), settings).with_session_path(session.to_path_buf());
    app.layout.editor = Rect::new(0, 0, 80, 24);
    app.open_initial(&root.join("notes.txt"));
    app.open_initial(&root.join("main.rs"));
    app
}

/// Run one iteration: `events` random inputs, drawing a frame after each.
fn run_iteration(
    seed: u64,
    events: usize,
    log: &Mutex<VecDeque<String>>,
    keep: usize,
    slow: Option<Duration>,
) {
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-chaos-{}-{seed}", std::process::id()));
    let root = base.join("ws");
    let _ = std::fs::remove_dir_all(&base);
    make_workspace(&root);
    let session = base.join("session.toml");

    let mut rng = Rng::new(seed);
    let churning = CHURN.load(Ordering::Relaxed);
    let mut churn_rng = Rng::new(seed ^ CHURN_SEED_MIX);
    let mut stamp = 0u64;
    let (mut width, mut height) = (80u16, 24u16);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test backend");
    let mut app = new_app(&root, &session);

    for n in 0..events {
        if churning && churn_rng.below(25) == 0 {
            let what = churn(&mut churn_rng, &root, &mut stamp);
            push_log(log, keep, format!("#{n} {what}"));
            app.check_file_changes();
            check_invariants(&app);
        }
        let input = next_input(&mut rng, width, height);
        let described = describe(&input);
        push_log(log, keep, format!("#{n} {described}"));
        let started = std::time::Instant::now();
        match input {
            Input::Key(k) => app.on_key(k),
            Input::Mouse(m) => app.on_mouse(m),
            Input::Paste(t) => app.on_paste(&t),
            Input::Resize(w, h) => {
                width = w;
                height = h;
                terminal.backend_mut().resize(w, h);
                terminal.resize(Rect::new(0, 0, w, h)).expect("resize");
            }
        }
        app.poll_command();
        check_invariants(&app);
        let handled = started.elapsed();
        terminal
            .draw(|frame| vix::ui::draw(&mut app, frame))
            .expect("draw a frame");
        if let Some(limit) = slow {
            let took = started.elapsed();
            if took >= limit {
                eprintln!(
                    "slow: #{n} {described} took {} ms (input {} ms, draw {} ms)",
                    took.as_millis(),
                    handled.as_millis(),
                    took.saturating_sub(handled).as_millis()
                );
            }
        }
        // A quit request is just the end of that session: start another.
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            app = new_app(&root, &session);
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Keep `line` among the last `keep` lines of the report's event log.
fn push_log(log: &Mutex<VecDeque<String>>, keep: usize, line: String) {
    let mut log = log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if log.len() >= keep {
        log.pop_front();
    }
    log.push_back(line);
}

/// Invariants that must hold after every event, checked so a bug is caught at
/// the event that causes it rather than at a later draw: the cursor and every
/// selection lie inside the text. A violation panics like any other failure.
fn check_invariants(app: &App) {
    let Some(tab) = app.editor.active_tab() else {
        return;
    };
    let len = tab.editor.code_ref().len_chars();
    let cursor = tab.editor.get_cursor();
    assert!(
        cursor <= len,
        "cursor {cursor} is past the end of the text ({len} chars)"
    );
    for pos in tab.editor.caret_positions() {
        assert!(
            pos <= len,
            "caret {pos} is past the end of the text ({len} chars)"
        );
    }
    if let Some((start, end)) = tab.editor.selection_span() {
        assert!(
            end <= len,
            "selection span {start}..{end} is past the end of the text ({len} chars)"
        );
    }
    for (start, end) in tab.editor.caret_selections() {
        assert!(
            start <= len && end <= len,
            "selection {start}..{end} is past the end of the text ({len} chars)"
        );
    }
}

/// Print a failure with everything needed to replay it.
fn report(kind: &str, seed: u64, events: usize, message: &str, log: &Mutex<VecDeque<String>>) {
    let mut out = String::new();
    let _ = writeln!(out, "\n=== chaos monkey: {kind} ===");
    let _ = writeln!(out, "seed: {seed}");
    if !message.is_empty() {
        let _ = writeln!(out, "message: {message}");
    }
    let mut flags = String::new();
    if RTL.load(Ordering::Relaxed) {
        flags.push_str(" --rtl 1");
    }
    if CHURN.load(Ordering::Relaxed) {
        flags.push_str(" --churn 1");
    }
    let _ = writeln!(
        out,
        "replay: cargo run --release --example chaos_monkey -- --seed {seed} --iterations 1 --events {events}{flags}"
    );
    let _ = writeln!(out, "last events (oldest first):");
    for line in log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
    {
        let _ = writeln!(out, "  {line}");
    }
    eprint!("{out}");
}

/// Re-run this example inside the sandbox described in the module docs.
fn run_in_sandbox() -> ! {
    let base = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-chaos-sandbox-{}", std::process::id()));
    let empty_path: PathBuf = base.join("empty-path");
    let home = base.join("home");
    let config = base.join("config");
    for dir in [&empty_path, &home, &config] {
        let _ = std::fs::create_dir_all(dir);
    }
    let status = Command::new(std::env::current_exe().expect("current exe"))
        .args(std::env::args().skip(1))
        // Relative paths a random "save as" types resolve here, not in the repo.
        .current_dir(&home)
        .env(SANDBOX_VAR, "1")
        .env("PATH", &empty_path)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", home.join("data"))
        .status();
    let _ = std::fs::remove_dir_all(&base);
    std::process::exit(status.ok().and_then(|s| s.code()).unwrap_or(1));
}

fn main() {
    if std::env::var_os(SANDBOX_VAR).is_none() {
        run_in_sandbox();
    }
    let o = parse_options();
    println!(
        "chaos monkey: seed {}, {} iterations x {} events{}",
        o.seed,
        o.iterations,
        o.events,
        if CHURN.load(Ordering::Relaxed) {
            ", outside file changes on"
        } else {
            ""
        }
    );

    let panic_message = Arc::new(Mutex::new(String::new()));
    {
        let slot = Arc::clone(&panic_message);
        std::panic::set_hook(Box::new(move |info| {
            // The location and message, then the frames inside Vix itself.
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            let frames: Vec<&str> = backtrace
                .lines()
                .filter(|l| l.contains("vix") && !l.contains("chaos_monkey"))
                .take(14)
                .collect();
            *slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                format!("{info}\n{}", frames.join("\n"));
        }));
    }

    for i in 0..o.iterations {
        let seed = o.seed.wrapping_add(i);
        let log = Arc::new(Mutex::new(VecDeque::new()));
        let (tx, rx) = channel();
        let worker_log = Arc::clone(&log);
        let (events, keep, slow) = (o.events, o.last, o.slow);
        // A generous stack: the renderer and menus recurse a little, and a debug
        // build uses more than a release one.
        let spawned = std::thread::Builder::new()
            .name(format!("chaos-{seed}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                run_iteration(seed, events, &worker_log, keep, slow);
                let _ = tx.send(());
            })
            .expect("spawn iteration thread");
        match rx.recv_timeout(o.timeout) {
            Ok(()) => {
                let _ = spawned.join();
            }
            Err(RecvTimeoutError::Timeout) => {
                report("HANG (watchdog timeout)", seed, o.events, "", &log);
                std::process::exit(2);
            }
            Err(RecvTimeoutError::Disconnected) => {
                let message = panic_message
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                report("PANIC", seed, o.events, &message, &log);
                std::process::exit(1);
            }
        }
    }
    println!("chaos monkey: {} iterations clean", o.iterations);
}

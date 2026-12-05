//! The production-candidate qualification tests (T871, `gui/spec/index.md`,
//! "Support qualification"): the user paths a release of `vix-egui` must
//! keep working, driven headlessly through the same startup (`startup`) and
//! the same egui-event conversion (`keys::key_events`) the window uses.
//!
//! Each test runs its body in a child process (this test binary, re-run on
//! the one test) whose home, configuration, data, state and cache folders
//! are a fresh temporary directory, so nothing reads or writes the
//! developer's own settings, session or crash reports, and no environment
//! variable is changed in this process.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Parser as _;
use eframe::egui::{Event, ImeEvent, Modifiers};
use vix::app::App;
use vix::cli::Cli;

use crate::{keys, startup};

/// Set in the child: run the test's body instead of spawning.
const CHILD: &str = "VIX_EGUI_QUALIFY_CHILD";

/// The child's temporary root (also its `HOME`).
const ROOT: &str = "VIX_EGUI_QUALIFY_ROOT";

/// A fresh temporary root for a child run named `tag`.
fn fresh_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("vix-egui-qualify-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::create_dir_all(root.join("ws"));
    root
}

/// Re-run this test binary on `test` alone, isolated under `root`, and
/// return whether it passed, with its output.
fn run_child(test_name: &str, root: &Path) -> (bool, String) {
    let Ok(exe) = std::env::current_exe() else {
        return (false, "no current_exe".into());
    };
    let spawned = Command::new(exe)
        .args([test_name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ROOT, root)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("APPDATA", root.join("appdata"))
        .env("LOCALAPPDATA", root.join("localappdata"))
        .output();
    match spawned {
        Ok(output) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            (output.status.success() && text.contains("1 passed"), text)
        }
        Err(e) => (false, e.to_string()),
    }
}

/// Start the App the way `main` does, on `args` after the program name.
fn start(args: &[&Path]) -> App {
    let mut command_line = vec![std::ffi::OsString::from("vix-egui")];
    command_line.extend(args.iter().map(|p| p.as_os_str().to_owned()));
    let cli = Cli::parse_from(command_line);
    let loaded = startup::load(&cli);
    let (app, _title) = startup::start(&cli, loaded, true).unwrap_or_else(|e| panic!("start: {e}"));
    app
}

/// Feed one egui event to the App as the window's `handle` does.
fn feed(app: &mut App, event: &Event, held: Modifiers) {
    for key in keys::key_events(event, held) {
        app.on_key(key);
    }
}

/// Type GPUI-syntax strokes (`ctrl-s`, `space`, `a`) as the window would
/// receive them.
fn strokes(app: &mut App, list: &str) {
    for stroke in list.split_whitespace() {
        let (events, held) = keys::scripted(stroke);
        for e in &events {
            feed(app, e, held);
        }
    }
}

/// The active buffer's text.
fn active_text(app: &App) -> String {
    app.editor
        .active_tab()
        .map_or_default(vix::editor::Tab::text)
}

/// Launch on a file, type (plain text, a space, an IME commit, Enter), save
/// with the save chord, close, start again on the same file: the edit is on
/// disk and in the reopened buffer.
#[test]
fn open_edit_save_and_reopen_through_the_window_input_path() {
    if std::env::var_os(CHILD).is_none() {
        let root = fresh_root("save");
        let (ok, out) = run_child(
            "qualification::open_edit_save_and_reopen_through_the_window_input_path",
            &root,
        );
        let _ = fs::remove_dir_all(&root);
        assert!(ok, "child failed:\n{out}");
        return;
    }
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let file = root.join("ws").join("notes.txt");
    fs::write(&file, "first line\n").unwrap();

    let mut app = start(&[&file]);
    assert_eq!(active_text(&app), "first line\n");
    // A fresh profile opens on the Welcome overlay.
    strokes(&mut app, "escape h i space");
    // Composed text arrives as one IME commit.
    feed(
        &mut app,
        &Event::Ime(ImeEvent::Commit("日本".into())),
        Modifiers::NONE,
    );
    strokes(&mut app, "enter ctrl-s");
    assert_eq!(fs::read_to_string(&file).unwrap(), "hi 日本\nfirst line\n");
    assert!(!app.editor.active_tab().unwrap().dirty);
    app.on_exit();
    drop(app);

    let app = start(&[&file]);
    assert_eq!(active_text(&app), "hi 日本\nfirst line\n");
}

/// After a crash, the next start says a report is waiting, once, and Help →
/// Report a Crash… shows it read-only, naming this front end.
#[test]
fn after_a_crash_the_next_start_offers_the_report() {
    if std::env::var_os(CHILD).is_none() {
        let root = fresh_root("recover");
        let (ok, out) = run_child(
            "qualification::after_a_crash_the_next_start_offers_the_report",
            &root,
        );
        let _ = fs::remove_dir_all(&root);
        assert!(ok, "child failed:\n{out}");
        return;
    }
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    startup::install_crash_reporting();
    let outcome = std::panic::catch_unwind(|| panic!("synthetic qualification crash"));
    assert!(outcome.is_err());
    let crashes = root.join("data").join("vix").join("crashes");
    let saved = vix::crash::reports(&crashes);
    assert_eq!(saved.len(), 1, "{crashes:?}");

    let ws = root.join("ws");
    let mut app = start(&[&ws]);
    assert_eq!(app.status, t!("status.crash_report_waiting").to_string());
    app.run_action("help.report_crash");
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only);
    let text = tab.text();
    assert!(text.starts_with("Vix crash report\n"), "{text}");
    assert!(text.contains("\nfrontend: vix-egui\n"), "{text}");
    assert!(
        text.contains("panic: synthetic qualification crash"),
        "{text}"
    );
    drop(app);

    // Told once: a second start is quiet.
    let app = start(&[&ws]);
    assert_ne!(app.status, t!("status.crash_report_waiting").to_string());
}

/// T969: a start offers to recover an interrupted save, as the terminal does.
#[test]
fn an_interrupted_save_is_offered_at_startup() {
    if std::env::var_os(CHILD).is_none() {
        let root = fresh_root("interrupted");
        let (ok, out) = run_child(
            "qualification::an_interrupted_save_is_offered_at_startup",
            &root,
        );
        let _ = fs::remove_dir_all(&root);
        assert!(ok, "child failed:\n{out}");
        return;
    }
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let file = root.join("ws").join("notes.txt");
    fs::write(&file, "damaged").unwrap();
    let file = fs::canonicalize(&file).unwrap();
    let recovery = root.join("state").join("vix").join("recovery");
    fs::create_dir_all(&recovery).unwrap();
    fs::write(
        recovery.join("7-0-notes.txt.vixrecover"),
        format!("VIXRECOVER\n{}\nold\n", file.display()),
    )
    .unwrap();

    let app = start(&[&root.join("ws")]);
    assert!(app.recovery_pending(), "{}", app.status);
}

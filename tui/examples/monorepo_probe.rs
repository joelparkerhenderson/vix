//! Measure what a large repository costs through the real code paths
//! (T800, `spec/git-monorepos`): open an App on an existing directory and
//! time the git refresh a save runs on the UI thread, the file index the
//! finder and workspace search build, and one workspace search that has to
//! read every file. Given a FILE inside a subproject, it also checks that
//! **Project → Subproject** finds that subproject straight after the file
//! opens, before the background file index has finished, and times a
//! save of FILE: how long the save takes to return (what typing waits for)
//! and how long until the background git refresh it asks for has landed
//! (T800a), and the subproject scopes against their whole-tree
//! counterparts (T800d): the Git changes panel and a no-hit search.
//! With `--blame FILE` it instead holds `j` down in FILE with inline blame
//! on (T800e) and times each key, then how long the note takes to appear
//! once the key is released.
//! With `--fetch FILE LINE REVISION COMMAND` it runs one command that may
//! fetch in a partial clone (T800f): `blame` (**Git → Blame Line** on the
//! 1-based LINE), `history` (**File History**) or `revision` (**Open File at
//! Revision…** REVISION), and times how long the action takes to return
//! (what the next key waits for) and how long until its answer is shown.
//! Each command fetches what it needs once, so run each on a fresh copy of
//! the partial clone.
//!
//! Run with:
//! `cargo run --profile bench --example monorepo_probe -p vix-tui -- DIR [samples] [FILE]`
//! or `… -- --blame FILE [presses]` or `… -- --fetch FILE LINE REVISION COMMAND`
//!
//! `DIR` is any checkout (the T800 numbers come from a generated
//! 100,000-file, 40-subproject repository; `spec/git-monorepos` says how to
//! make one). Nothing in `DIR` is changed: FILE is saved with the text it
//! already has. The figures are percentiles in
//! milliseconds; run it once first so the operating system's file cache is
//! warm, as it is for a project being worked on.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// p50, p90 and max of `v`, in milliseconds.
fn line(label: &str, mut v: Vec<Duration>) {
    v.sort_unstable();
    let at = |q: usize| v[(v.len() - 1) * q / 100];
    println!(
        "{label:<34} p50 {:>9.1}  p90 {:>9.1}  max {:>9.1} ms  (n={})",
        ms(at(50)),
        ms(at(90)),
        ms(*v.last().unwrap()),
        v.len()
    );
}

/// Wait for the background file index, ticking the App as the event loop does.
fn wait_index(app: &mut App) {
    while app.file_index_busy() {
        std::thread::sleep(Duration::from_millis(1));
        app.tick();
    }
}

/// T800d: **Git → Changes…** against **Git → In Subproject → Changes…**,
/// each opened from closed, and a no-hit **Search in Subproject…**, with
/// FILE open and the file index complete.
fn scoped(
    root: &std::path::Path,
    file: &std::path::Path,
    samples: usize,
) -> (Vec<Duration>, Vec<Duration>, Vec<Duration>) {
    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    let mut app = App::new(root.to_path_buf(), Settings::default());
    app.open_initial(file);
    wait_index(&mut app);
    let (mut changes, mut changes_sub, mut search_sub) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..samples {
        let start = Instant::now();
        app.run_action("git.changes");
        changes.push(start.elapsed());
        app.on_key(esc);
        let start = Instant::now();
        app.run_action("git.changes_subproject");
        changes_sub.push(start.elapsed());
        app.on_key(esc);
        // A query no file holds: every file of the subproject is read.
        app.run_action("search.subproject");
        for c in "qzxv".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.wait_for_workspace_search();
        if let Some(t) = app.workspace_search_timing() {
            search_sub.push(t.complete);
        }
        app.on_key(esc);
    }
    (changes, changes_sub, search_sub)
}

/// T800e: `j` held down in FILE (under the Vi keymap) with inline blame on,
/// at a key repeat of one key every `REPEAT`: how long each key takes to
/// return (`App::on_key` and the `App::tick` after it, what the next key
/// waits for).
fn held_j(file: &std::path::Path, presses: usize) -> Vec<Duration> {
    const REPEAT: Duration = Duration::from_millis(30);
    let root = file.parent().unwrap().to_path_buf();
    let mut settings = Settings::default();
    settings.keymap = "vi".to_string();
    settings.subsystems.inline_blame = true;
    settings.editor_behavior.local_history_keep = 0;
    settings.editor_behavior.persistent_undo = false;
    let mut app = App::new(root, settings);
    app.open_initial(file);
    app.refresh_git();
    app.tick();
    let j = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
    let mut took = Vec::with_capacity(presses);
    for _ in 0..presses {
        let start = Instant::now();
        app.on_key(j);
        app.tick();
        let spent = start.elapsed();
        took.push(spent);
        if let Some(rest) = REPEAT.checked_sub(spent) {
            std::thread::sleep(rest);
        }
    }
    let line = app.editor.active_tab().map(|t| t.editor.cursor_line());
    println!("held j: {presses} presses, cursor on 0-based line {line:?}");
    // Released: the event loop ticks every `poll_interval` until the blame of
    // the line it stopped on is shown.
    let start = Instant::now();
    while app.inline_blame_busy() {
        std::thread::sleep(app.poll_interval());
        app.tick();
    }
    println!(
        "  note shown {:.1} ms after the last key",
        ms(start.elapsed())
    );
    took
}

/// T800f: one command that may fetch in a partial clone, through the real
/// action: how long the action returns after, and how long until its answer
/// is installed, ticking as the event loop does.
fn fetching(file: &std::path::Path, line: usize, revision: &str, command: &str) {
    let root = file.parent().unwrap().to_path_buf();
    let mut settings = Settings::default();
    settings.editor_behavior.local_history_keep = 0;
    settings.editor_behavior.persistent_undo = false;
    let mut app = App::new(root, settings);
    app.open_initial(file);
    app.refresh_git();
    if let Some(t) = app.editor.active_tab_mut() {
        t.editor.set_cursor_line(line.saturating_sub(1));
    }
    let key = |c| KeyEvent::new(c, KeyModifiers::NONE);
    let start = Instant::now();
    match command {
        "blame" => app.run_action("git.blame"),
        "history" => app.run_action("git.file_history"),
        "revision" => {
            app.run_action("git.open_at_revision");
            for c in revision.chars() {
                app.on_key(key(KeyCode::Char(c)));
            }
            // Only the Enter that runs the command is timed.
            let enter = Instant::now();
            app.on_key(key(KeyCode::Enter));
            println!("  Enter returns after {:.1} ms", ms(enter.elapsed()));
        }
        other => panic!("unknown command {other}: blame, history or revision"),
    }
    let returned = start.elapsed();
    let status = app.status.clone();
    while app.git_fetch_busy() {
        std::thread::sleep(app.poll_interval());
        app.tick();
    }
    println!(
        "{command}: action returns {:.1} ms ({status:?}), answer shown {:.1} ms",
        ms(returned),
        ms(start.elapsed())
    );
}

/// Run the `--fetch` or `--blame` mode `first` names; `false` for neither.
fn other_mode(first: &str, args: &mut impl Iterator<Item = String>) -> bool {
    if first == "--fetch" {
        let usage = "usage: monorepo_probe --fetch FILE LINE REVISION COMMAND";
        let file = PathBuf::from(args.next().expect(usage));
        let line: usize = args.next().and_then(|a| a.parse().ok()).expect(usage);
        let revision = args.next().expect(usage);
        let command = args.next().expect(usage);
        fetching(&file, line, &revision, &command);
        return true;
    }
    if first == "--blame" {
        let file = PathBuf::from(
            args.next()
                .expect("usage: monorepo_probe --blame FILE [presses]"),
        );
        let presses: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(200);
        line("held j, key returns (UI thread)", held_j(&file, presses));
        return true;
    }
    false
}

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next().expect(
        "usage: monorepo_probe DIR [samples] [FILE] | --blame FILE [presses] \
             | --fetch FILE LINE REVISION COMMAND",
    );
    if other_mode(&first, &mut args) {
        return;
    }
    let root = PathBuf::from(first);
    let samples: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(10);
    let file = args.next().map(PathBuf::from);
    println!("monorepo probe: {}", root.display());

    let mut refresh = Vec::new();
    let mut index = Vec::new();
    let mut search = Vec::new();
    for _ in 0..samples {
        let mut app = App::new(root.clone(), Settings::default());
        // What every save, rename and finished command pays before the next key.
        let start = Instant::now();
        app.refresh_git();
        refresh.push(start.elapsed());
        // The file index behind Quick Open and Search in Workspace.
        let start = Instant::now();
        app.run_action("search.workspace");
        wait_index(&mut app);
        index.push(start.elapsed());
        // A query no file holds: every indexed file is read.
        for c in "qzxv".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.wait_for_workspace_search();
        if let Some(t) = app.workspace_search_timing() {
            search.push(t.complete);
        }
    }
    let mut save = Vec::new();
    let mut save_git = Vec::new();
    if let Some(file) = &file {
        // No Local History snapshot or undo file outside DIR: the probe
        // writes nothing but FILE, unchanged.
        let mut settings = Settings::default();
        settings.editor_behavior.local_history_keep = 0;
        settings.editor_behavior.persistent_undo = false;
        let mut app = App::new(root.clone(), settings);
        app.open_initial(file);
        app.refresh_git();
        for _ in 0..samples {
            // A save, as Ctrl+S runs it: what the next key waits for.
            let start = Instant::now();
            app.run_action("file.save");
            save.push(start.elapsed());
            // Until the git state it asked for is installed, ticking as the
            // event loop does.
            while app.git_refresh_busy() {
                std::thread::sleep(Duration::from_millis(1));
                app.tick();
            }
            save_git.push(start.elapsed());
        }
    }
    let (changes, changes_sub, search_sub) = match &file {
        Some(f) => scoped(&root, f, samples),
        None => Default::default(),
    };
    if let Some(file) = file {
        let mut app = App::new(root, Settings::default());
        app.open_initial(&file);
        // Find File opens the palette scoped to the subproject (and sets no
        // status); without one it says so in the status line.
        let found = |app: &App| match app.palette_file_scope() {
            Some(scope) => format!("{scope:?}"),
            None => format!("none ({:?})", app.status),
        };
        let start = Instant::now();
        app.run_action("project.subproject.find_file");
        let took = start.elapsed();
        let early = found(&app);
        app.palette = None;
        wait_index(&mut app);
        app.status.clear();
        app.run_action("project.subproject.find_file");
        println!("subproject of {}:", file.display());
        println!("  right after opening: {early} in {:.1} ms", ms(took));
        println!("  once the index is complete: {}", found(&app));
    }
    line("refresh_git (UI thread)", refresh);
    if !save.is_empty() {
        line("save returns (UI thread)", save);
        line("save, git state installed", save_git);
    }
    line("file index complete", index);
    if !search.is_empty() {
        line("workspace search, no hits", search);
    }
    if !changes.is_empty() {
        line("Git changes panel, repository", changes);
        line("Git changes panel, subproject", changes_sub);
    }
    if !search_sub.is_empty() {
        line("subproject search, no hits", search_sub);
    }
}

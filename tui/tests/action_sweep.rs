//! Every action, once (the coverage sweep): each id `App::run_action` can
//! dispatch runs on a fresh App over a small workspace, then a frame is drawn
//! at a wide and a narrow size, Esc is pressed twice and the frame drawn
//! again. In between, a prompt the action opened is answered (`sweep`, Enter;
//! [`answer_prompt`]), and [`poke`] hovers, clicks and scrolls across the
//! screen and presses the navigation keys, and then Enter accepts whatever
//! is highlighted, so the work behind prompts and lists and the mouse and
//! key handlers run too. Nothing is asserted beyond "no panic, no hang": the point is that
//! every overlay, panel and prompt an action opens is drawn and handled at
//! least once under test, so a panic in a rarely used one is caught here and
//! its code is measured by coverage (`bin/test-coverage`).
//!
//! A second sweep, [`keymap_sweep`], feeds every keymap its chords (`C-x`
//! and `C-c` with each letter, the Space leader, plain letters in normal
//! mode, a few Vim `:` commands), drawing as it goes.
//!
//! Like the chaos monkey (`tui/examples/chaos_monkey.rs`) both sweeps run in a
//! sandbox: the test re-executes its own binary with a `PATH` holding only a
//! link to `git` and a fake `docker` (shell built-ins and canned JSON, see
//! [`FAKE_DOCKER`]), so no action can start a shell, a browser or a language
//! server; the workspace is a throwaway repository with no remote; a throwaway
//! `HOME` and config directory, and no `SHELL`. The parent kills a child that
//! takes longer than [`TIMEOUT`] and names the action it was on.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use vix::app::{App, AppFlags, Focus};
use vix::settings::Settings;
use vix_action_catalog::dispatch_scan::every_dispatchable_action_id;
use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// The fake `docker` in the sandbox's `PATH` (see [`in_sandbox`]).
const FAKE_DOCKER: &str = r#"#!/bin/sh
case "$1 $2" in
  "ps "*) echo '{"ID":"abc123def456","Names":"web","Image":"nginx:latest","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:8080->80/tcp"}'
          echo '{"ID":"0011223344","Names":"db","Image":"postgres:16","State":"exited","Status":"Exited (0) 1 hour ago"}' ;;
  "images "*) echo '{"ID":"sha256:1111","Repository":"nginx","Tag":"latest","Size":"10MB","CreatedSince":"2 weeks ago"}' ;;
  "volume ls") echo '{"Name":"data","Driver":"local","Mountpoint":"/var/lib/docker/volumes/data"}' ;;
  "network ls") echo '{"ID":"n1","Name":"bridge","Driver":"bridge","Scope":"local"}' ;;
  "pod ps") echo '[]' ;;
  "version "*|"info "*) echo '{"Client":{"Version":"99.0"}}' ;;
  *) echo "fake docker: $*" ;;
esac
"#;

/// Marks the sandboxed child.
const SANDBOX_VAR: &str = "VIX_ACTION_SWEEP_SANDBOX";
/// The file the child writes the action it is on to, for a hang report.
const PROGRESS_VAR: &str = "VIX_ACTION_SWEEP_PROGRESS";
/// The whole sweep's time limit.
const TIMEOUT: Duration = Duration::from_secs(600);

/// Actions the sweep skips: each would block on something no test can
/// answer, or end the process.
const SKIP: &[&str] = &[
    // Suspends the process to the shell (SIGTSTP).
    "app.suspend",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn make_workspace(root: &Path) {
    let files = [
        (
            "main.rs",
            "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
        ),
        ("notes.txt", "hello world\nsecond line\n"),
        (
            "README.md",
            "# Title\n\nSome *text* and a [link](x).\n\n- one\n- two\n",
        ),
        (
            "todo.org",
            "#+TITLE: Todo\n* TODO Write tests :work:\nSCHEDULED: <2026-11-20 Thu>\n** DONE Sub\n:PROPERTIES:\n:ID: a\n:END:\n- [ ] one\n- [X] two\n| a | b |\n|---+---|\n| 1 | 2 |\n* Projects\n** Vix [/]\n* Archive\n",
        ),
        ("data.csv", "name,qty\napple,3\npear,5\n"),
        // A task for the task chooser (never run: the sweep presses no Enter,
        // and PATH is empty).
        (
            "tasks.toml",
            "[[task]]\nname = \"build\"\ncommand = \"make\"\n",
        ),
        ("data.json", "{\"a\": [1, 2], \"b\": {\"c\": true}}\n"),
        ("query.sql", "select 1;\n"),
        ("sub/nested.txt", "nested file\n"),
    ];
    for (name, body) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
}

/// The program `name` on this process's `PATH`, if any.
fn find_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// Make the workspace a repository the Git actions have something to show:
/// two commits, a second branch, a stash, and an uncommitted change. Skipped
/// (the Git actions then report "not a repository") when `git` is missing.
fn make_git_history(root: &Path) {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(root)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["add", "-A"]);
    git(&["commit", "-qm", "first"]);
    std::fs::write(root.join("notes.txt"), "hello world\nsecond line\nthird\n").unwrap();
    git(&["commit", "-qam", "second"]);
    git(&["branch", "feature"]);
    std::fs::write(root.join("notes.txt"), "stashed\n").unwrap();
    git(&["stash", "-q"]);
    std::fs::write(root.join("main.rs"), "fn main() {\n    let y = 2;\n}\n").unwrap();
}

fn new_app(root: &Path, session: &Path) -> App {
    // AI on, through the CLI provider only: its `sh -c` cannot start with
    // `git` alone on PATH, so every AI action builds its request and then
    // reports the failed command, and no HTTP provider is ever chosen.
    let mut settings = Settings::default();
    settings.ai = "on".into();
    settings.ai_provider = "cli".into();
    let mut app = App::new(root.to_path_buf(), settings).with_session_path(session.to_path_buf());
    app.layout.editor = Rect::new(0, 0, 100, 30);
    app.open_initial(&root.join("notes.txt"));
    app.open_initial(&root.join("main.rs"));
    app
}

fn draw(terminal: &mut Terminal<TestBackend>, app: &mut App) {
    terminal
        .draw(|frame| vix::ui::draw(app, frame))
        .expect("draw a frame");
}

fn resize(terminal: &mut Terminal<TestBackend>, w: u16, h: u16) {
    terminal.backend_mut().resize(w, h);
    terminal.resize(Rect::new(0, 0, w, h)).expect("resize");
}

/// If the action asked a question in the prompt line (a branch name, a
/// clone URL, a grep pattern, a capture title…), answer it the way a person
/// would, `sweep` and Enter, and draw the result: the work behind most
/// prompts runs only then. Safe in the sandbox: no shell can start, `git`
/// only touches the throwaway repository, and a bogus URL just fails.
fn answer_prompt(terminal: &mut Terminal<TestBackend>, app: &mut App) {
    if app.prompt.is_none() {
        return;
    }
    for c in "sweep".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.poll_command();
    draw(terminal, app);
}

/// Poke whatever an action opened, the way a person exploring it would:
/// hover, click and scroll across a grid of points (the menu bar row, the
/// body, the docks, the status bar), then the navigation keys, drawing after
/// each. Never Enter, so nothing is confirmed blindly.
fn poke(terminal: &mut Terminal<TestBackend>, app: &mut App) {
    let mouse = |kind, column, row| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    for &row in &[0u16, 1, 6, 20, 34, 39] {
        for &column in &[3u16, 40, 80, 117] {
            app.on_mouse(mouse(MouseEventKind::Moved, column, row));
            app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row));
            app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row));
            if app.flags.contains(AppFlags::SHOULD_QUIT) {
                return;
            }
        }
        app.on_mouse(mouse(MouseEventKind::ScrollDown, 60, row));
        app.on_mouse(mouse(MouseEventKind::ScrollUp, 60, row));
        draw(terminal, app);
    }
    for code in [
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::Tab,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::PageDown,
        KeyCode::End,
        KeyCode::Home,
    ] {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        app.poll_command();
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            return;
        }
    }
    draw(terminal, app);
}

/// A saved macro for **Play Saved Macro…**, written to the macros file only
/// when that file is inside the sandbox's throwaway `HOME` (never a real
/// config directory).
fn seed_saved_macro() {
    let (Some(path), Some(home)) = (Settings::macros_path(), std::env::var_os("HOME")) else {
        return;
    };
    let inside = path.starts_with(&home)
        || (vix_fileops::user_dirs::is_isolated() && path.starts_with(std::env::temp_dir()));
    if !inside || std::env::var_os(SANDBOX_VAR).is_none() {
        return;
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "[[macro]]\nname = \"greet\"\nkeys = [\"h\", \"i\"]\n",
    )
    .unwrap();
}

/// The sweep itself, run in the sandboxed child.
fn sweep(progress: &Path) {
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-action-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    make_workspace(&root);
    make_git_history(&root);
    let session = base.join("session.toml");
    let ids = every_dispatchable_action_id(&workspace_root()).unwrap();
    assert!(
        ids.len() > 100,
        "the dispatch scan found only {} ids",
        ids.len()
    );
    seed_saved_macro();
    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test backend");
    for id in ids.iter().filter(|id| !SKIP.contains(&id.as_str())) {
        std::fs::write(progress, id).unwrap();
        let mut app = new_app(&root, &session);
        // Org actions act on an Org buffer, with the cursor inside a subtree
        // (refile, archive, promote and the rest need one).
        if id.starts_with("org.") {
            app.open_initial(&root.join("todo.org"));
            // Table actions in the table, list and checkbox actions on an
            // item, everything else on a heading's body.
            let line = if id.starts_with("org.table") {
                11
            } else if id.contains("checkbox") || id.contains("list") || id.contains("item") {
                7
            } else {
                2
            };
            if let Some(tab) = app.editor.active_tab_mut() {
                tab.editor.set_cursor_line(line);
            }
        }
        resize(&mut terminal, 120, 40);
        draw(&mut terminal, &mut app);
        app.run_action(id);
        app.poll_command();
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            continue;
        }
        draw(&mut terminal, &mut app);
        answer_prompt(&mut terminal, &mut app);
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            continue;
        }
        poke(&mut terminal, &mut app);
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            continue;
        }
        // Accept whatever is highlighted (a branch, a log entry, a conflict,
        // a task) the way Enter would, and answer any prompt that follows.
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.poll_command();
        draw(&mut terminal, &mut app);
        answer_prompt(&mut terminal, &mut app);
        if app.flags.contains(AppFlags::SHOULD_QUIT) {
            continue;
        }
        resize(&mut terminal, 50, 16);
        draw(&mut terminal, &mut app);
        app.on_key(esc);
        app.on_key(esc);
        resize(&mut terminal, 120, 40);
        draw(&mut terminal, &mut app);
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Every keymap, fed its chords: each `C-x` and `C-c` chord with a plain
/// and a Ctrl second key, the Space leader followed by each letter, the
/// plain letters in a modal keymap's normal mode, and a few Vim `:`
/// commands, drawing as it goes. A new App replaces one that quits.
fn keymap_sweep(progress: &Path) {
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-keymap-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    make_workspace(&root);
    make_git_history(&root);
    let session = base.join("session.toml");
    let key = |code, mods| KeyEvent::new(code, mods);
    let plain = |c| key(KeyCode::Char(c), KeyModifiers::NONE);
    let ctrl = |c| key(KeyCode::Char(c), KeyModifiers::CONTROL);
    let esc = key(KeyCode::Esc, KeyModifiers::NONE);
    let letters: Vec<char> = ('a'..='z').collect();
    let mut sequences: Vec<(String, Vec<KeyEvent>)> = Vec::new();
    for prefix in ['x', 'c'] {
        for &c in &letters {
            sequences.push((format!("C-{prefix} {c}"), vec![ctrl(prefix), plain(c)]));
            sequences.push((format!("C-{prefix} C-{c}"), vec![ctrl(prefix), ctrl(c)]));
        }
    }
    for &c in &letters {
        sequences.push((format!("SPC {c}"), vec![esc, plain(' '), plain(c)]));
        sequences.push((format!("normal {c}"), vec![esc, plain(c), plain(c)]));
    }
    for cmd in ["w", "3", "Ex", "e notes.txt", "s/hello/bye/", "nosuch"] {
        let mut keys = vec![esc, plain(':')];
        keys.extend(cmd.chars().map(plain));
        keys.push(key(KeyCode::Enter, KeyModifiers::NONE));
        sequences.push((format!(":{cmd}"), keys));
    }
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test backend");
    for keymap in vix_keymap_model::KEYMAPS {
        let fresh = || {
            let mut app = new_app(&root, &session);
            app.settings.keymap = keymap.id.to_string();
            app
        };
        let mut app = fresh();
        for (name, keys) in &sequences {
            std::fs::write(progress, format!("{} {name}", keymap.id)).unwrap();
            for k in keys {
                app.on_key(*k);
                app.poll_command();
            }
            draw(&mut terminal, &mut app);
            app.on_key(esc);
            app.on_key(esc);
            if app.flags.contains(AppFlags::SHOULD_QUIT) {
                app = fresh();
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The panes an overlay is opened from in [`escape_sweep`] (T925).
const ESCAPE_FROM: [Focus; 3] = [Focus::Editor, Focus::Explorer, Focus::BottomDock];

/// Where one Esc deliberately does something other than close the overlay
/// and give focus back, each with the reason (T925, `spec/accessibility`
/// section 5): an overlay name (any action that opens it) or an action id
/// (that action only). [`escape_sweep`] accepts these and only these.
const ESCAPE_EXCEPTIONS: &[(&str, &str)] = &[
    (
        "Terminal",
        "keys go to the shell, and full-screen programs need Esc; Ctrl+] hides the terminal",
    ),
    (
        "CoworkTerminal",
        "keys go to the host's shared shell, as in the terminal; Ctrl+] closes the view",
    ),
    (
        "oc.build",
        "opens the containers panel with its build form; Esc closes the form, a second Esc the panel",
    ),
    (
        "oc.prune",
        "opens the containers panel with its prune question; Esc dismisses it, a second Esc closes the panel",
    ),
    (
        "oc.pull",
        "opens the containers panel with its pull form; Esc closes the form, a second Esc the panel",
    ),
    (
        "oc.run",
        "opens the containers panel with its run form; Esc closes the form, a second Esc the panel",
    ),
];

/// Overlays no action opens on the sweep's fresh App (they need a state
/// only a person's earlier steps make: a dirty buffer at quit, a paste
/// conflict, a server's reply). `tui/src/app/overlays/escape_tests.rs` opens
/// each by hand from the same three panes and checks the same rule; a unit
/// test there keeps this list equal to its table.
const OPENED_BY_HAND: &[&str] = &[
    "GitRebase",
    "GitMerge",
    "Notebook",
    "QueryReplace",
    "Confirm",
    "ReplaceConfirm",
    "Unsaved",
    "SpellSuggest",
    "ContextMenu",
    "ScriptChooser",
    "PluginChooser",
    "LocationChooser",
    "RefileChooser",
    "ColumnView",
    "LargeFile",
    "CoworkConfirm",
    "AiDiff",
    "UndoTree",
    "WhichKey",
    "WgrepConfirm",
    "DirEditConfirm",
    "FhirBundle",
    "Hl7Panel",
    "HttpEnvChooser",
    "StructuralReplace",
    "ClipboardChooser",
    "WorkspaceChooser",
    "MarkdownToc",
    "Vcard",
    "ConflictList",
    "Completion",
    "Hover",
    "Paste",
    "CodeActions",
    "ScriptTrust",
];

/// Give `focus` to its pane, as a person would before opening an overlay:
/// the explorer through its focus toggle, the bottom dock shown first.
fn focus_pane(app: &mut App, focus: Focus) {
    match focus {
        Focus::Explorer => app.run_action("view.toggle_explorer_focus"),
        Focus::BottomDock => {
            if app.focus != Focus::BottomDock {
                app.run_action("view.bottom_dock");
                if app.focus != Focus::BottomDock {
                    app.focus = Focus::BottomDock;
                }
            }
        }
        _ => app.focus = focus,
    }
}

/// One Esc closes every overlay and gives focus back (T925): every action
/// runs on a fresh App from the editor, the explorer and the bottom dock;
/// when it opened an overlay, one Esc must leave exactly the overlays that
/// were open before and the same pane focused. Overlays listed in
/// [`ESCAPE_EXCEPTIONS`] are allowed to do something else.
fn escape_sweep(progress: &Path) {
    let base =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-escape-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("ws");
    make_workspace(&root);
    make_git_history(&root);
    let session = base.join("session.toml");
    let ids = every_dispatchable_action_id(&workspace_root()).unwrap();
    seed_saved_macro();
    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    let mut reached: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    let mut failures = Vec::new();
    for id in ids.iter().filter(|id| !SKIP.contains(&id.as_str())) {
        for from in ESCAPE_FROM {
            std::fs::write(progress, format!("{id} from {from:?}")).unwrap();
            let mut app = new_app(&root, &session);
            focus_pane(&mut app, from);
            assert_eq!(app.focus, from, "{id}: could not focus {from:?}");
            let before = app.open_overlay_names();
            app.run_action(id);
            app.poll_command();
            if app.flags.contains(AppFlags::SHOULD_QUIT) {
                continue;
            }
            let after = app.open_overlay_names();
            let opened: Vec<String> = after
                .iter()
                .filter(|o| !before.contains(o))
                .cloned()
                .collect();
            let Some(top) = opened.last().cloned() else {
                continue;
            };
            // An action may move the focus as well as open an overlay (one
            // that shows a pane): Esc returns to where the action left it.
            let focus_after_action = app.focus;
            reached
                .entry(top.clone())
                .or_default()
                .insert(format!("{from:?}"));
            app.on_key(esc);
            app.poll_command();
            let left = app.open_overlay_names();
            let mut problems = Vec::new();
            if left != before {
                problems.push(format!("still open {left:?} (before {before:?})"));
            }
            if app.focus != focus_after_action {
                problems.push(format!("focus {:?}, was {focus_after_action:?}", app.focus));
            }
            let by_action = ESCAPE_EXCEPTIONS.iter().any(|(key, _)| key == id);
            let excepted = by_action || ESCAPE_EXCEPTIONS.iter().any(|(key, _)| *key == top);
            if by_action && !problems.is_empty() {
                // These step back one level first: a second Esc must close.
                app.on_key(esc);
                if app.open_overlay_names() != before {
                    failures.push(format!(
                        "{top} via {id} from {from:?}: two Esc left it open"
                    ));
                }
            }
            if !problems.is_empty() && !excepted {
                failures.push(format!(
                    "{top} via {id} from {from:?}: {}",
                    problems.join("; ")
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(failures.is_empty(), "one Esc did not close: {failures:#?}");
    // Between the actions, the hand-opened list and the exceptions, every
    // overlay of the full build is checked from every pane.
    // Off Unix the sandbox has no `git` and no fake container engine (both
    // need a symlink or a shell script), so their overlays are never reached.
    if cfg!(all(unix, feature = "full")) {
        let panes: std::collections::BTreeSet<String> =
            ESCAPE_FROM.iter().map(|f| format!("{f:?}")).collect();
        let unchecked: Vec<String> = App::overlay_names()
            .into_iter()
            .filter(|name| {
                reached.get(name) != Some(&panes)
                    && !OPENED_BY_HAND.contains(&name.as_str())
                    && !ESCAPE_EXCEPTIONS.iter().any(|(key, _)| key == name)
            })
            .collect();
        let seen: Vec<(&String, Option<&std::collections::BTreeSet<String>>)> =
            unchecked.iter().map(|n| (n, reached.get(n))).collect();
        assert!(
            unchecked.is_empty(),
            "overlays not checked from every pane: {seen:?}"
        );
        let both: Vec<&str> = OPENED_BY_HAND
            .iter()
            .copied()
            .filter(|name| reached.contains_key(*name))
            .collect();
        assert!(
            both.is_empty(),
            "an action opens these now; drop them from OPENED_BY_HAND: {both:?}"
        );
    }
}

#[test]
fn every_action_opens_and_draws_without_panicking() {
    in_sandbox("every_action_opens_and_draws_without_panicking", sweep);
}

#[test]
fn one_escape_closes_every_overlay_and_gives_focus_back() {
    in_sandbox(
        "one_escape_closes_every_overlay_and_gives_focus_back",
        escape_sweep,
    );
}

#[test]
fn every_keymap_takes_its_chords_without_panicking() {
    in_sandbox(
        "every_keymap_takes_its_chords_without_panicking",
        keymap_sweep,
    );
}

/// Run `body` in the sandbox described in the module docs: in the
/// re-executed child (which runs only the test named `test`), call it with
/// the progress file; in the parent, start that child and wait for it.
fn in_sandbox(test: &str, body: fn(&Path)) {
    if std::env::var_os(SANDBOX_VAR).is_some() {
        let progress = PathBuf::from(std::env::var_os(PROGRESS_VAR).unwrap());
        body(&progress);
        return;
    }
    let base = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-sweep-sandbox-{test}-{}", std::process::id()));
    let empty_path = base.join("empty-path");
    let home = base.join("home");
    let config = base.join("config");
    for dir in [&empty_path, &home, &config] {
        std::fs::create_dir_all(dir).unwrap();
    }
    // `git` is the one program the sandbox may run (a symlink, so nothing
    // else beside it is reachable), so the Git actions work on a real
    // repository; with no remote, nothing can leave the machine.
    #[cfg(unix)]
    if let Some(git) = find_on_path("git") {
        std::os::unix::fs::symlink(git, empty_path.join("git")).unwrap();
    }
    // A fake container engine, so the OC actions have containers, images,
    // volumes and networks to list: shell built-ins only, canned JSON for
    // each listing, an echo for anything else. It runs nothing.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let docker = empty_path.join("docker");
        std::fs::write(&docker, FAKE_DOCKER).unwrap();
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(
        home.join(".gitconfig"),
        "[user]\n\tname = Sweep\n\temail = sweep@example.invalid\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    let progress = base.join("progress");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_path(module_path!(), test),
            "--nocapture",
        ])
        .current_dir(&home)
        .env(SANDBOX_VAR, "1")
        .env(PROGRESS_VAR, &progress)
        .env("PATH", &empty_path)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", home.join("data"))
        .env_remove("SHELL")
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        // Some actions write terminal escapes (font zoom) to stdout.
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let last = std::fs::read_to_string(&progress).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&base);
    match status {
        Some(status) => {
            assert!(status.success(), "{test} failed at {last:?}");
            assert!(!last.is_empty(), "{test} never ran in the sandbox");
        }
        None => panic!("{test} hung at {last:?}"),
    }
}

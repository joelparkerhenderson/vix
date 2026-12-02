//! App acceptance tests (T813, [`spec/acceptance`](../../../spec/acceptance/index.md)).
//!
//! One named test per cross-feature promise: the places where the App joins
//! two features (a tab created by one feature for another, one action reached
//! by several routes, work carried across a restart). Each test drives the
//! real `App` through actions and keys only, and is linked from both owning
//! specs; `tui/tests/acceptance_links.rs` checks the table, the tests and the
//! links agree. Promises already pinned by a test elsewhere name that test in
//! the table instead of repeating it here.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;
use crate::test_scratch::Scratch;

fn active_path_ends_with(app: &App, tail: &str) -> bool {
    app.editor
        .active_tab()
        .and_then(|t| t.path.as_ref())
        .is_some_and(|p| p.ends_with(tail))
}

/// How many tabs hold `tail`.
fn tabs_for(app: &App, tail: &str) -> usize {
    app.editor
        .tabs
        .iter()
        .filter(|t| t.path.as_ref().is_some_and(|p| p.ends_with(tail)))
        .count()
}

/// Open `file` and replace its text in the buffer only, leaving it dirty.
fn open_unsaved(app: &mut App, file: &Path, text: &str) {
    app.open_initial(file);
    let tab = app.editor.active_tab_mut().unwrap();
    tab.editor.set_content(text);
    tab.dirty = true;
}

/// AT-1: Find reached from the menu bar, the command palette and its key
/// binding is one action, `edit.find`, with one effect.
#[test]
fn acceptance_find_from_menu_palette_and_key_is_one_action() {
    let ws = Scratch::new("t813-dispatch");
    let mut app = app_at(ws.path());
    buffer_with(&mut app, "a needle here\n", 0);

    // Menu bar: Edit › Find › Find.
    app.on_key(keycode(KeyCode::F(10)));
    let menus = vix::menu::menus();
    let edit_idx = menus.iter().position(|m| m.name == "menu.edit").unwrap();
    for _ in 0..edit_idx {
        app.on_key(keycode(KeyCode::Right));
    }
    let items = menus[edit_idx].items;
    let parent = items
        .iter()
        .position(|it| it.label == "menu.item.edit.find_menu")
        .unwrap();
    for _ in 0..=items.len() {
        if app.menu.item == Some(parent) {
            break;
        }
        app.on_key(keycode(KeyCode::Down));
    }
    app.on_key(keycode(KeyCode::Right));
    assert_eq!(app.menu.selected_action(), Some("edit.find"));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.menu.open.is_none(), "the menu closed");
    assert!(app.search.is_some(), "menu: Find opened the search box");
    app.on_key(esc());
    assert!(app.search.is_none());

    // Command palette: the entry for the same action id.
    app.on_key(ctrl('p'));
    for c in ">find".chars() {
        app.on_key(key(c));
    }
    let want = app
        .palette
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .position(|e| matches!(&e.action, vix::palette::Action::RunCommand(a) if a == "edit.find"))
        .expect("the palette lists edit.find");
    for _ in 0..want {
        app.on_key(keycode(KeyCode::Down));
    }
    assert_eq!(app.palette.as_ref().unwrap().selected, want);
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.palette.is_none(), "the palette closed");
    assert!(app.search.is_some(), "palette: Find opened the search box");
    app.on_key(esc());
    assert!(app.search.is_none());

    // The key binding.
    app.on_key(ctrl('f'));
    assert!(app.search.is_some(), "key: Find opened the search box");
    assert_eq!(
        app.editor.active_tab().unwrap().text(),
        "a needle here\n",
        "no route touched the buffer"
    );
}

/// AT-2: a workspace search hit in a file that is already open with unsaved
/// edits lands in that tab, not in a second copy read from disk.
#[test]
fn acceptance_search_hit_lands_in_the_open_unsaved_tab() {
    let ws = Scratch::new("t813-search-tab");
    let dir = ws.path();
    fs::write(dir.join("a.txt"), "one\ntwo NEEDLE\n").unwrap();
    fs::write(dir.join("b.txt"), "x\n").unwrap();
    let mut app = app_at(dir);
    open_unsaved(&mut app, &dir.join("a.txt"), "ONE\ntwo NEEDLE\n");
    app.open_initial(&dir.join("b.txt"));
    assert!(active_path_ends_with(&app, "b.txt"));
    let tabs = app.editor.tabs.len();

    app.run_action("search.workspace_dock");
    for c in "NEEDLE".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    let out = app.bottom_dock.lines.join("\n");
    assert!(out.contains("a.txt:2:5:"), "{out:?}");
    draw_frame(&mut app, 80, 24);
    let r = app.layout.bottom_dock;
    app.on_mouse(click(r.x + 1, r.y + 2));

    assert!(
        active_path_ends_with(&app, "a.txt"),
        "the hit's file is active"
    );
    assert_eq!(app.editor.tabs.len(), tabs, "no new tab");
    assert_eq!(tabs_for(&app, "a.txt"), 1);
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "ONE\ntwo NEEDLE\n", "the unsaved edit is kept");
    assert!(tab.dirty);
    assert_eq!(tab.cursor_1based(), (2, 5), "at the match");
}

/// AT-3: a problem from a task run opens its file at the reported line, in
/// the tab that already holds that file with unsaved edits.
#[cfg(all(unix, feature = "tasks"))]
#[test]
fn acceptance_task_problem_opens_the_open_unsaved_tab_at_its_line() {
    let ws = Scratch::new("t813-task-tab");
    let dir = ws.path();
    fs::write(dir.join("a.c"), "int a;\nint b;\n").unwrap();
    fs::write(dir.join("b.c"), "int c;\n").unwrap();
    fs::write(
        dir.join("tasks.toml"),
        "[[task]]\nname = \"build\"\n\
         command = \"printf 'a.c:2:5: error: first\\\\n'\"\n\
         matcher = \"gcc\"\n",
    )
    .unwrap();
    let mut app = app_at(dir);
    open_unsaved(&mut app, &dir.join("a.c"), "int A;\nint b;\n");
    app.open_initial(&dir.join("b.c"));
    let tabs = app.editor.tabs.len();

    app.run_action("tools.tasks");
    app.on_key(keycode(KeyCode::Enter));
    wait_until(
        &mut app,
        App::poll_command,
        |a| !a.command_running(),
        Duration::from_secs(10),
    );
    assert_eq!(app.task_problems.len(), 1, "{:?}", app.task_problems);

    app.run_action("go.next_error");
    assert!(active_path_ends_with(&app, "a.c"));
    assert_eq!(app.editor.tabs.len(), tabs, "no new tab");
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "int A;\nint b;\n", "the unsaved edit is kept");
    assert!(tab.dirty);
    assert_eq!(
        tab.cursor_1based(),
        (2, 5),
        "at the reported line and column"
    );
}

/// AT-4: after a crash, the restored session reopens every tab and offers
/// the unsaved work of the one that was dirty; nothing reaches the disk
/// until it is saved.
#[test]
fn acceptance_restart_restores_tabs_and_offers_unsaved_work() {
    let ws = Scratch::new("t813-restart");
    let dir = ws.path();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "alpha\n").unwrap();
    fs::write(&b, "one\n").unwrap();
    let backups = dir.join("backup");

    let mut crashed = app_at(dir).with_backup_dir(backups.clone());
    crashed.open_initial(&a);
    open_unsaved(&mut crashed, &b, "two\n");
    crashed.poll_hot_exit();
    let session = crashed.workspace_session();
    drop(crashed); // no save, no quit prompt

    let mut app = app_at(dir).with_backup_dir(backups);
    assert_eq!(app.apply_session(&session), 2, "both files reopened");
    assert_eq!(app.editor.tabs.len(), 2);
    assert!(active_path_ends_with(&app, "b.txt"), "focus restored");
    assert!(
        app.confirm
            .as_ref()
            .is_some_and(|c| c.kind == vix::app::ConfirmKind::RecoverBackup),
        "the dirty file's backup is offered"
    );
    assert_eq!(app.editor.active_tab().unwrap().text(), "one\n");
    app.on_key(key('r'));
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "two\n");
    assert!(tab.dirty, "recovered, not saved");
    assert_eq!(fs::read_to_string(&b).unwrap(), "one\n");
    assert_eq!(fs::read_to_string(&a).unwrap(), "alpha\n");
    assert!(!app.recovery_pending());
}

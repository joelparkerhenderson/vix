//! Bookmark mnemonics (T936): set, replace, move, toggle off, jump, the
//! list, the keys of the `IntelliJ` keymaps, and the session round trip.

use std::path::{Path, PathBuf};

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::chooser::ChooserSlot;
use crate::app::cov4::{app_at, app_with, code, ctrl, key, temp};
use crate::app::{App, PromptKind};
use crate::settings::Settings;

/// A three-line file `name` under `dir`.
fn lines(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, "one\ntwo\nthree\n").unwrap();
    p
}

/// Open `path` with the cursor on 1-based `line`.
fn at(app: &mut App, path: &Path, line: usize) {
    app.open_path(path, false);
    let area = app.layout.editor;
    app.editor.goto(line, None, area);
}

/// The bookmarks as `(file name, line, mnemonic)`, in the order made.
fn marks(app: &App) -> Vec<(String, usize, Option<char>)> {
    app.bookmarks
        .iter()
        .map(|b| {
            (
                b.location
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                b.location.line,
                b.mnemonic,
            )
        })
        .collect()
}

/// Run Toggle Bookmark with Mnemonic and press `c`.
fn toggle_with(app: &mut App, c: char) {
    app.run_action("bookmark.toggle_mnemonic");
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::BookmarkMnemonic),
        "the mnemonic prompt opens"
    );
    app.on_key(key(c));
    assert!(app.prompt.is_none(), "one key answers the prompt");
}

/// A key with modifiers.
fn with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

#[test]
fn a_mnemonic_is_set_replaced_moved_and_toggled_off() {
    let dir = temp("bm-set");
    let a = lines(&dir, "a.txt");
    let mut app = app_at(&dir);

    // A buffer without a file has no line to bookmark.
    app.editor.new_tab_with_content("scratch");
    app.run_action("bookmark.toggle_mnemonic");
    assert!(app.prompt.is_none());

    at(&mut app, &a, 1);
    toggle_with(&mut app, '1');
    assert_eq!(marks(&app), [("a.txt".into(), 1, Some('1'))]);
    assert_eq!(
        app.status,
        t!("status.bookmark_mnemonic_set", mnemonic = '1').to_string()
    );

    // Another key on the same line replaces the mnemonic; a letter is upper case.
    toggle_with(&mut app, 'a');
    assert_eq!(marks(&app), [("a.txt".into(), 1, Some('A'))]);

    // The prompt shows the mnemonics in use and this line's own.
    app.run_action("bookmark.toggle_mnemonic");
    let preview = app.prompt.as_ref().and_then(|p| p.preview.clone()).unwrap();
    assert!(preview.contains("A a.txt:1"), "{preview}");
    assert!(
        preview.contains(&t!("ui.bookmark_mnemonic_here", mnemonic = 'A').to_string()),
        "{preview}"
    );
    app.on_key(code(KeyCode::Esc));
    assert!(app.prompt.is_none(), "Esc closes it");
    assert_eq!(marks(&app), [("a.txt".into(), 1, Some('A'))]);

    // Giving A to another line moves it there; line 1 stays a plain bookmark.
    at(&mut app, &a, 3);
    toggle_with(&mut app, 'A');
    assert_eq!(
        marks(&app),
        [("a.txt".into(), 1, None), ("a.txt".into(), 3, Some('A'))]
    );
    assert_eq!(
        app.status,
        t!(
            "status.bookmark_mnemonic_moved",
            mnemonic = 'A',
            from = "a.txt:1"
        )
        .to_string()
    );

    // The same mnemonic on its own line removes the bookmark.
    toggle_with(&mut app, 'a');
    assert_eq!(marks(&app), [("a.txt".into(), 1, None)]);
    assert_eq!(
        app.status,
        t!("status.bookmark_mnemonic_removed", mnemonic = 'A').to_string()
    );

    // A key that is no mnemonic changes nothing and says so.
    toggle_with(&mut app, '-');
    assert_eq!(marks(&app), [("a.txt".into(), 1, None)]);
    assert_eq!(
        app.status,
        t!("status.bookmark_not_mnemonic", key = '-').to_string()
    );

    // Plain Toggle Bookmark on a line with a mnemonic removes it too.
    toggle_with(&mut app, '2');
    at(&mut app, &a, 1);
    app.run_action("bookmark.toggle");
    assert_eq!(marks(&app), [("a.txt".into(), 3, Some('2'))]);
}

#[test]
fn go_to_bookmark_jumps_by_mnemonic_and_says_when_there_is_none() {
    let dir = temp("bm-goto");
    let a = lines(&dir, "a.txt");
    let b = lines(&dir, "b.txt");
    let mut app = app_at(&dir);
    at(&mut app, &a, 1);
    app.run_action("bookmark.goto_mnemonic");
    assert!(app.prompt.is_none());
    assert_eq!(app.status, t!("status.no_bookmark_mnemonics").to_string());

    at(&mut app, &b, 3);
    toggle_with(&mut app, '3');
    at(&mut app, &a, 2);
    app.run_action("bookmark.goto_mnemonic");
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::BookmarkGoto)
    );
    app.on_key(key('3'));
    assert!(app.active_path().unwrap().ends_with("b.txt"));
    assert_eq!(app.editor.cursor_line(), 2);

    // The jump went into the position history: Back returns to a.txt.
    app.run_action("nav.back");
    assert!(app.active_path().unwrap().ends_with("a.txt"));

    app.run_action("bookmark.goto_mnemonic");
    app.on_key(key('q'));
    assert_eq!(
        app.status,
        t!("status.bookmark_mnemonic_missing", mnemonic = 'Q').to_string()
    );

    // The per-mnemonic actions the IntelliJ keys run.
    app.run_action("bookmark.goto:3");
    assert!(app.active_path().unwrap().ends_with("b.txt"));
    at(&mut app, &a, 2);
    app.run_action("bookmark.toggle:5");
    assert!(marks(&app).contains(&("a.txt".into(), 2, Some('5'))));
    app.run_action("bookmark.goto:9");
    assert_eq!(
        app.status,
        t!("status.bookmark_mnemonic_missing", mnemonic = '9').to_string()
    );
    // A malformed one does nothing.
    let before = marks(&app);
    app.run_action("bookmark.toggle:");
    app.run_action("bookmark.toggle:-");
    assert_eq!(marks(&app), before);
}

#[test]
fn the_bookmark_list_jumps_on_a_mnemonic() {
    let dir = temp("bm-list");
    let a = lines(&dir, "a.txt");
    let b = lines(&dir, "b.txt");
    let mut app = app_at(&dir);
    at(&mut app, &a, 2);
    app.run_action("bookmark.toggle");
    at(&mut app, &b, 3);
    toggle_with(&mut app, 'B');
    at(&mut app, &a, 1);
    app.run_action("bookmark.list");
    assert_eq!(app.chooser.location().map(|c| c.entries.len()), Some(2));
    // A key no row carries does nothing.
    app.on_key(key('z'));
    assert!(app.chooser.location().is_some());
    app.on_key(key('b'));
    assert!(app.chooser.location().is_none(), "the mnemonic jumps");
    assert!(app.active_path().unwrap().ends_with("b.txt"));
    assert_eq!(app.editor.cursor_line(), 2);
}

#[test]
fn bookmarks_and_mnemonics_survive_a_session_save_and_restart() {
    let dir = temp("bm-session");
    let a = lines(&dir, "a.txt");
    let b = lines(&dir, "b.txt");
    let mut app = app_at(&dir);
    app.restore_bookmarks();
    at(&mut app, &a, 2);
    toggle_with(&mut app, '7');
    at(&mut app, &b, 1);
    app.run_action("bookmark.toggle");
    app.save_session().unwrap();
    let saved = marks(&app);

    let mut fresh = app_at(&dir);
    assert!(fresh.bookmarks.is_empty());
    fresh.restore_bookmarks();
    assert_eq!(marks(&fresh), saved);
    fresh.run_action("bookmark.goto:7");
    assert!(fresh.active_path().unwrap().ends_with("a.txt"));

    // A run that never read them back and made none leaves them saved.
    let idle = app_at(&dir);
    idle.save_session().unwrap();
    let mut again = app_at(&dir);
    again.restore_bookmarks();
    assert_eq!(marks(&again), saved);

    // Removing every bookmark after reading them back saves none.
    again.bookmarks.clear();
    again.save_session().unwrap();
    let mut empty = app_at(&dir);
    empty.restore_bookmarks();
    assert!(empty.bookmarks.is_empty());

    // Switching workspaces brings the other workspace's bookmarks.
    let other = temp("bm-session-other");
    let c = lines(&other, "c.txt");
    let mut there = app_at(&other).with_session_path(dir.join("session.toml"));
    at(&mut there, &c, 3);
    toggle_with(&mut there, 'C');
    there.save_session().unwrap();
    let mut here = app_at(&dir);
    here.restore_bookmarks();
    at(&mut here, &a, 1);
    toggle_with(&mut here, 'H');
    here.switch_workspace(&other, &[]);
    assert_eq!(marks(&here), [("c.txt".into(), 3, Some('C'))]);
    here.switch_workspace(&dir, &[]);
    assert_eq!(marks(&here), [("a.txt".into(), 1, Some('H'))]);
}

#[test]
fn the_intellij_keymaps_bind_the_bookmark_keys() {
    let dir = temp("bm-keys");
    let a = lines(&dir, "a.txt");
    let mut s = Settings::default();
    s.keymap = "intellij-windows".into();
    let mut app = app_with(&dir, s);
    at(&mut app, &a, 1);
    app.on_key(code(KeyCode::F(11)));
    assert_eq!(marks(&app), [("a.txt".into(), 1, None)], "F11 toggles");
    app.on_key(with(KeyCode::F(11), KeyModifiers::CONTROL));
    assert!(
        app.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::BookmarkMnemonic),
        "Ctrl+F11 asks for a mnemonic"
    );
    app.on_key(key('4'));
    assert_eq!(marks(&app), [("a.txt".into(), 1, Some('4'))]);
    at(&mut app, &a, 3);
    app.on_key(with(
        KeyCode::Char('2'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert!(
        marks(&app).contains(&("a.txt".into(), 3, Some('2'))),
        "Ctrl+Shift+2"
    );
    app.on_key(ctrl('4'));
    assert_eq!(app.editor.cursor_line(), 0, "Ctrl+4 goes to bookmark 4");
    app.on_key(with(KeyCode::F(11), KeyModifiers::SHIFT));
    assert!(app.chooser.location().is_some(), "Shift+F11 lists them");

    let mut s = Settings::default();
    s.keymap = "intellij-macos".into();
    let mut mac = app_with(&dir, s);
    at(&mut mac, &a, 2);
    mac.on_key(with(KeyCode::F(3), KeyModifiers::ALT));
    assert!(
        mac.prompt
            .as_ref()
            .is_some_and(|p| p.kind == PromptKind::BookmarkMnemonic),
        "Option+F3 asks for a mnemonic"
    );
    mac.on_key(key('9'));
    at(&mut mac, &a, 1);
    mac.on_key(ctrl('9'));
    assert_eq!(mac.editor.cursor_line(), 1, "Ctrl+9 goes to bookmark 9");
    mac.on_key(with(KeyCode::F(3), KeyModifiers::CONTROL));
    assert!(mac.chooser.location().is_some(), "Cmd+F3 lists them");
    // Ctrl+7 stays Comment: some terminals send it for Ctrl+/.
    assert_eq!(
        vix_keybindings::lookup("intellij-macos", "", "C-7"),
        Some("edit.toggle_comment")
    );
}

/// T965: a bookmark whose file is gone leaves the cursor of the current file
/// where it is, from both bookmark commands.
#[test]
fn a_bookmark_of_a_deleted_file_moves_no_cursor() {
    let dir = temp("bm-gone");
    let a = lines(&dir, "a.txt");
    let gone = lines(&dir, "gone.txt");
    let mut app = app_at(&dir);
    at(&mut app, &gone, 3);
    toggle_with(&mut app, 'g');
    app.run_action("file.close");
    assert!(app.active_path().is_none(), "the file is closed");
    at(&mut app, &a, 1);
    std::fs::remove_file(&gone).unwrap();
    let before = app.active_path();
    let cursor = |app: &mut App| app.editor.active_tab_mut().unwrap().editor.get_cursor();
    for action in ["bookmark.goto:g", "bookmark.next"] {
        app.run_action(action);
        assert_eq!(app.active_path(), before, "{action}");
        assert_eq!(cursor(&mut app), 0, "{action}");
    }
}

//! T966: what trim-whitespace and final-newline change on save reaches the
//! buffer too, as one undo step.

use std::fs;

use crate::app::App;
use crate::app::cov4::{app_at, app_with, temp};
use crate::settings::{AutoSave, Settings};

/// The active tab's text, cursor and unsaved flag.
fn state(app: &mut App) -> (String, usize, bool) {
    let tab = app.editor.active_tab_mut().expect("tab");
    (tab.text(), tab.editor.get_cursor(), tab.dirty)
}

/// Replace the buffer with `text`, unsaved, the cursor at `cursor`.
fn type_in(app: &mut App, text: &str, cursor: usize) {
    let tab = app.editor.active_tab_mut().expect("tab");
    tab.editor.set_content(text);
    tab.editor.set_cursor(cursor);
    tab.dirty = true;
}

#[test]
fn a_save_leaves_the_buffer_equal_to_the_file_in_one_undo_step() {
    let dir = temp("t966-save");
    let a = dir.join("a.txt");
    fs::write(&a, "").unwrap();
    let mut settings = Settings::default();
    settings.editor_behavior.persistent_undo = true;
    let mut app = app_with(&dir, settings.clone());
    app.open_path(&a, false);
    // The cursor is after "cd", before the blank that will go.
    type_in(&mut app, "ab  \ncd \nef\t", 7);
    app.run_action("file.save");
    assert_eq!(fs::read_to_string(&a).unwrap(), "ab\ncd\nef\n");
    assert_eq!(state(&mut app), ("ab\ncd\nef\n".to_string(), 5, false));
    app.run_action("edit.undo");
    assert_eq!(state(&mut app).0, "ab  \ncd \nef\t");
    app.run_action("edit.redo");
    assert_eq!(state(&mut app).0, "ab\ncd\nef\n");

    // The undo history was stored beside the saved text.
    app.run_action("file.close");
    let mut again = app_with(&dir, settings);
    again.open_path(&a, false);
    again.run_action("edit.undo");
    assert_eq!(state(&mut again).0, "ab  \ncd \nef\t");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_failed_save_changes_neither_the_buffer_nor_its_unsaved_flag() {
    let dir = temp("t966-fail");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let a = sub.join("a.txt");
    fs::write(&a, "x\n").unwrap();
    let mut app = app_at(&dir);
    app.open_path(&a, false);
    type_in(&mut app, "x  ", 1);
    fs::remove_dir_all(&sub).unwrap();
    // A regular file where the directory was: the write cannot happen.
    fs::write(&sub, "").unwrap();
    app.run_action("file.save");
    assert_eq!(state(&mut app), ("x  ".to_string(), 1, true));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_automatic_save_keeps_the_blanks_on_the_line_being_typed() {
    let dir = temp("t966-auto");
    let a = dir.join("a.txt");
    fs::write(&a, "").unwrap();
    let mut settings = Settings::default();
    settings.editor_behavior.auto_save = AutoSave::Interval;
    let mut app = app_with(&dir, settings);
    app.open_path(&a, false);
    type_in(&mut app, "ab  \nfoo ", 9);
    app.poll_auto_save();
    assert_eq!(fs::read_to_string(&a).unwrap(), "ab\nfoo \n");
    assert_eq!(state(&mut app), ("ab\nfoo \n".to_string(), 7, false));
    // An explicit save trims that line too.
    app.run_action("file.save");
    assert_eq!(fs::read_to_string(&a).unwrap(), "ab\nfoo\n");
    assert_eq!(state(&mut app), ("ab\nfoo\n".to_string(), 6, false));
    fs::remove_dir_all(&dir).ok();
}

//! The terminal cursor follows the logical focus (`spec/accessibility`):
//! terminal screen readers and magnifiers track the hardware cursor, so
//! every focused surface puts it on its caret or selected row.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;
use ratatui::layout::Position;
use vix::settings::TerminalCursor;

/// Draw one frame on a 100x30 test terminal and return where the terminal
/// cursor ended up, with the frame's buffer.
fn cursor_after_draw(app: &mut App) -> (Position, ratatui::buffer::Buffer) {
    use ratatui::{Terminal, backend::TestBackend};
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let pos = term.get_cursor_position().unwrap();
    (pos, term.backend().buffer().clone())
}

/// The text of row `y` of `buf`.
fn row(buf: &ratatui::buffer::Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

/// An app on a fresh directory with `text` in its buffer, the caret at
/// char `cursor`.
fn app_with_text(tag: &str, text: &str, cursor: usize) -> App {
    let dir = unique_dir(tag);
    let mut app = app_at(&dir);
    buffer_with(&mut app, text, cursor);
    app
}

#[test]
fn the_terminal_cursor_sits_on_the_editor_caret() {
    let mut app = app_with_text("a11y-editor-caret", "alpha\nbravo\n", 8);
    app.focus = Focus::Editor;
    let (pos, buf) = cursor_after_draw(&mut app);
    let caret = app.editor.active_tab().unwrap().editor.drawn_caret();
    assert_eq!(
        Some((pos.x, pos.y)),
        caret,
        "the cursor is on the drawn caret"
    );
    assert_eq!(buf[(pos.x, pos.y)].symbol(), "a", "on \"br|avo\"");
}

#[test]
fn a_find_field_puts_the_cursor_just_after_the_typed_text() {
    let mut app = app_with_text("a11y-find", "one two\n", 0);
    app.run_action("edit.find");
    type_str(&mut app, "two");
    let (pos, buf) = cursor_after_draw(&mut app);
    let line = row(&buf, pos.y);
    let before: String = (0..pos.x).map(|x| buf[(x, pos.y)].symbol()).collect();
    assert!(line.contains("two"), "on the find row: {line:?}");
    assert!(
        before.trim_end().ends_with("two"),
        "right after the query: {before:?}"
    );
    assert_eq!(buf[(pos.x, pos.y)].symbol(), " ");
}

#[test]
fn the_command_palette_puts_the_cursor_on_its_caret() {
    let mut app = app_with_text("a11y-palette", "x\n", 0);
    app.run_action("tools.palette");
    type_str(&mut app, "sav");
    let (pos, buf) = cursor_after_draw(&mut app);
    assert_eq!(buf[(pos.x, pos.y)].symbol(), "\u{2588}", "the drawn caret");
    let before: String = (0..pos.x).map(|x| buf[(x, pos.y)].symbol()).collect();
    assert!(before.ends_with("sav"), "{before:?}");
}

#[test]
fn an_open_menu_puts_the_cursor_on_its_selected_item() {
    let mut app = app_with_text("a11y-menu", "x\n", 0);
    app.on_key(func(10));
    app.on_key(keycode(KeyCode::Down));
    let (pos, buf) = cursor_after_draw(&mut app);
    assert!(
        buf[(pos.x, pos.y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED),
        "on the highlighted item: {:?}",
        row(&buf, pos.y)
    );
    let first_pos = pos;
    app.on_key(keycode(KeyCode::Down));
    let (pos, _) = cursor_after_draw(&mut app);
    assert!(pos.y > first_pos.y, "it follows the highlight down");
}

#[test]
fn a_focused_explorer_puts_the_cursor_on_its_selected_row() {
    let dir = unique_dir("a11y-explorer");
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    let mut app = app_at(&dir);
    app.focus = Focus::Explorer;
    let (pos, buf) = cursor_after_draw(&mut app);
    let ex = app.layout.explorer;
    assert!(ex.contains(pos), "inside the explorer {ex:?}: {pos:?}");
    assert!(
        buf[(pos.x, pos.y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_dialog_with_no_caret_or_selection_gets_the_cursor_at_its_top_left() {
    let mut app = app_with_text("a11y-dialog", "x\n", 0);
    app.run_action("help.welcome");
    let (pos, buf) = cursor_after_draw(&mut app);
    // The corner up-left of the cursor is the dialog's border.
    let corner = buf[(pos.x - 1, pos.y - 1)].symbol();
    assert!(
        ["\u{256d}", "\u{250c}"].contains(&corner),
        "inside the border, got corner {corner:?} at {pos:?}"
    );
}

#[test]
fn the_hidden_mode_leaves_the_cursor_where_the_terminal_had_it() {
    let mut settings = Settings::default();
    settings.accessibility.terminal_cursor = TerminalCursor::Hidden;
    let dir = unique_dir("a11y-hidden");
    let mut app = app_at_with(&dir, settings);
    buffer_with(&mut app, "alpha\nbravo\n", 8);
    let (pos, _) = cursor_after_draw(&mut app);
    assert_eq!(pos, Position::new(0, 0), "never moved");
}

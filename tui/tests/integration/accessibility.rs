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

/// The View menu's index and the Accessibility submenu's index within it.
fn view_accessibility() -> (usize, usize, &'static [vix::menu::Item]) {
    let (mi, view) = vix::menu::menus()
        .iter()
        .enumerate()
        .find(|(_, m)| m.name == "menu.view")
        .unwrap();
    let ii = view
        .items
        .iter()
        .position(|it| it.label == "menu.item.view.accessibility")
        .expect("View → Accessibility");
    (mi, ii, view.items[ii].submenu.unwrap())
}

#[test]
fn view_accessibility_draws_check_and_radio_marks_for_the_settings() {
    let dir = unique_dir("a11y-menu-marks");
    let mut app = app_at(&dir);
    let (mi, ii, items) = view_accessibility();
    app.menu.open_index(mi);
    app.menu.highlight_item(ii);
    app.menu.right();
    let off = draw_frame(&mut app, 120, 40);
    let sr = t!("menu.item.view.screen_reader").to_string();
    assert!(off.contains(&format!("[ ] {sr}")), "unchecked:\n{off}");

    app.run_action("view.screen_reader_toggle");
    let on = draw_frame(&mut app, 120, 40);
    assert!(on.contains(&format!("[x] {sr}")), "checked:\n{on}");
    // The unmarked items line up with the marked one.
    let hc = t!("menu.item.view.theme_high_contrast").to_string();
    assert!(on.contains(&format!("    {hc}")), "aligned:\n{on}");

    // Terminal Cursor ▸ draws its modes as radio items, the current one on.
    let tc = items
        .iter()
        .position(|it| it.label == "menu.item.view.terminal_cursor")
        .unwrap();
    app.menu.highlight_sub(tc);
    app.menu.right();
    app.run_action("view.terminal_cursor_steady");
    let radio = draw_frame(&mut app, 120, 40);
    let follow = t!("menu.item.view.terminal_cursor_follow").to_string();
    let steady = t!("menu.item.view.terminal_cursor_steady").to_string();
    assert!(radio.contains(&format!("( ) {follow}")), "{radio}");
    assert!(radio.contains(&format!("(\u{2022}) {steady}")), "{radio}");
}

#[test]
fn the_palette_lists_the_accessibility_settings_by_their_menu_path() {
    let dir = unique_dir("a11y-palette");
    let mut app = app_at(&dir);
    let path = format!(
        "{} › {}",
        t!("menu.view"),
        t!("menu.item.view.accessibility")
    );
    app.on_key(ctrl('p'));
    app.on_key(key('>'));
    let p = app.palette.as_ref().unwrap();
    for id in [
        "view.screen_reader_toggle",
        "view.terminal_cursor_follow",
        "view.terminal_cursor_steady",
        "view.terminal_cursor_hidden",
        "view.theme_high_contrast",
    ] {
        let entry = p
            .entries
            .iter()
            .find(|e| matches!(&e.action, vix::palette::Action::RunCommand(a) if a == id))
            .unwrap_or_else(|| panic!("{id} in the palette"));
        assert!(entry.label.contains(&path), "{id}: {}", entry.label);
    }
    // Run from the palette, it is the same action.
    for c in "screen reader mode".chars() {
        app.on_key(key(c));
    }
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.settings.accessibility.screen_reader);
    assert_eq!(app.status, t!("status.screen_reader_on"));
}

#[test]
fn accessibility_menu_changes_take_effect_at_once_and_persist() {
    // It switches the live theme to High Contrast.
    let _theme = live_theme_lock();
    let dir = unique_dir("a11y-persist");
    let config = dir.join("config.toml");
    let mut app = app_at(&dir).with_settings_path(&config);
    buffer_with(&mut app, "alpha\nbravo\n", 8);
    let (pos, _) = cursor_after_draw(&mut app);
    assert_ne!(pos, Position::new(0, 0), "follows the caret by default");

    // Hidden: the very next frame leaves the cursor alone.
    app.run_action("view.terminal_cursor_hidden");
    let (pos, _) = cursor_after_draw(&mut app);
    assert_eq!(pos, Position::new(0, 0), "hidden at once");
    app.run_action("view.terminal_cursor_steady");
    let (pos, _) = cursor_after_draw(&mut app);
    assert_ne!(pos, Position::new(0, 0), "steady follows the focus again");

    // Screen-reader mode keeps its own confirmation in Messages.
    app.run_action("view.screen_reader_toggle");
    app.tick();
    assert_eq!(
        app.messages.items.last().map(|m| m.text.clone()),
        Some(t!("status.screen_reader_on").to_string())
    );

    app.run_action("view.theme_high_contrast");
    assert_eq!(app.settings.theme, "High Contrast");
    let back = format!("{} › {}", t!("menu.view"), t!("menu.item.view.theme"));
    assert!(
        app.status.contains(&back),
        "says how to switch back: {}",
        app.status
    );

    app.on_exit();
    let saved = Settings::load_from(&config);
    assert!(saved.accessibility.screen_reader);
    assert_eq!(saved.accessibility.terminal_cursor, TerminalCursor::Steady);
    assert_eq!(saved.theme, "High Contrast");
}

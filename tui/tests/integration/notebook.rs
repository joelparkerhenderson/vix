//! Jupyter notebooks (T804): an `.ipynb` opens as its cells, edits go
//! through the notebook view's keys and a cell's own tab, and saving keeps
//! every byte nobody edited. Running cells is in `tui/tests/jupyter.rs`
//! (the `jupyter` feature).
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

/// Written by Jupyter's own nbformat (see the corpus in vix-jupyter-core).
const BASIC: &str =
    include_str!("../../../crates/vix-jupyter-core/tests/notebooks/basic-4.5.ipynb");

/// Write `text` as `name` in a fresh workspace and open it.
fn open_notebook(tag: &str, name: &str, text: &str) -> (App, PathBuf) {
    let dir = unique_dir(tag);
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&path);
    (app, path)
}

fn press(app: &mut App, c: char) {
    app.on_key(key(c));
}

fn cell(app: &App, i: usize) -> (String, String, Option<u64>, Vec<serde_json::Value>) {
    app.notebook_cell_at(i).unwrap()
}

#[test]
fn an_ipynb_opens_as_cells_and_an_unedited_save_is_byte_identical() {
    let (mut app, path) = open_notebook("t804-open", "basic.ipynb", BASIC);
    assert!(app.notebook_open());
    assert_eq!(app.notebook_state(), Some((6, 0, false)));
    let screen = draw_frame(&mut app, 100, 40);
    assert!(screen.contains("nbformat 4.5"), "{screen}");
    assert!(screen.contains("Café"), "{screen}");
    assert!(screen.contains("│ hello 21"), "{screen}");
    assert!(screen.contains("│ 42"), "{screen}");
    assert!(
        screen.contains("ZeroDivisionError: division by zero"),
        "{screen}"
    );
    assert!(!screen.contains('\u{1b}'));
    assert!(screen.contains("image/png"), "{screen}");

    // Save with nothing edited: the file is untouched.
    app.on_key(ctrl('s'));
    assert_eq!(fs::read_to_string(&path).unwrap(), BASIC);
    // Esc shows the JSON buffer, unchanged.
    app.on_key(esc());
    assert!(!app.notebook_open());
    assert_eq!(app.editor.active_tab().unwrap().text(), BASIC);
    assert!(!app.editor.active_tab().unwrap().dirty);
    // Edit → Mode → Notebook… shows it again.
    app.run_action("tools.edit_notebook");
    assert!(app.notebook_open());
}

#[test]
fn cell_edits_undo_and_save_only_what_changed() {
    let (mut app, path) = open_notebook("t804-edit", "basic.ipynb", BASIC);
    // Delete the second cell (code-1), then save.
    press(&mut app, 'j');
    press(&mut app, 'd');
    assert_eq!(app.notebook_state().map(|s| s.0), Some(5));
    app.on_key(ctrl('s'));
    let saved = fs::read_to_string(&path).unwrap();
    let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let ids: Vec<&str> = value["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["md-intro", "code-2", "code-3", "raw-1", "empty-1"]);
    // Only the deleted cell's lines are gone: the rest is the original text.
    let deleted_start = BASIC
        .find("  {\n   \"cell_type\": \"code\",\n   \"execution_count\": 1")
        .unwrap();
    let deleted_end = BASIC
        .find("  {\n   \"cell_type\": \"code\",\n   \"execution_count\": 2")
        .unwrap();
    let expected = format!("{}{}", &BASIC[..deleted_start], &BASIC[deleted_end..]);
    assert_eq!(saved, expected);

    // Undo puts it back; saving now writes the original file again.
    press(&mut app, 'u');
    assert_eq!(app.notebook_state().map(|s| s.0), Some(6));
    app.on_key(ctrl('s'));
    assert_eq!(fs::read_to_string(&path).unwrap(), BASIC);
}

#[test]
fn add_move_change_type_split_merge_and_clear() {
    let (mut app, _path) = open_notebook("t804-ops", "basic.ipynb", BASIC);
    // b adds a code cell below and selects it; m makes it Markdown.
    press(&mut app, 'b');
    assert_eq!(app.notebook_state(), Some((7, 1, true)));
    assert_eq!(cell(&app, 1).0, "code");
    press(&mut app, 'm');
    assert_eq!(cell(&app, 1).0, "markdown");
    press(&mut app, 'r');
    assert_eq!(cell(&app, 1).0, "raw");
    press(&mut app, 'y');
    assert_eq!(cell(&app, 1).0, "code");
    // K moves it up, J back down.
    press(&mut app, 'K');
    assert_eq!(app.notebook_state().map(|s| s.1), Some(0));
    press(&mut app, 'J');
    assert_eq!(app.notebook_state().map(|s| s.1), Some(1));
    press(&mut app, 'd');

    // Split code-1 (4 lines, now selected again) before its third line,
    // then merge it back.
    assert_eq!(app.notebook_state().map(|s| s.1), Some(1));
    press(&mut app, 's');
    app.on_key(keycode(KeyCode::Down));
    let screen = draw_frame(&mut app, 100, 40);
    assert!(screen.contains("✂ print('hello', x)"), "{screen}");
    app.on_key(keycode(KeyCode::Enter));
    assert_eq!(app.notebook_state().map(|s| s.0), Some(7));
    assert_eq!(cell(&app, 1).1, "import math\nx = 21");
    assert_eq!(cell(&app, 2).1, "print('hello', x)\nx * 2");
    // The first part keeps its outputs; the new cell has none.
    assert_eq!(cell(&app, 1).3.len(), 2);
    assert_eq!(cell(&app, 2).3, Vec::<serde_json::Value>::new());
    press(&mut app, 'M');
    assert_eq!(
        cell(&app, 1).1,
        "import math\nx = 21\n\nprint('hello', x)\nx * 2"
    );
    // Merging cleared the outputs; c clears one cell, C every cell.
    assert_eq!(cell(&app, 1).3, Vec::<serde_json::Value>::new());
    press(&mut app, 'j');
    press(&mut app, 'c');
    assert_eq!(cell(&app, 2).3, Vec::<serde_json::Value>::new());
    assert_eq!(cell(&app, 2).2, None);
    press(&mut app, 'C');
    assert!((0..6).all(|i| cell(&app, i).3.is_empty()));
}

#[test]
fn a_cell_is_edited_in_its_own_tab_and_written_back_on_save() {
    let (mut app, path) = open_notebook("t804-cell", "basic.ipynb", BASIC);
    press(&mut app, 'j');
    let tabs = app.editor.tabs.len();
    app.on_key(keycode(KeyCode::Enter));
    assert!(!app.notebook_open());
    assert_eq!(app.editor.tabs.len(), tabs + 1);
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.path.is_none());
    assert_eq!(tab.text(), "import math\nx = 21\nprint('hello', x)\nx * 2");
    buffer_with(&mut app, "x = 2\nx * 3", 0);
    // Save in the cell's tab writes the cell, not a file.
    app.run_action("file.save");
    assert!(app.notebook_open());
    assert_eq!(cell(&app, 1).1, "x = 2\nx * 3");
    // The cell's tab is gone, and the notebook's own tab is active.
    assert_eq!(app.editor.tabs.len(), tabs);
    assert!(app.editor.active_tab().unwrap().path.is_some());
    // And the notebook saves as Jupyter would write it.
    app.on_key(ctrl('s'));
    let saved = fs::read_to_string(&path).unwrap();
    assert!(
        saved.contains("   \"source\": [\n    \"x = 2\\n\",\n    \"x * 3\"\n   ]\n"),
        "{saved}"
    );
    assert_eq!(
        saved.len(),
        BASIC.len()
            - "import math\\n\",\n    \"x = 21\\n\",\n    \"print('hello', x)\\n\",\n    \"x * 2"
                .len()
            + "x = 2\\n\",\n    \"x * 3".len()
    );
}

#[test]
fn the_plain_text_view_and_the_raw_json() {
    let (mut app, _path) = open_notebook("t804-text", "basic.ipynb", BASIC);
    press(&mut app, 'v');
    assert!(!app.notebook_open());
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only);
    assert!(
        tab.text()
            .contains("# %% [code] In[1] id=code-1\nimport math\n")
    );
    assert!(tab.text().contains("# > hello 21\n"));
}

#[test]
fn a_notebook_that_is_not_nbformat_4_stays_json() {
    let v3 = "{\"metadata\": {}, \"nbformat\": 3, \"nbformat_minor\": 0, \"worksheets\": []}\n";
    let (app, _path) = open_notebook("t804-v3", "old.ipynb", v3);
    assert!(!app.notebook_open());
    assert_eq!(app.editor.active_tab().unwrap().text(), v3);
    assert!(
        app.messages.items.iter().any(|m| m.text.contains("3.0")),
        "{:?}",
        app.messages
            .items
            .iter()
            .map(|m| &m.text)
            .collect::<Vec<_>>()
    );
}

#[test]
fn saving_a_notebook_skips_whitespace_trimming() {
    // A cell written with trailing spaces, by some other tool.
    let text = "{\n \"cells\": [\n  {\"cell_type\": \"markdown\", \"metadata\": {}, \"source\": [\"a\"]}   ,\n  {\n   \"cell_type\": \"markdown\",\n   \"metadata\": {},\n   \"source\": [\n    \"b\"   \n   ]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 4\n}\n";
    let dir = unique_dir("t804-trim");
    let path = dir.join("t.ipynb");
    fs::write(&path, text).unwrap();
    let mut settings = vix::settings::Settings::default();
    settings.save.trim_trailing_whitespace = true;
    settings.save.format_on_save = true;
    let mut app = app_at_with(&dir, settings);
    app.open_initial(&path);
    assert!(app.notebook_open());
    // Edit the first cell; the second keeps its trailing spaces on save.
    press(&mut app, 'c');
    press(&mut app, 'y');
    app.on_key(ctrl('s'));
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("    \"b\"   \n"), "{saved}");
    assert!(saved.contains("\"cell_type\": \"code\""), "{saved}");
}

#[cfg(not(feature = "jupyter"))]
#[test]
fn running_a_cell_needs_the_jupyter_capability() {
    let (mut app, _path) = open_notebook("t804-nojupyter", "basic.ipynb", BASIC);
    press(&mut app, 'j');
    press(&mut app, 'x');
    assert!(
        app.messages
            .items
            .iter()
            .any(|m| m.text.contains("jupyter")),
        "{:?}",
        app.messages
            .items
            .iter()
            .map(|m| &m.text)
            .collect::<Vec<_>>()
    );
}

/// At 80 × 24 the view leaves the status bar showing (what `x` and the
/// other keys report goes there) and wraps its key hint instead of cutting
/// it off: it lost everything after "M merg" even at 120 columns.
#[test]
fn the_view_keeps_the_status_bar_and_its_whole_hint_at_80_columns() {
    let (mut app, _path) = open_notebook("ux4-nb-80", "basic.ipynb", BASIC);
    // The first cell is Markdown: `x` has nothing to run and says so.
    press(&mut app, 'x');
    assert_eq!(app.status, t!("status.notebook_nothing_to_run").to_string());
    let screen = draw_frame(&mut app, 80, 24);
    let last = screen.lines().last().unwrap_or_default();
    assert!(last.contains(&app.status), "status bar:\n{screen}");
    let hint = t!("ui.notebook_hint").to_string();
    let end = hint.rsplit(" · ").next().unwrap();
    assert!(
        screen.contains(end),
        "the hint's last group {end:?}:\n{screen}"
    );
}

/// A cell's tab is backed up like any unsaved untitled buffer while it is
/// open; once its text goes back into the notebook, the backup goes too,
/// so a crash afterwards brings back no stray untitled buffer.
#[test]
fn a_finished_cell_edit_leaves_no_untitled_backup() {
    let dir = unique_dir("ux4-nb-backup");
    let _ = fs::remove_dir_all(dir.join("backup"));
    let path = dir.join("basic.ipynb");
    fs::write(&path, BASIC).unwrap();
    let mut app = app_at(&dir).with_backup_dir(dir.join("backup"));
    app.open_initial(&path);
    press(&mut app, 'j');
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!app.notebook_open(), "the cell is in a tab of its own");
    let tab = app.editor.active_tab_mut().unwrap();
    tab.editor.set_content("x = 1\n");
    tab.dirty = true;
    app.hot_exit.make_pass_due();
    app.poll_hot_exit();
    let mut crashed = app_at(&dir).with_backup_dir(dir.join("backup"));
    crashed.offer_untitled_recovery();
    assert!(crashed.confirm.is_some(), "the open cell tab was backed up");
    drop(crashed);

    app.on_key(ctrl('s'));
    assert!(app.notebook_open(), "Save wrote the cell back");
    assert_eq!(cell(&app, 1).1, "x = 1");
    drop(app);
    let mut again = app_at(&dir).with_backup_dir(dir.join("backup"));
    again.offer_untitled_recovery();
    assert!(again.confirm.is_none(), "nothing to recover");
}

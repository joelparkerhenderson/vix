//! The editing patterns in `docs/patterns/` (T828), run step by step: each
//! test starts from its page's **Before** block, runs the page's steps
//! through the same actions and keys a user would, and checks the buffer is
//! the page's **After** block. A page whose steps stopped working, or whose
//! blocks were edited without the steps, fails here.

use crate::integration::common::*;

/// The page `docs/patterns/<name>.md`.
fn page(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/patterns")
        .join(format!("{name}.md"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The fenced block after the line `label` (`Before:` or `After:`), with
/// its final newline.
fn block(page: &str, label: &str) -> String {
    let mut lines = page.lines().skip_while(|l| *l != label);
    assert!(lines.next().is_some(), "no {label:?} line");
    let mut lines = lines.skip_while(|l| !l.starts_with("```")).skip(1);
    let mut out = String::new();
    for line in lines.by_ref() {
        if line.starts_with("```") {
            return out;
        }
        out.push_str(line);
        out.push('\n');
    }
    panic!("the {label:?} block is not closed");
}

/// A fresh app whose buffer holds `name`'s Before block, the cursor at
/// `cursor`; and the After block it should end with.
fn start(name: &str, cursor: usize) -> (App, String) {
    let text = page(name);
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, &block(&text, "Before:"), cursor);
    (app, block(&text, "After:"))
}

fn text(app: &App) -> String {
    app.editor.active_tab().unwrap().text()
}

#[test]
fn quote_a_list() {
    let (mut app, after) = start("quote-a-list", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.split_selection_into_lines");
    app.on_key(keycode(KeyCode::Home));
    app.on_key(key('"'));
    app.on_key(keycode(KeyCode::End));
    type_str(&mut app, "\",");
    app.on_key(esc());
    assert_eq!(
        text(&app),
        "\"apple\",\n\"banana\",\n\"cherry\",\n",
        "after step 5"
    );
    app.run_action("edit.select_all");
    app.run_action("edit.join_lines");
    assert_eq!(text(&app), after);
}

#[test]
fn surround_wraps_only_the_main_selection() {
    // The page's Variations say so; when Surround learns every caret, this
    // fails and the page can offer it.
    let (mut app, _) = start("quote-a-list", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.split_selection_into_lines");
    app.run_action("edit.surround.double_quote");
    assert_eq!(text(&app).matches('"').count(), 2, "{:?}", text(&app));
}

#[test]
fn tidy_a_settings_block() {
    let (mut app, after) = start("tidy-a-settings-block", 0);
    app.run_action("edit.select_all");
    app.run_action("edit.sort_unique");
    app.run_action("edit.select_all");
    app.run_action("edit.align.equals");
    assert_eq!(text(&app), after);
}

#[test]
fn repeat_an_edit_with_a_macro() {
    let (mut app, after) = start("repeat-an-edit-with-a-macro", 0);
    app.run_action("macro.record");
    app.on_key(keycode(KeyCode::Home));
    type_str(&mut app, "- ");
    app.on_key(keycode(KeyCode::Down));
    app.run_action("macro.record");
    app.run_action("macro.play");
    app.run_action("macro.play");
    assert_eq!(text(&app), after);
}

#[test]
fn rename_in_one_file() {
    // The cursor goes in the first `total` (byte 4 starts it).
    let (mut app, after) = start("rename-in-one-file", 5);
    app.run_action("edit.select_all_occurrences");
    type_str(&mut app, "sum");
    app.on_key(esc());
    assert_eq!(text(&app), after);
}

#[test]
fn select_all_occurrences_matches_inside_longer_words() {
    // The page's warning: the text is matched, not the symbol.
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "total totals\n", 1);
    app.run_action("edit.select_all_occurrences");
    type_str(&mut app, "sum");
    assert_eq!(text(&app), "sum sums\n");
}

//! T994: user-facing text names actions, not keys. A key spelled in a
//! catalog string (`Ctrl+O`, `Alt+Enter`, `C-c`, `^S`) is right in one
//! keymap and wrong in the others, so a hint gets the active keymap's key
//! from `vix_keybindings::key_for` and passes it as a placeholder instead.
//!
//! This test reads every English catalog string and fails on one that spells
//! a modified key, unless the string is listed below: [`ALLOWED`] for text
//! that is right in every keymap, [`NOT_YET`] for the strings T994 has still
//! to convert, a list that may only shrink (a listed key that no longer spells
//! a key fails too, so the list is trimmed as they are fixed).

use std::collections::BTreeSet;

use regex::Regex;

use crate::i18n_keys::catalog_entries;

/// Strings that spell a key and are right to, with the reason.
const ALLOWED: &[(&str, &str)] = &[
    (
        "prompt.rebind_key",
        "shows the key syntax to type (\"e.g. C-S-k\"), not a key to press",
    ),
    (
        "status.emacs_universal",
        "shown only in the Emacs keymap, after C-u itself was typed",
    ),
];

/// Strings that still spell a key a keymap may bind to something else (T994,
/// `tasks.md`): convert each to a placeholder filled from the active keymap,
/// or move it to [`ALLOWED`] with the reason the key is the same in every
/// keymap (an overlay that reads the key itself), and delete it here.
const NOT_YET: &[&str] = &[
    "menu.item.cowork.terminal.help",
    "menu.item.lsp.open_link.help",
    "msg.db_ai_ready",
    "msg.db_running",
    "prompt.org_capture_review",
    "prompt.org_close_note",
    "status.cowork_terminal_can_type",
    "status.cowork_terminal_read_only",
    "status.hierarchy_n",
    "status.org_src_editing",
    "ui.agent_conversation_hint",
    "ui.agent_decision",
    "ui.agent_handoff_preview",
    "ui.agent_queue_active",
    "ui.agent_queue_keys",
    "ui.agent_queue_paused",
    "ui.ai_panel_hint",
    "ui.column_view_hint",
    "ui.commit_hint",
    "ui.cowork_terminal_input",
    "ui.cowork_terminal_read_only",
    "ui.db_hint",
    "ui.db_query_running",
    "ui.db_results_empty",
    "ui.db_saved_empty",
    "ui.edit_bytes_hint",
    "ui.edit_outline_hint",
    "ui.edit_sql_hint",
    "ui.edit_table_hint",
    "ui.edit_value_hint",
    "ui.file_browser_hint",
    "ui.git_graph_hint",
    "ui.git_rebase_hint",
    "ui.notebook_hint",
    "ui.terminal",
    "ui.terminal_scrolled",
    "ui.theme_editor_hint",
    "welcome.body",
];

/// A modified key as UI text writes one: `Ctrl+X`/`Alt+X`/`Shift+X`/
/// `Cmd+X` (and `Ctrl X`), Emacs `C-x`/`M-x`, and caret `^S`.
fn key_pattern() -> Regex {
    Regex::new(
        r#"(?x)
        (Ctrl|Alt|Shift|Cmd|Option|Meta)\s?\+
        | (^|[\s("'“])Ctrl\ [A-Z0-9\]\[\\/.,;`]
        | (^|[\s("'“])(C|M|S-M|C-M)-\S
        | (^|[\s("'“])\^[A-Z\]]
        "#,
    )
    .expect("the key pattern compiles")
}

/// The English text of every catalog entry that spells a modified key.
fn spelled_keys() -> BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tui/ has a parent")
        .to_path_buf();
    let pattern = key_pattern();
    catalog_entries(&root)
        .into_iter()
        .filter(|(_, locales)| {
            locales
                .get("en")
                .and_then(serde_norway::Value::as_str)
                .is_some_and(|en| pattern.is_match(en))
        })
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn catalog_strings_name_actions_not_keys() {
    let found = spelled_keys();
    let listed: BTreeSet<String> = ALLOWED
        .iter()
        .map(|(key, _)| *key)
        .chain(NOT_YET.iter().copied())
        .map(str::to_string)
        .collect();
    let new: Vec<_> = found.difference(&listed).collect();
    assert!(
        new.is_empty(),
        "these catalog strings spell a key, which another keymap binds to \
         something else; pass the active keymap's key as a placeholder \
         (vix_keybindings::key_for + key_label, T994) or, when the key is the \
         same in every keymap, add it to ALLOWED with the reason: {new:?}"
    );
    let stale: Vec<_> = listed.difference(&found).collect();
    assert!(
        stale.is_empty(),
        "these listed strings no longer spell a key (or are gone); delete \
         them from ALLOWED/NOT_YET in tui/tests/key_hints.rs: {stale:?}"
    );
}

/// The pattern catches each way a key is written, and leaves ranges,
/// placeholders and plain function keys alone.
#[test]
fn the_pattern_finds_keys_and_only_keys() {
    let pattern = key_pattern();
    for planted in [
        "Press Ctrl+O to optimize",
        "Alt+Enter = newline",
        "Ctrl P find any file",
        "run C-c C-c again",
        "M-x to run a command",
        "^S save",
        "Shift+End to follow",
    ] {
        assert!(pattern.is_match(planted), "{planted:?} spells a key");
    }
    for clean in [
        "Press %{palette} for the command palette",
        "A-Z sorts by name",
        "Pages 1-9",
        "F5 run",
        "The control key",
        "x^2 grows",
    ] {
        assert!(!pattern.is_match(clean), "{clean:?} spells no key");
    }
}

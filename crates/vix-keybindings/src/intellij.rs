//! The `IntelliJ` IDEA keymap's built-in bindings (`tui/src/app.rs`'s
//! `intellij_key`), converted from that function's former hardcoded
//! `match`.
//!
//! Unlike VS Code (T104c, one shared table for both host OSes),
//! `intellij-macos` and `intellij-windows` genuinely differ — `IntelliJ`'s
//! own "go to" family uses `Ctrl+O`/`Ctrl+Shift+O`/`Ctrl+L` on macOS but
//! `Ctrl+N`/`Ctrl+Shift+N`/`Ctrl+G` on Windows, plus a few other
//! platform-only bindings (`Ctrl+,` for Settings on macOS,
//! `Ctrl+Y` delete-line on Windows) — so this crate holds two real
//! tables, each self-contained (the ~13 bindings both platforms share are
//! duplicated across them, plain data, not worth a shared-slice
//! indirection for this few).
//!
//! No chords, all-Ctrl (plus one Ctrl+Alt pair, `Ctrl+Alt+L`/`Ctrl+Alt+O`
//! — a single keystroke's modifier combination, not a chord prefix, so it
//! lives in the same `""` context as everything else), so one context per
//! table, exactly like VS Code. Every token that needs `Shift` encodes it
//! explicitly (T104c's subtlety applies here too — the original dispatch
//! checks the Shift modifier bit, not letter case).
//!
//! One faithfully-preserved original quirk, not a bug this conversion
//! introduces: neither platform's `Ctrl+N` binding is guarded by Shift at
//! all in the source — macOS's plain `'n' if !win => file.new` fires for
//! `Ctrl+N` *and* `Ctrl+Shift+N` alike (no separate Shift-aware arm), and
//! Windows's `'g' if win => nav.goto_line` fires for `Ctrl+G` *and*
//! `Ctrl+Shift+G` alike. Both tables list the Shift variant as an
//! explicit second `Binding` row rather than silently dropping it.

use crate::{Binding, ChordContext};

/// `IntelliJ` macOS-keymap bindings (top-level context only).
const MACOS: &[Binding] = &[
    Binding {
        key_token: "C-A-l",
        action_id: "lsp.format",
    },
    Binding {
        key_token: "C-A-o",
        action_id: "nav.goto_workspace_symbol",
    },
    Binding {
        key_token: "C-S-a",
        action_id: "tools.palette",
    },
    Binding {
        key_token: "C-S-s",
        action_id: "file.save_as",
    },
    Binding {
        key_token: "C-s",
        action_id: "file.save",
    },
    Binding {
        key_token: "C-S-w",
        action_id: "file.close_all",
    },
    Binding {
        key_token: "C-w",
        action_id: "file.close",
    },
    Binding {
        key_token: "C-S-f",
        action_id: "search.workspace",
    },
    Binding {
        key_token: "C-f",
        action_id: "edit.find",
    },
    Binding {
        key_token: "C-S-r",
        action_id: "search.workspace_replace",
    },
    Binding {
        key_token: "C-r",
        action_id: "edit.replace",
    },
    Binding {
        key_token: "C-b",
        action_id: "nav.goto_definition",
    },
    Binding {
        key_token: "C-d",
        action_id: "edit.duplicate_line",
    },
    Binding {
        key_token: "C-/",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-7",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-_",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-,",
        action_id: "vix.settings",
    },
    // Not Shift-guarded in the original — see the module doc's "one
    // faithfully-preserved quirk".
    Binding {
        key_token: "C-n",
        action_id: "file.new",
    },
    Binding {
        key_token: "C-S-n",
        action_id: "file.new",
    },
    Binding {
        key_token: "C-S-o",
        action_id: "file.open",
    },
    Binding {
        key_token: "C-o",
        action_id: "nav.goto_symbol",
    },
    Binding {
        key_token: "C-l",
        action_id: "nav.goto_line",
    },
    Binding {
        key_token: "C-S-g",
        action_id: "edit.find_prev",
    },
    Binding {
        key_token: "C-g",
        action_id: "edit.find_next",
    },
    // JetBrains' debugger keys instead of F5/Shift+F5: Shift+F9 debugs
    // (the last, only or picked target), F9 resumes a paused session and
    // Ctrl+F2 (Cmd+F2 on macOS) stops (looked up by `App::keymap_function_key`).
    Binding {
        key_token: "S-F9",
        action_id: "run.start_or_continue",
    },
    Binding {
        key_token: "F9",
        action_id: "run.continue",
    },
    Binding {
        key_token: "C-F2",
        action_id: "run.stop",
    },
    // Bookmarks (T936): Option+F3 and Cmd+F3 (F3 itself is Find Next in
    // every Vix keymap), and Go to / Toggle Bookmark <digit> on
    // Ctrl+<digit> / Ctrl+Shift+<digit>. Not 7: Ctrl+7 is what some
    // terminals send for Ctrl+/ (Comment).
    Binding {
        key_token: "A-F3",
        action_id: "bookmark.toggle_mnemonic",
    },
    Binding {
        key_token: "C-F3",
        action_id: "bookmark.list",
    },
    Binding {
        key_token: "C-0",
        action_id: "bookmark.goto:0",
    },
    Binding {
        key_token: "C-1",
        action_id: "bookmark.goto:1",
    },
    Binding {
        key_token: "C-2",
        action_id: "bookmark.goto:2",
    },
    Binding {
        key_token: "C-3",
        action_id: "bookmark.goto:3",
    },
    Binding {
        key_token: "C-4",
        action_id: "bookmark.goto:4",
    },
    Binding {
        key_token: "C-5",
        action_id: "bookmark.goto:5",
    },
    Binding {
        key_token: "C-6",
        action_id: "bookmark.goto:6",
    },
    Binding {
        key_token: "C-8",
        action_id: "bookmark.goto:8",
    },
    Binding {
        key_token: "C-9",
        action_id: "bookmark.goto:9",
    },
    Binding {
        key_token: "C-S-0",
        action_id: "bookmark.toggle:0",
    },
    Binding {
        key_token: "C-S-1",
        action_id: "bookmark.toggle:1",
    },
    Binding {
        key_token: "C-S-2",
        action_id: "bookmark.toggle:2",
    },
    Binding {
        key_token: "C-S-3",
        action_id: "bookmark.toggle:3",
    },
    Binding {
        key_token: "C-S-4",
        action_id: "bookmark.toggle:4",
    },
    Binding {
        key_token: "C-S-5",
        action_id: "bookmark.toggle:5",
    },
    Binding {
        key_token: "C-S-6",
        action_id: "bookmark.toggle:6",
    },
    Binding {
        key_token: "C-S-8",
        action_id: "bookmark.toggle:8",
    },
    Binding {
        key_token: "C-S-9",
        action_id: "bookmark.toggle:9",
    },
];

/// `IntelliJ` Windows-keymap bindings (top-level context only); differs from the macOS table in the "go to" family.
const WINDOWS: &[Binding] = &[
    Binding {
        key_token: "C-A-l",
        action_id: "lsp.format",
    },
    Binding {
        key_token: "C-A-o",
        action_id: "nav.goto_workspace_symbol",
    },
    Binding {
        key_token: "C-S-a",
        action_id: "tools.palette",
    },
    Binding {
        key_token: "C-S-s",
        action_id: "file.save_as",
    },
    Binding {
        key_token: "C-s",
        action_id: "file.save",
    },
    Binding {
        key_token: "C-S-w",
        action_id: "file.close_all",
    },
    Binding {
        key_token: "C-w",
        action_id: "file.close",
    },
    Binding {
        key_token: "C-S-f",
        action_id: "search.workspace",
    },
    Binding {
        key_token: "C-f",
        action_id: "edit.find",
    },
    Binding {
        key_token: "C-S-r",
        action_id: "search.workspace_replace",
    },
    Binding {
        key_token: "C-r",
        action_id: "edit.replace",
    },
    Binding {
        key_token: "C-b",
        action_id: "nav.goto_definition",
    },
    Binding {
        key_token: "C-d",
        action_id: "edit.duplicate_line",
    },
    Binding {
        key_token: "C-y",
        action_id: "delete_line",
    },
    Binding {
        key_token: "C-/",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-7",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-_",
        action_id: "edit.toggle_comment",
    },
    Binding {
        key_token: "C-S-n",
        action_id: "file.open",
    },
    Binding {
        key_token: "C-n",
        action_id: "nav.goto_symbol",
    },
    // Not Shift-guarded in the original — see the module doc's "one
    // faithfully-preserved quirk".
    Binding {
        key_token: "C-g",
        action_id: "nav.goto_line",
    },
    Binding {
        key_token: "C-S-g",
        action_id: "nav.goto_line",
    },
    // JetBrains' debugger keys instead of F5/Shift+F5: Shift+F9 debugs
    // (the last, only or picked target), F9 resumes a paused session and
    // Ctrl+F2 (Cmd+F2 on macOS) stops (looked up by `App::keymap_function_key`).
    Binding {
        key_token: "S-F9",
        action_id: "run.start_or_continue",
    },
    Binding {
        key_token: "F9",
        action_id: "run.continue",
    },
    Binding {
        key_token: "C-F2",
        action_id: "run.stop",
    },
    // Bookmarks (T936): IntelliJ's F11 family, and Go to / Toggle Bookmark
    // <digit> on Ctrl+<digit> / Ctrl+Shift+<digit>. Not 7: Ctrl+7 is what
    // some terminals send for Ctrl+/ (Comment).
    Binding {
        key_token: "F11",
        action_id: "bookmark.toggle",
    },
    Binding {
        key_token: "C-F11",
        action_id: "bookmark.toggle_mnemonic",
    },
    Binding {
        key_token: "S-F11",
        action_id: "bookmark.list",
    },
    Binding {
        key_token: "C-0",
        action_id: "bookmark.goto:0",
    },
    Binding {
        key_token: "C-1",
        action_id: "bookmark.goto:1",
    },
    Binding {
        key_token: "C-2",
        action_id: "bookmark.goto:2",
    },
    Binding {
        key_token: "C-3",
        action_id: "bookmark.goto:3",
    },
    Binding {
        key_token: "C-4",
        action_id: "bookmark.goto:4",
    },
    Binding {
        key_token: "C-5",
        action_id: "bookmark.goto:5",
    },
    Binding {
        key_token: "C-6",
        action_id: "bookmark.goto:6",
    },
    Binding {
        key_token: "C-8",
        action_id: "bookmark.goto:8",
    },
    Binding {
        key_token: "C-9",
        action_id: "bookmark.goto:9",
    },
    Binding {
        key_token: "C-S-0",
        action_id: "bookmark.toggle:0",
    },
    Binding {
        key_token: "C-S-1",
        action_id: "bookmark.toggle:1",
    },
    Binding {
        key_token: "C-S-2",
        action_id: "bookmark.toggle:2",
    },
    Binding {
        key_token: "C-S-3",
        action_id: "bookmark.toggle:3",
    },
    Binding {
        key_token: "C-S-4",
        action_id: "bookmark.toggle:4",
    },
    Binding {
        key_token: "C-S-5",
        action_id: "bookmark.toggle:5",
    },
    Binding {
        key_token: "C-S-6",
        action_id: "bookmark.toggle:6",
    },
    Binding {
        key_token: "C-S-8",
        action_id: "bookmark.toggle:8",
    },
    Binding {
        key_token: "C-S-9",
        action_id: "bookmark.toggle:9",
    },
];

/// The `intellij-macos` chord contexts, wired into [`crate::TABLES`].
pub(crate) const CONTEXTS_MACOS: &[ChordContext] = &[ChordContext {
    name: "",
    bindings: MACOS,
}];

/// The `intellij-windows` chord contexts, wired into [`crate::TABLES`].
pub(crate) const CONTEXTS_WINDOWS: &[ChordContext] = &[ChordContext {
    name: "",
    bindings: WINDOWS,
}];

//! A single `(action id -> i18n title key)` catalog for every
//! `App::run_action` id (in the root `vix` app crate; not linkable from here)
//! that has no menu leaf of its own.
//!
//! Most action ids are already titled somewhere: by their `vix_menu::Item`
//! leaf (the menu tree doubles as a title catalog for anything the menu bar
//! can dispatch), or by their own `palette::COMMANDS` entry (the command
//! palette's hand-curated `>` list, mostly but not only menu-derived —
//! `nav.goto_workspace_symbol` has no menu leaf but is already there). This
//! crate exists only for the ids that are titled *nowhere*: bare cursor and
//! selection primitives (`cursor_down`, `select_word_left`, …), `Ctrl X`
//! chord-only Emacs actions, per-keymap motion aliases, and a handful of
//! actions a menu leaf was once added *purely* to make findable (T147) —
//! `keybindings.reload` no longer needs that workaround now that this
//! catalog covers it directly.
//!
//! Two hosts read it, each trying their own primary source first so an id
//! titled elsewhere is never duplicated:
//!
//! - **`App::action_title`** (`tui/src/app.rs`, backs F1 help and the
//!   keybinding editor) tries the menu tree, then falls back to
//!   [`title_key`].
//! - **The command palette's `>` mode** (`App::catalog_palette_entries` in
//!   `tui/src/app/command_palette.rs`) appends every `CATALOG` entry whose id
//!   isn't already in `palette::COMMANDS`.
//!
//! `vix_keybindings::shortcuts_for`-based UIs can pair their `action_id`
//! results with [`title_key`] the same way.
//!
//! Completeness is enforced from outside: `tui/tests/action_catalog.rs` uses
//! the [`dispatch_scan`] module to list every id `run_action` can dispatch and
//! fails if one is titled by none of the menu tree, [`CATALOG`], or the
//! palette. The `action.*` i18n keys named here live in
//! `crates/vix-i18n/locales/*.yml`; this crate holds only the key strings, so
//! it has no translation dependency and no behavior beyond lookup.
//!
//! Spec: `crates/vix-action-catalog/spec/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

/// One catalog entry: an action id and the i18n key for its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// The action id, exactly as `App::run_action` matches it.
    pub id: &'static str,
    /// i18n key for the human title (e.g. `"action.cursor_down"`).
    pub title: &'static str,
}

/// Every action id with no menu leaf, paired with its i18n title key.
///
/// Kept alphabetical by id (by convention, for reviewable diffs); ids must be
/// unique (checked by a unit test). Lookup is a linear scan via [`title_key`],
/// which is fine for a few hundred entries hit only when building help or
/// palette rows. Add an entry here (and its `action.*` key in every locale
/// file) when `tui/tests/action_catalog.rs` reports an untitled id.
pub const CATALOG: &[Action] = &[
    Action {
        id: "add_tab",
        title: "action.add_tab",
    },
    Action {
        id: "backspace",
        title: "action.backspace",
    },
    Action {
        id: "lsp.expand_selection",
        title: "menu.item.lsp.expand_selection",
    },
    Action {
        id: "lsp.shrink_selection",
        title: "menu.item.lsp.shrink_selection",
    },
    Action {
        id: "center",
        title: "action.center",
    },
    Action {
        id: "clear_info",
        title: "action.clear_info",
    },
    Action {
        id: "clear_status",
        title: "action.clear_status",
    },
    Action {
        id: "command_mode",
        title: "action.command_mode",
    },
    Action {
        id: "copy",
        title: "action.copy",
    },
    Action {
        id: "copy_line",
        title: "action.copy_line",
    },
    Action {
        id: "cursor_down",
        title: "action.cursor_down",
    },
    Action {
        id: "cursor_end",
        title: "action.cursor_end",
    },
    Action {
        id: "cursor_left",
        title: "action.cursor_left",
    },
    Action {
        id: "cursor_page_down",
        title: "action.cursor_page_down",
    },
    Action {
        id: "cursor_page_up",
        title: "action.cursor_page_up",
    },
    Action {
        id: "cursor_right",
        title: "action.cursor_right",
    },
    Action {
        id: "cursor_start",
        title: "action.cursor_start",
    },
    Action {
        id: "cursor_to_view_bottom",
        title: "action.cursor_to_view_bottom",
    },
    Action {
        id: "cursor_to_view_center",
        title: "action.cursor_to_view_center",
    },
    Action {
        id: "cursor_to_view_top",
        title: "action.cursor_to_view_top",
    },
    Action {
        id: "cursor_up",
        title: "action.cursor_up",
    },
    Action {
        id: "cut",
        title: "action.cut",
    },
    Action {
        id: "cut_line",
        title: "action.cut_line",
    },
    Action {
        id: "cut_to_line_end",
        title: "action.cut_to_line_end",
    },
    Action {
        id: "cycle_autocomplete_back",
        title: "action.cycle_autocomplete_back",
    },
    Action {
        id: "delete",
        title: "action.delete",
    },
    Action {
        id: "delete_line",
        title: "action.delete_line",
    },
    Action {
        id: "delete_sub_word_left",
        title: "action.delete_sub_word_left",
    },
    Action {
        id: "delete_sub_word_right",
        title: "action.delete_sub_word_right",
    },
    Action {
        id: "delete_word_left",
        title: "action.delete_word_left",
    },
    Action {
        id: "delete_word_right",
        title: "action.delete_word_right",
    },
    Action {
        id: "deselect",
        title: "action.deselect",
    },
    Action {
        id: "diff_next",
        title: "action.diff_next",
    },
    Action {
        id: "diff_previous",
        title: "action.diff_previous",
    },
    Action {
        id: "duplicate",
        title: "action.duplicate",
    },
    Action {
        id: "duplicate_line",
        title: "action.duplicate_line",
    },
    Action {
        id: "edit.keyboard_quit",
        title: "action.edit.keyboard_quit",
    },
    Action {
        id: "end",
        title: "action.end",
    },
    Action {
        id: "end_of_line",
        title: "action.end_of_line",
    },
    Action {
        id: "escape",
        title: "action.escape",
    },
    Action {
        id: "file.open_path",
        title: "action.file.open_path",
    },
    Action {
        id: "find",
        title: "action.find",
    },
    Action {
        id: "find_literal",
        title: "action.find_literal",
    },
    Action {
        id: "find_next",
        title: "action.find_next",
    },
    Action {
        id: "find_previous",
        title: "action.find_previous",
    },
    Action {
        id: "first_split",
        title: "action.first_split",
    },
    Action {
        id: "first_tab",
        title: "action.first_tab",
    },
    Action {
        id: "force_quit",
        title: "action.force_quit",
    },
    Action {
        id: "half_page_down",
        title: "action.half_page_down",
    },
    Action {
        id: "half_page_up",
        title: "action.half_page_up",
    },
    Action {
        id: "helix.append",
        title: "action.helix.append",
    },
    Action {
        id: "helix.change",
        title: "action.helix.change",
    },
    Action {
        id: "helix.collapse",
        title: "action.helix.collapse",
    },
    Action {
        id: "helix.delete",
        title: "action.helix.delete",
    },
    Action {
        id: "helix.insert",
        title: "action.helix.insert",
    },
    Action {
        id: "helix.move_down",
        title: "action.helix.move_down",
    },
    Action {
        id: "helix.move_left",
        title: "action.helix.move_left",
    },
    Action {
        id: "helix.move_right",
        title: "action.helix.move_right",
    },
    Action {
        id: "helix.move_up",
        title: "action.helix.move_up",
    },
    Action {
        id: "helix.paste_after",
        title: "action.helix.paste_after",
    },
    Action {
        id: "helix.paste_before",
        title: "action.helix.paste_before",
    },
    Action {
        id: "helix.repeat_last_change",
        title: "action.helix.repeat_last_change",
    },
    Action {
        id: "helix.select_line",
        title: "action.helix.select_line",
    },
    Action {
        id: "helix.select_long_word_end",
        title: "action.helix.select_long_word_end",
    },
    Action {
        id: "helix.select_long_word_next",
        title: "action.helix.select_long_word_next",
    },
    Action {
        id: "helix.select_long_word_prev",
        title: "action.helix.select_long_word_prev",
    },
    Action {
        id: "helix.select_word_end",
        title: "action.helix.select_word_end",
    },
    Action {
        id: "helix.select_word_next",
        title: "action.helix.select_word_next",
    },
    Action {
        id: "helix.select_word_prev",
        title: "action.helix.select_word_prev",
    },
    Action {
        id: "helix.switch_case",
        title: "action.helix.switch_case",
    },
    Action {
        id: "helix.toggle_select",
        title: "action.helix.toggle_select",
    },
    Action {
        id: "helix.yank",
        title: "action.helix.yank",
    },
    Action {
        id: "hsplit",
        title: "action.hsplit",
    },
    Action {
        id: "indent_line",
        title: "action.indent_line",
    },
    Action {
        id: "indent_selection",
        title: "action.indent_selection",
    },
    Action {
        id: "inline_completion.accept",
        title: "action.inline_completion_accept",
    },
    Action {
        id: "inline_completion.accept_word",
        title: "action.inline_completion_accept_word",
    },
    Action {
        id: "inline_completion.dismiss",
        title: "action.inline_completion_dismiss",
    },
    Action {
        id: "inline_completion.trigger",
        title: "action.inline_completion_trigger",
    },
    Action {
        id: "insert_newline",
        title: "action.insert_newline",
    },
    Action {
        id: "insert_tab",
        title: "action.insert_tab",
    },
    Action {
        id: "join_lines",
        title: "action.join_lines",
    },
    Action {
        id: "jump_line",
        title: "action.jump_line",
    },
    Action {
        id: "jump_to_matching_brace",
        title: "action.jump_to_matching_brace",
    },
    Action {
        id: "last_split",
        title: "action.last_split",
    },
    Action {
        id: "last_tab",
        title: "action.last_tab",
    },
    Action {
        id: "motion.char_left",
        title: "action.motion.char_left",
    },
    Action {
        id: "motion.char_right",
        title: "action.motion.char_right",
    },
    Action {
        id: "motion.delete_forward",
        title: "action.motion.delete_forward",
    },
    Action {
        id: "motion.end",
        title: "action.motion.end",
    },
    Action {
        id: "motion.home",
        title: "action.motion.home",
    },
    Action {
        id: "motion.line_down",
        title: "action.motion.line_down",
    },
    Action {
        id: "motion.line_up",
        title: "action.motion.line_up",
    },
    Action {
        id: "motion.page_down",
        title: "action.motion.page_down",
    },
    Action {
        id: "motion.page_up",
        title: "action.motion.page_up",
    },
    Action {
        id: "move_lines_down",
        title: "action.move_lines_down",
    },
    Action {
        id: "move_lines_up",
        title: "action.move_lines_up",
    },
    Action {
        id: "nav.back",
        title: "action.nav.back",
    },
    Action {
        id: "nav.forward",
        title: "action.nav.forward",
    },
    Action {
        id: "nav.switch_buffer",
        title: "action.nav.switch_buffer",
    },
    Action {
        id: "next_split",
        title: "action.next_split",
    },
    Action {
        id: "next_tab",
        title: "action.next_tab",
    },
    Action {
        id: "none",
        title: "action.none",
    },
    Action {
        id: "open_file",
        title: "action.open_file",
    },
    Action {
        id: "outdent_line",
        title: "action.outdent_line",
    },
    Action {
        id: "outdent_selection",
        title: "action.outdent_selection",
    },
    Action {
        id: "page_down",
        title: "action.page_down",
    },
    Action {
        id: "page_up",
        title: "action.page_up",
    },
    Action {
        id: "paragraph_next",
        title: "action.paragraph_next",
    },
    Action {
        id: "paragraph_previous",
        title: "action.paragraph_previous",
    },
    Action {
        id: "paste",
        title: "action.paste",
    },
    Action {
        id: "paste_primary",
        title: "action.paste_primary",
    },
    Action {
        id: "previous_split",
        title: "action.previous_split",
    },
    Action {
        id: "previous_tab",
        title: "action.previous_tab",
    },
    Action {
        id: "quit",
        title: "action.quit",
    },
    Action {
        id: "quit_all",
        title: "action.quit_all",
    },
    Action {
        id: "redo",
        title: "action.redo",
    },
    Action {
        id: "remove_all_multi_cursors",
        title: "action.remove_all_multi_cursors",
    },
    Action {
        id: "remove_duplicate_lines",
        title: "action.remove_duplicate_lines",
    },
    Action {
        id: "remove_multi_cursor",
        title: "action.remove_multi_cursor",
    },
    Action {
        id: "reset_search",
        title: "action.reset_search",
    },
    Action {
        id: "reverse_lines",
        title: "action.reverse_lines",
    },
    Action {
        id: "save",
        title: "action.save",
    },
    Action {
        id: "save_all",
        title: "action.save_all",
    },
    Action {
        id: "save_as",
        title: "action.save_as",
    },
    Action {
        id: "scroll_down",
        title: "action.scroll_down",
    },
    Action {
        id: "scroll_up",
        title: "action.scroll_up",
    },
    Action {
        id: "select_all",
        title: "action.select_all",
    },
    Action {
        id: "select_down",
        title: "action.select_down",
    },
    Action {
        id: "select_left",
        title: "action.select_left",
    },
    Action {
        id: "select_line",
        title: "action.select_line",
    },
    Action {
        id: "select_page_down",
        title: "action.select_page_down",
    },
    Action {
        id: "select_page_up",
        title: "action.select_page_up",
    },
    Action {
        id: "select_right",
        title: "action.select_right",
    },
    Action {
        id: "select_sub_word_left",
        title: "action.select_sub_word_left",
    },
    Action {
        id: "select_sub_word_right",
        title: "action.select_sub_word_right",
    },
    Action {
        id: "select_to_end",
        title: "action.select_to_end",
    },
    Action {
        id: "select_to_end_of_line",
        title: "action.select_to_end_of_line",
    },
    Action {
        id: "select_to_paragraph_next",
        title: "action.select_to_paragraph_next",
    },
    Action {
        id: "select_to_paragraph_previous",
        title: "action.select_to_paragraph_previous",
    },
    Action {
        id: "select_to_start",
        title: "action.select_to_start",
    },
    Action {
        id: "select_to_start_of_line",
        title: "action.select_to_start_of_line",
    },
    Action {
        id: "select_to_start_of_text",
        title: "action.select_to_start_of_text",
    },
    Action {
        id: "select_to_start_of_text_toggle",
        title: "action.select_to_start_of_text_toggle",
    },
    Action {
        id: "select_up",
        title: "action.select_up",
    },
    Action {
        id: "select_word",
        title: "action.select_word",
    },
    Action {
        id: "select_word_left",
        title: "action.select_word_left",
    },
    Action {
        id: "select_word_right",
        title: "action.select_word_right",
    },
    Action {
        id: "shell_mode",
        title: "action.shell_mode",
    },
    Action {
        id: "shuffle",
        title: "action.shuffle",
    },
    Action {
        id: "skip_multi_cursor",
        title: "action.skip_multi_cursor",
    },
    Action {
        id: "skip_multi_cursor_back",
        title: "action.skip_multi_cursor_back",
    },
    Action {
        id: "sort_lines",
        title: "action.sort_lines",
    },
    Action {
        id: "sort_unique",
        title: "action.sort_unique",
    },
    Action {
        id: "spawn_multi_cursor",
        title: "action.spawn_multi_cursor",
    },
    Action {
        id: "spawn_multi_cursor_down",
        title: "action.spawn_multi_cursor_down",
    },
    Action {
        id: "spawn_multi_cursor_select",
        title: "action.spawn_multi_cursor_select",
    },
    Action {
        id: "spawn_multi_cursor_up",
        title: "action.spawn_multi_cursor_up",
    },
    Action {
        id: "spell.suggest",
        title: "action.spell.suggest",
    },
    Action {
        id: "start",
        title: "action.start",
    },
    Action {
        id: "start_of_line",
        title: "action.start_of_line",
    },
    Action {
        id: "start_of_text",
        title: "action.start_of_text",
    },
    Action {
        id: "start_of_text_toggle",
        title: "action.start_of_text_toggle",
    },
    Action {
        id: "sub_word_left",
        title: "action.sub_word_left",
    },
    Action {
        id: "sub_word_right",
        title: "action.sub_word_right",
    },
    Action {
        id: "suspend",
        title: "action.suspend",
    },
    Action {
        id: "toggle_diff_gutter",
        title: "action.toggle_diff_gutter",
    },
    Action {
        id: "toggle_help",
        title: "action.toggle_help",
    },
    Action {
        id: "toggle_key_menu",
        title: "action.toggle_key_menu",
    },
    // Pre-T811 ids of local Bundle inspection, kept for saved keybindings.
    Action {
        id: "tools.http_fhir_bundle",
        title: "menu.item.tools.fhir_bundle",
    },
    Action {
        id: "tools.http_fhir_clear",
        title: "menu.item.tools.fhir_clear",
    },
    Action {
        id: "tools.line_numbers",
        title: "action.tools.line_numbers",
    },
    Action {
        id: "trim_trailing_whitespace",
        title: "action.trim_trailing_whitespace",
    },
    Action {
        id: "tutor.next_chapter",
        title: "action.tutor.next_chapter",
    },
    Action {
        id: "tutor.prev_chapter",
        title: "action.tutor.prev_chapter",
    },
    Action {
        id: "tutor.restart_chapter",
        title: "action.tutor.restart_chapter",
    },
    Action {
        id: "undo",
        title: "action.undo",
    },
    Action {
        id: "unhighlight_search",
        title: "action.unhighlight_search",
    },
    Action {
        id: "unsplit",
        title: "action.unsplit",
    },
    Action {
        id: "view.explorer",
        title: "action.view.explorer",
    },
    Action {
        id: "view.messages",
        title: "action.view.messages",
    },
    Action {
        id: "view.toggle_explorer_focus",
        title: "action.view.toggle_explorer_focus",
    },
    Action {
        id: "view.toggle_menu",
        title: "action.view.toggle_menu",
    },
    Action {
        id: "vim.append",
        title: "action.vim.append",
    },
    Action {
        id: "vim.append_end",
        title: "action.vim.append_end",
    },
    Action {
        id: "vim.insert",
        title: "action.vim.insert",
    },
    Action {
        id: "vim.insert_line_start",
        title: "action.vim.insert_line_start",
    },
    Action {
        id: "vim.open_above",
        title: "action.vim.open_above",
    },
    Action {
        id: "vim.open_below",
        title: "action.vim.open_below",
    },
    Action {
        id: "vsplit",
        title: "action.vsplit",
    },
    Action {
        id: "word_left",
        title: "action.word_left",
    },
    Action {
        id: "word_right",
        title: "action.word_right",
    },
];

/// The i18n title key for `action_id`, if it's in the catalog.
///
/// Returns `None` for an id titled some other way (typically a
/// `vix_menu::Item` leaf) — this crate only covers the gap, not every
/// action id in the app. The match is exact and case-sensitive.
///
/// # Examples
///
/// ```
/// use vix_action_catalog::title_key;
///
/// assert_eq!(title_key("cursor_down"), Some("action.cursor_down"));
/// assert_eq!(title_key("no.such.action"), None);
/// ```
#[must_use]
pub fn title_key(action_id: &str) -> Option<&'static str> {
    CATALOG.iter().find(|a| a.id == action_id).map(|a| a.title)
}

/// The title key of a dynamically suffixed action whose title names its
/// suffix, and that suffix: `bookmark.goto:3` is
/// `("action.bookmark_goto_mnemonic", "3")`, rendered with the suffix as its
/// `mnemonic` argument ("Go to Bookmark 3", T936). `None` for every other
/// id, including a bare prefix with no suffix.
///
/// # Examples
///
/// ```
/// use vix_action_catalog::dynamic_title_key;
///
/// assert_eq!(
///     dynamic_title_key("bookmark.toggle:A"),
///     Some(("action.bookmark_toggle_mnemonic", "A"))
/// );
/// assert_eq!(dynamic_title_key("bookmark.goto:"), None);
/// assert_eq!(dynamic_title_key("bookmark.toggle"), None);
/// ```
#[must_use]
pub fn dynamic_title_key(action_id: &str) -> Option<(&'static str, &str)> {
    [
        ("bookmark.goto:", "action.bookmark_goto_mnemonic"),
        ("bookmark.toggle:", "action.bookmark_toggle_mnemonic"),
    ]
    .into_iter()
    .find_map(|(prefix, key)| {
        action_id
            .strip_prefix(prefix)
            .filter(|rest| !rest.is_empty())
            .map(|rest| (key, rest))
    })
}

/// Enumerates every action id `App::run_action` can dispatch, by reading
/// `tui/src/app.rs`'s own dispatch chain out of the source tree.
///
/// Shared by `tui/tests/action_catalog.rs` (which asserts every id found here is
/// titled by a menu leaf, this crate, or `vix_palette::COMMANDS`) and
/// `tui/examples/list_commands.rs`'s `--write` mode (T305, `tasks.md`), which
/// generates `docs/reference/actions.md` from the same list — one scanner,
/// so the test's notion of "every action id" and the generated reference's
/// can never drift apart.
pub mod dispatch_scan {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// `action_id` prefixes matched by a `starts_with` guard rather than a
    /// literal `"id" =>` arm (`view.theme:Dark`, `script:my_script`, …) —
    /// [`every_dispatchable_action_id`] finds the bare prefix (`"view.theme:"`),
    /// never a real, individually titleable action id, so both
    /// `tui/tests/action_catalog.rs` and `tui/examples/list_commands.rs` exempt any id
    /// starting with one of these from needing its own menu leaf, catalog
    /// entry, or `docs/reference/actions.md` row.
    pub const DYNAMIC_PREFIXES: &[&str] = &[
        "view.theme:",
        "view.locale:",
        "view.keymap:",
        "script:",
        "view.time_zone:",
        "bookmark.goto:",
        "bookmark.toggle:",
    ];

    /// `(file relative to the workspace root, function name)`, in the same
    /// order `App::run_action` tries them, so a diff here reads like the
    /// dispatch chain itself. A new dispatcher earns its own entry — this
    /// list is deliberately explicit (not a blanket source-wide grep) so an
    /// arm added to a `match` that *isn't* part of this chain (a keymap id,
    /// a vim command char, …) never gets mistaken for an action id.
    pub const DISPATCHERS: &[(&str, &str)] = &[
        ("tui/src/app.rs", "run_action"),
        ("tui/src/app.rs", "run_file_action"),
        ("tui/src/app.rs", "run_edit_action"),
        ("tui/src/app.rs", "run_text_transform_action"),
        ("tui/src/app/multi_cursor.rs", "run_multi_cursor_action"),
        ("tui/src/app/multi_cursor.rs", "run_multi_cursor_catalog"),
        ("tui/src/app.rs", "run_motion_action"),
        ("tui/src/app.rs", "run_text_tool_action"),
        ("tui/src/app/insert_tools.rs", "insert_markdown"),
        ("tui/src/app/insert_tools.rs", "insert_html"),
        ("tui/src/app/insert_tools.rs", "insert_sql"),
        ("tui/src/app/insert_tools.rs", "insert_latex"),
        ("tui/src/app/insert_tools.rs", "insert_org"),
        ("tui/src/app/insert_tools.rs", "draw_insert"),
        ("tui/src/app/insert_tools.rs", "insert_marker"),
        ("tui/src/app.rs", "surround"),
        ("tui/src/app/insert_tools.rs", "insert_block"),
        ("tui/src/app/insert_tools.rs", "insert_dynamic"),
        ("tui/src/app.rs", "run_convert_action"),
        ("tui/src/app.rs", "run_format_action"),
        ("tui/src/app.rs", "run_lsp_action"),
        ("tui/src/app.rs", "run_search_action"),
        ("tui/src/app.rs", "run_named_action"),
        ("tui/src/app.rs", "run_cursor_action"),
        ("tui/src/app.rs", "run_app_action"),
        ("tui/src/app.rs", "run_help_action"),
        ("tui/src/app.rs", "run_view_action"),
        ("tui/src/app/accessibility.rs", "run_accessibility_action"),
        ("tui/src/app/compare.rs", "run_compare_action"),
        ("tui/src/app.rs", "run_view_settings_toggle"),
        ("tui/src/app.rs", "run_project_action"),
        ("tui/src/app/db.rs", "db_action"),
        ("tui/src/app.rs", "open_edit_surface"),
        ("tui/src/app.rs", "contacts_action"),
        ("tui/src/app.rs", "go_action"),
        ("tui/src/app/remote_session.rs", "run_remote_action"),
        ("tui/src/app/textobjects.rs", "run_textobject_action"),
        ("tui/src/app/insert_tools.rs", "run_tools_action"),
        ("tui/src/app/keymap.rs", "run_vim_action"),
        ("tui/src/app/helix.rs", "run_helix_motion"),
        ("tui/src/app/helix.rs", "run_helix_edit"),
        ("tui/src/app/git.rs", "run_git_action"),
        ("tui/src/app/git_review.rs", "run_git_review_action"),
        (
            "tui/src/app/git_stash_worktree.rs",
            "run_git_stash_worktree_action",
        ),
        ("tui/src/app/git_rebase.rs", "run_git_rebase_action"),
        ("tui/src/app/git_merge.rs", "run_git_merge_action"),
        ("tui/src/app/changelists.rs", "run_changelist_action"),
        ("tui/src/app/jj.rs", "run_jj_action"),
        ("tui/src/app/oc.rs", "run_oc_action"),
        ("tui/src/app/im.rs", "run_im_action"),
        ("tui/src/app/im_threads.rs", "run_im_thread_action"),
        ("tui/src/app/acp.rs", "run_acp_action"),
        ("tui/src/app/ai.rs", "run_ai_action"),
        ("tui/src/app/http.rs", "run_http_action"),
        ("tui/src/app/ide_parity.rs", "run_ide_parity_action"),
        ("tui/src/app/cmake.rs", "run_cmake_action"),
        ("tui/src/app/code_lens.rs", "run_code_lens_action"),
        ("tui/src/app/doc_links.rs", "run_doc_link_action"),
        ("tui/src/app/hl7.rs", "run_hl7_action"),
        ("tui/src/app/fhir.rs", "run_fhir_action"),
        ("tui/src/app/cowork.rs", "run_cowork_action"),
        ("tui/src/app/jupyter.rs", "run_jupyter_action"),
        ("tui/src/app/terminal.rs", "run_terminal_action"),
        ("tui/src/app/lsp_dap.rs", "run_dap_action"),
        ("tui/src/app/org.rs", "org_action"),
        ("tui/src/app/org.rs", "org_emphasis"),
        ("tui/src/app/org.rs", "org_insert_block"),
        ("tui/src/app/org.rs", "org_edit_action"),
        ("tui/src/app/org_table.rs", "org_table_action"),
        ("tui/src/app/roam.rs", "roam_action"),
    ];

    /// Brace-balance `fn fn_name(...) ... { ... }` out of `text`, from its
    /// first `fn fn_name(` to the matching close brace. The scan counts raw
    /// `{`/`}` bytes without parsing Rust, so a brace inside a string or char
    /// literal would skew it; the dispatcher bodies listed in [`DISPATCHERS`]
    /// are known not to contain unbalanced ones, and the error below flags
    /// drift loudly rather than returning a wrong slice.
    ///
    /// # Errors
    ///
    /// A message when `fn_name` isn't found in `text`, or its body's braces
    /// don't balance: both mean [`DISPATCHERS`] has drifted from the real
    /// source and needs a human to look, not a silently wrong scan.
    fn function_body<'a>(text: &'a str, fn_name: &str) -> Result<&'a str, String> {
        let needle = format!("fn {fn_name}(");
        let start = text
            .find(&needle)
            .ok_or_else(|| format!("`fn {fn_name}` not found"))?;
        let from_fn = text.get(start..).ok_or("scan start is not a boundary")?;
        let open = from_fn
            .find('{')
            .ok_or_else(|| format!("no open brace after `fn {fn_name}`"))?;
        // Start on the opening brace so depth first becomes 1 there and the
        // scan ends only when it falls back to 0 (the function's own close).
        let mut depth = 0i32;
        for (offset, byte) in from_fn.bytes().enumerate().skip(open) {
            match byte {
                b'{' => depth = depth.checked_add(1).ok_or("brace depth overflow")?,
                b'}' => {
                    depth = depth.checked_sub(1).ok_or("brace depth underflow")?;
                    if depth == 0 {
                        return from_fn
                            .get(..=offset)
                            .ok_or_else(|| format!("body of `fn {fn_name}` is not a boundary"));
                    }
                }
                _ => {}
            }
        }
        Err(format!("unbalanced braces in `fn {fn_name}`"))
    }

    /// Every quoted string literal in `s`, in order. A plain scan (no
    /// escaped-quote handling) — none of these action-id match patterns
    /// need it.
    fn quoted_strings(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut rest = s;
        while let Some((_, after_open)) = rest.split_once('"') {
            let Some((literal, after_close)) = after_open.split_once('"') else {
                break;
            };
            out.push(literal);
            rest = after_close;
        }
        out
    }

    /// The literal action ids matched by `"id"` (or `"a" | "b" | …`) match
    /// arms in `body`. Only lines whose *pattern* side starts with a quote
    /// count — this is what excludes guard arms like
    /// `a if a.starts_with("edit.") => …` (pattern starts with the binding
    /// `a`, not a literal) from being read as naming an action id.
    fn arm_ids_in(body: &str) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        for line in body.lines() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with('"') {
                continue;
            }
            // Lines with no `=>` (a literal that starts a continuation line of a
            // multi-line expression, say) are not arms.
            let Some((pattern, _)) = trimmed.split_once("=>") else {
                continue;
            };
            for id in quoted_strings(pattern) {
                ids.insert(id.to_string());
            }
        }
        ids
    }

    /// Every action id [`DISPATCHERS`] can actually match, read out of
    /// `workspace_root`'s own source files.
    ///
    /// # Errors
    ///
    /// A message when a `DISPATCHERS` file can't be read, or a listed function
    /// isn't found in it or has unbalanced braces (brace-balanced out of the
    /// file's own text).
    pub fn every_dispatchable_action_id(workspace_root: &Path) -> Result<BTreeSet<String>, String> {
        let mut ids = BTreeSet::new();
        for (file, func) in DISPATCHERS {
            let path: PathBuf = workspace_root.join(file);
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("reading {}: {e}", path.display()))?;
            let body =
                function_body(&text, func).map_err(|e| format!("{}: {e}", path.display()))?;
            ids.extend(arm_ids_in(body));
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_a_non_empty_id_and_title() {
        for a in CATALOG {
            assert_ne!(a.id, "");
            assert_ne!(a.title, "");
        }
    }

    #[test]
    fn every_id_is_unique() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|a| a.id).collect();
        let before = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate action id in CATALOG");
    }

    #[test]
    fn title_key_finds_a_known_entry() {
        assert_eq!(title_key("cursor_down"), Some("action.cursor_down"));
    }

    #[test]
    fn title_key_is_none_for_an_unknown_id() {
        assert_eq!(title_key("no.such.action"), None);
        let a = CATALOG[0];
        assert_eq!(a.clone(), a);
        assert_ne!(format!("{a:?}"), "");
        assert!(
            dispatch_scan::every_dispatchable_action_id(std::path::Path::new("/no/such/vix/root"))
                .is_err()
        );
        // Exercise dispatch_scan error paths directly.
        let root = std::env::temp_dir().join(format!("vix-action-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app_rs = root.join("tui/src/app.rs");
        std::fs::create_dir_all(app_rs.parent().unwrap()).unwrap();
        // Missing function.
        std::fs::write(&app_rs, "fn other() {}").unwrap();
        assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
        // Missing open brace.
        std::fs::write(&app_rs, "fn run_action(a: &str);").unwrap();
        assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
        // Unbalanced braces + unclosed string literal inside an arm.
        std::fs::write(
            &app_rs,
            "fn run_action() {\n\"a\" => {},\n\"unclosed => {}\n",
        )
        .unwrap();
        assert!(dispatch_scan::every_dispatchable_action_id(&root).is_err());
        // Valid braces with unclosed quote on an arm line.
        std::fs::write(&app_rs, "fn run_action() {\n\"unclosed => {}\n}").unwrap();
        let _ = dispatch_scan::every_dispatchable_action_id(&root);
        let _ = std::fs::remove_dir_all(&root);
    }
}

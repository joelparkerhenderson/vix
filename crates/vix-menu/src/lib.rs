//! Top menu bar with keyboard-navigable dropdowns (a dropdown plus up to two
//! nested submenu levels).
//!
//! Menu items carry an `action` string that `App::run_action` dispatches; the
//! command palette reuses the very same action names. Display text is stored as
//! an i18n key (see `locales/`) and translated at render time via [`Item::label`]
//! and [`MenuDef::title`], so the bar follows the active locale. An item may
//! instead open a nested submenu (e.g. View → Editor, Edit → Find).
//!
//! # Structure
//!
//! * The menu *data* is a tree of `const &[Item]` slices (one per dropdown or
//!   submenu, e.g. `FILE`, `TOOLS_INSERT_SQL`) wired together by
//!   parent entries whose `submenu` points at the child slice. Only the few menus whose contents are
//!   known at run time (View → Theme / Locale / Time Zone) are built in
//!   `build_menus` and leaked to `'static`, so every [`Item`] can stay `Copy`
//!   and hold `&'static` data.
//! * [`menus`] returns the cached bar; [`menus_without_ai`] is the same bar
//!   minus `ai.*` items (the runtime `ai = "off"` switch). A build that
//!   compiles a capability out installs [`set_action_filter`] so its leaves
//!   (and any menu left empty) disappear.
//! * [`Menu`] is the pure open/highlight state machine the host drives from
//!   key and mouse events: [`Menu::left`]/[`Menu::right`]/[`Menu::up`]/
//!   [`Menu::down`]/[`Menu::enter`]/[`Menu::type_ahead`]. It never runs an
//!   action itself; [`Menu::enter`] hands back the action id for the host.
//!   Rendering lives in the App shell's `src/ui.rs`, not here.
//!
//! # Invariants
//!
//! * Every leaf `action` must have exactly one `run_action` arm, and label
//!   keys must exist in `crates/vix-i18n/locales/*.yml`; tests in the App
//!   shell and `vix-action-catalog` guard both.
//! * Separators ([`SEPARATOR`]) are never selectable: all navigation helpers
//!   skip them.
//! * [`Menu`] indices always refer to [`Menu::defs`], which depends on
//!   [`Menu::ai_hidden`].
//!
//! The owning spec is `crates/vix-menu/spec/index.md`.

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

// Shared workspace i18n (see the vix_i18n crate).
#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// A single dropdown entry: a leaf action, a separator, or a submenu.
#[derive(Clone, Copy)]
pub struct Item {
    /// i18n key for the displayed label (e.g. `"menu.item.file.new"`).
    pub label: &'static str,
    /// Action identifier dispatched by `App::run_action` (e.g. `"file.new"`).
    /// Empty for separators and submenu parents.
    pub action: &'static str,
    /// Keyboard shortcut shown right-aligned; never translated.
    pub shortcut: &'static str,
    /// When set, selecting this item opens a nested submenu instead of running
    /// an action.
    pub submenu: Option<&'static [Item]>,
    /// Override for the label key `.help` is derived from (see
    /// [`Item::help`]). `None` (the common case) derives help from `label`
    /// itself; `Some(other_label)` shares another item's help translation --
    /// used by a handful of items that surface the very same action (and so
    /// the very same help text) at two menu locations (Run H, T527: Org →
    /// Roam's node commands are also reachable under Org → Node), so the
    /// sentence-length help string isn't duplicated per locale for both.
    help_key: Option<&'static str>,
    /// Whether the entry shows an on/off state (see [`Item::mark`]).
    mark: Option<Mark>,
}

/// How a dropdown entry shows the on/off state of the setting it changes
/// (`crates/vix-menu/spec`, "Check and radio items"). The host decides
/// whether the entry is on, by its action id; the menu only says which kind
/// of mark to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mark {
    /// An independent on/off toggle, drawn `[x]` or `[ ]`.
    Check,
    /// One of a set of mutually exclusive choices, drawn `(•)` or `( )`.
    Radio,
}

/// Sentinel `action` marking a non-selectable separator row in a dropdown.
pub const SEPARATOR: &str = "menu.separator";

impl Item {
    /// A leaf item that runs `action` when selected.
    const fn leaf(label: &'static str, action: &'static str, shortcut: &'static str) -> Item {
        Item {
            label,
            action,
            shortcut,
            submenu: None,
            help_key: None,
            mark: None,
        }
    }

    /// A leaf item whose hover-tooltip help text is shared with another
    /// item's translation, rather than its own `label.help`. See
    /// [`Item::help_key`].
    const fn leaf_shared_help(
        label: &'static str,
        action: &'static str,
        shortcut: &'static str,
        help_key: &'static str,
    ) -> Item {
        Item {
            label,
            action,
            shortcut,
            submenu: None,
            help_key: Some(help_key),
            mark: None,
        }
    }

    /// A leaf item for an on/off setting, drawn with a check mark showing
    /// whether it is on ([`Mark::Check`]).
    const fn check(label: &'static str, action: &'static str) -> Item {
        Item {
            mark: Some(Mark::Check),
            ..Item::leaf(label, action, "")
        }
    }

    /// A leaf item for one of a set of exclusive choices, drawn with a radio
    /// mark showing whether it is the chosen one ([`Mark::Radio`]).
    const fn radio(label: &'static str, action: &'static str) -> Item {
        Item {
            mark: Some(Mark::Radio),
            ..Item::leaf(label, action, "")
        }
    }

    /// An item that opens a nested submenu when selected.
    const fn sub(label: &'static str, items: &'static [Item]) -> Item {
        Item {
            label,
            action: "",
            shortcut: "",
            submenu: Some(items),
            help_key: None,
            mark: None,
        }
    }

    /// The label translated into the active locale.
    #[must_use]
    pub fn label(&self) -> String {
        t!(self.label).to_string()
    }

    /// Hover-tooltip help text for this entry, translated into the active locale.
    /// Derived by appending `.help` to `help_key` when set, else to the label
    /// key itself; `None` when no such key exists (see `help_text`, private).
    /// Separators never have help.
    #[must_use]
    pub fn help(&self) -> Option<String> {
        if self.is_separator() {
            return None;
        }
        help_text(self.help_key.unwrap_or(self.label))
    }

    /// Whether this entry is a separator (a non-selectable divider line).
    #[must_use]
    pub fn is_separator(&self) -> bool {
        self.action == SEPARATOR
    }

    /// The on/off mark this entry draws, if it changes a setting with a
    /// visible state (`None` for ordinary commands, submenus and separators).
    #[must_use]
    pub fn mark(&self) -> Option<Mark> {
        self.mark
    }

    /// Whether this entry opens a nested submenu.
    #[must_use]
    pub fn has_submenu(&self) -> bool {
        self.submenu.is_some()
    }
}

/// Optional hover-tooltip help text for a menu label `key`: the translation of
/// `"{key}.help"`, or `None` when no such key exists. rust-i18n returns the key
/// itself for a missing translation, so a result equal to the looked-up key means
/// "no help defined". Shared by [`Item::help`] and [`MenuDef::help`].
#[must_use]
// `t!` returns the key itself for a missing translation, hence the comparison
// below; this keeps help text optional per item without a separate registry.
fn help_text(key: &str) -> Option<String> {
    let help_key = format!("{key}.help");
    let text = t!(&help_key).to_string();
    if text == help_key { None } else { Some(text) }
}

/// A dropdown separator (divider line).
const SEP: Item = Item {
    label: "",
    action: SEPARATOR,
    shortcut: "",
    submenu: None,
    help_key: None,
    mark: None,
};

/// A top-level menu and its items.
pub struct MenuDef {
    /// i18n key for the menu name (e.g. `"menu.file"`).
    pub name: &'static str,
    /// The dropdown entries.
    pub items: &'static [Item],
}

impl MenuDef {
    /// The menu name translated into the active locale.
    #[must_use]
    pub fn title(&self) -> String {
        t!(self.name).to_string()
    }

    /// Hover-tooltip help text for this top-level menu, translated into the active
    /// locale. Derived from the name key by appending `.help`; `None` when no such
    /// key exists (see `help_text`, private).
    #[must_use]
    pub fn help(&self) -> Option<String> {
        help_text(self.name)
    }
}

/// The File menu: new/open (recent, large, remote), workspaces, save (as, all,
/// encodings), rename/revert/local history, and close.
const FILE: &[Item] = &[
    Item::leaf("menu.item.file.new", "file.new", "Ctrl N"),
    Item::leaf("menu.item.file.scratch", "file.scratch", ""),
    SEP,
    Item::leaf("menu.item.file.open", "file.open", "Ctrl O"),
    Item::leaf(
        "menu.item.file.open_recent",
        "file.open_recent",
        "Ctrl Shift O",
    ),
    Item::leaf("menu.item.file.open_large", "file.open_large", ""),
    Item::leaf("menu.item.file.switch_project", "file.switch_project", ""),
    Item::leaf("menu.item.file.open_remote", "file.open_remote", ""),
    Item::leaf(
        "menu.item.file.reconnect_remote",
        "file.reconnect_remote",
        "",
    ),
    Item::leaf("menu.item.file.trust_remote", "file.trust_remote", ""),
    Item::leaf("menu.item.file.insert", "file.insert_file", ""),
    SEP,
    Item::leaf("menu.item.file.workspace_open", "workspace.open", ""),
    Item::leaf("menu.item.file.workspace_save", "workspace.save", ""),
    Item::leaf(
        "menu.item.file.workspace_add_folder",
        "workspace.add_folder",
        "",
    ),
    SEP,
    Item::leaf("menu.item.file.save", "file.save", "Ctrl S"),
    Item::leaf("menu.item.file.save_as", "file.save_as", "Ctrl Shift S"),
    Item::leaf("menu.item.file.save_all", "file.save_all", ""),
    Item::leaf("menu.item.file.rename", "file.rename", ""),
    Item::leaf(
        "menu.item.file.edit_directory",
        "explorer.edit_directory",
        "",
    ),
    Item::leaf("menu.item.file.revert", "file.revert", ""),
    Item::leaf("menu.item.file.local_history", "file.local_history", ""),
    Item::leaf(
        "menu.item.file.local_history_label",
        "file.local_history_label",
        "",
    ),
    Item::leaf(
        "menu.item.file.reopen_with_encoding",
        "file.reopen_with_encoding",
        "",
    ),
    Item::leaf(
        "menu.item.file.save_with_encoding",
        "file.save_with_encoding",
        "",
    ),
    SEP,
    Item::leaf("menu.item.file.close", "file.close", "Ctrl W"),
    Item::leaf("menu.item.file.close_all", "file.close_all", "Ctrl Shift W"),
    Item::leaf(
        "menu.item.file.reopen_closed",
        "file.reopen_closed",
        "Ctrl Shift T",
    ),
];

/// Find-related items, grouped under Edit → Find.
///
/// Searching *files* and the *workspace* are not separate items: they are the
/// find dialog's own scope option (`Alt+I`, or the "In:" button), which carries
/// the query and toggles across instead of making the user retype them. Replace
/// is likewise a mode of the same dialog (`Alt+P`), not a second command. The
/// `search.workspace` / `search.workspace_replace` / `search.workspace_dock`
/// action ids still exist for key bindings and the command palette.
const EDIT_FIND: &[Item] = &[
    Item::leaf("menu.item.edit.find", "edit.find", "Ctrl F"),
    Item::leaf("menu.item.edit.find_next", "edit.find_next", "Ctrl G"),
    Item::leaf("menu.item.edit.find_prev", "edit.find_prev", "Ctrl Shift G"),
    Item::leaf(
        "menu.item.edit.find_selection",
        "search.next_selection",
        "Alt N",
    ),
    Item::leaf(
        "menu.item.edit.toggle_highlight",
        "toggle_highlight_search",
        "",
    ),
];

/// Align selected lines on a delimiter, grouped under Edit → Align.
const EDIT_ALIGN: &[Item] = &[
    Item::leaf("menu.item.edit.align.equals", "edit.align.equals", ""),
    Item::leaf("menu.item.edit.align.colon", "edit.align.colon", ""),
    Item::leaf("menu.item.edit.align.comma", "edit.align.comma", ""),
    Item::leaf("menu.item.edit.align.pipe", "edit.align.pipe", ""),
];

/// Surround the selection with a bracket/quote pair (add, or remove on repeat),
/// grouped under Edit → Surround.
const EDIT_SURROUND: &[Item] = &[
    Item::leaf("menu.item.edit.surround.paren", "edit.surround.paren", ""),
    Item::leaf(
        "menu.item.edit.surround.bracket",
        "edit.surround.bracket",
        "",
    ),
    Item::leaf("menu.item.edit.surround.brace", "edit.surround.brace", ""),
    Item::leaf("menu.item.edit.surround.angle", "edit.surround.angle", ""),
    Item::leaf(
        "menu.item.edit.surround.double_quote",
        "edit.surround.double_quote",
        "",
    ),
    Item::leaf(
        "menu.item.edit.surround.single_quote",
        "edit.surround.single_quote",
        "",
    ),
    Item::leaf(
        "menu.item.edit.surround.backtick",
        "edit.surround.backtick",
        "",
    ),
];

/// Delete the text unit at the cursor, grouped under Edit → Delete.
const EDIT_DELETE: &[Item] = &[
    Item::leaf(
        "menu.item.edit.delete.character",
        "edit.delete.character",
        "",
    ),
    Item::leaf("menu.item.edit.delete.word", "edit.delete.word", ""),
    Item::leaf("menu.item.edit.delete.sentence", "edit.delete.sentence", ""),
    Item::leaf(
        "menu.item.edit.delete.paragraph",
        "edit.delete.paragraph",
        "",
    ),
    Item::leaf("menu.item.edit.delete.section", "edit.delete.section", ""),
];

/// Swap the two units around the cursor, grouped under Edit → Transpose.
const EDIT_TRANSPOSE: &[Item] = &[
    Item::leaf("menu.item.edit.transpose_chars", "edit.transpose_chars", ""),
    Item::leaf("menu.item.edit.transpose_words", "edit.transpose_words", ""),
    Item::leaf("menu.item.edit.transpose_lines", "edit.transpose_lines", ""),
    Item::leaf(
        "menu.item.edit.transpose_sentences",
        "edit.transpose_sentences",
        "",
    ),
    Item::leaf(
        "menu.item.edit.transpose_paragraphs",
        "edit.transpose_paragraphs",
        "",
    ),
    Item::leaf(
        "menu.item.edit.transpose_sections",
        "edit.transpose_sections",
        "",
    ),
];

/// The Edit menu: undo/redo, clipboard, find/replace, selection, line and case
/// operations, macros, and the structured-editor modes, mostly via submenus.
const EDIT: &[Item] = &[
    Item::leaf("menu.item.edit.undo", "edit.undo", "Ctrl Z"),
    Item::leaf("menu.item.edit.redo", "edit.redo", "Ctrl Shift Z"),
    Item::leaf("menu.item.edit.undo_branch", "edit.undo_branch", ""),
    Item::leaf("menu.item.edit.undo_tree", "edit.undo_tree", ""),
    SEP,
    Item::leaf("menu.item.edit.cut", "edit.cut", "Ctrl X"),
    Item::leaf("menu.item.edit.copy", "edit.copy", "Ctrl C"),
    Item::leaf("menu.item.edit.paste", "edit.paste", "Ctrl V"),
    Item::leaf(
        "menu.item.edit.paste_from_history",
        "edit.paste_from_history",
        "",
    ),
    SEP,
    Item::sub("menu.item.edit.find_menu", EDIT_FIND),
    Item::leaf(
        "menu.item.edit.structural_replace",
        "edit.structural_replace",
        "",
    ),
    Item::leaf(
        "menu.item.edit.structural_replace_workspace",
        "edit.structural_replace_workspace",
        "",
    ),
    Item::sub("menu.item.edit.select_menu", EDIT_SELECT),
    Item::sub("menu.item.edit.lines_menu", EDIT_MOVE),
    Item::sub("menu.item.edit.surround_menu", EDIT_SURROUND),
    Item::sub("menu.item.edit.align_menu", EDIT_ALIGN),
    Item::sub("menu.item.edit.mode", EDIT_MODE),
    SEP,
    Item::leaf(
        "menu.item.edit.toggle_comment",
        "edit.toggle_comment",
        "Ctrl /",
    ),
    Item::leaf("menu.item.edit.comment_banner", "edit.comment_banner", ""),
    Item::leaf("menu.item.edit.emmet_expand", "edit.emmet_expand", ""),
    Item::leaf("menu.item.edit.toggle_value", "edit.toggle_value", ""),
    Item::sub("menu.item.edit.delete_menu", EDIT_DELETE),
    Item::sub("menu.item.edit.transpose_menu", EDIT_TRANSPOSE),
    Item::leaf("menu.item.edit.wrap", "edit.wrap", ""),
    Item::leaf(
        "menu.item.edit.increment_number",
        "edit.increment_number",
        "",
    ),
    Item::leaf(
        "menu.item.edit.decrement_number",
        "edit.decrement_number",
        "",
    ),
    SEP,
    Item::sub("menu.item.edit.macro", EDIT_MACRO),
];

/// Keyboard-macro commands, grouped under Edit → Macro.
const EDIT_MACRO: &[Item] = &[
    Item::leaf("menu.item.edit.record_macro", "macro.record", ""),
    Item::leaf("menu.item.edit.play_macro", "macro.play", ""),
    Item::leaf("menu.item.edit.save_macro", "macro.save", ""),
    Item::leaf("menu.item.edit.play_saved_macro", "macro.play_saved", ""),
];

/// Bookmark commands, grouped under Go → Bookmarks.
const GO_BOOKMARKS: &[Item] = &[
    Item::leaf("menu.item.edit.bookmark_toggle", "bookmark.toggle", ""),
    Item::leaf("menu.item.edit.bookmark_next", "bookmark.next", ""),
    Item::leaf("menu.item.edit.bookmark_prev", "bookmark.prev", ""),
    Item::leaf("menu.item.edit.bookmark_list", "bookmark.list", ""),
    Item::leaf(
        "menu.item.edit.bookmark_toggle_mnemonic",
        "bookmark.toggle_mnemonic",
        "",
    ),
    Item::leaf(
        "menu.item.edit.bookmark_goto_mnemonic",
        "bookmark.goto_mnemonic",
        "",
    ),
];

/// Go → Word: start/end/next/previous/Nth word.
const GO_WORD: &[Item] = &[
    Item::leaf("menu.go.start", "nav.word_start", ""),
    Item::leaf("menu.go.end", "nav.word_end", ""),
    Item::leaf("menu.go.next", "nav.word_next", ""),
    Item::leaf("menu.go.previous", "nav.word_prev", ""),
    Item::leaf("menu.go.number", "nav.goto_word", ""),
];

/// Go → Sentence: start/end/next/previous/Nth sentence.
const GO_SENTENCE: &[Item] = &[
    Item::leaf("menu.go.start", "nav.sentence_start", ""),
    Item::leaf("menu.go.end", "nav.sentence_end", ""),
    Item::leaf("menu.go.next", "nav.sentence_next", ""),
    Item::leaf("menu.go.previous", "nav.sentence_prev", ""),
    Item::leaf("menu.go.number", "nav.goto_sentence", ""),
];

/// Go → Line: start/end/next/previous/Nth line.
const GO_LINE: &[Item] = &[
    Item::leaf("menu.go.start", "edit.line_start", ""),
    Item::leaf("menu.go.end", "edit.line_end", ""),
    Item::leaf("menu.go.next", "nav.line_next", ""),
    Item::leaf("menu.go.previous", "nav.line_prev", ""),
    Item::leaf("menu.go.number", "nav.goto_line", ""),
];

/// Go → Paragraph: start/end/next/previous/Nth paragraph.
const GO_PARAGRAPH: &[Item] = &[
    Item::leaf("menu.go.start", "edit.para_start", ""),
    Item::leaf("menu.go.end", "edit.para_end", ""),
    Item::leaf("menu.go.next", "nav.para_next", ""),
    Item::leaf("menu.go.previous", "nav.para_prev", ""),
    Item::leaf("menu.go.number", "nav.goto_paragraph", ""),
];

/// Go → Section: start/end/next/previous/Nth section.
const GO_SECTION: &[Item] = &[
    Item::leaf("menu.go.start", "edit.section_start", ""),
    Item::leaf("menu.go.end", "edit.section_end", ""),
    Item::leaf("menu.go.next", "nav.section_next", ""),
    Item::leaf("menu.go.previous", "nav.section_prev", ""),
    Item::leaf("menu.go.number", "nav.goto_section", ""),
];

/// Go → Function: next/previous function by Tree-sitter textobject (T616).
const GO_FUNCTION: &[Item] = &[
    Item::leaf_shared_help(
        "menu.go.next",
        "nav.next_function",
        "",
        "menu.go.next_function",
    ),
    Item::leaf_shared_help(
        "menu.go.previous",
        "nav.prev_function",
        "",
        "menu.go.prev_function",
    ),
];

/// Go → Class: next/previous class-like type by Tree-sitter textobject (T616).
const GO_CLASS: &[Item] = &[
    Item::leaf_shared_help("menu.go.next", "nav.next_class", "", "menu.go.next_class"),
    Item::leaf_shared_help(
        "menu.go.previous",
        "nav.prev_class",
        "",
        "menu.go.prev_class",
    ),
];

/// Go → File: start/end of the buffer.
const GO_FILE: &[Item] = &[
    Item::leaf("menu.go.start", "edit.go_first", ""),
    Item::leaf("menu.go.end", "edit.go_last", ""),
];

/// The top-level Go menu (promoted from Edit → Go), placed after View.
const GO: &[Item] = &[
    Item::leaf("menu.go.search_everywhere", "nav.search_everywhere", ""),
    SEP,
    Item::leaf("menu.go.symbol", "nav.goto_symbol", ""),
    Item::leaf("menu.go.declaration", "nav.goto_declaration", ""),
    Item::leaf("menu.go.implementations", "nav.goto_implementation", ""),
    Item::leaf("menu.go.references", "lsp.references", ""),
    SEP,
    Item::leaf("menu.go.next_issue", "nav.next_issue", ""),
    Item::leaf("menu.go.prev_issue", "nav.prev_issue", ""),
    Item::leaf("menu.go.next_error", "go.next_error", ""),
    Item::leaf("menu.go.prev_error", "go.prev_error", ""),
    SEP,
    Item::leaf("menu.go.next_change", "git.diff_next", ""),
    Item::leaf("menu.go.prev_change", "git.diff_prev", ""),
    SEP,
    Item::leaf(
        "menu.item.edit.recent_locations",
        "nav.recent_locations",
        "",
    ),
    Item::leaf("menu.go.jump", "nav.jump", ""),
    Item::sub("menu.go.bookmarks", GO_BOOKMARKS),
    SEP,
    Item::sub("menu.go.line", GO_LINE),
    Item::sub("menu.go.word", GO_WORD),
    Item::sub("menu.go.sentence", GO_SENTENCE),
    Item::sub("menu.go.paragraph", GO_PARAGRAPH),
    Item::sub("menu.go.section", GO_SECTION),
    Item::sub("menu.go.function", GO_FUNCTION),
    Item::sub("menu.go.class", GO_CLASS),
    Item::sub("menu.go.file", GO_FILE),
    SEP,
    Item::leaf("menu.go.matching_tag", "nav.matching_tag", ""),
    Item::leaf("menu.go.percent", "nav.goto_percent", ""),
    Item::leaf("menu.go.byte", "nav.goto_byte", ""),
];

/// Line operations (move, duplicate, join, sort, dedupe, trim, pipe through a
/// command, line endings), grouped under Edit → Lines. The `EDIT_MOVE` name is
/// historical: it began as just the move-line pair.
const EDIT_MOVE: &[Item] = &[
    Item::leaf("menu.item.edit.move_up", "edit.move_line_up", "Alt ↑"),
    Item::leaf("menu.item.edit.move_down", "edit.move_line_down", "Alt ↓"),
    SEP,
    Item::leaf("menu.item.edit.duplicate", "edit.duplicate_line", ""),
    Item::leaf("menu.item.edit.join", "edit.join_lines", ""),
    SEP,
    Item::leaf("menu.item.edit.sort", "edit.sort_lines", ""),
    Item::leaf("menu.item.edit.sort_unique", "edit.sort_unique", ""),
    Item::leaf("menu.item.edit.shuffle", "edit.shuffle", ""),
    Item::leaf("menu.item.edit.reverse", "edit.reverse_lines", ""),
    Item::leaf("menu.item.edit.dedupe", "edit.remove_duplicate_lines", ""),
    Item::leaf(
        "menu.item.edit.squeeze_blank_lines",
        "edit.squeeze_blank_lines",
        "",
    ),
    Item::leaf("menu.item.edit.trim", "edit.trim_trailing_whitespace", ""),
    Item::leaf("menu.item.edit.cleanup_code", "edit.cleanup_code", ""),
    SEP,
    Item::leaf("menu.item.edit.pipe_selection", "edit.pipe_selection", ""),
    Item::leaf(
        "menu.item.edit.insert_command_output",
        "edit.insert_command_output",
        "",
    ),
    SEP,
    Item::sub("menu.item.edit.eol_menu", EDIT_EOL),
];

/// Side-by-side Compare Files (T660), grouped under Tools → Compare.
const TOOLS_COMPARE: &[Item] = &[
    Item::leaf("menu.item.tools.diff", "tools.diff", ""),
    SEP,
    Item::leaf("menu.item.diff.next", "diff.next", ""),
    Item::leaf("menu.item.diff.prev", "diff.prev", ""),
    Item::leaf("menu.item.diff.copy_to_left", "diff.copy_to_left", ""),
    Item::leaf("menu.item.diff.copy_to_right", "diff.copy_to_right", ""),
    SEP,
    Item::leaf("menu.item.diff.unified", "diff.unified", ""),
    Item::leaf("menu.item.diff.close", "diff.close", ""),
];

/// Line-ending conversion, grouped under Edit → Lines → Line Endings.
const EDIT_EOL: &[Item] = &[
    Item::leaf("menu.item.edit.eol_lf", "edit.eol_lf", ""),
    Item::leaf("menu.item.edit.eol_crlf", "edit.eol_crlf", ""),
];

/// Selection commands, grouped under Edit → Select.
const EDIT_SELECT: &[Item] = &[
    Item::leaf(
        "menu.item.edit.select_more",
        "edit.select_more",
        "Ctrl Shift →",
    ),
    Item::leaf(
        "menu.item.edit.select_less",
        "edit.select_less",
        "Ctrl Shift ←",
    ),
    SEP,
    Item::leaf("menu.item.edit.select_line", "edit.select_line", ""),
    Item::leaf(
        "menu.item.edit.select_paragraph",
        "edit.select_paragraph",
        "",
    ),
    Item::leaf("menu.item.edit.select_section", "edit.select_section", ""),
    SEP,
    Item::leaf(
        "menu.item.edit.select_function_inside",
        "edit.select_function_inside",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_function_around",
        "edit.select_function_around",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_class_inside",
        "edit.select_class_inside",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_class_around",
        "edit.select_class_around",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_parameter_inside",
        "edit.select_parameter_inside",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_parameter_around",
        "edit.select_parameter_around",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.edit.select_all_occurrences",
        "edit.select_all_occurrences",
        "",
    ),
    Item::leaf(
        "menu.item.edit.column_select_up",
        "edit.column_select_up",
        "Alt Shift ↑",
    ),
    Item::leaf(
        "menu.item.edit.column_select_down",
        "edit.column_select_down",
        "Alt Shift ↓",
    ),
    Item::leaf(
        "menu.item.edit.split_selection_into_lines",
        "edit.split_selection_into_lines",
        "",
    ),
    Item::leaf(
        "menu.item.edit.select_regex_in_selection",
        "edit.select_regex_in_selection",
        "",
    ),
    Item::leaf("menu.item.edit.select_all", "edit.select_all", "Ctrl A"),
];

/// Type-specific edit surfaces, grouped under Edit → Mode. Each opens the active
/// buffer in a structured editor overlay.
const EDIT_MODE: &[Item] = &[
    Item::leaf("menu.item.edit.mode.table", "tools.edit_table", ""),
    Item::leaf("menu.item.edit.mode.outline", "tools.edit_outline", ""),
    Item::leaf("menu.item.edit.mode.json", "tools.edit_json", ""),
    Item::leaf("menu.item.edit.mode.yaml", "tools.edit_yaml", ""),
    Item::leaf("menu.item.edit.mode.bytes", "tools.edit_bytes", ""),
    Item::leaf("menu.item.edit.mode.sql", "tools.edit_sql", ""),
    Item::leaf("menu.item.edit.mode.notebook", "tools.edit_notebook", ""),
];

/// Case transforms applied to the selection, grouped under Edit → Case.
const EDIT_CASE: &[Item] = &[
    Item::leaf("menu.item.edit.case_upper", "edit.case_upper", ""),
    Item::leaf("menu.item.edit.case_lower", "edit.case_lower", ""),
    Item::leaf("menu.item.edit.case_title", "edit.case_title", ""),
    Item::leaf("menu.item.edit.case_kebab", "edit.case_kebab", ""),
    Item::leaf("menu.item.edit.case_snake", "edit.case_snake", ""),
    Item::leaf("menu.item.edit.case_camel", "edit.case_camel", ""),
    Item::leaf("menu.item.edit.case_pascal", "edit.case_pascal", ""),
];

/// Editor split commands, grouped under View → Split.
const VIEW_SPLIT: &[Item] = &[
    Item::leaf(
        "menu.item.view.split_horizontal",
        "view.split_horizontal",
        "",
    ),
    Item::leaf("menu.item.view.split_vertical", "view.split_vertical", ""),
    SEP,
    Item::leaf(
        "menu.item.view.focus_other_pane",
        "view.focus_other_pane",
        "F6",
    ),
    Item::leaf("menu.item.view.unsplit", "view.unsplit", ""),
];

/// Dock/status-bar visibility toggles, grouped under View → Layout.
const VIEW_LAYOUT: &[Item] = &[
    Item::leaf("menu.item.view.left_dock", "view.left_dock", "Ctrl B"),
    Item::leaf("menu.item.view.right_dock", "view.right_dock", ""),
    Item::leaf("menu.item.view.bottom_dock", "view.bottom_dock", ""),
    Item::leaf("menu.item.view.status_bar", "view.status_bar", ""),
    Item::leaf("menu.item.view.breadcrumbs", "view.breadcrumbs", ""),
    Item::leaf("menu.item.view.outline_dock", "view.outline_dock", ""),
    Item::leaf("menu.item.view.zen", "view.zen", ""),
    SEP,
    // Keyboard paths for the dock resizing a mouse drag does (spec/accessibility).
    Item::leaf("menu.item.view.grow_panel", "view.grow_panel", ""),
    Item::leaf("menu.item.view.shrink_panel", "view.shrink_panel", ""),
];

/// Accessibility settings (`spec/accessibility`), under View → Accessibility:
/// the same keys `config.toml` takes, changed in place.
const VIEW_ACCESSIBILITY: &[Item] = &[
    Item::check("menu.item.view.screen_reader", "view.screen_reader_toggle"),
    Item::sub("menu.item.view.terminal_cursor", VIEW_TERMINAL_CURSOR),
    SEP,
    Item::leaf(
        "menu.item.view.theme_high_contrast",
        "view.theme_high_contrast",
        "",
    ),
];

/// The `terminal_cursor` modes, under View → Accessibility → Terminal Cursor.
const VIEW_TERMINAL_CURSOR: &[Item] = &[
    Item::radio(
        "menu.item.view.terminal_cursor_follow",
        "view.terminal_cursor_follow",
    ),
    Item::radio(
        "menu.item.view.terminal_cursor_steady",
        "view.terminal_cursor_steady",
    ),
    Item::radio(
        "menu.item.view.terminal_cursor_hidden",
        "view.terminal_cursor_hidden",
    ),
];

/// Terminal font-zoom commands, grouped under View → Zoom. Best-effort: works on
/// terminals that honor a font-resize escape (xterm/urxvt); others zoom via their
/// own keybindings.
const VIEW_ZOOM: &[Item] = &[
    Item::leaf("menu.item.view.zoom_in", "view.zoom_in", ""),
    Item::leaf("menu.item.view.zoom_out", "view.zoom_out", ""),
    Item::leaf("menu.item.view.zoom_reset", "view.zoom_reset", ""),
];

/// Editor display toggles, grouped under View → Editor.
const VIEW_EDITOR: &[Item] = &[
    Item::leaf("menu.item.view.line_numbers", "view.line_numbers", ""),
    Item::leaf(
        "menu.item.view.relative_line_numbers",
        "view.relative_line_numbers",
        "",
    ),
    Item::leaf("menu.item.view.read_only", "view.read_only", ""),
    Item::leaf("menu.item.view.whitespace", "view.whitespace", ""),
    Item::leaf("menu.item.view.scrollbar", "view.scrollbar", ""),
    Item::leaf("menu.item.view.soft_wrap", "view.soft_wrap", ""),
    Item::leaf("menu.item.view.overwrite", "toggle_overwrite_mode", ""),
    Item::leaf("menu.item.view.ruler", "toggle_ruler", ""),
    SEP,
    Item::leaf("menu.item.view.fold_toggle", "editor.fold_toggle", ""),
    Item::leaf("menu.item.view.fold", "editor.fold", ""),
    Item::leaf("menu.item.view.unfold", "editor.unfold", ""),
    Item::leaf("menu.item.view.fold_all", "editor.fold_all", ""),
    Item::leaf("menu.item.view.unfold_all", "editor.unfold_all", ""),
    SEP,
    Item::leaf("menu.item.view.inlay_hints", "view.inlay_hints", ""),
    Item::leaf("menu.item.view.code_lens", "view.code_lens", ""),
    Item::leaf("menu.item.view.sticky_scroll", "view.sticky_scroll", ""),
    Item::leaf("menu.item.view.minimap", "view.minimap", ""),
    Item::leaf("menu.item.view.highlight_word", "view.highlight_word", ""),
    Item::leaf("menu.item.view.spellcheck", "view.spellcheck", ""),
    SEP,
    Item::leaf("menu.item.view.auto_pair", "view.auto_pair", ""),
    Item::leaf(
        "menu.item.view.rainbow_brackets",
        "view.rainbow_brackets",
        "",
    ),
    Item::leaf("menu.item.view.trim_on_save", "view.trim_on_save", ""),
    Item::leaf(
        "menu.item.view.final_newline_on_save",
        "view.final_newline_on_save",
        "",
    ),
    Item::leaf("menu.item.view.format_on_save", "view.format_on_save", ""),
    Item::leaf("menu.item.view.format_on_type", "view.format_on_type", ""),
    Item::leaf("menu.item.view.auto_save", "view.auto_save", ""),
    SEP,
    Item::leaf("menu.item.view.next_tab", "tab.next", "Ctrl Tab"),
    Item::leaf("menu.item.view.prev_tab", "tab.prev", "Ctrl Shift Tab"),
];

/// Keyboard navigation styles, grouped under View → Keymap. The labels are the
/// proper-noun keymap names (not translated); the actions carry the keymap id
/// after `view.keymap:`. Kept in sync with `vix_keymap_model::KEYMAPS` (a unit
/// test guards the ids).
const VIEW_KEYMAP: &[Item] = &[
    Item::leaf("menu.name.apple", "view.keymap:apple", ""),
    Item::leaf("menu.name.vscode_macos", "view.keymap:vscode-macos", ""),
    Item::leaf("menu.name.vscode_win", "view.keymap:vscode-windows", ""),
    Item::leaf("menu.name.emacs", "view.keymap:emacs", ""),
    Item::leaf("menu.name.vim", "view.keymap:vi", ""),
    Item::leaf("menu.name.spacemacs", "view.keymap:spacemacs", ""),
    Item::leaf("menu.name.intellij_mac", "view.keymap:intellij-macos", ""),
    Item::leaf("menu.name.intellij_win", "view.keymap:intellij-windows", ""),
    Item::leaf("menu.name.eclipse", "view.keymap:eclipse", ""),
    Item::leaf("menu.name.sublime", "view.keymap:sublime", ""),
    Item::leaf("menu.name.zed", "view.keymap:zed", ""),
    Item::leaf("menu.name.fresh", "view.keymap:fresh", ""),
    Item::leaf("menu.name.ttt", "view.keymap:ttt", ""),
    Item::leaf("menu.name.helix", "view.keymap:helix", ""),
];

/// The Vix (application) menu: About, License, Website.
const VIX: &[Item] = &[
    Item::leaf("menu.item.vix.about", "vix.about", ""),
    Item::leaf("menu.item.vix.license", "vix.license", ""),
    Item::leaf("menu.item.vix.website", "vix.website", ""),
    Item::leaf("menu.item.vix.email", "vix.email", ""),
    SEP,
    Item::leaf("menu.item.vix.keybindings", "keybindings.editor", ""),
    Item::leaf("menu.item.vix.settings", "vix.settings", ""),
    Item::leaf("menu.item.vix.reload_settings", "vix.reload_settings", ""),
    Item::leaf("menu.item.vix.export_settings", "vix.export_settings", ""),
    Item::leaf("menu.item.vix.import_settings", "vix.import_settings", ""),
    Item::leaf("menu.item.vix.plugins", "script.plugins", ""),
    SEP,
    Item::leaf("menu.item.file.quit", "file.quit", "Ctrl Q"),
];

/// UUID versions, grouped under Tools → Insert → UUID. Labels are the bare
/// version digit (RFC 4122 / RFC 9562 v1–v8).
const TOOLS_INSERT_UUID: &[Item] = &[
    Item::leaf("menu.item.tools.insert.uuid.v1", "tools.insert.uuid.v1", ""),
    Item::leaf("menu.item.tools.insert.uuid.v2", "tools.insert.uuid.v2", ""),
    Item::leaf("menu.item.tools.insert.uuid.v3", "tools.insert.uuid.v3", ""),
    Item::leaf("menu.item.tools.insert.uuid.v4", "tools.insert.uuid.v4", ""),
    Item::leaf("menu.item.tools.insert.uuid.v5", "tools.insert.uuid.v5", ""),
    Item::leaf("menu.item.tools.insert.uuid.v6", "tools.insert.uuid.v6", ""),
    Item::leaf("menu.item.tools.insert.uuid.v7", "tools.insert.uuid.v7", ""),
    Item::leaf("menu.item.tools.insert.uuid.v8", "tools.insert.uuid.v8", ""),
];

/// ZID sizes, grouped under Tools → Insert → ZID. Labels show the bit width
/// and the resulting hex length.
const TOOLS_INSERT_ZID: &[Item] = &[
    Item::leaf("menu.item.tools.insert.zid.128", "tools.insert.zid.128", ""),
    Item::leaf("menu.item.tools.insert.zid.256", "tools.insert.zid.256", ""),
    Item::leaf("menu.item.tools.insert.zid.512", "tools.insert.zid.512", ""),
];

/// HTML snippets, grouped under Tools → Insert → HTML. Each inserts a small HTML
/// template at the cursor. The item labels are shared with the Markdown submenu
/// (same display text), so they reuse the `…insert.markdown.*` label keys.
const TOOLS_INSERT_HTML: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.markdown.headline1",
        "tools.insert.html.headline1",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.headline2",
        "tools.insert.html.headline2",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.headline3",
        "tools.insert.html.headline3",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.link",
        "tools.insert.html.link",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.list",
        "tools.insert.html.list",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.table",
        "tools.insert.html.table",
        "",
    ),
];

/// Markdown snippets, grouped under Tools → Insert → Markdown. Each inserts a
/// small Markdown template at the cursor.
const TOOLS_INSERT_MARKDOWN: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.markdown.headline1",
        "tools.insert.markdown.headline1",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.headline2",
        "tools.insert.markdown.headline2",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.headline3",
        "tools.insert.markdown.headline3",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.link",
        "tools.insert.markdown.link",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.list",
        "tools.insert.markdown.list",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.table",
        "tools.insert.markdown.table",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.markdown.todos",
        "tools.insert.markdown.todos",
        "",
    ),
];

/// Lorem ipsum placeholder snippets, grouped under Tools → Insert → Lorem ipsum.
const TOOLS_INSERT_LOREM: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.lorem.words",
        "tools.insert.lorem.words",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.lorem.sentence",
        "tools.insert.lorem.sentence",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.lorem.paragraph",
        "tools.insert.lorem.paragraph",
        "",
    ),
];

/// Date/time presets, grouped under Tools → Insert → Date/Time. Each inserts the
/// current local time formatted to the named standard.
const TOOLS_INSERT_DATETIME: &[Item] = &[
    Item::leaf("menu.name.iso8601", "tools.insert.datetime.iso8601", ""),
    Item::leaf("menu.name.rfc3339", "tools.insert.datetime.rfc3339", ""),
    Item::leaf(
        "menu.item.tools.insert.datetime.epoch",
        "tools.insert.datetime.epoch",
        "",
    ),
];

/// SQL (`PostgreSQL`) snippets, grouped under Tools → Insert → SQL. Each inserts a
/// ready-to-edit statement at the cursor.
const TOOLS_INSERT_SQL: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.sql.alter_role",
        "tools.insert.sql.alter_role",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.create_extension",
        "tools.insert.sql.create_extension",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.create_function",
        "tools.insert.sql.create_function",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.create_user",
        "tools.insert.sql.create_user",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.grant_create",
        "tools.insert.sql.grant_create",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.grant_usage",
        "tools.insert.sql.grant_usage",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.sql.create_table",
        "tools.insert.sql.create_table",
        "",
    ),
];

/// Org/LaTeX markup snippets, grouped under Tools → Insert → LaTeX. Each inserts
/// a ready-to-edit construct at the cursor.
const TOOLS_INSERT_LATEX: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.latex.headline",
        "tools.insert.latex.headline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.subheadline",
        "tools.insert.latex.subheadline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.link",
        "tools.insert.latex.link",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.bold",
        "tools.insert.latex.bold",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.italic",
        "tools.insert.latex.italic",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.underline",
        "tools.insert.latex.underline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.table",
        "tools.insert.latex.table",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.deadline",
        "tools.insert.latex.deadline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.scheduled",
        "tools.insert.latex.scheduled",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.time_range",
        "tools.insert.latex.time_range",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.timestamp",
        "tools.insert.latex.timestamp",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.timestamp_repeater",
        "tools.insert.latex.timestamp_repeater",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.quote",
        "tools.insert.latex.quote",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.verse",
        "tools.insert.latex.verse",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.center",
        "tools.insert.latex.center",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.latex.drawer",
        "tools.insert.latex.drawer",
        "",
    ),
];

/// Org-mode snippets, grouped under Tools → Insert → Org.
const TOOLS_INSERT_ORG: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.org.title",
        "tools.insert.org.title",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.author",
        "tools.insert.org.author",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.headline",
        "tools.insert.org.headline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.subheadline",
        "tools.insert.org.subheadline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.link",
        "tools.insert.org.link",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.image",
        "tools.insert.org.image",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.list",
        "tools.insert.org.list",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.ordered_list",
        "tools.insert.org.ordered_list",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.check_list",
        "tools.insert.org.check_list",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.table",
        "tools.insert.org.table",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.todo",
        "tools.insert.org.todo",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.done",
        "tools.insert.org.done",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.deadline",
        "tools.insert.org.deadline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.scheduled",
        "tools.insert.org.scheduled",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.time_range",
        "tools.insert.org.time_range",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.timestamp",
        "tools.insert.org.timestamp",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.timestamp_repeater",
        "tools.insert.org.timestamp_repeater",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.drawer",
        "tools.insert.org.drawer",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.org.properties",
        "tools.insert.org.properties",
        "",
    ),
    SEP,
    // Inline emphasis markers (formerly the "Markers" submenu). Each toggles the
    // marker character(s) around the selection. Menus are three levels deep, so
    // these live directly inside Org rather than as a fourth-level submenu.
    Item::leaf(
        "menu.item.tools.insert.marker.tag",
        "tools.insert.marker.tag",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.bold",
        "tools.insert.marker.bold",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.italic",
        "tools.insert.marker.italic",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.underline",
        "tools.insert.marker.underline",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.strikethrough",
        "tools.insert.marker.strikethrough",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.code",
        "tools.insert.marker.code",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.marker.verbatim",
        "tools.insert.marker.verbatim",
        "",
    ),
];

/// Org block constructs, grouped under Tools → Insert → Begin-End. Each toggles a
/// `#+BEGIN_…`/`#+END_…` block around the selection.
const TOOLS_INSERT_BLOCK: &[Item] = &[
    Item::leaf(
        "menu.item.tools.insert.block.comment",
        "tools.insert.block.comment",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.block.center",
        "tools.insert.block.center",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.block.quote",
        "tools.insert.block.quote",
        "",
    ),
    Item::leaf(
        "menu.item.tools.insert.block.verse",
        "tools.insert.block.verse",
        "",
    ),
];

/// Insert helpers, grouped under Tools → Insert: one submenu per snippet family.
const TOOLS_INSERT: &[Item] = &[
    Item::sub("menu.item.tools.insert.uuid", TOOLS_INSERT_UUID),
    Item::sub("menu.item.tools.insert.zid", TOOLS_INSERT_ZID),
    Item::sub("menu.name.html", TOOLS_INSERT_HTML),
    Item::sub("menu.item.tools.insert.markdown", TOOLS_INSERT_MARKDOWN),
    Item::sub("menu.name.sql", TOOLS_INSERT_SQL),
    Item::sub("menu.name.latex", TOOLS_INSERT_LATEX),
    Item::sub("menu.name.org", TOOLS_INSERT_ORG),
    Item::sub("menu.item.tools.insert.block", TOOLS_INSERT_BLOCK),
    Item::sub("menu.name.lorem", TOOLS_INSERT_LOREM),
    Item::sub("menu.item.tools.insert.datetime", TOOLS_INSERT_DATETIME),
];

/// Checksum digests, grouped under Tools → Checksum. Each replaces the selection
/// (or whole buffer) with its hex digest.
const TOOLS_CHECKSUM: &[Item] = &[
    Item::leaf(
        "menu.item.tools.checksum.sha256",
        "tools.checksum.sha256",
        "",
    ),
    Item::leaf(
        "menu.item.tools.checksum.sha512",
        "tools.checksum.sha512",
        "",
    ),
    Item::leaf("menu.name.md5", "tools.checksum.md5", ""),
    Item::leaf("menu.name.crc32", "tools.checksum.crc32", ""),
];

/// User `.rhai` scripting (`crates/vix-script/spec/index.md`). Two static
/// leaves, not a dynamic per-script list: `Run…` opens a chooser overlay
/// (built fresh each time from whatever is currently loaded) rather than the
/// menu itself growing an item per script command.
const TOOLS_SCRIPTS: &[Item] = &[
    Item::leaf("menu.item.tools.scripts.run", "script.run", ""),
    Item::leaf("menu.item.tools.scripts.reload", "script.reload", ""),
];

// Tools → Convert: each entry converts the selection (or whole buffer). Format
// names (CSV/TSV/JSON/…) route through shared `menu.name.*` keys that hold the
// (locale-neutral) name; only Encode/Decode carry descriptive translations.
const TOOLS_CONVERT_BASE64: &[Item] = &[
    Item::leaf(
        "menu.item.tools.convert.encode",
        "tools.convert.base64.encode",
        "",
    ),
    Item::leaf(
        "menu.item.tools.convert.decode",
        "tools.convert.base64.decode",
        "",
    ),
];
const TOOLS_CONVERT_URL: &[Item] = &[
    Item::leaf(
        "menu.item.tools.convert.encode",
        "tools.convert.url.encode",
        "",
    ),
    Item::leaf(
        "menu.item.tools.convert.decode",
        "tools.convert.url.decode",
        "",
    ),
];
const TOOLS_CONVERT_CSV: &[Item] = &[
    Item::leaf("menu.name.json", "tools.convert.csv.json", ""),
    Item::leaf("menu.name.tsv", "tools.convert.csv.tsv", ""),
];
const TOOLS_CONVERT_TSV: &[Item] = &[
    Item::leaf("menu.name.csv", "tools.convert.tsv.csv", ""),
    Item::leaf("menu.name.json", "tools.convert.tsv.json", ""),
];
const TOOLS_CONVERT_JSON: &[Item] = &[
    Item::leaf("menu.name.csv", "tools.convert.json.csv", ""),
    Item::leaf("menu.name.tsv", "tools.convert.json.tsv", ""),
    Item::leaf("menu.name.yaml", "tools.convert.json.yaml", ""),
    Item::leaf("menu.name.toml", "tools.convert.json.toml", ""),
];
const TOOLS_CONVERT_TOML: &[Item] = &[Item::leaf("menu.name.json", "tools.convert.toml.json", "")];
const TOOLS_CONVERT_YAML: &[Item] = &[Item::leaf("menu.name.json", "tools.convert.yaml.json", "")];
const TOOLS_CONVERT_NUMBER: &[Item] = &[
    Item::leaf("menu.name.dec", "tools.convert.number.dec", ""),
    Item::leaf("menu.name.hex", "tools.convert.number.hex", ""),
    Item::leaf("menu.name.bin", "tools.convert.number.bin", ""),
    Item::leaf("menu.name.oct", "tools.convert.number.oct", ""),
];
const TOOLS_CONVERT_HTML: &[Item] = &[Item::leaf(
    "menu.name.markdown",
    "tools.convert.html.markdown",
    "",
)];
const TOOLS_CONVERT_MARKDOWN: &[Item] = &[Item::leaf(
    "menu.name.html",
    "tools.convert.markdown.html",
    "",
)];

/// ditaa ASCII-art shapes, grouped under Tools → Draw. Each inserts an ASCII
/// diagram fragment at the cursor (see <https://ditaa.sourceforge.net/>).
const TOOLS_DRAW: &[Item] = &[
    Item::leaf("menu.item.tools.draw.rectangle", "tools.draw.rectangle", ""),
    Item::leaf("menu.item.tools.draw.rounded", "tools.draw.rounded", ""),
    Item::leaf("menu.item.tools.draw.document", "tools.draw.document", ""),
    Item::leaf("menu.item.tools.draw.storage", "tools.draw.storage", ""),
    SEP,
    Item::leaf("menu.item.tools.draw.line_h", "tools.draw.line_h", ""),
    Item::leaf("menu.item.tools.draw.line_v", "tools.draw.line_v", ""),
    Item::leaf("menu.item.tools.draw.dashed_h", "tools.draw.dashed_h", ""),
    Item::leaf("menu.item.tools.draw.dashed_v", "tools.draw.dashed_v", ""),
    SEP,
    Item::leaf(
        "menu.item.tools.draw.arrow_right",
        "tools.draw.arrow_right",
        "",
    ),
    Item::leaf(
        "menu.item.tools.draw.arrow_left",
        "tools.draw.arrow_left",
        "",
    ),
    Item::leaf("menu.item.tools.draw.arrow_up", "tools.draw.arrow_up", ""),
    Item::leaf(
        "menu.item.tools.draw.arrow_down",
        "tools.draw.arrow_down",
        "",
    ),
    Item::leaf("menu.item.tools.draw.point", "tools.draw.point", ""),
    SEP,
    Item::leaf("menu.item.tools.draw.flow", "tools.draw.flow", ""),
    Item::leaf("menu.item.tools.draw.color_box", "tools.draw.color_box", ""),
];

/// In-place reformatters, grouped under Tools → Format.
const TOOLS_FORMAT: &[Item] = &[
    Item::leaf(
        "menu.item.tools.format.json_pretty",
        "tools.format.json_pretty",
        "",
    ),
    Item::leaf(
        "menu.item.tools.format.json_minify",
        "tools.format.json_minify",
        "",
    ),
    Item::leaf("menu.name.yaml", "tools.format.yaml", ""),
    Item::leaf("menu.name.toml", "tools.format.toml", ""),
];

/// Converters, grouped under Tools → Convert.
const TOOLS_CONVERT: &[Item] = &[
    Item::sub("menu.name.base64", TOOLS_CONVERT_BASE64),
    Item::sub("menu.name.csv", TOOLS_CONVERT_CSV),
    Item::sub("menu.name.html", TOOLS_CONVERT_HTML),
    Item::sub("menu.name.json", TOOLS_CONVERT_JSON),
    Item::sub("menu.name.markdown", TOOLS_CONVERT_MARKDOWN),
    Item::sub("menu.name.toml", TOOLS_CONVERT_TOML),
    Item::sub("menu.name.tsv", TOOLS_CONVERT_TSV),
    Item::sub("menu.name.url", TOOLS_CONVERT_URL),
    Item::sub("menu.name.yaml", TOOLS_CONVERT_YAML),
    Item::sub("menu.item.tools.convert.number", TOOLS_CONVERT_NUMBER),
    Item::sub("menu.item.edit.case", EDIT_CASE),
    SEP,
    Item::leaf("menu.item.tools.convert.jwt", "tools.convert.jwt", ""),
    Item::leaf("menu.item.tools.convert.rot13", "tools.convert.rot13", ""),
];

/// Character pickers, grouped under Tools → Characters.
const TOOLS_CHARACTERS: &[Item] = &[
    Item::leaf("menu.item.tools.nerd_palette", "tools.nerd_palette", ""),
    Item::leaf("menu.item.tools.html_chars", "tools.html_chars", ""),
    Item::leaf("menu.item.tools.ascii", "tools.ascii", ""),
];

/// Information panels, grouped under Tools → About.
const TOOLS_ABOUT: &[Item] = &[
    Item::leaf("menu.item.tools.about.text", "tools.text_info", ""),
    Item::leaf("menu.item.tools.about.file", "tools.file_info", ""),
    Item::leaf("menu.item.tools.about.workspace", "tools.dashboard", ""),
    Item::leaf("menu.item.tools.about.system", "tools.system_info", ""),
];

/// Tools → Terminal (T631): several integrated terminals as tabs.
const TOOLS_TERMINAL: &[Item] = &[
    Item::leaf("menu.item.terminal.toggle", "tools.terminal", ""),
    Item::leaf("menu.item.terminal.new", "terminal.new", ""),
    Item::leaf("menu.item.terminal.next", "terminal.next", ""),
    Item::leaf("menu.item.terminal.prev", "terminal.prev", ""),
    Item::leaf("menu.item.terminal.copy", "terminal.copy", ""),
    Item::leaf(
        "menu.item.terminal.send_selection",
        "terminal.send_selection",
        "",
    ),
    Item::leaf("menu.item.terminal.restart", "terminal.restart", ""),
    Item::leaf(
        "menu.item.terminal.toggle_capture",
        "terminal.toggle_capture",
        "",
    ),
    Item::leaf("menu.item.terminal.close", "terminal.close", ""),
];

/// The Tools menu: palette, insert/convert/format/checksum helpers, panels,
/// terminal, LSP, Cowork. Its large submenu tree is built from the
/// `TOOLS_*` slices above.
const TOOLS: &[Item] = &[
    Item::leaf("menu.item.tools.palette", "tools.palette", "Ctrl P"),
    Item::leaf("menu.item.tools.palette_resume", "palette.resume", ""),
    Item::leaf("menu.item.tools.run_command", "tools.run_command", ""),
    Item::leaf("menu.item.tools.cancel_command", "tools.cancel_command", ""),
    Item::leaf("menu.item.tools.tasks", "tools.tasks", ""),
    Item::leaf("menu.item.tools.test", "tools.test", ""),
    Item::leaf("menu.item.tools.test_panel", "tools.test_panel", ""),
    Item::leaf(
        "menu.item.tools.test_next_failure",
        "tools.test_next_failure",
        "",
    ),
    Item::leaf("menu.item.tools.test_rerun", "tools.test_rerun", ""),
    Item::leaf("menu.item.tools.test_output", "tools.test_output", ""),
    Item::sub("menu.item.tools.terminal", TOOLS_TERMINAL),
    Item::sub("menu.item.tools.compare", TOOLS_COMPARE),
    SEP,
    Item::sub("menu.item.tools.about", TOOLS_ABOUT),
    Item::sub("menu.item.tools.lsp", TOOLS_LSP),
    Item::sub("menu.item.tools.insert", TOOLS_INSERT),
    Item::sub("menu.item.tools.checksum", TOOLS_CHECKSUM),
    Item::sub("menu.item.tools.convert", TOOLS_CONVERT),
    Item::sub("menu.item.tools.format", TOOLS_FORMAT),
    Item::sub("menu.item.tools.draw", TOOLS_DRAW),
    Item::leaf(
        "menu.item.tools.color_converter",
        "tools.color_converter",
        "",
    ),
    Item::leaf("menu.item.tools.convert.unit", "tools.convert.unit", ""),
    Item::leaf(
        "menu.item.tools.markdown_preview",
        "tools.markdown_preview",
        "",
    ),
    Item::leaf("menu.item.tools.qrcode", "tools.qrcode", ""),
    Item::leaf("menu.item.tools.snippets", "tools.snippets", ""),
    Item::leaf(
        "menu.item.tools.snippet_new_from_selection",
        "tools.snippet_new_from_selection",
        "",
    ),
    Item::leaf(
        "menu.item.tools.load_coverage_file",
        "tools.load_coverage_file",
        "",
    ),
    Item::leaf(
        "menu.item.tools.toggle_coverage_gutter",
        "tools.toggle_coverage_gutter",
        "",
    ),
    Item::sub("menu.item.tools.scripts", TOOLS_SCRIPTS),
    Item::leaf(
        "menu.item.tools.reload_keybindings",
        "keybindings.reload",
        "",
    ),
    SEP,
    Item::leaf("menu.item.tools.contacts", "tools.contacts", ""),
    Item::leaf("menu.item.tools.calendar", "tools.calendar", ""),
    Item::leaf("menu.item.tools.clock", "tools.clock", ""),
    Item::leaf("menu.item.tools.pomodoro", "tools.pomodoro", ""),
    Item::leaf("menu.item.tools.calculator", "tools.calculator", ""),
    Item::leaf("menu.item.tools.regex_tester", "tools.regex_tester", ""),
    Item::leaf("menu.item.tools.todo_finder", "tools.todo_finder", ""),
    Item::leaf("menu.item.tools.todo_tree", "tools.todo_tree", ""),
    Item::leaf("menu.item.tools.http_send", "tools.http_send", ""),
    Item::leaf("menu.item.tools.http_copy_curl", "tools.http_copy_curl", ""),
    Item::leaf(
        "menu.item.tools.http_environment",
        "tools.http_environment",
        "",
    ),
    Item::leaf("menu.item.tools.hl7_view", "tools.hl7_view", ""),
    Item::leaf("menu.item.tools.hl7_send", "tools.hl7_send", ""),
    Item::leaf(
        "menu.item.tools.http_fhir_request",
        "tools.http_fhir_request",
        "",
    ),
    Item::leaf("menu.item.tools.fhir_bundle", "tools.fhir_bundle", ""),
    Item::leaf("menu.item.tools.fhir_clear", "tools.fhir_clear", ""),
    Item::sub("menu.item.tools.cowork", TOOLS_COWORK),
    Item::sub("menu.item.tools.characters", TOOLS_CHARACTERS),
    Item::leaf("menu.item.tools.x11_colors", "tools.x11_colors", ""),
    Item::leaf("menu.item.tools.media_types", "tools.media_types", ""),
];

/// Real-time collaboration (T695), under Tools → Cowork. Compiled in only with
/// the `cowork` feature; otherwise the runtime capability filter hides it.
const TOOLS_COWORK: &[Item] = &[
    Item::leaf("menu.item.cowork.host", "cowork.host", ""),
    Item::leaf("menu.item.cowork.invite", "cowork.invite", ""),
    Item::leaf("menu.item.cowork.share", "cowork.share", ""),
    Item::leaf("menu.item.cowork.unshare", "cowork.unshare", ""),
    Item::leaf(
        "menu.item.cowork.share_workspace",
        "cowork.share_workspace",
        "",
    ),
    Item::leaf(
        "menu.item.cowork.share_terminal",
        "cowork.share_terminal",
        "",
    ),
    Item::leaf(
        "menu.item.cowork.terminal_input",
        "cowork.terminal_input",
        "",
    ),
    Item::leaf("menu.item.cowork.join", "cowork.join", ""),
    Item::leaf("menu.item.cowork.files", "cowork.files", ""),
    Item::leaf("menu.item.cowork.terminal", "cowork.terminal", ""),
    Item::leaf("menu.item.cowork.peers", "cowork.peers", ""),
    Item::leaf("menu.item.cowork.notes", "cowork.notes", ""),
    Item::leaf("menu.item.cowork.mute", "cowork.mute", ""),
    Item::leaf("menu.item.cowork.remove", "cowork.remove", ""),
    Item::leaf("menu.item.cowork.follow", "cowork.follow", ""),
    Item::leaf("menu.item.cowork.permissions", "cowork.permissions", ""),
    Item::leaf("menu.item.cowork.leave", "cowork.leave", ""),
];

/// Language-server (LSP) actions, grouped under Tools → Language Server.
const TOOLS_LSP: &[Item] = &[
    Item::leaf("menu.item.lsp.definition", "nav.goto_definition", "F12"),
    Item::leaf("menu.item.lsp.peek_definition", "nav.peek_definition", ""),
    Item::leaf(
        "menu.item.lsp.implementation",
        "nav.goto_implementation",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.type_definition",
        "nav.goto_type_definition",
        "",
    ),
    SEP,
    Item::leaf("menu.item.lsp.references", "lsp.references", ""),
    Item::leaf("menu.item.lsp.call_hierarchy", "lsp.call_hierarchy", ""),
    Item::leaf(
        "menu.item.lsp.call_hierarchy_outgoing",
        "lsp.call_hierarchy_outgoing",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.type_hierarchy_supertypes",
        "lsp.type_hierarchy_supertypes",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.type_hierarchy_subtypes",
        "lsp.type_hierarchy_subtypes",
        "",
    ),
    Item::leaf("menu.item.lsp.rename", "lsp.rename", "F2"),
    Item::leaf("menu.item.lsp.linked_edit", "lsp.linked_edit", ""),
    SEP,
    Item::leaf("menu.item.lsp.code_action", "lsp.code_action", ""),
    Item::leaf("menu.item.lsp.refactor", "lsp.refactor", ""),
    Item::leaf(
        "menu.item.lsp.apply_previewed_edit",
        "lsp.apply_previewed_edit",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.cancel_previewed_edit",
        "lsp.cancel_previewed_edit",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.revert_workspace_edit",
        "lsp.revert_workspace_edit",
        "",
    ),
    Item::leaf("menu.item.lsp.organize_imports", "lsp.organize_imports", ""),
    Item::leaf("menu.item.lsp.code_lens", "lsp.code_lens", ""),
    Item::leaf("menu.item.lsp.code_lens_run", "lsp.code_lens_run", ""),
    Item::leaf("menu.item.lsp.open_link", "lsp.open_link", ""),
    Item::leaf("menu.item.lsp.edit_color", "lsp.edit_color", ""),
    SEP,
    Item::leaf("menu.item.lsp.highlight", "lsp.highlight", ""),
    SEP,
    Item::leaf(
        "menu.item.lsp.expand_selection",
        "edit.expand_selection",
        "",
    ),
    Item::leaf(
        "menu.item.lsp.shrink_selection",
        "edit.shrink_selection",
        "",
    ),
    SEP,
    Item::leaf("menu.item.lsp.format", "lsp.format", ""),
    Item::leaf("menu.item.lsp.hover", "lsp.hover", ""),
    Item::leaf("menu.item.lsp.signature_help", "lsp.signature_help", ""),
    Item::leaf("menu.item.lsp.complete", "lsp.complete", "Ctrl Space"),
    SEP,
    Item::leaf("menu.item.lsp.document_symbols", "lsp.document_symbols", ""),
    Item::leaf(
        "menu.item.lsp.workspace_symbols",
        "lsp.workspace_symbols",
        "",
    ),
    SEP,
    Item::leaf("menu.item.lsp.diagnostics", "lsp.diagnostics", ""),
    SEP,
    Item::leaf("menu.item.lsp.restart", "lsp.restart", ""),
    Item::leaf("menu.item.lsp.show_log", "lsp.show_log", ""),
];

/// The AI menu (`ai.*` actions): chat, selection helpers, edit-with-instruction,
/// doc-comment generation and the agent controls. Hidden at run time
/// when the `ai = "off"` setting is on (see [`menus_without_ai`]).
const AI: &[Item] = &[
    Item::leaf("menu.item.ai.chat", "ai.chat", ""),
    SEP,
    Item::leaf("menu.item.ai.summarize", "ai.summarize", ""),
    Item::leaf("menu.item.ai.explain", "ai.explain", ""),
    Item::leaf("menu.item.ai.define", "ai.define", ""),
    SEP,
    Item::leaf("menu.item.ai.annotate", "ai.annotate", ""),
    Item::leaf("menu.item.ai.improve", "ai.improve", ""),
    Item::leaf(
        "menu.item.ai.edit_with_instruction",
        "ai.edit_with_instruction",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.ai.generate_doc_comment",
        "ai.generate_doc_comment",
        "",
    ),
    SEP,
    Item::leaf("menu.item.ai.agent_start", "ai.agent_start", ""),
    Item::leaf("menu.item.ai.agent_prompt", "ai.agent_prompt", ""),
    Item::leaf(
        "menu.item.ai.agent_conversations",
        "ai.agent_conversations",
        "",
    ),
    Item::leaf("menu.item.ai.agent_resume", "ai.agent_resume", ""),
    Item::leaf("menu.item.ai.agent_plan", "ai.agent_plan", ""),
    Item::leaf("menu.item.ai.agent_plan_dock", "ai.agent_plan_dock", ""),
    Item::leaf("menu.item.ai.agent_stop", "ai.agent_stop", ""),
];

/// Database workbench (the `vix-db` crate spec): connection management, schema browsing,
/// and the SQL query editor.
const DB: &[Item] = &[
    Item::leaf("menu.item.db.connections", "db.connections", ""),
    Item::leaf("menu.item.db.query", "db.query", ""),
    SEP,
    Item::leaf("menu.item.db.execute", "db.execute", "F5"),
    Item::leaf("menu.item.db.execute_all", "db.execute_all", "F9"),
    Item::leaf("menu.item.db.run_buffer", "db.run_buffer", ""),
    Item::leaf("menu.item.db.explain", "db.explain", "F6"),
    Item::leaf("menu.item.db.explain_analyze", "db.explain_analyze", "F7"),
    Item::leaf("menu.item.db.format", "db.format", "Alt Shift F"),
    SEP,
    Item::leaf("menu.item.db.history", "db.history", "Ctrl R"),
    Item::leaf("menu.item.db.saved", "db.saved", "Ctrl B"),
    Item::leaf("menu.item.db.save_query", "db.save_query", "Ctrl S"),
    Item::leaf("menu.item.db.export", "db.export", ""),
    SEP,
    Item::leaf("menu.item.db.begin", "db.begin", ""),
    Item::leaf("menu.item.db.commit", "db.commit", ""),
    Item::leaf("menu.item.db.rollback", "db.rollback", ""),
    SEP,
    Item::leaf("menu.item.db.refresh", "db.refresh", ""),
    Item::leaf("menu.item.db.schema_compare", "db.schema_compare", "Ctrl D"),
    Item::leaf("menu.item.db.disconnect", "db.disconnect", ""),
];

/// Log views, grouped under Git → Log.
const GIT_LOG: &[Item] = &[
    Item::leaf("menu.item.git.log_graph", "git.log_graph", ""),
    Item::leaf("menu.item.git.log_1_day", "git.log_since_1_day_ago", ""),
    Item::leaf("menu.item.git.log_1_week", "git.log_since_1_week_ago", ""),
    Item::leaf("menu.item.git.log_1_month", "git.log_since_1_month_ago", ""),
    Item::leaf("menu.item.git.log_all", "git.log", ""),
    SEP,
    // T207: an interactive commit-list panel (select a row to see that
    // commit's diff in a tab), distinct from the plain streamed-to-the-dock
    // views above.
    Item::leaf("menu.item.git.browse_log", "git.browse_log", ""),
    // T681: the interactive commit graph (lanes, decorations, filter, actions).
    Item::leaf("menu.item.git.graph", "git.graph", ""),
    Item::leaf("menu.item.git.file_history", "git.file_history", ""),
    Item::leaf("menu.item.git.open_at_revision", "git.open_at_revision", ""),
];

/// Git commands limited to the active file's nearest subproject (T800d),
/// grouped under Git → In Subproject: each adds `-- <dir>` to the command
/// (the Changes panel filters its rows instead).
const GIT_SUBPROJECT: &[Item] = &[
    Item::leaf(
        "menu.item.git.status_subproject",
        "git.status_subproject",
        "",
    ),
    Item::leaf(
        "menu.item.git.changes_subproject",
        "git.changes_subproject",
        "",
    ),
    Item::leaf("menu.item.git.log_subproject", "git.log_subproject", ""),
    Item::leaf("menu.item.git.grep_subproject", "git.grep_subproject", ""),
];

/// Git commands limited to the workspace root's own folder (`-- .`, T800d),
/// grouped under Git → In Workspace Folder: narrower than the repository when
/// the workspace was opened at a subdirectory of it.
const GIT_WORKSPACE_FOLDER: &[Item] = &[
    Item::leaf("menu.item.git.status_workspace", "git.status_workspace", ""),
    Item::leaf(
        "menu.item.git.changes_workspace",
        "git.changes_workspace",
        "",
    ),
];

/// Branch commands, grouped under Git → Branch.
const GIT_BRANCH: &[Item] = &[
    Item::leaf("menu.item.git.new_branch", "git.new_branch", ""),
    Item::leaf("menu.item.git.switch_branch", "git.switch_branch", ""),
    Item::leaf("menu.item.git.merge_branch", "git.merge_branch", ""),
    Item::leaf("menu.item.git.delete_branch", "git.delete_branch", ""),
    Item::leaf("menu.item.git.edit_description", "git.edit_description", ""),
];

/// Merge-conflict resolutions, grouped under Git → Resolve.
const GIT_RESOLVE: &[Item] = &[
    Item::leaf("menu.item.git.conflict_ours", "git.conflict_ours", ""),
    Item::leaf("menu.item.git.conflict_theirs", "git.conflict_theirs", ""),
    Item::leaf("menu.item.git.conflict_both", "git.conflict_both", ""),
];

/// Worktree commands (T634), grouped under Git → Worktree.
const GIT_WORKTREE: &[Item] = &[
    Item::leaf("menu.item.git.worktree_add", "git.worktree_add", ""),
    Item::leaf("menu.item.git.worktree_list", "git.worktree_list", ""),
    Item::leaf("menu.item.git.worktree_remove", "git.worktree_remove", ""),
];

/// Changelists (T941), grouped under Git → Changelists.
const GIT_CHANGELISTS: &[Item] = &[
    Item::leaf("menu.item.git.changelist_new", "git.changelist_new", ""),
    Item::leaf("menu.item.git.changelist_move", "git.changelist_move", ""),
    Item::leaf(
        "menu.item.git.changelist_commit",
        "git.changelist_commit",
        "",
    ),
    Item::leaf(
        "menu.item.git.changelist_shelve",
        "git.changelist_shelve",
        "",
    ),
    Item::leaf(
        "menu.item.git.changelist_unshelve",
        "git.changelist_unshelve",
        "",
    ),
    Item::leaf(
        "menu.item.git.changelist_delete",
        "git.changelist_delete",
        "",
    ),
];

/// Rebase and cherry-pick (T633), grouped under Git → Rebase.
const GIT_REBASE: &[Item] = &[
    Item::leaf(
        "menu.item.git.rebase_interactive",
        "git.rebase_interactive",
        "",
    ),
    Item::leaf("menu.item.git.rebase_continue", "git.rebase_continue", ""),
    Item::leaf("menu.item.git.rebase_abort", "git.rebase_abort", ""),
    Item::leaf("menu.item.git.cherry_pick", "git.cherry_pick", ""),
];

/// Pull strategies, grouped under Git → Pull.
const GIT_PULL: &[Item] = &[
    Item::leaf("menu.item.git.pull_ff", "git.pull_ff", ""),
    Item::leaf("menu.item.git.pull_rebase", "git.pull_rebase", ""),
    Item::leaf("menu.item.git.pull_merge", "git.pull_merge", ""),
    Item::leaf("menu.item.git.pull_squash", "git.pull_squash", ""),
];

/// The Git menu: init/clone, status/stage/commit, and the Log, Branch, Resolve,
/// Worktree, Rebase and Pull submenus. Output streams into the bottom dock.
const GIT: &[Item] = &[
    Item::leaf("menu.item.git.init", "git.init", ""),
    Item::leaf("menu.item.git.clone", "git.clone", ""),
    Item::sub("menu.item.git.branch", GIT_BRANCH),
    SEP,
    Item::leaf("menu.item.git.status", "git.status", ""),
    Item::leaf("menu.item.git.changes", "git.changes", ""),
    Item::sub("menu.item.git.changelists", GIT_CHANGELISTS),
    Item::sub("menu.item.git.log", GIT_LOG),
    Item::leaf("menu.item.git.grep", "git.grep", ""),
    Item::sub("menu.item.git.in_subproject", GIT_SUBPROJECT),
    Item::sub("menu.item.git.in_workspace_folder", GIT_WORKSPACE_FOLDER),
    Item::leaf("menu.item.git.blame", "git.blame", ""),
    Item::leaf("menu.item.git.blame_inline", "git.blame_inline", ""),
    // T800i: who owns the active file, from CODEOWNERS.
    Item::leaf("menu.item.git.code_owners", "git.code_owners", ""),
    SEP,
    Item::leaf("menu.item.git.diff_head", "git.diff_head", ""),
    Item::leaf("menu.item.git.diff_index", "git.diff_index", ""),
    Item::leaf("menu.item.git.gutter_base", "git.gutter_base", ""),
    Item::leaf("menu.item.git.diff_next", "git.diff_next", ""),
    Item::leaf("menu.item.git.diff_prev", "git.diff_prev", ""),
    Item::leaf("menu.item.git.stage_hunk", "git.stage_hunk", ""),
    Item::leaf("menu.item.git.unstage_hunk", "git.unstage_hunk", ""),
    Item::leaf("menu.item.git.revert_hunk", "git.revert_hunk", ""),
    SEP,
    // T665: review a branch or commit range as one multi-file diff.
    Item::leaf("menu.item.git.review", "git.review", ""),
    Item::leaf("menu.item.git.review_comment", "git.review_comment", ""),
    Item::leaf("menu.item.git.review_next", "git.review_next", ""),
    Item::leaf("menu.item.git.review_prev", "git.review_prev", ""),
    Item::leaf("menu.item.git.review_export", "git.review_export", ""),
    Item::leaf(
        "menu.item.git.review_stage_hunk",
        "git.review_stage_hunk",
        "",
    ),
    Item::leaf(
        "menu.item.git.review_stage_lines",
        "git.review_stage_lines",
        "",
    ),
    Item::leaf("menu.item.git.review_stage_all", "git.review_stage_all", ""),
    Item::leaf(
        "menu.item.git.review_discard_hunk",
        "git.review_discard_hunk",
        "",
    ),
    Item::leaf(
        "menu.item.git.review_discard_lines",
        "git.review_discard_lines",
        "",
    ),
    Item::leaf(
        "menu.item.git.review_discard_all",
        "git.review_discard_all",
        "",
    ),
    Item::leaf(
        "menu.item.git.review_toggle_view",
        "git.review_toggle_view",
        "",
    ),
    SEP,
    Item::leaf("menu.item.git.conflict_next", "git.conflict_next", ""),
    Item::leaf("menu.item.git.conflict_list", "git.conflict_list", ""),
    Item::leaf("menu.item.git.merge_editor", "git.merge_editor", ""),
    Item::sub("menu.item.git.resolve", GIT_RESOLVE),
    SEP,
    Item::leaf("menu.item.git.amend", "git.amend", ""),
    Item::leaf("menu.item.git.stash", "git.stash", ""),
    Item::leaf("menu.item.git.stash_pop", "git.stash_pop", ""),
    Item::leaf("menu.item.git.stash_list", "git.stash_list", ""),
    Item::sub("menu.item.git.worktree", GIT_WORKTREE),
    Item::sub("menu.item.git.rebase", GIT_REBASE),
    SEP,
    Item::sub("menu.item.git.pull", GIT_PULL),
    Item::leaf("menu.item.git.push", "git.push", ""),
    Item::leaf("menu.item.git.fetch", "git.fetch", ""),
];

/// Revision-history views, grouped under JJ → Log.
const JJ_LOG: &[Item] = &[
    Item::leaf("menu.item.jj.log", "jj.log", ""),
    Item::leaf("menu.item.jj.log_all", "jj.log_all", ""),
    Item::leaf("menu.item.jj.op_log", "jj.op_log", ""),
];

/// Bookmark commands (jj's named pointers, akin to git branches), grouped under
/// JJ → Bookmark.
const JJ_BOOKMARK: &[Item] = &[
    Item::leaf("menu.item.jj.bookmark_create", "jj.bookmark_create", ""),
    Item::leaf("menu.item.jj.bookmark_set", "jj.bookmark_set", ""),
    Item::leaf("menu.item.jj.bookmark_delete", "jj.bookmark_delete", ""),
    Item::leaf("menu.item.jj.bookmark_list", "jj.bookmark_list", ""),
];

/// Git-remote commands (`jj git …`), grouped under JJ → Git.
const JJ_REMOTE: &[Item] = &[
    Item::leaf("menu.item.jj.git_push", "jj.git_push", ""),
    Item::leaf("menu.item.jj.git_fetch", "jj.git_fetch", ""),
];

/// Jujutsu (jj) version control — a Git-compatible VCS. Mirrors the Git menu's
/// purpose using `jj` commands; output streams into the bottom dock.
const JJ: &[Item] = &[
    Item::leaf("menu.item.jj.init", "jj.init", ""),
    Item::leaf("menu.item.jj.clone", "jj.clone", ""),
    Item::sub("menu.item.jj.bookmark", JJ_BOOKMARK),
    SEP,
    Item::leaf("menu.item.jj.status", "jj.status", ""),
    Item::leaf("menu.item.jj.diff", "jj.diff", ""),
    Item::leaf("menu.item.jj.show", "jj.show", ""),
    Item::sub("menu.item.jj.log", JJ_LOG),
    SEP,
    Item::leaf("menu.item.jj.new", "jj.new", ""),
    Item::leaf("menu.item.jj.describe", "jj.describe", ""),
    Item::leaf("menu.item.jj.commit", "jj.commit", ""),
    Item::leaf("menu.item.jj.edit", "jj.edit", ""),
    SEP,
    Item::leaf("menu.item.jj.squash", "jj.squash", ""),
    Item::leaf("menu.item.jj.abandon", "jj.abandon", ""),
    Item::leaf("menu.item.jj.restore", "jj.restore", ""),
    Item::leaf("menu.item.jj.rebase", "jj.rebase", ""),
    SEP,
    Item::leaf("menu.item.jj.undo", "jj.undo", ""),
    Item::sub("menu.item.jj.git", JJ_REMOTE),
];

/// Engine commands, grouped under OC → Engine.
const OC_ENGINE: &[Item] = &[
    Item::leaf("menu.item.oc.engine_detect", "oc.engine_detect", ""),
    Item::leaf("menu.item.oc.engine_choose", "oc.engine_choose", ""),
];

/// Compose commands, grouped under OC → Compose.
const OC_COMPOSE: &[Item] = &[
    Item::leaf("menu.item.oc.compose_up", "oc.compose_up", ""),
    Item::leaf("menu.item.oc.compose_down", "oc.compose_down", ""),
    Item::leaf("menu.item.oc.compose_logs", "oc.compose_logs", ""),
];

/// OC (Open Container Initiative, T700-T708): containers, images, volumes,
/// networks and pods of Docker, Podman or nerdctl, driven through the CLI.
const OC: &[Item] = &[
    Item::sub("menu.item.oc.engine", OC_ENGINE),
    SEP,
    Item::leaf("menu.item.oc.containers", "oc.containers", ""),
    Item::leaf("menu.item.oc.images", "oc.images", ""),
    Item::leaf("menu.item.oc.volumes", "oc.volumes", ""),
    Item::leaf("menu.item.oc.networks", "oc.networks", ""),
    Item::leaf("menu.item.oc.pods", "oc.pods", ""),
    SEP,
    Item::leaf("menu.item.oc.open_workspace", "oc.open_workspace", ""),
    Item::leaf(
        "menu.item.oc.devcontainer_reopen",
        "oc.devcontainer_reopen",
        "",
    ),
    SEP,
    Item::sub("menu.item.oc.compose", OC_COMPOSE),
    SEP,
    Item::leaf("menu.item.oc.build", "oc.build", ""),
    Item::leaf("menu.item.oc.run", "oc.run", ""),
    Item::leaf("menu.item.oc.pull", "oc.pull", ""),
    SEP,
    Item::leaf("menu.item.oc.prune", "oc.prune", ""),
];

/// Presence, grouped under IM → Status.
const IM_STATUS: &[Item] = &[
    Item::leaf("menu.item.im.status_available", "im.status_available", ""),
    Item::leaf("menu.item.im.status_away", "im.status_away", ""),
    Item::leaf("menu.item.im.status_busy", "im.status_busy", ""),
];

/// Notification policy, grouped under IM → Notifications.
const IM_NOTIFY: &[Item] = &[
    Item::leaf("menu.item.im.notify_all", "im.notify_all", ""),
    Item::leaf("menu.item.im.notify_mentions", "im.notify_mentions", ""),
    Item::leaf("menu.item.im.notify_off", "im.notify_off", ""),
];

/// IM (T752, `spec/instant-message`): code-aware chat -- local Notes, IRC
/// rooms and direct messages, shared selections and locations.
const IM: &[Item] = &[
    Item::leaf("menu.item.im.panel", "im.panel", ""),
    SEP,
    Item::leaf("menu.item.im.connect", "im.connect", ""),
    Item::leaf("menu.item.im.disconnect", "im.disconnect", ""),
    Item::leaf("menu.item.im.join", "im.join", ""),
    Item::leaf("menu.item.im.leave", "im.leave", ""),
    Item::leaf("menu.item.im.direct", "im.direct", ""),
    SEP,
    Item::leaf("menu.item.im.next_unread", "im.next_unread", ""),
    SEP,
    Item::leaf("menu.item.im.share_selection", "im.share_selection", ""),
    Item::leaf("menu.item.im.share_location", "im.share_location", ""),
    SEP,
    Item::leaf("menu.item.im.comment_line", "im.comment_line", ""),
    Item::leaf("menu.item.im.threads", "im.threads", ""),
    Item::leaf("menu.item.im.next_thread", "im.next_thread", ""),
    Item::leaf("menu.item.im.prev_thread", "im.prev_thread", ""),
    Item::leaf("menu.item.im.resolve_thread", "im.resolve_thread", ""),
    SEP,
    Item::sub("menu.item.im.status", IM_STATUS),
    Item::sub("menu.item.im.notify", IM_NOTIFY),
    SEP,
    Item::leaf("menu.item.im.clear_history", "im.clear_history", ""),
];

/// Headline structure commands, grouped under Org → Headline.
const ORG_HEADLINE: &[Item] = &[
    Item::leaf("menu.item.org.promote", "org.promote", ""),
    Item::leaf("menu.item.org.demote", "org.demote", ""),
    SEP,
    Item::leaf("menu.item.org.move_up", "org.move_up", ""),
    Item::leaf("menu.item.org.move_down", "org.move_down", ""),
    SEP,
    Item::leaf("menu.item.org.subtree_copy", "org.subtree.copy", ""),
    Item::leaf(
        "menu.item.org.subtree_cut",
        "org.subtree.cut",
        "C-c C-x C-w",
    ),
    Item::leaf(
        "menu.item.org.subtree_paste",
        "org.subtree.paste",
        "C-c C-x C-y",
    ),
    SEP,
    Item::leaf("menu.item.org.sort_children", "org.sort_children", ""),
    Item::leaf("menu.item.org.refile", "org.refile", "C-c C-w"),
];

/// Folding commands, grouped under Org → Show/Hide (the fold engine is the
/// editor's; these are the Org-flavored entry points).
const ORG_SHOWHIDE: &[Item] = &[
    Item::leaf("menu.item.org.cycle_visibility", "org.cycle_visibility", ""),
    SEP,
    Item::leaf("menu.item.org.fold_all", "editor.fold_all", ""),
    Item::leaf("menu.item.org.show_all", "editor.unfold_all", ""),
    SEP,
    Item::leaf("menu.item.org.sparse_todo", "org.sparse.todo", ""),
    Item::leaf("menu.item.org.sparse_match", "org.sparse.match", "C-c /"),
];

/// Heading motions, grouped under Org → Navigate.
const ORG_NAVIGATE: &[Item] = &[
    Item::leaf("menu.item.org.nav.up", "org.nav.up", ""),
    Item::leaf("menu.item.org.nav.previous", "org.nav.previous", ""),
    Item::leaf("menu.item.org.nav.next", "org.nav.next", ""),
    SEP,
    Item::leaf("menu.item.org.nav.backward", "org.nav.backward", ""),
    Item::leaf("menu.item.org.nav.forward", "org.nav.forward", ""),
];

/// Inline emphasis wrappers, grouped under Org → Editing → Emphasis.
const ORG_EMPHASIS: &[Item] = &[
    Item::leaf("menu.item.org.emphasis.bold", "org.emphasis.bold", ""),
    Item::leaf("menu.item.org.emphasis.italic", "org.emphasis.italic", ""),
    Item::leaf(
        "menu.item.org.emphasis.underline",
        "org.emphasis.underline",
        "",
    ),
    Item::leaf("menu.item.org.emphasis.code", "org.emphasis.code", ""),
    Item::leaf(
        "menu.item.org.emphasis.verbatim",
        "org.emphasis.verbatim",
        "",
    ),
    Item::leaf("menu.item.org.emphasis.strike", "org.emphasis.strike", ""),
];

/// Block-structure templates, grouped under Org → Editing → Insert Block.
const ORG_BLOCK: &[Item] = &[
    Item::leaf("menu.item.org.block.src", "org.block.src", ""),
    Item::leaf("menu.item.org.block.example", "org.block.example", ""),
    Item::leaf("menu.item.org.block.quote", "org.block.quote", ""),
    Item::leaf("menu.item.org.block.center", "org.block.center", ""),
    Item::leaf("menu.item.org.block.verse", "org.block.verse", ""),
    Item::leaf("menu.item.org.block.comment", "org.block.comment", ""),
];

/// Markup helpers, grouped under Org → Editing.
const ORG_EDITING: &[Item] = &[
    Item::sub("menu.item.org.emphasis", ORG_EMPHASIS),
    Item::sub("menu.item.org.block", ORG_BLOCK),
    SEP,
    Item::leaf("menu.item.org.edit_src", "org.edit_src", "C-c '"),
    Item::leaf("menu.item.org.footnote", "org.footnote", "C-c C-x f"),
];

/// Archiving commands, grouped under Org → Archive.
const ORG_ARCHIVE: &[Item] = &[
    Item::leaf(
        "menu.item.org.archive.subtree",
        "org.archive.subtree",
        "C-c C-x C-s",
    ),
    Item::leaf("menu.item.org.archive.tag", "org.archive.tag", "C-c C-x a"),
];

/// Link commands, grouped under Org → Hyperlinks.
const ORG_LINKS: &[Item] = &[
    Item::leaf("menu.item.org.links.store", "org.link.store", "C-c l"),
    Item::leaf("menu.item.org.links.insert", "org.link.insert", "C-c C-l"),
    Item::leaf("menu.item.org.links.follow", "org.link.follow", "C-c C-o"),
    SEP,
    Item::leaf("menu.item.org.links.next", "org.link.next", ""),
    Item::leaf("menu.item.org.links.prev", "org.link.prev", ""),
];

/// The interactive Column View overlay plus its `columnview` dynamic-block
/// commands, grouped under Org → Tags & Properties → Column View. Menus are
/// three levels deep ([`Menu::subsubmenu_items`] is the last), so
/// the dynamic-block commands are flat leaves here (a fourth `Dynamic Block ▸`
/// level would be structurally unreachable) rather than their own nested
/// submenu.
const ORG_COLUMN_VIEW: &[Item] = &[
    Item::leaf(
        "menu.item.org.column_view",
        "org.column_view",
        "C-c C-x C-c",
    ),
    Item::leaf(
        "menu.item.org.column_view_export",
        "org.column_view_export",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.org.columns.insert_dblock",
        "org.columns.insert_dblock",
        "",
    ),
    Item::leaf(
        "menu.item.org.columns.update_dblock",
        "org.columns.update_dblock",
        "C-c C-x C-u",
    ),
    Item::leaf(
        "menu.item.org.columns.update_all_dblocks",
        "org.columns.update_all_dblocks",
        "",
    ),
];

/// Tag and property drawer commands, grouped under Org → Tags & Properties.
const ORG_TAGS_PROPS: &[Item] = &[
    Item::leaf("menu.item.org.set_tags", "org.set_tags", "C-c C-q"),
    Item::leaf("menu.item.org.set_property", "org.set_property", ""),
    SEP,
    Item::sub("menu.item.org.column_view_menu", ORG_COLUMN_VIEW),
];

/// Timestamp and planning commands, grouped under Org → Dates & Scheduling.
const ORG_DATES: &[Item] = &[
    Item::leaf("menu.item.org.dates.timestamp", "org.timestamp", "C-c ."),
    Item::leaf(
        "menu.item.org.dates.timestamp_inactive",
        "org.timestamp_inactive",
        "C-c !",
    ),
    SEP,
    Item::leaf("menu.item.org.dates.schedule", "org.schedule", "C-c C-s"),
    Item::leaf("menu.item.org.dates.deadline", "org.deadline", "C-c C-d"),
    SEP,
    Item::leaf("menu.item.org.dates.up", "org.date_up", ""),
    Item::leaf("menu.item.org.dates.down", "org.date_down", ""),
];

/// Export targets, grouped under Org → Export.
const ORG_EXPORT: &[Item] = &[
    Item::leaf("menu.item.org.export.markdown", "org.export_markdown", ""),
    Item::leaf("menu.item.org.export.html", "org.export_html", ""),
    Item::leaf("menu.item.org.export.latex", "org.export_latex", ""),
    Item::leaf("menu.item.org.export.ics", "org.export_ics", ""),
];

/// Agenda file-list management, grouped under Org → Agenda → File List.
const ORG_AGENDA_FILES: &[Item] = &[
    Item::leaf("menu.item.org.agenda.file_add", "org.agenda.file_add", ""),
    Item::leaf(
        "menu.item.org.agenda.file_remove",
        "org.agenda.file_remove",
        "",
    ),
    Item::leaf(
        "menu.item.org.agenda.file_clear",
        "org.agenda.file_clear",
        "",
    ),
    SEP,
    Item::leaf("menu.item.org.agenda.file_list", "org.agenda.file_list", ""),
];

/// The built-in Org agenda views (Org manual: "Agenda Views"), grouped under
/// Org → Agenda, plus the scoping commands (restriction lock, file list).
/// Each view opens a read-only, interactive agenda buffer.
const ORG_AGENDA: &[Item] = &[
    Item::leaf("menu.item.org.agenda.week", "org.agenda", "C-c a"),
    Item::leaf("menu.item.org.agenda.todo", "org.agenda.todo", ""),
    Item::leaf("menu.item.org.agenda.match", "org.agenda.match", ""),
    Item::leaf("menu.item.org.agenda.search", "org.agenda.search", ""),
    Item::leaf("menu.item.org.agenda.stuck", "org.agenda.stuck", ""),
    SEP,
    Item::leaf("menu.item.org.agenda.lock", "org.agenda.lock", "C-c C-x <"),
    Item::leaf(
        "menu.item.org.agenda.unlock",
        "org.agenda.unlock",
        "C-c C-x >",
    ),
    Item::sub("menu.item.org.agenda.files", ORG_AGENDA_FILES),
];

/// Org-roam daily-note commands, grouped under Org → Roam → Dailies.
const ORG_ROAM_DAILIES: &[Item] = &[
    Item::leaf("menu.item.org.roam.dailies_today", "roam.dailies_today", ""),
    Item::leaf(
        "menu.item.org.roam.dailies_capture",
        "roam.dailies_capture",
        "",
    ),
    Item::leaf("menu.item.org.roam.dailies_date", "roam.dailies_date", ""),
    Item::leaf(
        "menu.item.org.roam.dailies_calendar",
        "roam.dailies_calendar",
        "",
    ),
];

/// Org-roam node-metadata commands, grouped under Org → Roam → Metadata.
const ORG_ROAM_METADATA: &[Item] = &[
    Item::leaf("menu.item.org.roam.tag_add", "roam.tag_add", ""),
    Item::leaf("menu.item.org.roam.alias_add", "roam.alias_add", ""),
    Item::leaf("menu.item.org.roam.ref_add", "roam.ref_add", ""),
];

/// Org-roam commands (networked note-taking), grouped under Org → Roam.
const ORG_ROAM: &[Item] = &[
    Item::leaf("menu.item.org.roam.node_find", "roam.node_find", ""),
    Item::leaf("menu.item.org.roam.node_insert", "roam.node_insert", ""),
    Item::leaf("menu.item.org.roam.node_random", "roam.node_random", ""),
    SEP,
    Item::leaf("menu.item.org.roam.capture", "roam.capture", ""),
    Item::leaf("menu.item.org.roam.backlinks", "roam.backlinks", ""),
    Item::leaf(
        "menu.item.org.roam.backlinks_follow",
        "roam.backlinks_follow",
        "",
    ),
    SEP,
    Item::sub("menu.item.org.roam.dailies", ORG_ROAM_DAILIES),
    Item::sub("menu.item.org.roam.metadata", ORG_ROAM_METADATA),
    SEP,
    Item::leaf("menu.item.org.roam.graph", "roam.graph", ""),
    Item::leaf("menu.item.org.roam.db_sync", "roam.db_sync", ""),
];

/// Org-node commands (fast, ID-based nodes — files *or* subtrees), grouped under
/// Org → Node. Find / Insert Link / Random reuse the shared node infrastructure;
/// the rest are org-node's distinctive operations.
const ORG_NODE: &[Item] = &[
    Item::leaf_shared_help(
        "menu.item.org.node.find",
        "roam.node_find",
        "",
        "menu.item.org.roam.node_find",
    ),
    Item::leaf_shared_help(
        "menu.item.org.node.insert_link",
        "roam.node_insert",
        "",
        "menu.item.org.roam.node_insert",
    ),
    Item::leaf("menu.item.org.node.link_complete", "roam.link_complete", ""),
    Item::leaf(
        "menu.item.org.node.insert_transclusion",
        "node.insert_transclusion",
        "",
    ),
    Item::leaf_shared_help(
        "menu.item.org.node.random",
        "roam.node_random",
        "",
        "menu.item.org.roam.node_random",
    ),
    SEP,
    Item::leaf("menu.item.org.node.nodeify", "node.nodeify", ""),
    Item::leaf(
        "menu.item.org.node.extract_subtree",
        "node.extract_subtree",
        "",
    ),
    SEP,
    Item::leaf_shared_help(
        "menu.item.org.node.backlinks",
        "roam.backlinks",
        "",
        "menu.item.org.roam.backlinks",
    ),
    Item::leaf("menu.item.org.node.dead_links", "node.dead_links", ""),
    SEP,
    Item::leaf(
        "menu.item.org.node.rename_by_title",
        "node.rename_by_title",
        "",
    ),
    Item::leaf("menu.item.org.node.reset", "node.reset", ""),
];

/// Org-contacts: insert a contact field into the current entry's drawer.
const ORG_CONTACTS_FIELD: &[Item] = &[
    Item::leaf(
        "menu.item.org.contacts.email",
        "org.contacts.field.email",
        "",
    ),
    Item::leaf(
        "menu.item.org.contacts.phone",
        "org.contacts.field.phone",
        "",
    ),
    Item::leaf(
        "menu.item.org.contacts.address",
        "org.contacts.field.address",
        "",
    ),
    Item::leaf(
        "menu.item.org.contacts.birthday",
        "org.contacts.field.birthday",
        "",
    ),
    Item::leaf(
        "menu.item.org.contacts.nickname",
        "org.contacts.field.nickname",
        "",
    ),
    Item::leaf("menu.item.org.contacts.note", "org.contacts.field.note", ""),
];

/// Org-contacts commands (contacts stored as Org headlines), grouped under
/// Org → Contacts.
const ORG_CONTACTS: &[Item] = &[
    // New Contact… moved to Org → Capture → Contact… (action org.capture.contact).
    Item::leaf("menu.item.org.contacts.find", "org.contacts.find", ""),
    Item::leaf(
        "menu.item.org.contacts.link_complete",
        "org.contacts.link_complete",
        "",
    ),
    SEP,
    Item::sub("menu.item.org.contacts.insert_field", ORG_CONTACTS_FIELD),
    SEP,
    Item::leaf(
        "menu.item.org.contacts.birthdays",
        "org.contacts.birthdays",
        "",
    ),
    Item::leaf("menu.item.org.contacts.vcard", "org.contacts.vcard", ""),
];

/// Rectangle clipboard commands, grouped under Org → Table → Rectangle
/// (Org manual: "Regions"). These shadow the Emacs `C-c C-x M-w`/`C-w`/`C-y`
/// chords contextually inside a pipe table — see `App::emacs_c_x_chord_key`.
const ORG_TABLE_RECTANGLE: &[Item] = &[
    Item::leaf(
        "menu.item.org.table.rectangle.copy",
        "org.table.copy_rectangle",
        "C-c C-x M-w",
    ),
    Item::leaf(
        "menu.item.org.table.rectangle.cut",
        "org.table.cut_rectangle",
        "C-c C-x C-w",
    ),
    Item::leaf(
        "menu.item.org.table.rectangle.paste",
        "org.table.paste_rectangle",
        "C-c C-x C-y",
    ),
];

/// Org's built-in pipe-table editor, grouped under Org → Table, following the
/// manual's own "Built-in Table Editor" grouping: creation and conversion;
/// column and row editing; regions (rectangle clipboard); calculations;
/// miscellaneous. "Re-aligning and field motion" (`TAB`/`S-TAB`/`RET`) is
/// skipped — those aren't menu-worthy actions — except `S-RET` copy-down,
/// which does have its own action id and so is kept, under Misc.
const ORG_TABLE: &[Item] = &[
    Item::leaf(
        "menu.item.org.table.create_from_region",
        "org.table.create_from_region",
        "C-c |",
    ),
    Item::leaf("menu.item.org.table.export_tsv", "org.table.export_tsv", ""),
    SEP,
    Item::leaf(
        "menu.item.org.table.insert_row_above",
        "org.table.insert_row_above",
        "M-S-Down",
    ),
    Item::leaf(
        "menu.item.org.table.insert_row_below",
        "org.table.insert_row_below",
        "",
    ),
    Item::leaf(
        "menu.item.org.table.kill_row",
        "org.table.kill_row",
        "M-S-Up",
    ),
    SEP,
    Item::leaf(
        "menu.item.org.table.move_row_up",
        "org.table.move_row_up",
        "M-Up",
    ),
    Item::leaf(
        "menu.item.org.table.move_row_down",
        "org.table.move_row_down",
        "M-Down",
    ),
    SEP,
    Item::leaf(
        "menu.item.org.table.insert_hline",
        "org.table.insert_hline",
        "C-c -",
    ),
    Item::leaf(
        "menu.item.org.table.hline_and_move",
        "org.table.hline_and_move",
        "C-c RET",
    ),
    SEP,
    Item::leaf(
        "menu.item.org.table.insert_column",
        "org.table.insert_column",
        "M-S-Right",
    ),
    Item::leaf(
        "menu.item.org.table.delete_column",
        "org.table.delete_column",
        "M-S-Left",
    ),
    SEP,
    Item::leaf(
        "menu.item.org.table.move_column_left",
        "org.table.move_column_left",
        "M-Left",
    ),
    Item::leaf(
        "menu.item.org.table.move_column_right",
        "org.table.move_column_right",
        "M-Right",
    ),
    SEP,
    Item::sub("menu.item.org.table.rectangle", ORG_TABLE_RECTANGLE),
    SEP,
    Item::leaf("menu.item.org.table.align", "org.table.align", "C-c C-c"),
    Item::leaf(
        "menu.item.org.table.recalc",
        "org.table.recalc",
        "C-u C-c C-c",
    ),
    Item::leaf(
        "menu.item.org.table.sum_column",
        "org.table.sum_column",
        "C-c +",
    ),
    Item::leaf("menu.item.org.table.sort", "org.table.sort", "C-c ^"),
    SEP,
    Item::leaf("menu.item.org.table.transpose", "org.table.transpose", ""),
    Item::leaf(
        "menu.item.org.table.copy_down",
        "org.table.copy_down",
        "S-RET",
    ),
];

/// Capture helpers, grouped under Org → Capture.
const ORG_CAPTURE: &[Item] = &[
    Item::leaf("menu.item.org.capture.anything", "org.capture", ""),
    Item::leaf("menu.item.org.capture.babel", "org.capture.babel", ""),
    Item::leaf("menu.item.org.capture.contact", "org.capture.contact", ""),
    Item::leaf("menu.item.org.capture.note", "org.capture.note", ""),
    Item::leaf("menu.item.org.capture.task", "org.capture.task", ""),
    SEP,
    Item::leaf("menu.item.org.capture.select", "org.capture.select", ""),
];

/// Org-mode editing commands, grouped under the top-level Org menu. Insertion of
/// Org snippets/markers/blocks lives under Tools → Insert.
const ORG: &[Item] = &[
    Item::sub("menu.item.org.capture", ORG_CAPTURE),
    SEP,
    Item::sub("menu.item.org.showhide", ORG_SHOWHIDE),
    Item::leaf("menu.item.org.new_heading", "org.new_heading", ""),
    Item::sub("menu.item.org.navigate", ORG_NAVIGATE),
    Item::sub("menu.item.org.headline", ORG_HEADLINE),
    Item::sub("menu.item.org.table", ORG_TABLE),
    Item::sub("menu.item.org.editing", ORG_EDITING),
    Item::sub("menu.item.org.archive", ORG_ARCHIVE),
    SEP,
    Item::sub("menu.item.org.links", ORG_LINKS),
    SEP,
    Item::leaf("menu.item.org.cycle_todo", "org.cycle_todo", "C-c C-t"),
    Item::leaf("menu.item.org.priority.up", "org.priority.up", ""),
    Item::leaf("menu.item.org.priority.down", "org.priority.down", ""),
    Item::leaf("menu.item.org.close_note", "org.close_note", "C-u C-c C-t"),
    Item::leaf("menu.item.org.toggle_checkbox", "org.toggle_checkbox", ""),
    Item::leaf(
        "menu.item.org.update_statistics",
        "org.update_statistics",
        "",
    ),
    Item::sub("menu.item.org.tags_props", ORG_TAGS_PROPS),
    Item::sub("menu.item.org.dates", ORG_DATES),
    SEP,
    Item::leaf("menu.item.org.clock_in", "org.clock_in", "C-c C-x C-i"),
    Item::leaf("menu.item.org.clock_out", "org.clock_out", "C-c C-x C-o"),
    Item::leaf("menu.item.org.time_report", "org.time_report", ""),
    SEP,
    Item::sub("menu.item.org.agenda", ORG_AGENDA),
    Item::sub("menu.item.org.roam", ORG_ROAM),
    Item::sub("menu.item.org.node", ORG_NODE),
    Item::sub("menu.item.org.contacts", ORG_CONTACTS),
    Item::sub("menu.item.org.export", ORG_EXPORT),
    SEP,
    Item::leaf("menu.item.org.refresh", "org.ctrl_c_ctrl_c", "C-c C-c"),
];

/// Monorepo subproject commands, grouped under Project → Subproject
/// (`vix-tasks`): same six lifecycle commands as the top-level Project
/// menu plus Find File, all resolved at the nearest enclosing subproject
/// (the nearest directory containing a project-type marker file between the
/// active file and the workspace root) rather than the workspace root.
const PROJECT_SUBPROJECT: &[Item] = &[
    Item::leaf(
        "menu.item.project.subproject.find_file",
        "project.subproject.find_file",
        "C-c p c m f",
    ),
    Item::leaf(
        "menu.item.project.subproject.search",
        "search.subproject",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.project.subproject.configure",
        "project.subproject.configure",
        "C-c p c m o",
    ),
    Item::leaf(
        "menu.item.project.subproject.compile",
        "project.subproject.compile",
        "C-c p c m c",
    ),
    Item::leaf(
        "menu.item.project.subproject.test",
        "project.subproject.test",
        "C-c p c m t",
    ),
    Item::leaf(
        "menu.item.project.subproject.install",
        "project.subproject.install",
        "C-c p c m i",
    ),
    Item::leaf(
        "menu.item.project.subproject.package",
        "project.subproject.package",
        "C-c p c m p",
    ),
    Item::leaf(
        "menu.item.project.subproject.run",
        "project.subproject.run",
        "C-c p c m r",
    ),
];

/// CMake project commands, grouped under Project → CMake (`vix-tasks`'
/// `cmake`, T799): choose the configure preset, build type, build target and
/// launch target, then configure, build, clean, install, test, run and debug.
const PROJECT_CMAKE: &[Item] = &[
    Item::leaf(
        "menu.item.project.cmake.select_preset",
        "project.cmake.select_preset",
        "",
    ),
    Item::leaf(
        "menu.item.project.cmake.select_build_type",
        "project.cmake.select_build_type",
        "",
    ),
    Item::leaf(
        "menu.item.project.cmake.configure",
        "project.cmake.configure",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.project.cmake.select_build_target",
        "project.cmake.select_build_target",
        "",
    ),
    Item::leaf(
        "menu.item.project.cmake.select_launch_target",
        "project.cmake.select_launch_target",
        "",
    ),
    SEP,
    Item::leaf("menu.item.project.cmake.build", "project.cmake.build", ""),
    Item::leaf("menu.item.project.cmake.clean", "project.cmake.clean", ""),
    Item::leaf(
        "menu.item.project.cmake.install",
        "project.cmake.install",
        "",
    ),
    SEP,
    Item::leaf("menu.item.project.cmake.test", "project.cmake.test", ""),
    Item::leaf(
        "menu.item.project.cmake.select_test",
        "project.cmake.select_test",
        "",
    ),
    Item::leaf(
        "menu.item.project.cmake.test_at_point",
        "project.cmake.test_at_point",
        "",
    ),
    SEP,
    Item::leaf("menu.item.project.cmake.run", "project.cmake.run", ""),
    Item::leaf("menu.item.project.cmake.debug", "project.cmake.debug", ""),
    SEP,
    Item::leaf(
        "menu.item.project.cmake.edit_settings",
        "project.cmake.edit_settings",
        "",
    ),
];

/// Project task running (`vix-tasks`): lifecycle commands, task
/// discovery/running, test-at-point, and monorepo subproject support. Its
/// own top-level menu (rather than folded into Tools) since this is a large
/// enough feature area to deserve one.
const PROJECT: &[Item] = &[
    Item::leaf(
        "menu.item.project.configure",
        "project.configure",
        "C-c p c o",
    ),
    Item::leaf("menu.item.project.compile", "project.compile", "C-c p c c"),
    Item::leaf("menu.item.project.test", "project.test", "C-c p c t"),
    Item::leaf(
        "menu.item.project.test_at_point",
        "project.test_at_point",
        "C-c p c .",
    ),
    Item::leaf("menu.item.project.install", "project.install", "C-c p c i"),
    Item::leaf("menu.item.project.package", "project.package", "C-c p c p"),
    Item::leaf("menu.item.project.run", "project.run", "C-c p c r"),
    SEP,
    Item::leaf(
        "menu.item.project.run_task",
        "project.run_task",
        "C-c p c x",
    ),
    Item::leaf(
        "menu.item.project.repeat_last_task",
        "project.repeat_last_task",
        "C-c p c X",
    ),
    Item::leaf("menu.item.project.run_config", "project.run_config", ""),
    Item::leaf(
        "menu.item.project.run_config_edit",
        "project.run_config_edit",
        "",
    ),
    Item::leaf(
        "menu.item.project.import_vscode",
        "project.import_vscode",
        "",
    ),
    Item::leaf("menu.item.project.dependencies", "project.dependencies", ""),
    SEP,
    Item::sub("menu.item.project.subproject", PROJECT_SUBPROJECT),
    Item::sub("menu.item.project.cmake", PROJECT_CMAKE),
    SEP,
    Item::leaf("menu.item.project.reload_env", "project.reload_env", ""),
    Item::leaf(
        "menu.item.project.discard_command_cache",
        "project.discard_command_cache",
        "",
    ),
];

/// The Help menu: welcome, shortcuts, tutorial, what's new, license, issue reporting,
/// privacy, and the environment doctor.
const HELP: &[Item] = &[
    Item::leaf("menu.item.help.welcome", "help.welcome", ""),
    Item::leaf("menu.item.help.shortcuts", "help.shortcuts", "F1"),
    Item::leaf("menu.item.help.tutorial", "help.tutorial", ""),
    Item::leaf("menu.item.help.whats_new", "help.whats_new", ""),
    SEP,
    Item::leaf("menu.item.help.license", "help.license", ""),
    Item::leaf("menu.item.help.report_issue", "help.report_issue", ""),
    Item::leaf("menu.item.help.report_crash", "help.report_crash", ""),
    Item::leaf("menu.item.help.privacy", "help.privacy", ""),
    SEP,
    Item::leaf("menu.item.help.doctor", "help.doctor", ""),
];

/// Available theme names for the View → Theme submenu, set once by the host at
/// startup (before the menu is first used).
static THEME_NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The fully-built menu bar, cached on first use.
static MENUS_CELL: std::sync::OnceLock<Vec<MenuDef>> = std::sync::OnceLock::new();

/// Provide the theme names that populate the View → Theme submenu. Call once at
/// startup, before [`menus`] is first called; later calls are ignored (the menu
/// is built and cached on first use).
pub fn set_theme_names(names: Vec<String>) {
    let _ = THEME_NAMES.set(names);
}

/// The full menu bar, left to right. Built once: every menu is static except
/// View → Theme, whose items are the runtime theme list (see [`set_theme_names`]).
#[must_use]
pub fn menus() -> &'static [MenuDef] {
    MENUS_CELL
        .get_or_init(|| {
            let menus = build_menus();
            match ACTION_FILTER.get() {
                Some(keep) => filter_menus(menus, *keep),
                None => menus,
            }
        })
        .as_slice()
}

/// The menu bar before any action filter, cached on first use (see
/// [`all_menus`]).
static ALL_MENUS_CELL: std::sync::OnceLock<Vec<MenuDef>> = std::sync::OnceLock::new();

/// Every menu and leaf the source defines, whatever [`set_action_filter`] says
/// (T884): for tests and tools that ask what the menus define rather than what
/// this build shows. [`menus`] is filtered once a host has set a filter, and
/// which of the two happens first is process-wide state: a test that read
/// [`menus`] saw the `ai-agents` leaf when it ran alone and lost it when
/// another test in the same binary had built an `App` first.
#[must_use]
pub fn all_menus() -> &'static [MenuDef] {
    ALL_MENUS_CELL.get_or_init(build_menus).as_slice()
}

/// The menu bar with AI hidden, cached on first use (see [`menus_without_ai`]).
static MENUS_NO_AI_CELL: std::sync::OnceLock<Vec<MenuDef>> = std::sync::OnceLock::new();

/// Whether `action` belongs to the AI menu's namespace (`ai.*`).
#[must_use]
pub fn is_ai_action(action: &str) -> bool {
    action.starts_with("ai.")
}

/// [`menus`] with every `ai.*` leaf removed, and with it the AI menu itself
/// (T730: the runtime `ai = "off"` switch, as opposed to a build without the
/// `ai` capability). Built once, from [`menus`], so the build's own action
/// filter still applies.
#[must_use]
pub fn menus_without_ai() -> &'static [MenuDef] {
    // `MenuDef` is not `Clone`, so rebuild the (cheap) top-level list from the
    // already-filtered `menus()`; only the item slices are shared.
    MENUS_NO_AI_CELL
        .get_or_init(|| {
            let all = menus()
                .iter()
                .map(|m| MenuDef {
                    name: m.name,
                    items: m.items,
                })
                .collect();
            filter_menus(all, |a| !is_ai_action(a))
        })
        .as_slice()
}

/// Decides whether an action id belongs in this build's menus.
type ActionFilter = fn(&str) -> bool;

/// The optional action filter (see [`set_action_filter`]).
static ACTION_FILTER: std::sync::OnceLock<ActionFilter> = std::sync::OnceLock::new();

/// Hide every leaf whose action `keep` rejects (a capability compiled out of
/// this build), along with submenus and top-level menus left empty. Call once at
/// startup, before [`menus`] is first called; later calls are ignored. With no
/// filter set the menus are unchanged, so this crate stays free of any build
/// configuration.
pub fn set_action_filter(keep: ActionFilter) {
    let _ = ACTION_FILTER.set(keep);
}

/// `menus` with every leaf `keep` rejects removed, and any submenu or menu that
/// ends up with no selectable item removed too. Separators are collapsed so a
/// removed run never leaves one leading, trailing, or doubled.
fn filter_menus(menus: Vec<MenuDef>, keep: ActionFilter) -> Vec<MenuDef> {
    menus
        .into_iter()
        .filter_map(|m| {
            let items = filter_items(m.items, keep);
            (!items.is_empty()).then_some(MenuDef {
                name: m.name,
                items,
            })
        })
        .collect()
}

/// One level of [`filter_menus`]; the result is leaked to `'static` like every
/// other runtime-built submenu here.
fn filter_items(items: &'static [Item], keep: ActionFilter) -> &'static [Item] {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let kept = if let Some(sub) = item.submenu {
            let sub = filter_items(sub, keep);
            (!sub.is_empty()).then_some(Item {
                submenu: Some(sub),
                ..*item
            })
        } else if item.action == SEPARATOR {
            // Never lead with a separator or stack two.
            (out.last().is_some_and(|l| l.action != SEPARATOR)).then_some(*item)
        } else {
            keep(item.action).then_some(*item)
        };
        out.extend(kept);
    }
    while out.last().is_some_and(|l| l.action == SEPARATOR) {
        out.pop();
    }
    Box::leak(out.into_boxed_slice())
}

/// Build the View → Theme submenu items from the available theme names, leaking
/// them to `'static`. Falls back to the bundled Dark/Light when none are set.
fn theme_submenu() -> &'static [Item] {
    // Before the theme names are set there are none to list (the fallback
    // below then supplies Dark and Light).
    let names: &[String] = THEME_NAMES.get().map_or(&[], Vec::as_slice);
    let mut items: Vec<Item> = names
        .iter()
        .map(|n| {
            let label: &'static str = Box::leak(n.clone().into_boxed_str());
            let action: &'static str = Box::leak(format!("view.theme:{n}").into_boxed_str());
            Item::leaf(label, action, "")
        })
        .collect();
    if items.is_empty() {
        items.push(Item::leaf("Dark", "view.theme:Dark", ""));
        items.push(Item::leaf("Light", "view.theme:Light", ""));
    }
    Box::leak(items.into_boxed_slice())
}

/// The View → Locale submenu: one item per bundled locale (endonym label),
/// dispatching `view.locale:<code>`.
fn locale_submenu() -> &'static [Item] {
    let items: Vec<Item> = vix_locale_model::LOCALES
        .iter()
        .map(|l| {
            let action: &'static str =
                Box::leak(format!("view.locale:{}", l.code).into_boxed_str());
            Item::leaf(l.name, action, "")
        })
        .collect();
    Box::leak(items.into_boxed_slice())
}

/// The View → Time Zone submenu: one item per IANA zone, ordered by UTC offset
/// then name, labeled `UTC±HH:MM  Name` and dispatching `view.time_zone:<name>`.
fn time_zone_submenu() -> &'static [Item] {
    let mut zones: Vec<&'static vix_time_zone_model::Zone> =
        vix_time_zone_model::ZONES.iter().collect();
    zones.sort_by(|a, b| {
        a.std_offset_minutes
            .cmp(&b.std_offset_minutes)
            .then_with(|| a.name.cmp(b.name))
    });
    let items: Vec<Item> = zones
        .iter()
        .map(|z| {
            let label: &'static str =
                Box::leak(format!("{}  {}", z.offset_label(), z.name).into_boxed_str());
            let action: &'static str =
                Box::leak(format!("view.time_zone:{}", z.name).into_boxed_str());
            Item::leaf(label, action, "")
        })
        .collect();
    Box::leak(items.into_boxed_slice())
}

/// Debugger commands (DAP), grouped under the top-level Run menu.
const RUN: &[Item] = &[
    Item::leaf("menu.item.run.start", "run.start", ""),
    Item::leaf("menu.item.run.attach", "run.attach", ""),
    Item::leaf("menu.item.run.debug_target", "run.debug_target", ""),
    Item::leaf("menu.item.run.stop", "run.stop", ""),
    SEP,
    Item::leaf(
        "menu.item.run.toggle_breakpoint",
        "run.toggle_breakpoint",
        "",
    ),
    Item::leaf("menu.item.run.edit_breakpoint", "run.edit_breakpoint", ""),
    Item::leaf(
        "menu.item.run.exception_filters",
        "run.exception_filters",
        "",
    ),
    Item::leaf(
        "menu.item.run.function_breakpoint",
        "run.function_breakpoint",
        "",
    ),
    Item::leaf("menu.item.run.data_breakpoint", "run.data_breakpoint", ""),
    Item::leaf(
        "menu.item.run.instruction_breakpoint",
        "run.instruction_breakpoint",
        "",
    ),
    SEP,
    Item::leaf("menu.item.run.continue", "run.continue", ""),
    Item::leaf("menu.item.run.step_over", "run.step_over", ""),
    Item::leaf("menu.item.run.step_into", "run.step_into", ""),
    Item::leaf("menu.item.run.step_out", "run.step_out", ""),
    Item::leaf("menu.item.run.pause", "run.pause", ""),
    SEP,
    Item::leaf("menu.item.run.watch", "run.watch", ""),
    Item::leaf("menu.item.run.repl", "run.repl", ""),
    Item::leaf("menu.item.run.panel", "run.panel", ""),
    Item::leaf("menu.item.run.focus_panel", "run.focus_panel", ""),
    SEP,
    Item::sub("menu.item.run.jupyter", RUN_JUPYTER),
];

/// Jupyter kernels (T734c, `spec/jupyter`), under Run → Jupyter. Compiled in
/// only with the `jupyter` feature; otherwise the runtime capability filter
/// hides it.
const RUN_JUPYTER: &[Item] = &[
    Item::leaf("menu.item.jupyter.start", "jupyter.start", ""),
    SEP,
    Item::leaf("menu.item.jupyter.run", "jupyter.run", "Ctrl+Shift+Enter"),
    Item::leaf("menu.item.jupyter.run_advance", "jupyter.run_advance", ""),
    SEP,
    Item::leaf("menu.item.jupyter.interrupt", "jupyter.interrupt", ""),
    Item::leaf("menu.item.jupyter.restart", "jupyter.restart", ""),
    Item::leaf("menu.item.jupyter.shutdown", "jupyter.shutdown", ""),
    SEP,
    Item::leaf(
        "menu.item.jupyter.clear_results",
        "jupyter.clear_results",
        "",
    ),
];

// The `view_items` Vec is leaked (`Box::leak`) so the dropdown can be a
// `&'static [Item]` like the const menus. This runs at most once per process
// (cached in `MENUS_CELL`), so the leak is bounded. Order here is the bar's
// left-to-right order, and Alt-mnemonic indices in the host depend on it: add
// a menu at the end of its group deliberately.
/// Assemble the top-level menu bar in display order, splicing in the
/// runtime-built View submenus. Called once, by [`menus`].
fn build_menus() -> Vec<MenuDef> {
    let view_items: &'static [Item] = Box::leak(
        vec![
            Item::sub("menu.item.view.keymap", VIEW_KEYMAP),
            Item::sub("menu.item.view.theme", theme_submenu()),
            Item::leaf("menu.item.view.theme_edit", "view.theme_edit", ""),
            Item::sub("menu.item.view.locale", locale_submenu()),
            Item::sub("menu.item.view.time_zone", time_zone_submenu()),
            SEP,
            Item::sub("menu.item.view.split", VIEW_SPLIT),
            Item::sub("menu.item.view.layout", VIEW_LAYOUT),
            Item::sub("menu.item.view.editor", VIEW_EDITOR),
            Item::sub("menu.item.view.zoom", VIEW_ZOOM),
            Item::sub("menu.item.view.accessibility", VIEW_ACCESSIBILITY),
            SEP,
            Item::leaf("menu.item.view.lsp_status", "lsp.status", ""),
            Item::leaf("menu.item.view.menu_tooltips", "view.menu_tooltips", ""),
        ]
        .into_boxed_slice(),
    );
    vec![
        MenuDef {
            name: "menu.vix",
            items: VIX,
        },
        MenuDef {
            name: "menu.file",
            items: FILE,
        },
        MenuDef {
            name: "menu.edit",
            items: EDIT,
        },
        MenuDef {
            name: "menu.view",
            items: view_items,
        },
        MenuDef {
            name: "menu.go",
            items: GO,
        },
        MenuDef {
            name: "menu.run",
            items: RUN,
        },
        MenuDef {
            name: "menu.ai",
            items: AI,
        },
        MenuDef {
            name: "menu.db",
            items: DB,
        },
        MenuDef {
            name: "menu.jj",
            items: JJ,
        },
        MenuDef {
            name: "menu.git",
            items: GIT,
        },
        MenuDef {
            name: "menu.im",
            items: IM,
        },
        MenuDef {
            name: "menu.org",
            items: ORG,
        },
        MenuDef {
            name: "menu.project",
            items: PROJECT,
        },
        MenuDef {
            name: "menu.oc",
            items: OC,
        },
        MenuDef {
            name: "menu.tools",
            items: TOOLS,
        },
        MenuDef {
            name: "menu.help",
            items: HELP,
        },
    ]
}

/// Index of the first non-separator item in `items` (0 if none).
fn first_selectable(items: &[Item]) -> usize {
    items.iter().position(|it| !it.is_separator()).unwrap_or(0)
}

/// The next item after `from` (cycling) whose translated label starts with `c`
/// (ASCII case-insensitive), skipping separators. `None` if none match.
fn label_starting(items: &[Item], from: usize, c: char) -> Option<usize> {
    let target = c.to_ascii_lowercase();
    let len = items.len();
    (1..=len)
        .filter_map(|step| wrap_next(from, step, len))
        .find(|&j| {
            items.get(j).is_some_and(|item| {
                !item.is_separator()
                    && item
                        .label()
                        .chars()
                        .next()
                        .is_some_and(|fc| fc.to_ascii_lowercase() == target)
            })
        })
}

/// `from` moved `step` places forward in a ring of `len` slots; `None` for an
/// empty ring.
fn wrap_next(from: usize, step: usize, len: usize) -> Option<usize> {
    from.checked_add(step)?.checked_rem(len)
}

/// `from` moved one place back in a ring of `len` slots; `None` for an empty ring.
fn wrap_prev(from: usize, len: usize) -> Option<usize> {
    // `from` plus the length less one is `from - 1` modulo the length, without
    // going below zero at index 0.
    from.checked_add(len.checked_sub(1)?)?.checked_rem(len)
}

/// The next non-separator index after `from`, wrapping around.
fn next_selectable(items: &[Item], from: usize) -> usize {
    let len = items.len();
    let mut j = from;
    for _ in 0..len {
        j = wrap_next(j, 1, len).unwrap_or(j);
        if items.get(j).is_none_or(|item| !item.is_separator()) {
            break;
        }
    }
    j
}

/// The previous non-separator index before `from`, wrapping around.
fn prev_selectable(items: &[Item], from: usize) -> usize {
    let len = items.len();
    let mut j = from;
    for _ in 0..len {
        j = wrap_prev(j, len).unwrap_or(j);
        if items.get(j).is_none_or(|item| !item.is_separator()) {
            break;
        }
    }
    j
}

/// Open/highlight state for the menu bar, including up to two nested submenu
/// levels (dropdown, submenu, sub-submenu).
///
/// Invariant: `sub`/`sub_open` are only meaningful while `item` is a submenu
/// parent, and `subsub`/`subsub_open` only while `sub` is one. The mutators
/// below reset the deeper levels whenever a shallower one changes.
#[derive(Default)]
pub struct Menu {
    /// Which top-level menu is open, if any.
    pub open: Option<usize>,
    /// Highlighted item within the open dropdown, or `None` when the dropdown has
    /// just opened and nothing is highlighted yet (the user must arrow, hover, or
    /// type to pick an item).
    pub item: Option<usize>,
    /// The highlighted index within the open submenu, or `None` when the submenu
    /// has just opened and nothing is highlighted yet. Only meaningful while
    /// [`Self::sub_open`] is true.
    pub sub: Option<usize>,
    /// Whether the highlighted item's submenu is open (independent of whether a
    /// submenu row is highlighted — opening one highlights nothing).
    pub sub_open: bool,
    /// The highlighted index within the open sub-submenu (third level), or `None`
    /// when it has just opened. Only meaningful while [`Self::subsub_open`] is true.
    pub subsub: Option<usize>,
    /// Whether the highlighted submenu item's own submenu (third level) is open.
    pub subsub_open: bool,
    /// Hide the AI menu and every other `ai.*` item (T730, the `ai = "off"`
    /// setting). Set by the host from its settings; see [`menus_without_ai`].
    pub ai_hidden: bool,
}

impl Menu {
    /// The menu bar this state navigates: [`menus`], or [`menus_without_ai`]
    /// when [`Self::ai_hidden`] is set. Indices in [`Self::open`] and the rest
    /// always refer to this list.
    #[must_use]
    pub fn defs(&self) -> &'static [MenuDef] {
        if self.ai_hidden {
            menus_without_ai()
        } else {
            menus()
        }
    }

    /// Whether a dropdown is currently open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Toggle the first menu open, or close the open one.
    pub fn toggle(&mut self) {
        if self.open.is_some() {
            self.close();
        } else {
            self.open_index(0);
        }
    }

    /// Close any open dropdown.
    pub fn close(&mut self) {
        self.open = None;
        self.item = None;
        self.sub = None;
        self.sub_open = false;
        self.subsub = None;
        self.subsub_open = false;
    }

    /// Open the menu at index `i` (no-op if out of range). No item is highlighted
    /// yet — the user picks one by arrowing, hovering, or typing.
    pub fn open_index(&mut self, i: usize) {
        if i < self.defs().len() {
            self.open = Some(i);
            self.item = None;
            self.sub = None;
            self.sub_open = false;
            self.subsub = None;
            self.subsub_open = false;
        }
    }

    /// Highlight top-level dropdown item `idx`, collapsing any open submenu and
    /// sub-submenu. Used when the pointer moves to a different top item, so a
    /// later [`Self::right`] can open the new item's submenu (a stale
    /// `subsub_open` would otherwise make `right` a no-op).
    pub fn highlight_item(&mut self, idx: usize) {
        self.item = Some(idx);
        self.sub = None;
        self.sub_open = false;
        self.subsub = None;
        self.subsub_open = false;
    }

    /// Highlight submenu row `idx`, collapsing any open sub-submenu.
    pub fn highlight_sub(&mut self, idx: usize) {
        self.sub = Some(idx);
        self.subsub = None;
        self.subsub_open = false;
    }

    /// Whether the highlighted item's submenu is open.
    #[must_use]
    pub fn submenu_open(&self) -> bool {
        self.sub_open
    }

    /// The items of top-level menu `i` (empty for an index with no menu).
    fn items_of(&self, i: usize) -> &'static [Item] {
        self.defs().get(i).map_or(&[], |def| def.items)
    }

    /// The submenu items of the currently highlighted top item, if it has one.
    #[must_use]
    pub fn submenu_items(&self) -> Option<&'static [Item]> {
        let i = self.open?;
        let it = self.item?;
        self.items_of(i).get(it).and_then(|item| item.submenu)
    }

    /// Whether the highlighted submenu item's own (third-level) submenu is open.
    #[must_use]
    pub fn subsubmenu_open(&self) -> bool {
        self.subsub_open
    }

    /// The third-level submenu items of the currently highlighted submenu item, if
    /// it has any.
    #[must_use]
    pub fn subsubmenu_items(&self) -> Option<&'static [Item]> {
        let sub = self.submenu_items()?;
        let sidx = self.sub?;
        sub.get(sidx).and_then(|it| it.submenu)
    }

    /// Move to the previous top-level menu; or, if a deeper level is open, close
    /// the deepest one.
    pub fn left(&mut self) {
        let Some(i) = self.open else { return };
        if self.subsub_open {
            self.subsub_open = false;
            self.subsub = None;
            return;
        }
        if self.sub_open {
            self.sub_open = false;
            self.sub = None;
            return;
        }
        let n = self.defs().len();
        self.open_index(wrap_prev(i, n).unwrap_or(i));
    }

    /// Move to the next top-level menu; or, if the highlighted item has a closed
    /// submenu, open it (without highlighting any item yet). Works at every depth.
    pub fn right(&mut self) {
        // At the deepest level there is nowhere further right to go, so the
        // key is a no-op rather than switching menus out from under the user.
        let Some(i) = self.open else { return };
        if self.subsub_open {
            return;
        }
        if self.sub_open {
            // Open the third level (highlighting its first item) if the highlighted
            // submenu row has one.
            if let Some(ss) = self.subsubmenu_items() {
                self.subsub_open = true;
                self.subsub = Some(first_selectable(ss));
            }
            return;
        }
        if let Some(it) = self.item
            && let Some(sub) = self.items_of(i).get(it).and_then(|item| item.submenu)
        {
            self.sub_open = true;
            self.sub = Some(first_selectable(sub));
            return;
        }
        let n = self.defs().len();
        self.open_index(wrap_next(i, 1, n).unwrap_or(i));
    }

    /// Highlight the previous selectable item in the deepest open level. With
    /// nothing highlighted yet, highlights the last selectable item.
    pub fn up(&mut self) {
        let Some(i) = self.open else { return };
        let items = self.items_of(i);
        if self.subsub_open {
            if let Some(ss) = self.subsubmenu_items() {
                self.subsub = Some(prev_selectable(ss, self.subsub.unwrap_or(0)));
            }
            return;
        }
        if self.sub_open {
            if let Some(sub) = self
                .item
                .and_then(|it| items.get(it).and_then(|item| item.submenu))
            {
                self.sub = Some(prev_selectable(sub, self.sub.unwrap_or(0)));
            }
            return;
        }
        // From the first item, Up moves to the menu title (nothing highlighted);
        // from the title (None), Up wraps to the last item.
        match self.item {
            Some(it) if it == first_selectable(items) => self.item = None,
            Some(it) => self.item = Some(prev_selectable(items, it)),
            None => self.item = Some(prev_selectable(items, 0)),
        }
    }

    /// Highlight the next selectable item in the deepest open level. With nothing
    /// highlighted yet, highlights the first selectable item.
    pub fn down(&mut self) {
        let Some(i) = self.open else { return };
        let items = self.items_of(i);
        if self.subsub_open {
            if let Some(ss) = self.subsubmenu_items() {
                self.subsub = Some(match self.subsub {
                    Some(s) => next_selectable(ss, s),
                    None => first_selectable(ss),
                });
            }
            return;
        }
        if self.sub_open {
            if let Some(sub) = self
                .item
                .and_then(|it| items.get(it).and_then(|item| item.submenu))
            {
                self.sub = Some(match self.sub {
                    Some(s) => next_selectable(sub, s),
                    None => first_selectable(sub),
                });
            }
            return;
        }
        match self.item {
            Some(it) => self.item = Some(next_selectable(items, it)),
            None => self.item = Some(first_selectable(items)),
        }
    }

    /// Activate the highlighted item: open its submenu (returning `None`) or
    /// return the leaf action to run. Does nothing when nothing is highlighted.
    pub fn enter(&mut self) -> Option<&'static str> {
        let i = self.open?;
        let items = self.items_of(i);
        let it_idx = self.item?;
        if self.subsub_open {
            let ss = self.subsubmenu_items()?;
            let it = ss.get(self.subsub?)?;
            return (!it.is_separator()).then_some(it.action);
        }
        if self.sub_open {
            let sub = items.get(it_idx)?.submenu?;
            let it = sub.get(self.sub?)?;
            if it.submenu.is_some() {
                // Open the third level; highlight nothing yet.
                self.subsub_open = true;
                self.subsub = None;
                return None;
            }
            return (!it.is_separator()).then_some(it.action);
        }
        let it = items.get(it_idx)?;
        if it.submenu.is_some() {
            // Open the submenu; highlight nothing yet.
            self.sub_open = true;
            self.sub = None;
            return None;
        }
        (!it.is_separator()).then_some(it.action)
    }

    /// Type-ahead: highlight the next item whose label starts with `c` (cycling
    /// from the current selection), within the deepest open level. With nothing
    /// highlighted yet, searches from the top. Lets the user press e.g. `S`, `S`
    /// to step Save → Save As.
    pub fn type_ahead(&mut self, c: char) {
        let Some(i) = self.open else { return };
        let items = self.items_of(i);
        if self.subsub_open {
            if let Some(ss) = self.subsubmenu_items() {
                let from = self.subsub.unwrap_or_else(|| sub_or(ss.len(), 1, 0));
                if let Some(j) = label_starting(ss, from, c) {
                    self.subsub = Some(j);
                }
            }
            return;
        }
        if self.sub_open {
            if let Some(sub) = self
                .item
                .and_then(|it| items.get(it).and_then(|item| item.submenu))
            {
                let from = self.sub.unwrap_or_else(|| sub_or(sub.len(), 1, 0));
                if let Some(j) = label_starting(sub, from, c) {
                    self.sub = Some(j);
                }
            }
            return;
        }
        if let Some(it) = self.item {
            if let Some(j) = label_starting(items, it, c) {
                self.item = Some(j);
            }
        } else if let Some(j) = label_starting(items, sub_or(items.len(), 1, 0), c) {
            // Nothing highlighted: search "from the last row" so the wrap-around
            // makes index 0 the first candidate and the first match from the
            // top wins.
            self.item = Some(j);
        }
    }

    /// The action of the highlighted leaf item, or `None` for a separator, a
    /// submenu parent, or nothing highlighted. Non-mutating (unlike [`Menu::enter`]).
    #[must_use]
    pub fn selected_action(&self) -> Option<&'static str> {
        let i = self.open?;
        let items = self.items_of(i);
        let it_idx = self.item?;
        if self.subsub_open {
            let ss = self.subsubmenu_items()?;
            let it = ss.get(self.subsub?)?;
            return (!it.is_separator()).then_some(it.action);
        }
        if self.sub_open {
            let sub = items.get(it_idx)?.submenu?;
            let it = sub.get(self.sub?)?;
            if it.has_submenu() {
                return None;
            }
            return (!it.is_separator()).then_some(it.action);
        }
        let it = items.get(it_idx)?;
        if it.has_submenu() {
            return None;
        }
        (!it.is_separator()).then_some(it.action)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn filter_drops_rejected_leaves_empty_submenus_and_stray_separators() {
        fn walk(items: &[Item]) {
            for (i, it) in items.iter().enumerate() {
                assert!(!it.action.starts_with("db."), "leaked {}", it.action);
                assert!(
                    !(it.action == SEPARATOR && (i == 0 || i + 1 == items.len())),
                    "edge separator"
                );
                assert!(
                    !(it.action == SEPARATOR && i > 0 && items[i - 1].action == SEPARATOR),
                    "doubled separator"
                );
                if let Some(sub) = it.submenu {
                    walk(sub);
                }
            }
        }
        fn keep(action: &str) -> bool {
            !action.starts_with("db.")
        }
        let all = build_menus();
        let before: usize = all.len();
        let filtered = filter_menus(all, keep);
        // The whole DB menu goes; nothing else with a surviving leaf does.
        assert_eq!(filtered.len(), before - 1);
        assert!(filtered.iter().all(|m| m.name != "menu.db"));
        for m in &filtered {
            walk(m.items);
        }
    }

    use super::*;

    /// Hover help resolves via the `{label}.help` i18n convention: a real key
    /// yields text, a bogus label yields `None`, and separators never have help.
    #[test]
    fn help_text_present_for_known_absent_for_bogus() {
        assert_eq!(help_text("menu.item.__no_such_item__"), None);
        // `menu.file` / `menu.item.file.new` carry `.help` keys in locales/menu.yml.
        let file = menus()
            .iter()
            .find(|m| m.name == "menu.file")
            .expect("file menu");
        assert!(file.help().is_some(), "top-level menu help present");
        let new = file
            .items
            .iter()
            .find(|it| it.label == "menu.item.file.new")
            .expect("file.new item");
        assert!(new.help().is_some(), "menu item help present");
        assert_eq!(SEP.help(), None, "separators have no help");
    }

    /// Org → Node's Find/Insert Link/Random/Backlinks entries reuse Org →
    /// Roam's exact actions (Run H, T527) and, via `Item::leaf_shared_help`,
    /// their exact help text too -- rather than each locale carrying two
    /// copies of the same sentence. `locales/menu.yml` has no
    /// `menu.item.org.node.find.help` (etc.) entry any more, so this only
    /// passes if the item's `help_key` override is actually wired up.
    #[test]
    fn org_node_items_share_help_text_with_their_org_roam_counterparts() {
        let pairs = [
            ("menu.item.org.node.find", "menu.item.org.roam.node_find"),
            (
                "menu.item.org.node.insert_link",
                "menu.item.org.roam.node_insert",
            ),
            (
                "menu.item.org.node.random",
                "menu.item.org.roam.node_random",
            ),
            (
                "menu.item.org.node.backlinks",
                "menu.item.org.roam.backlinks",
            ),
        ];
        let find_item = |label: &str| -> &Item {
            ORG_ROAM
                .iter()
                .chain(ORG_NODE.iter())
                .find(|it| it.label == label)
                .expect(label)
        };
        for (node_label, roam_label) in pairs {
            let node_help = find_item(node_label).help();
            let roam_help = find_item(roam_label).help();
            assert!(
                node_help.is_some(),
                "{node_label} should resolve shared help text"
            );
            assert_eq!(
                node_help, roam_help,
                "{node_label} and {roam_label} should share identical help text"
            );
            let stale_key = format!("{node_label}.help");
            assert_eq!(
                t!(&stale_key).to_string(),
                stale_key,
                "{stale_key} should no longer exist as its own catalog entry"
            );
        }
    }

    /// Every menu label that is an i18n key (by convention, prefixed `menu.` —
    /// see [`Item::label`]) must actually translate. A few submenus (theme,
    /// locale, time zone, …) are built at runtime with the raw display text
    /// *as* the label (no `menu.` prefix), since there's nothing to translate;
    /// those are intentionally skipped here. rust-i18n returns the key itself
    /// for a missing translation, so a `menu.`-prefixed label coming back
    /// unchanged means `locales/menu.yml` has no entry for it — or, as happened
    /// once, the entry existed but `vix-i18n`'s embedded table was stale
    /// because Cargo didn't know a locale-only edit should trigger a rebuild
    /// (see `crates/vix-i18n/build.rs`).
    #[test]
    fn every_menu_label_translates() {
        fn check_items(items: &[Item], path: &mut Vec<&'static str>) {
            for item in items {
                if item.is_separator() {
                    continue;
                }
                path.push(item.label);
                if item.label.starts_with("menu.") {
                    assert_ne!(
                        item.label(),
                        item.label,
                        "menu label did not translate: {}",
                        path.join(" > ")
                    );
                }
                if let Some(sub) = item.submenu {
                    check_items(sub, path);
                }
                path.pop();
            }
        }
        for menu in menus() {
            assert_ne!(
                menu.title(),
                menu.name,
                "menu title did not translate: {}",
                menu.name
            );
            let mut path = vec![menu.name];
            check_items(menu.items, &mut path);
        }
    }

    /// The View → Keymap submenu must stay in sync with the keymap model: one
    /// item per keymap, each action `view.keymap:<id>` in list order.
    #[test]
    fn keymap_submenu_matches_model() {
        let ids: Vec<&str> = VIEW_KEYMAP
            .iter()
            .map(|it| {
                it.action
                    .strip_prefix("view.keymap:")
                    .expect("keymap action prefix")
            })
            .collect();
        let model: Vec<&str> = vix_keymap_model::KEYMAPS.iter().map(|k| k.id).collect();
        assert_eq!(ids, model);
    }

    /// Index of the Tools menu and of its Generate item, derived from the live
    /// menu so the test is independent of ordering.
    fn tools_and_generate() -> (usize, usize) {
        let tools = menus()
            .iter()
            .position(|m| m.name == "menu.tools")
            .expect("tools menu");
        let gen_idx = menus()[tools]
            .items
            .iter()
            .position(|it| it.label == "menu.item.tools.insert")
            .expect("generate item");
        (tools, gen_idx)
    }

    /// Tools → Insert → UUID offers exactly v1…v8, dispatching the matching
    /// `tools.insert.uuid.vN` actions.
    #[test]
    fn generate_uuid_submenu_lists_all_versions() {
        let actions: Vec<&str> = TOOLS_INSERT_UUID.iter().map(|it| it.action).collect();
        assert_eq!(
            actions,
            (1..=8)
                .map(|n| format!("tools.insert.uuid.v{n}"))
                .collect::<Vec<_>>()
        );
    }

    /// Keyboard navigation can descend all three levels: Tools → Insert → UUID
    /// → "4" and `enter` returns the v4 action; `left` walks back up level by level.
    #[test]
    fn three_level_navigation_reaches_uuid_leaf() {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        m.open_index(tools);
        m.item = Some(gen_idx);
        m.right(); // open Generate
        assert!(m.sub_open && !m.subsub_open);
        // Highlight the UUID submenu row (index 0) and open it.
        m.sub = Some(0);
        m.right();
        assert!(m.subsub_open, "third level should be open");
        // Opening highlights the first version (v1); step down to the 4th.
        assert_eq!(m.subsub, Some(0), "third level highlights its first item");
        for _ in 0..3 {
            m.down();
        }
        assert_eq!(m.enter(), Some("tools.insert.uuid.v4"));
        // Walking left collapses one level at a time.
        m.left();
        assert!(!m.subsub_open && m.sub_open);
        m.left();
        assert!(!m.sub_open);
    }

    #[test]
    fn edit_macro_submenu_hosts_the_macro_actions() {
        let edit = menus().iter().find(|m| m.name == "menu.edit").unwrap();
        let mac = edit
            .items
            .iter()
            .find(|it| it.label == "menu.item.edit.macro")
            .and_then(|it| it.submenu)
            .expect("Edit has a Macro submenu");
        let actions: Vec<&str> = mac.iter().map(|it| it.action).collect();
        assert_eq!(
            actions,
            vec![
                "macro.record",
                "macro.play",
                "macro.save",
                "macro.play_saved"
            ]
        );
        // The macro items no longer sit directly in the Edit menu.
        assert!(!edit.items.iter().any(|it| it.action == "macro.record"));
    }

    #[test]
    fn edit_mode_submenu_hosts_the_edit_surfaces() {
        let edit = menus().iter().find(|m| m.name == "menu.edit").unwrap();
        let mode = edit
            .items
            .iter()
            .find(|it| it.label == "menu.item.edit.mode")
            .and_then(|it| it.submenu)
            .expect("Edit has a Mode submenu");
        let actions: Vec<&str> = mode.iter().map(|it| it.action).collect();
        assert_eq!(
            actions,
            vec![
                "tools.edit_table",
                "tools.edit_outline",
                "tools.edit_json",
                "tools.edit_yaml",
                "tools.edit_bytes",
                "tools.edit_sql",
                "tools.edit_notebook",
            ]
        );
        // The edit surfaces no longer live in the Tools menu.
        let tools = menus().iter().find(|m| m.name == "menu.tools").unwrap();
        assert!(!tools.items.iter().any(|it| it.action == "tools.edit_table"));
    }

    #[test]
    fn right_highlights_first_submenu_item() {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        m.open_index(tools);
        m.item = Some(gen_idx);
        m.right();
        assert!(m.sub_open, "submenu opens");
        assert_eq!(
            m.sub,
            Some(first_selectable(
                menus()[tools].items[gen_idx].submenu.unwrap()
            ))
        );
    }

    #[test]
    fn up_from_first_item_highlights_the_title() {
        let mut m = Menu::default();
        m.open_index(0);
        m.down(); // first item highlighted
        let first = first_selectable(menus()[0].items);
        assert_eq!(m.item, Some(first));
        m.up(); // moves up to the title (nothing highlighted)
        assert_eq!(
            m.item, None,
            "Up from the first item highlights the menu title"
        );
        m.up(); // from the title, Up wraps to the last item
        assert_eq!(m.item, Some(prev_selectable(menus()[0].items, 0)));
    }

    /// Regression: after descending into a third-level submenu, moving the
    /// pointer to a *different* top item (via `highlight_item`) must still let
    /// `right` open that item's submenu — a stale `subsub_open` used to block it.
    #[test]
    fn reanchoring_after_three_levels_reopens_submenu() {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        m.open_index(tools);
        m.highlight_item(gen_idx);
        m.right(); // Generate submenu
        m.highlight_sub(0); // UUID row
        m.right(); // third level open
        assert!(m.subsub_open);
        // Move to another top item that has a submenu (find one after Generate).
        let other = menus()[tools]
            .items
            .iter()
            .position(|it| it.has_submenu() && it.label != "menu.item.tools.insert")
            .expect("another submenu item");
        m.highlight_item(other);
        m.right();
        assert!(m.sub_open, "the new item's submenu must open");
        assert!(!m.subsub_open, "no stale third level remains");
    }

    /// Opens Tools -> Insert and highlights its UUID row, one level short of the
    /// third level.
    fn at_uuid_row() -> Menu {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        m.open_index(tools);
        m.highlight_item(gen_idx);
        m.right();
        m.highlight_sub(0);
        m
    }

    /// `enter` on a submenu parent opens the next level without choosing an
    /// action and with nothing highlighted; `selected_action` is `None` on parents.
    #[test]
    fn enter_on_parents_opens_each_level_with_no_action() {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        assert_eq!(m.enter(), None, "closed menu has nothing to enter");
        assert_eq!(m.selected_action(), None);
        m.open_index(tools);
        assert_eq!(m.enter(), None, "nothing highlighted");
        m.highlight_item(gen_idx);
        assert_eq!(
            m.selected_action(),
            None,
            "a submenu parent is not an action"
        );
        assert_eq!(m.enter(), None);
        assert!(m.submenu_open() && m.sub.is_none());
        m.highlight_sub(0);
        assert_eq!(m.selected_action(), None);
        assert_eq!(m.enter(), None);
        assert!(m.subsubmenu_open() && m.subsub.is_none());
        assert_eq!(m.selected_action(), None, "nothing highlighted at level 3");
        assert_eq!(m.enter(), None);
        m.subsub = Some(3);
        assert_eq!(m.selected_action(), Some("tools.insert.uuid.v4"));
        assert_eq!(m.enter(), Some("tools.insert.uuid.v4"));
    }

    /// Up/Down inside the third level wrap around the UUID list, and `right`
    /// at the deepest level is a no-op.
    #[test]
    fn third_level_up_down_wrap_and_right_is_noop() {
        let mut m = at_uuid_row();
        m.right();
        assert_eq!(m.subsub, Some(0));
        m.up();
        assert_eq!(m.subsub, Some(7), "up from the first wraps to v8");
        m.down();
        assert_eq!(m.subsub, Some(0), "down from the last wraps to v1");
        m.right();
        assert!(
            m.subsub_open && m.subsub == Some(0),
            "right does nothing here"
        );
        m.subsub = None;
        m.down();
        assert_eq!(
            m.subsub,
            Some(0),
            "down with nothing highlighted picks the first"
        );
        assert_eq!(m.subsubmenu_items().map(<[Item]>::len), Some(8));
        assert_eq!(
            m.submenu_items().map(<[Item]>::len),
            Some(TOOLS_INSERT.len())
        );
    }

    /// Second-level Up/Down, with and without a highlighted row, and `right`
    /// on a leaf row of the second level leaves the menu where it is.
    #[test]
    fn second_level_up_down_from_nothing() {
        let (tools, gen_idx) = tools_and_generate();
        let mut m = Menu::default();
        m.open_index(tools);
        m.highlight_item(gen_idx);
        m.right();
        let sub = m.submenu_items().expect("submenu");
        m.sub = None;
        m.down();
        assert_eq!(m.sub, Some(first_selectable(sub)));
        m.sub = None;
        m.up();
        assert_eq!(m.sub, Some(prev_selectable(sub, 0)));
        // A submenu row without its own third-level submenu: `right` leaves the state alone.
        let found_leaf = menus().iter().enumerate().find_map(|(mi, menu)| {
            menu.items.iter().enumerate().find_map(|(ii, it)| {
                let sub_items = it.submenu?;
                let leaf_idx = sub_items
                    .iter()
                    .position(|s| !s.has_submenu() && !s.is_separator())?;
                Some((mi, ii, leaf_idx))
            })
        });
        let (mi, ii, leaf_idx) = found_leaf.expect("at least one submenu has a leaf item");
        m.open_index(mi);
        m.highlight_item(ii);
        m.right();
        m.highlight_sub(leaf_idx);
        m.right();
        assert!(!m.subsub_open);

        // Defensive no-op paths when sub_open/subsub_open are set without a backing submenu.
        m.sub_open = true;
        m.item = None;
        m.subsub_open = false;
        m.up();
        m.down();
        m.type_ahead('a');
        m.subsub_open = true;
        m.sub = None;
        m.up();
        m.down();
        m.type_ahead('a');
    }

    /// Type-ahead steps through rows by first letter at every depth, wrapping,
    /// and ignores letters nothing starts with.
    #[test]
    fn type_ahead_at_each_level() {
        let mut m = Menu::default();
        m.type_ahead('f');
        assert!(!m.is_open(), "closed menu ignores typing");
        m.open_index(0);
        let items = menus()[0].items;
        let first_letter = |it: &Item| it.label().chars().next().unwrap().to_ascii_lowercase();
        let want = items
            .iter()
            .position(|it| {
                !it.is_separator()
                    && first_letter(it) == first_letter(&items[first_selectable(items)])
            })
            .unwrap();
        m.type_ahead(first_letter(&items[first_selectable(items)]));
        assert_eq!(m.item, Some(want));
        let before = m.item;
        m.type_ahead('\u{1}');
        assert_eq!(m.item, before, "no label starts with it");

        // Level 2: UUID row is first among Insert's rows; step by letter.
        let mut m = at_uuid_row();
        let sub = m.submenu_items().unwrap();
        let letter = first_letter(&sub[1]);
        m.sub = None;
        m.type_ahead(letter);
        let hit = m.sub.expect("a row matches");
        assert_eq!(first_letter(&sub[hit]), letter);
        m.type_ahead('\u{1}');
        assert_eq!(m.sub, Some(hit));

        // Level 3: numeric labels; typing a digit highlights it.
        m.sub = Some(0);
        m.right();
        let ss = m.subsubmenu_items().unwrap();
        let digit = ss[4].label().chars().next().unwrap();
        m.subsub = None;
        m.type_ahead(digit);
        let hit = m.subsub.expect("matches a label");
        assert_eq!(ss[hit].label().chars().next(), Some(digit));
        let keep = m.subsub;
        m.type_ahead('\u{1}');
        assert_eq!(m.subsub, keep);
    }

    /// `toggle` opens the first menu then closes; `close` resets every level
    /// and `open_index` out of range is ignored.
    #[test]
    fn toggle_close_and_open_index_bounds() {
        let mut m = Menu::default();
        m.toggle();
        assert_eq!(m.open, Some(0));
        m.toggle();
        assert!(!m.is_open());
        m.open_index(usize::MAX);
        assert!(!m.is_open(), "out-of-range index is a no-op");
        let mut m = at_uuid_row();
        m.right();
        assert!(m.subsub_open);
        m.close();
        assert!(!m.is_open() && m.item.is_none() && m.sub.is_none() && m.subsub.is_none());
        assert!(!m.sub_open && !m.subsub_open);
        m.left();
        m.right();
        m.up();
        m.down();
        assert!(!m.is_open(), "navigation on a closed menu does nothing");
    }

    /// `left` / `right` at the top level wrap around the menu bar.
    #[test]
    fn left_right_wrap_around_the_bar() {
        let n = menus().len();
        let mut m = Menu::default();
        m.open_index(0);
        m.left();
        assert_eq!(m.open, Some(n - 1));
        m.right();
        assert_eq!(m.open, Some(0));
    }

    /// With AI hidden, the menu bar loses `ai.*` leaves and the AI menu while
    /// every other menu survives; `Menu::defs` follows the flag.
    #[test]
    fn hiding_ai_removes_ai_actions_only() {
        fn any_ai(items: &[Item]) -> bool {
            items
                .iter()
                .any(|it| is_ai_action(it.action) || it.submenu.is_some_and(any_ai))
        }
        assert!(is_ai_action("ai.chat"));
        assert!(!is_ai_action("file.new"));
        let full = menus();
        let lean = menus_without_ai();
        assert!(
            full.iter().any(|m| any_ai(m.items)),
            "baseline has AI items"
        );
        assert!(lean.iter().all(|m| !any_ai(m.items)));
        assert!(lean.len() < full.len());
        assert!(lean.iter().any(|m| m.name == "menu.file"));
        let mut m = Menu::default();
        assert_eq!(m.defs().len(), full.len());
        m.ai_hidden = true;
        assert_eq!(m.defs().len(), lean.len());
    }

    /// Without any runtime theme list the View -> Theme submenu offers the
    /// bundled Dark and Light; locale and time-zone submenus dispatch typed ids.
    #[test]
    fn runtime_submenus_dispatch_prefixed_actions() {
        let theme = theme_submenu();
        assert!(!theme.is_empty());
        assert!(theme.iter().all(|it| it.action.starts_with("view.theme:")));
        let locales = locale_submenu();
        assert_eq!(locales.len(), vix_locale_model::LOCALES.len());
        assert!(
            locales
                .iter()
                .all(|it| it.action.starts_with("view.locale:"))
        );
        let zones = time_zone_submenu();
        assert_eq!(zones.len(), vix_time_zone_model::ZONES.len());
        assert!(
            zones
                .iter()
                .all(|it| it.action.starts_with("view.time_zone:"))
        );
    }

    /// The ring helpers refuse empty rings.
    #[test]
    fn ring_helpers_handle_empty_and_wrap() {
        assert_eq!(wrap_next(0, 1, 0), None);
        assert_eq!(wrap_prev(0, 0), None);
        assert_eq!(wrap_prev(0, 3), Some(2));
        assert_eq!(wrap_next(2, 1, 3), Some(0));
        assert_eq!(sub_or(1, 2, 7), 7);
        assert_eq!(sub_or(5, 2, 7), 3);
        assert_eq!(first_selectable(&[]), 0);
        assert_eq!(label_starting(&[], 0, 'a'), None);
    }

    /// Index of the Edit menu and of its Find item (a submenu of leaves).
    fn edit_and_find() -> (usize, usize) {
        let edit = menus()
            .iter()
            .position(|m| m.name == "menu.edit")
            .expect("edit menu");
        let find = menus()[edit]
            .items
            .iter()
            .position(|it| it.label == "menu.item.edit.find_menu")
            .expect("find item");
        (edit, find)
    }

    /// A runtime-built shared-help leaf behaves like a plain leaf except that
    /// its help comes from the other label's `.help` key.
    #[test]
    fn leaf_shared_help_borrows_the_other_items_help() {
        let shared = Item::leaf_shared_help(
            "menu.item.__no_such_item__",
            "file.new",
            "Ctrl+N",
            "menu.item.file.new",
        );
        assert_eq!(shared.action, "file.new");
        assert_eq!(shared.shortcut, "Ctrl+N");
        assert!(!shared.has_submenu() && !shared.is_separator());
        let own = Item::leaf("menu.item.file.new", "file.new", "");
        assert!(own.help().is_some());
        assert_eq!(shared.help(), own.help());
        assert_eq!(
            Item::leaf("menu.item.__no_such_item__", "file.new", "").help(),
            None,
            "without the override the bogus label has no help"
        );
    }

    /// The selectable-index helpers step over separators in both directions.
    #[test]
    fn selectable_helpers_skip_separators() {
        let items = [Item::leaf("a", "a", ""), SEP, SEP, Item::leaf("b", "b", "")];
        assert_eq!(next_selectable(&items, 0), 3);
        assert_eq!(next_selectable(&items, 3), 0, "wraps forward");
        assert_eq!(prev_selectable(&items, 3), 0);
        assert_eq!(prev_selectable(&items, 0), 3, "wraps backward");
    }

    /// Filtering drops a separator left trailing (or leading) by removed leaves.
    #[test]
    fn filter_items_trims_edge_separators() {
        const SAMPLE: &[Item] = &[
            SEP,
            Item::leaf("a", "keep.a", ""),
            SEP,
            Item::leaf("x", "drop.x", ""),
        ];
        let out = filter_items(SAMPLE, |a| !a.starts_with("drop."));
        let actions: Vec<&str> = out.iter().map(|it| it.action).collect();
        assert_eq!(actions, vec!["keep.a"]);
    }

    /// Top-level Up/Down step between items, and a top-level leaf is both the
    /// selected action and what `enter` returns.
    #[test]
    fn top_level_leaf_navigation_and_enter() {
        let file = menus()
            .iter()
            .position(|m| m.name == "menu.file")
            .expect("file menu");
        let items = menus()[file].items;
        let mut m = Menu::default();
        m.open_index(file);
        m.down();
        let first = first_selectable(items);
        assert_eq!(m.item, Some(first));
        m.down();
        let second = next_selectable(items, first);
        assert_eq!(m.item, Some(second));
        m.up();
        assert_eq!(
            m.item,
            Some(first),
            "up from the second item returns to the first"
        );
        m.highlight_item(first);
        let action = items[first].action;
        assert!(!items[first].has_submenu());
        assert_eq!(m.selected_action(), Some(action));
        assert_eq!(m.enter(), Some(action));
    }

    /// Edit -> Find: `right` on a leaf row of the open submenu is a no-op, and
    /// that leaf is the selected action and what `enter` returns.
    #[test]
    fn second_level_leaf_right_noop_and_enter() {
        let (edit, find) = edit_and_find();
        let mut m = Menu::default();
        m.open_index(edit);
        m.highlight_item(find);
        m.right();
        let sub = m.submenu_items().expect("find submenu");
        let leaf = sub
            .iter()
            .position(|it| !it.has_submenu() && !it.is_separator())
            .expect("a leaf row");
        m.highlight_sub(leaf);
        m.down();
        assert_eq!(m.sub, Some(next_selectable(sub, leaf)));
        m.highlight_sub(leaf);
        m.right();
        assert!(m.submenu_open() && !m.subsubmenu_open());
        assert_eq!(m.sub, Some(leaf), "right on a leaf row keeps the highlight");
        let action = sub[leaf].action;
        assert_eq!(m.selected_action(), Some(action));
        assert_eq!(m.enter(), Some(action));
    }

    /// Type-ahead with a letter no row starts with leaves the highlight alone,
    /// whether or not anything was highlighted.
    #[test]
    fn type_ahead_without_a_match_keeps_the_highlight() {
        let mut m = Menu::default();
        m.open_index(0);
        m.type_ahead('#');
        assert_eq!(m.item, None);
        m.down();
        let before = m.item;
        m.type_ahead('#');
        assert_eq!(m.item, before);
    }

    /// View → Accessibility holds the accessibility settings: a check item
    /// for screen-reader mode, a radio set for the terminal cursor, and the
    /// High Contrast theme as a plain command (`spec/accessibility`).
    #[test]
    fn view_accessibility_has_check_and_radio_items() {
        let view = menus().iter().find(|m| m.name == "menu.view").unwrap();
        let a11y = view
            .items
            .iter()
            .find(|it| it.label == "menu.item.view.accessibility")
            .and_then(|it| it.submenu)
            .expect("View → Accessibility");
        let screen_reader = a11y
            .iter()
            .find(|it| it.action == "view.screen_reader_toggle")
            .unwrap();
        assert_eq!(screen_reader.mark(), Some(Mark::Check));
        let cursor = a11y
            .iter()
            .find(|it| it.label == "menu.item.view.terminal_cursor")
            .and_then(|it| it.submenu)
            .expect("Terminal Cursor ▸");
        let actions: Vec<_> = cursor.iter().map(|it| it.action).collect();
        assert_eq!(
            actions,
            [
                "view.terminal_cursor_follow",
                "view.terminal_cursor_steady",
                "view.terminal_cursor_hidden"
            ]
        );
        assert!(cursor.iter().all(|it| it.mark() == Some(Mark::Radio)));
        let hc = a11y
            .iter()
            .find(|it| it.action == "view.theme_high_contrast")
            .unwrap();
        assert_eq!(hc.mark(), None);
        assert!(
            a11y.iter()
                .chain(cursor)
                .all(|it| it.is_separator() || it.help().is_some())
        );
        assert_eq!(SEP.mark(), None);
    }
}

//! Command palette (Ctrl+P) with prefix-driven modes.
//!
//! | Prefix | Mode               |
//! |--------|--------------------|
//! | (none) | File finder        |
//! | `>`    | Commands           |
//! | `#`    | Buffers            |
//! | `:`    | Go to line         |
//! | `@`    | Symbols (file)     |
//! | `@@`   | Symbols (workspace)|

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

// Shared workspace i18n: brings `t!` into scope unqualified and surfaces the
// translation lookup fns at this crate root (see the vix_i18n crate).
#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

use std::path::PathBuf;

mod history;
mod preview;

pub use history::{HISTORY_CAP, QueryHistory};
pub use preview::{
    MIN_PREVIEW_WIDTH, PREVIEW_BYTES, PREVIEW_RADIUS, Preview, preview_from_bytes,
    preview_from_lines,
};

/// `a + b` of two relevance scores; a sum past the top of the scale is the top.
fn add_score(a: i32, b: i32) -> i32 {
    a.checked_add(b).unwrap_or(i32::MAX)
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// Which palette sub-mode is active, chosen by the input's leading prefix.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Fuzzy file finder (no prefix).
    Files,
    /// Command list (`>` prefix).
    Commands,
    /// Open-buffer switcher (`#` prefix).
    Buffers,
    /// Jump to a line number (`:` prefix).
    GotoLine,
    /// Jump to a declaration in the current file (`@` prefix).
    Symbols,
    /// Jump to a declaration anywhere in the workspace (`@@` prefix).
    WorkspaceSymbols,
}

impl Mode {
    /// Infer the mode from the palette input's leading prefix.
    #[must_use]
    pub fn from_input(input: &str) -> Mode {
        if input.starts_with("@@") {
            return Mode::WorkspaceSymbols;
        }
        match input.chars().next() {
            Some('>') => Mode::Commands,
            Some('#') => Mode::Buffers,
            Some(':') => Mode::GotoLine,
            Some('@') => Mode::Symbols,
            _ => Mode::Files,
        }
    }

    /// The input prefix that selects this mode (`""` for the file finder),
    /// the inverse of [`Mode::from_input`].
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Mode::Files => "",
            Mode::Commands => ">",
            Mode::Buffers => "#",
            Mode::GotoLine => ":",
            Mode::Symbols => "@",
            Mode::WorkspaceSymbols => "@@",
        }
    }

    /// Mode name translated into the active locale (shown in the palette title).
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Mode::Files => t!("palette.mode.files"),
            Mode::Commands => t!("palette.mode.commands"),
            Mode::Buffers => t!("palette.mode.buffers"),
            Mode::GotoLine => t!("palette.mode.goto_line"),
            Mode::Symbols => t!("palette.mode.symbols"),
            Mode::WorkspaceSymbols => t!("palette.mode.workspace_symbols"),
        }
        .to_string()
    }
}

/// What happens when an entry is accepted.
#[derive(Clone)]
pub enum Action {
    /// Open a file, optionally jumping to a 1-based (line, column).
    OpenFile(PathBuf, Option<(usize, usize)>),
    /// Dispatch an `App::run_action` command.
    RunCommand(String),
    /// Switch to the open buffer at this index.
    SwitchBuffer(usize),
    /// Jump to a 1-based line in the active buffer.
    GotoLine(usize),
}

/// One row shown in the palette list.
#[derive(Clone)]
pub struct Entry {
    /// Already-translated, display-ready label.
    pub label: String,
    /// Action performed when the entry is accepted.
    pub action: Action,
}

/// Command palette state.
pub struct Palette {
    /// Raw input text, including any mode prefix.
    pub input: String,
    /// Currently matching entries.
    pub entries: Vec<Entry>,
    /// Index of the highlighted entry.
    pub selected: usize,
}

/// Same as [`Palette::new`].
impl Default for Palette {
    fn default() -> Self {
        Palette::new()
    }
}

impl Palette {
    /// An empty palette.
    #[must_use]
    pub fn new() -> Self {
        Palette {
            input: String::new(),
            entries: Vec::new(),
            selected: 0,
        }
    }

    /// The active mode, derived from the input prefix.
    #[must_use]
    pub fn mode(&self) -> Mode {
        Mode::from_input(&self.input)
    }

    /// The query with any mode-prefix stripped.
    #[must_use]
    pub fn query(&self) -> &str {
        let s = self.input.as_str();
        match self.mode() {
            Mode::Files => s,
            Mode::WorkspaceSymbols => s.get(2..).unwrap_or(""),
            _ => s.get(1..).unwrap_or(""),
        }
    }

    /// Move the highlight up one row.
    pub fn up(&mut self) {
        self.selected = sub_or(self.selected, 1, 0);
    }

    /// Move the highlight down one row.
    pub fn down(&mut self) {
        let next = add_or(self.selected, 1, usize::MAX);
        if next < self.entries.len() {
            self.selected = next;
        }
    }

    /// The highlighted entry, if any.
    #[must_use]
    pub fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected)
    }

    /// Append a typed character and reset the selection.
    pub fn insert(&mut self, c: char) {
        self.input.push(c);
        self.selected = 0;
    }

    /// Delete the last character and reset the selection.
    pub fn backspace(&mut self) {
        self.input.pop();
        self.selected = 0;
    }
}

/// How a palette was left, for **Resume Last Picker** (`palette.resume`,
/// T630): its mode, the query without the prefix, the highlighted row, and
/// whether it was Search Everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteMemory {
    /// The mode it was in.
    pub mode: Mode,
    /// The query, without the mode prefix.
    pub query: String,
    /// The highlighted row.
    pub selected: usize,
    /// Whether it was opened as Search Everywhere.
    pub everywhere: bool,
}

impl PaletteMemory {
    /// Remember `palette` as it is now.
    #[must_use]
    pub fn of(palette: &Palette, everywhere: bool) -> Self {
        PaletteMemory {
            mode: palette.mode(),
            query: palette.query().to_string(),
            selected: palette.selected,
            everywhere,
        }
    }

    /// The full input (prefix and query) that restores the mode and query.
    #[must_use]
    pub fn input(&self) -> String {
        format!("{}{}", self.mode.prefix(), self.query)
    }
}

/// Commands offered in `>` mode: `(label_key, action)`, where `label_key` is an
/// i18n key (translated at render time) and `action` is the same identifier the
/// menu bar dispatches. Hand-curated from the menu tree — the host
/// (`App::recompute_palette`) appends every `vix_action_catalog::CATALOG`
/// entry too (T147), so an action with no menu leaf is still reachable here.
pub const COMMANDS: &[(&str, &str)] = &[
    ("cmd.new_file", "file.new"),
    ("cmd.open_file", "file.open"),
    ("cmd.open_recent", "file.open_recent"),
    ("cmd.open_large_file", "file.open_large"),
    ("cmd.open_remote", "file.open_remote"),
    ("cmd.reconnect_remote", "file.reconnect_remote"),
    ("cmd.trust_remote", "file.trust_remote"),
    ("cmd.save", "file.save"),
    ("cmd.save_as", "file.save_as"),
    ("cmd.save_all", "file.save_all"),
    ("cmd.reopen_with_encoding", "file.reopen_with_encoding"),
    ("cmd.save_with_encoding", "file.save_with_encoding"),
    ("cmd.local_history", "file.local_history"),
    ("cmd.local_history_label", "file.local_history_label"),
    ("cmd.close_tab", "file.close"),
    ("cmd.close_all", "file.close_all"),
    ("cmd.reopen_closed", "file.reopen_closed"),
    ("cmd.quit", "file.quit"),
    ("cmd.undo", "edit.undo"),
    ("cmd.undo_tree", "edit.undo_tree"),
    ("cmd.redo", "edit.redo"),
    ("cmd.select_all", "edit.select_all"),
    ("cmd.select_all_occurrences", "edit.select_all_occurrences"),
    ("cmd.column_select_down", "edit.column_select_down"),
    ("cmd.column_select_up", "edit.column_select_up"),
    (
        "cmd.split_selection_into_lines",
        "edit.split_selection_into_lines",
    ),
    (
        "cmd.select_regex_in_selection",
        "edit.select_regex_in_selection",
    ),
    ("cmd.duplicate_line", "edit.duplicate_line"),
    ("cmd.join_lines", "edit.join_lines"),
    ("cmd.sort_lines", "edit.sort_lines"),
    ("cmd.sort_unique", "edit.sort_unique"),
    ("cmd.reverse_lines", "edit.reverse_lines"),
    ("cmd.remove_duplicate_lines", "edit.remove_duplicate_lines"),
    ("cmd.pipe_selection", "edit.pipe_selection"),
    ("cmd.diff_next", "diff.next"),
    ("cmd.diff_prev", "diff.prev"),
    ("cmd.diff_copy_to_left", "diff.copy_to_left"),
    ("cmd.diff_copy_to_right", "diff.copy_to_right"),
    ("cmd.diff_unified", "diff.unified"),
    ("cmd.diff_close", "diff.close"),
    ("cmd.insert_command_output", "edit.insert_command_output"),
    (
        "cmd.trim_trailing_whitespace",
        "edit.trim_trailing_whitespace",
    ),
    ("cmd.cleanup_code", "edit.cleanup_code"),
    ("cmd.move_line_up", "edit.move_line_up"),
    ("cmd.move_line_down", "edit.move_line_down"),
    ("cmd.go_first", "edit.go_first"),
    ("cmd.go_last", "edit.go_last"),
    ("cmd.go_line", "nav.goto_line"),
    ("cmd.line_start", "edit.line_start"),
    ("cmd.line_end", "edit.line_end"),
    ("cmd.para_start", "edit.para_start"),
    ("cmd.para_end", "edit.para_end"),
    ("cmd.section_start", "edit.section_start"),
    ("cmd.section_end", "edit.section_end"),
    ("cmd.match_bracket", "edit.match_bracket"),
    ("cmd.toggle_comment", "edit.toggle_comment"),
    ("cmd.find", "edit.find"),
    ("cmd.find_next", "edit.find_next"),
    ("cmd.find_prev", "edit.find_prev"),
    ("cmd.replace", "edit.replace"),
    ("cmd.query_replace", "edit.query_replace"),
    ("cmd.structural_replace", "edit.structural_replace"),
    (
        "cmd.structural_replace_workspace",
        "edit.structural_replace_workspace",
    ),
    ("cmd.find_next_selection", "search.next_selection"),
    ("cmd.find_prev_selection", "search.prev_selection"),
    ("cmd.toggle_highlight", "toggle_highlight_search"),
    ("cmd.search_workspace", "search.workspace"),
    ("cmd.search_subproject", "search.subproject"),
    ("cmd.search_workspace_dock", "search.workspace_dock"),
    ("cmd.search_replace_workspace", "search.workspace_replace"),
    ("cmd.search_edit_results", "search.edit_results"),
    ("cmd.goto_definition", "nav.goto_definition"),
    ("cmd.lsp_peek_definition", "nav.peek_definition"),
    ("cmd.lsp_hover", "lsp.hover"),
    ("cmd.lsp_complete", "lsp.complete"),
    ("cmd.lsp_diagnostics", "lsp.diagnostics"),
    ("cmd.go_next_error", "go.next_error"),
    ("cmd.go_prev_error", "go.prev_error"),
    ("cmd.lsp_implementation", "nav.goto_implementation"),
    ("cmd.lsp_type_definition", "nav.goto_type_definition"),
    ("cmd.lsp_references", "lsp.references"),
    ("cmd.lsp_format", "lsp.format"),
    ("cmd.lsp_rename", "lsp.rename"),
    ("cmd.lsp_linked_edit", "lsp.linked_edit"),
    ("cmd.lsp_code_action", "lsp.code_action"),
    ("cmd.lsp_refactor", "lsp.refactor"),
    ("cmd.lsp_apply_previewed_edit", "lsp.apply_previewed_edit"),
    ("cmd.lsp_cancel_previewed_edit", "lsp.cancel_previewed_edit"),
    ("cmd.lsp_revert_workspace_edit", "lsp.revert_workspace_edit"),
    ("cmd.lsp_organize_imports", "lsp.organize_imports"),
    ("cmd.lsp_code_lens", "lsp.code_lens"),
    ("cmd.lsp_open_link", "lsp.open_link"),
    ("cmd.lsp_edit_color", "lsp.edit_color"),
    ("cmd.lsp_code_lens_run", "lsp.code_lens_run"),
    ("cmd.lsp_highlight", "lsp.highlight"),
    ("cmd.inlay_hints", "view.inlay_hints"),
    ("cmd.code_lens", "view.code_lens"),
    ("cmd.fold_toggle", "editor.fold_toggle"),
    ("cmd.fold", "editor.fold"),
    ("cmd.unfold", "editor.unfold"),
    ("cmd.fold_all", "editor.fold_all"),
    ("cmd.unfold_all", "editor.unfold_all"),
    ("cmd.lsp_expand_selection", "edit.expand_selection"),
    ("cmd.lsp_shrink_selection", "edit.shrink_selection"),
    ("cmd.select_function_inside", "edit.select_function_inside"),
    ("cmd.select_function_around", "edit.select_function_around"),
    ("cmd.select_class_inside", "edit.select_class_inside"),
    ("cmd.select_class_around", "edit.select_class_around"),
    (
        "cmd.select_parameter_inside",
        "edit.select_parameter_inside",
    ),
    (
        "cmd.select_parameter_around",
        "edit.select_parameter_around",
    ),
    ("cmd.next_function", "nav.next_function"),
    ("cmd.prev_function", "nav.prev_function"),
    ("cmd.next_class", "nav.next_class"),
    ("cmd.prev_class", "nav.prev_class"),
    ("cmd.lsp_document_symbols", "lsp.document_symbols"),
    ("cmd.lsp_workspace_symbols", "lsp.workspace_symbols"),
    ("cmd.lsp_signature_help", "lsp.signature_help"),
    ("cmd.goto_symbol", "nav.goto_symbol"),
    ("cmd.search_everywhere", "nav.search_everywhere"),
    ("cmd.palette_resume", "palette.resume"),
    ("cmd.goto_workspace_symbol", "nav.goto_workspace_symbol"),
    ("cmd.recent_locations", "nav.recent_locations"),
    ("cmd.bookmark_toggle", "bookmark.toggle"),
    ("cmd.bookmark_next", "bookmark.next"),
    ("cmd.bookmark_prev", "bookmark.prev"),
    ("cmd.bookmark_list", "bookmark.list"),
    ("cmd.bookmark_toggle_mnemonic", "bookmark.toggle_mnemonic"),
    ("cmd.bookmark_goto_mnemonic", "bookmark.goto_mnemonic"),
    ("cmd.outline", "nav.outline"),
    ("cmd.explorer_filter_include", "explorer.filter_include"),
    ("cmd.explorer_filter_exclude", "explorer.filter_exclude"),
    ("cmd.explorer_edit_directory", "explorer.edit_directory"),
    ("cmd.toggle_left_dock", "view.left_dock"),
    ("cmd.toggle_right_dock", "view.right_dock"),
    ("cmd.toggle_bottom_dock", "view.bottom_dock"),
    ("cmd.toggle_status_bar", "view.status_bar"),
    ("cmd.zen", "view.zen"),
    ("cmd.breadcrumbs", "view.breadcrumbs"),
    ("cmd.trim_on_save", "view.trim_on_save"),
    ("cmd.final_newline_on_save", "view.final_newline_on_save"),
    ("cmd.toggle_line_numbers", "view.line_numbers"),
    ("cmd.toggle_whitespace", "view.whitespace"),
    ("cmd.toggle_overwrite", "toggle_overwrite_mode"),
    ("cmd.toggle_ruler", "toggle_ruler"),
    ("cmd.record_macro", "macro.record"),
    ("cmd.play_macro", "macro.play"),
    ("cmd.autocomplete", "autocomplete"),
    ("cmd.toggle_soft_wrap", "view.soft_wrap"),
    ("cmd.toggle_scrollbar", "view.scrollbar"),
    ("cmd.toggle_spellcheck", "view.spellcheck"),
    ("cmd.im_panel", "im.panel"),
    ("cmd.im_connect", "im.connect"),
    ("cmd.im_disconnect", "im.disconnect"),
    ("cmd.im_join", "im.join"),
    ("cmd.im_leave", "im.leave"),
    ("cmd.im_direct", "im.direct"),
    ("cmd.im_next_unread", "im.next_unread"),
    ("cmd.im_share_selection", "im.share_selection"),
    ("cmd.im_share_location", "im.share_location"),
    ("cmd.im_comment_line", "im.comment_line"),
    ("cmd.im_threads", "im.threads"),
    ("cmd.im_next_thread", "im.next_thread"),
    ("cmd.im_prev_thread", "im.prev_thread"),
    ("cmd.im_resolve_thread", "im.resolve_thread"),
    ("cmd.im_status_available", "im.status_available"),
    ("cmd.im_status_away", "im.status_away"),
    ("cmd.im_status_busy", "im.status_busy"),
    ("cmd.im_notify_all", "im.notify_all"),
    ("cmd.im_notify_mentions", "im.notify_mentions"),
    ("cmd.im_notify_off", "im.notify_off"),
    ("cmd.im_clear_history", "im.clear_history"),
    ("cmd.git_status", "git.status"),
    ("cmd.git_changes", "git.changes"),
    ("cmd.git_status_subproject", "git.status_subproject"),
    ("cmd.git_changes_subproject", "git.changes_subproject"),
    ("cmd.git_status_workspace", "git.status_workspace"),
    ("cmd.git_changes_workspace", "git.changes_workspace"),
    // Reuse the menu item's own (already fully-translated) label rather than
    // adding new `cmd.*` keys: found missing from here entirely while
    // scripting the git-hunks demo (T406) -- `git.stage_hunk`/
    // `git.unstage_hunk` had no palette entry and no keybinding in any
    // keymap, reachable only through Git menu → Stage Hunk. Doesn't match
    // the "Git: X" label convention the other `cmd.git_*` entries above use,
    // but that's a purely cosmetic difference, and this way the fix needs no
    // new translations at all.
    ("menu.item.git.stage_hunk", "git.stage_hunk"),
    ("menu.item.git.unstage_hunk", "git.unstage_hunk"),
    ("cmd.git_log", "git.log"),
    ("cmd.git_log_subproject", "git.log_subproject"),
    ("cmd.git_grep_subproject", "git.grep_subproject"),
    ("cmd.git_code_owners", "git.code_owners"),
    ("cmd.git_diff_head", "git.diff_head"),
    ("cmd.git_diff_index", "git.diff_index"),
    ("cmd.git_gutter_base", "git.gutter_base"),
    ("cmd.git_review", "git.review"),
    ("cmd.git_review_comment", "git.review_comment"),
    ("cmd.git_review_next", "git.review_next"),
    ("cmd.git_review_prev", "git.review_prev"),
    ("cmd.git_review_export", "git.review_export"),
    ("cmd.git_review_stage_hunk", "git.review_stage_hunk"),
    ("cmd.git_review_stage_lines", "git.review_stage_lines"),
    ("cmd.git_review_stage_all", "git.review_stage_all"),
    ("cmd.git_review_discard_hunk", "git.review_discard_hunk"),
    ("cmd.git_review_discard_lines", "git.review_discard_lines"),
    ("cmd.git_review_discard_all", "git.review_discard_all"),
    ("cmd.git_review_toggle_view", "git.review_toggle_view"),
    ("cmd.git_clone", "git.clone"),
    ("cmd.git_switch_branch", "git.switch_branch"),
    ("cmd.git_new_branch", "git.new_branch"),
    ("cmd.git_pull_ff", "git.pull_ff"),
    ("cmd.git_pull_rebase", "git.pull_rebase"),
    ("cmd.git_pull_merge", "git.pull_merge"),
    ("cmd.git_pull_squash", "git.pull_squash"),
    ("cmd.git_push", "git.push"),
    ("cmd.git_fetch", "git.fetch"),
    ("cmd.jj_status", "jj.status"),
    ("cmd.jj_diff", "jj.diff"),
    ("cmd.jj_log", "jj.log"),
    ("cmd.jj_new", "jj.new"),
    ("cmd.jj_describe", "jj.describe"),
    ("cmd.jj_commit", "jj.commit"),
    ("cmd.jj_squash", "jj.squash"),
    ("cmd.jj_undo", "jj.undo"),
    ("cmd.jj_git_push", "jj.git_push"),
    ("cmd.jj_git_fetch", "jj.git_fetch"),
    ("cmd.conflict_next", "git.conflict_next"),
    ("cmd.conflict_ours", "git.conflict_ours"),
    ("cmd.conflict_theirs", "git.conflict_theirs"),
    ("cmd.conflict_both", "git.conflict_both"),
    // Same gap, same fix as git.stage_hunk/git.unstage_hunk above (found
    // scripting the org-roam demo, T406): the whole Org-roam link/backlink/
    // graph feature area had zero Command Palette entries, `org.link.follow`
    // reachable only via a chord that's Emacs-keymap-only (`C-c C-o`) and
    // not the default keymap at all, `roam.backlinks`/`roam.graph` not
    // bound to any key in any keymap. Reusing the existing menu labels
    // again, for the same no-new-translations reason.
    ("menu.item.org.links.follow", "org.link.follow"),
    ("menu.item.org.roam.backlinks", "roam.backlinks"),
    ("menu.item.org.roam.graph", "roam.graph"),
    // Same again (found scripting the themes demo, T406): the theme editor
    // is real but had no palette entry either.
    ("menu.item.view.theme_edit", "view.theme_edit"),
    ("cmd.toggle_calendar", "tools.calendar"),
    ("cmd.edit_table", "tools.edit_table"),
    ("cmd.edit_outline", "tools.edit_outline"),
    ("cmd.edit_json", "tools.edit_json"),
    ("cmd.edit_yaml", "tools.edit_yaml"),
    ("cmd.edit_bytes", "tools.edit_bytes"),
    ("cmd.edit_notebook", "tools.edit_notebook"),
    ("cmd.db_connections", "db.connections"),
    ("cmd.db_query", "db.query"),
    ("cmd.db_history", "db.history"),
    ("cmd.db_saved", "db.saved"),
    ("cmd.db_run_buffer", "db.run_buffer"),
    ("cmd.qrcode", "tools.qrcode"),
    ("cmd.run_command", "tools.run_command"),
    ("cmd.cancel_command", "tools.cancel_command"),
    // The Test panel's keyboard path (T818): failed row → source → rerun → output.
    (
        "menu.item.tools.test_next_failure",
        "tools.test_next_failure",
    ),
    ("menu.item.tools.test_rerun", "tools.test_rerun"),
    ("menu.item.tools.test_output", "tools.test_output"),
    ("cmd.insert_uuid_v4", "tools.insert.uuid.v4"),
    ("cmd.insert_uuid_v7", "tools.insert.uuid.v7"),
    ("cmd.insert_zid", "tools.insert.zid.256"),
    ("cmd.next_tab", "tab.next"),
    ("cmd.prev_tab", "tab.prev"),
    // Jupyter (T734c): hidden by the capability filter unless built with `jupyter`.
    ("cmd.jupyter_start", "jupyter.start"),
    ("cmd.jupyter_run", "jupyter.run"),
    ("cmd.jupyter_run_advance", "jupyter.run_advance"),
    ("cmd.jupyter_interrupt", "jupyter.interrupt"),
    ("cmd.jupyter_restart", "jupyter.restart"),
    ("cmd.jupyter_shutdown", "jupyter.shutdown"),
    ("cmd.jupyter_clear_results", "jupyter.clear_results"),
    // Cowork (T695): hidden by the capability filter unless built with `cowork`.
    ("cmd.cowork_host", "cowork.host"),
    ("cmd.cowork_invite", "cowork.invite"),
    ("cmd.cowork_share", "cowork.share"),
    ("cmd.cowork_unshare", "cowork.unshare"),
    ("cmd.cowork_share_workspace", "cowork.share_workspace"),
    ("cmd.cowork_share_terminal", "cowork.share_terminal"),
    ("cmd.cowork_terminal_input", "cowork.terminal_input"),
    ("cmd.cowork_join", "cowork.join"),
    ("cmd.cowork_files", "cowork.files"),
    ("cmd.cowork_terminal", "cowork.terminal"),
    ("cmd.cowork_peers", "cowork.peers"),
    ("cmd.cowork_notes", "cowork.notes"),
    ("cmd.cowork_mute", "cowork.mute"),
    ("cmd.cowork_remove", "cowork.remove"),
    ("cmd.cowork_follow", "cowork.follow"),
    ("cmd.cowork_permissions", "cowork.permissions"),
    ("cmd.cowork_leave", "cowork.leave"),
    ("cmd.run_config", "project.run_config"),
    ("cmd.run_attach", "run.attach"),
    ("cmd.run_debug_target", "run.debug_target"),
    ("cmd.run_start_or_continue", "run.start_or_continue"),
    ("cmd.project_import_vscode", "project.import_vscode"),
    ("cmd.project_dependencies", "project.dependencies"),
    ("cmd.run_edit_breakpoint", "run.edit_breakpoint"),
    ("cmd.run_exception_filters", "run.exception_filters"),
    ("cmd.run_function_breakpoint", "run.function_breakpoint"),
    ("cmd.run_data_breakpoint", "run.data_breakpoint"),
    (
        "cmd.run_instruction_breakpoint",
        "run.instruction_breakpoint",
    ),
    ("cmd.run_focus_panel", "run.focus_panel"),
    ("cmd.run_config_edit", "project.run_config_edit"),
];

// The offline declaration scan lives in `vix_textops::symbol` (T861), so the
// headless MCP server can use it without this crate. `Symbol`, `symbols` and
// `symbol_in_line` stay defined here, as thin wrappers, and not as `pub use`
// re-exports: cargo-semver-checks cannot see an item re-exported from another
// crate and would report the published `vix_palette::Symbol` and
// `vix_palette::symbols` as removed.

/// One declaration found in a buffer, for the `@` go-to-symbol mode and the
/// outline panel: [`vix_textops::Symbol`] under this crate's published name.
#[derive(Clone)]
pub struct Symbol {
    /// The structural keyword (`fn`, `struct`, `mod`, `impl`, …), for the outline
    /// type prefix. May be empty for `#define`-style matches.
    pub kind: String,
    /// The declared identifier (used for fuzzy matching).
    pub name: String,
    /// 1-based line of the declaration.
    pub line: usize,
    /// The trimmed source line, for display.
    pub text: String,
}

impl From<vix_textops::Symbol> for Symbol {
    fn from(s: vix_textops::Symbol) -> Self {
        Self {
            kind: s.kind,
            name: s.name,
            line: s.line,
            text: s.text,
        }
    }
}

/// Scan `text` for declaration-style lines and return their symbols, in order:
/// [`vix_textops::symbols`].
///
/// A fast, offline, language-agnostic heuristic (the same family as
/// go-to-definition): a structural keyword followed by an identifier. Local
/// bindings (`let`/`var`/`const`) are intentionally excluded to keep the outline
/// to top-level structure.
#[must_use]
pub fn symbols(text: &str) -> Vec<Symbol> {
    vix_textops::symbols(text)
        .into_iter()
        .map(Symbol::from)
        .collect()
}

/// The declaration on one line, as [`symbols`] finds it, numbered `line`
/// (1-based): [`vix_textops::symbol_in_line`]. The sticky-scroll header and
/// the breadcrumb scan up from one line with it instead of listing the whole
/// buffer (T858). `text` is the line without its line break.
#[must_use]
pub fn symbol_in_line(text: &str, line: usize) -> Option<Symbol> {
    vix_textops::symbol_in_line(text, line).map(Symbol::from)
}

/// Case-insensitive, space-separated subsequence match. Every whitespace term
/// must appear (in order, as a subsequence) in `haystack`.
#[must_use]
pub fn fuzzy_match(haystack: &str, query: &str) -> bool {
    fuzzy_score(haystack, query).is_some()
}

/// Score how well `query` fuzzy-matches `haystack`: `None` when any whitespace
/// term is not a subsequence, else a score where higher is a better match.
///
/// The heuristic rewards contiguous runs, matches at word boundaries, and early
/// matches, and lightly prefers shorter haystacks — so typing `sl` ranks
/// "Sort Lines" above "Toggle Spell**l**check" and an exact/prefix hit wins.
#[must_use]
pub fn fuzzy_score(haystack: &str, query: &str) -> Option<i32> {
    // This runs for every candidate on every keystroke — 20,000 paths in a large
    // workspace — so it allocates once (the lowercased haystack) and never per
    // character. It used to also collect a `Vec<char>` and copy that back into a
    // `String` for the exact/prefix test, which cost more than the matching did.
    // Paths and command names are nearly always ASCII: score those without
    // allocating at all (T845).
    if haystack.is_ascii() && query.is_ascii() {
        return fuzzy_score_ascii(haystack.as_bytes(), query);
    }
    let hay = haystack.to_lowercase();
    let hay_len = hay.chars().count();
    let mut total = 0;
    for term in query.split_whitespace() {
        let term = term.to_lowercase();
        let greedy = term_score(&hay, hay_len, &term)?;
        let run = run_score(&hay, hay_len, &term).unwrap_or(i32::MIN);
        total = add_score(total, greedy.max(run));
    }

    // Bonus for matching the whole (whitespace-normalized) query.
    let mut q = String::new();
    for term in query.split_whitespace() {
        if !q.is_empty() {
            q.push(' ');
        }
        q.push_str(term);
    }
    let q = q.to_lowercase();
    if !q.is_empty() {
        if hay == q {
            total = add_score(total, 100); // exact match
        } else if hay.starts_with(&q) {
            total = add_score(total, 40); // prefix match
        } else if hay.contains(&q) {
            total = add_score(total, PHRASE_BONUS); // the whole query, as written
        }
    }
    Some(total)
}

/// [`fuzzy_score`] for an ASCII haystack and query, with no allocation in
/// the common one-term case. ASCII lowercasing is byte-wise and keeps every
/// position, so lowercasing each byte as it is compared gives exactly the
/// scores the general path gives on lowercased copies.
fn fuzzy_score_ascii(hay: &[u8], query: &str) -> Option<i32> {
    let mut total = 0;
    for term in query.split_whitespace() {
        let greedy = term_score_ascii(hay, term.as_bytes())?;
        let run = run_score_ascii(hay, term.as_bytes()).unwrap_or(i32::MIN);
        total = add_score(total, greedy.max(run));
    }
    // Bonus for matching the whole (whitespace-normalized) query.
    let mut terms = query.split_whitespace();
    let bonus = match (terms.next(), terms.next()) {
        (None, _) => 0,
        (Some(only), None) => whole_query_bonus(hay, only.as_bytes()),
        (Some(_), Some(_)) => {
            let q = query.split_whitespace().collect::<Vec<_>>().join(" ");
            whole_query_bonus(hay, q.as_bytes())
        }
    };
    Some(add_score(total, bonus))
}

/// 100 when `hay` is the query `q`, 40 when it starts with it, ignoring
/// ASCII case.
fn whole_query_bonus(hay: &[u8], q: &[u8]) -> i32 {
    if hay.eq_ignore_ascii_case(q) {
        100 // exact match
    } else if hay
        .get(..q.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(q))
    {
        40 // prefix match
    } else if !q.is_empty() && hay.windows(q.len()).any(|w| w.eq_ignore_ascii_case(q)) {
        PHRASE_BONUS // the whole query, as written
    } else {
        0
    }
}

/// Bonus for a haystack that contains the whole (whitespace-normalized)
/// query as written, so typing "server log" puts "Show Server Log" above a
/// haystack that only scatters those letters about.
const PHRASE_BONUS: i32 = 25;

/// The score of `needle`'s best contiguous occurrence in `hay`, scored the way
/// [`term_score`] scores matched positions, or `None` when it does not occur
/// as a run. The greedy walk takes each letter at its first chance, so for
/// "server" in "Tools › Language Server" it picked letters out of "Tools" and
/// "Language" and missed the word itself; a term that is really there as a
/// word must score as one.
///
/// Within the run, every matched character after the first is contiguous
/// (15 each) and a word start exactly when the needle's own previous
/// character is not alphanumeric; only the first character's bonus depends
/// on the haystack.
fn run_score_from(
    starts: impl Iterator<Item = (usize, Option<char>)>,
    needle: &str,
    hay_len: usize,
) -> Option<i32> {
    let n = needle.chars().count();
    let inner = needle
        .chars()
        .zip(needle.chars().skip(1))
        .map(|(before, _)| if before.is_alphanumeric() { 15 } else { 25 })
        .fold(0i32, add_score);
    let length = i32::try_from(hay_len).unwrap_or(i32::MAX);
    let length_penalty = length.checked_div(4).unwrap_or(0);
    let best = starts
        .map(|(p, before)| {
            let start = if before.is_none_or(|c| !c.is_alphanumeric()) {
                10
            } else {
                0
            };
            let early = i32::try_from(p).unwrap_or(i32::MAX);
            add_score(inner, start)
                .checked_sub(early)
                .unwrap_or(i32::MIN)
                .checked_sub(length_penalty)
                .unwrap_or(i32::MIN)
        })
        .max()?;
    (n > 0).then_some(best)
}

/// [`run_score_from`] over an ASCII haystack, comparing without case.
fn run_score_ascii(hay: &[u8], needle: &[u8]) -> Option<i32> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let needle_text = std::str::from_utf8(needle).ok()?.to_ascii_lowercase();
    let starts = hay
        .windows(needle.len())
        .enumerate()
        .filter(|(_, w)| w.eq_ignore_ascii_case(needle))
        .map(|(p, _)| {
            let before = p
                .checked_sub(1)
                .and_then(|i| hay.get(i))
                .map(|b| char::from(*b));
            (p, before)
        });
    run_score_from(starts, &needle_text, hay.len())
}

/// [`run_score_from`] over an already-lowercased haystack of `hay_len` chars.
fn run_score(hay: &str, hay_len: usize, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return None;
    }
    let mut before = None;
    let mut starts = Vec::new();
    for (p, (byte, c)) in hay.char_indices().enumerate() {
        if hay.get(byte..).is_some_and(|rest| rest.starts_with(needle)) {
            starts.push((p, before));
        }
        before = Some(c);
    }
    run_score_from(starts.into_iter(), needle, hay_len)
}

/// [`term_score`] over ASCII bytes, lowercasing each as it is compared.
fn term_score_ascii(hay: &[u8], needle: &[u8]) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut prev: Option<usize> = None;
    let mut first: Option<usize> = None;
    let mut cursor = hay.iter().enumerate();
    let mut before: Option<u8> = None;
    for nc in needle {
        let nc = nc.to_ascii_lowercase();
        let mut found = None;
        for (idx, hc) in cursor.by_ref() {
            let preceding = before;
            before = Some(*hc);
            if hc.to_ascii_lowercase() == nc {
                found = Some((idx, preceding));
                break;
            }
        }
        let (idx, preceding) = found?;
        if first.is_none() {
            first = Some(idx);
        }
        if prev.is_some_and(|p| p.checked_add(1) == Some(idx)) {
            score = add_score(score, 15); // contiguous with the previous matched char
        }
        if preceding.is_none_or(|c| !c.is_ascii_alphanumeric()) {
            score = add_score(score, 10); // start of a word (or of the haystack)
        }
        prev = Some(idx);
    }
    // Earlier is better, and a shorter haystack is slightly better.
    let early = i32::try_from(first.unwrap_or(0)).unwrap_or(i32::MAX);
    let length = i32::try_from(hay.len()).unwrap_or(i32::MAX);
    score = score.checked_sub(early).unwrap_or(i32::MIN);
    score = score
        .checked_sub(length.checked_div(4).unwrap_or(0))
        .unwrap_or(i32::MIN);
    Some(score)
}

/// Score a single (already-lowercased) term against the lowercased `hay`, whose
/// length in `char`s the caller has already counted. `None` when the term is not
/// a subsequence.
///
/// One forward pass, no indexing: the haystack is walked as characters while the
/// character *before* the cursor is carried along, which is all the word-start
/// bonus needs. Scores are positional in `char`s, not bytes, so the numbers match
/// what a `Vec<char>` walk produced.
fn term_score(hay: &str, hay_len: usize, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut prev: Option<usize> = None;
    let mut first: Option<usize> = None;
    let mut cursor = hay.chars().enumerate();
    let mut before: Option<char> = None;
    for nc in needle.chars() {
        let mut found = None;
        for (idx, hc) in cursor.by_ref() {
            let preceding = before;
            before = Some(hc);
            if hc == nc {
                found = Some((idx, preceding));
                break;
            }
        }
        let (idx, preceding) = found?;
        if first.is_none() {
            first = Some(idx);
        }
        if prev.is_some_and(|p| p.checked_add(1) == Some(idx)) {
            score = add_score(score, 15); // contiguous with the previous matched char
        }
        if preceding.is_none_or(|c| !c.is_alphanumeric()) {
            score = add_score(score, 10); // start of a word (or of the haystack)
        }
        prev = Some(idx);
    }
    // Earlier is better, and a shorter haystack is slightly better.
    let early = i32::try_from(first.unwrap_or(0)).unwrap_or(i32::MAX);
    let length = i32::try_from(hay_len).unwrap_or(i32::MAX);
    score = score.checked_sub(early).unwrap_or(i32::MIN);
    score = score
        .checked_sub(length.checked_div(4).unwrap_or(0))
        .unwrap_or(i32::MIN);
    Some(score)
}

/// Parse a `path:line[:col]` suffix. Returns the path part and an optional
/// (line, col) target.
///
/// A Windows absolute path's drive letter (`C:\src\lib.rs`) carries its own
/// colon, indistinguishable from the `path:line` separator by position
/// alone — skip over it first (T547: a real Windows CI run found this left
/// `C:\src\lib.rs:12` parsing as path `"C"`, line `"\src\lib.rs:12"` \[not a
/// number, so no target at all\] instead of path `"C:\src\lib.rs"`, line
/// `12`).
#[must_use]
pub fn parse_path_target(input: &str) -> (String, Option<(usize, usize)>) {
    let drive_len = windows_drive_prefix_len(input);
    let (drive, rest) = input.split_at(drive_len);
    let mut parts = rest.splitn(3, ':');
    let path = format!("{drive}{}", parts.next().unwrap_or(""));
    let line = parts.next().and_then(|s| s.parse::<usize>().ok());
    let col = parts.next().and_then(|s| s.parse::<usize>().ok());
    match line {
        Some(l) => (path, Some((l, col.unwrap_or(1)))),
        None => (path, None),
    }
}

/// The length of a leading Windows drive-letter prefix (a single ASCII
/// letter, a colon, then `\` or `/`), or 0 when `input` doesn't start with
/// one. Anything else with a colon early in the string (a relative path, a
/// URL-ish scheme, …) is left alone.
fn windows_drive_prefix_len(input: &str) -> usize {
    let mut bytes = input.bytes();
    match (bytes.next(), bytes.next(), bytes.next()) {
        (Some(letter), Some(b':'), Some(b'\\' | b'/')) if letter.is_ascii_alphabetic() => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_prefix_round_trips_through_from_input() {
        for mode in [
            Mode::Files,
            Mode::Commands,
            Mode::Buffers,
            Mode::GotoLine,
            Mode::Symbols,
            Mode::WorkspaceSymbols,
        ] {
            assert_eq!(Mode::from_input(&format!("{}abc", mode.prefix())), mode);
        }
        let mut p = Palette::new();
        p.input = "@@foo".into();
        p.selected = 3;
        let m = PaletteMemory::of(&p, false);
        assert_eq!(
            (m.mode, m.query.as_str(), m.selected),
            (Mode::WorkspaceSymbols, "foo", 3)
        );
        assert_eq!(m.input(), "@@foo");
    }

    /// The pre-optimization implementation, kept as the reference the current
    /// one must agree with (see `fuzzy_score_matches_the_reference`); since
    /// the first-hour round 3 it also scores a term's best contiguous run and
    /// the whole-phrase bonus, naively.
    fn reference_score(haystack: &str, query: &str) -> Option<i32> {
        fn term(hay: &[char], needle: &str) -> Option<i32> {
            if needle.is_empty() {
                return Some(0);
            }
            let mut hi = 0usize;
            let mut score = 0i32;
            let mut prev: Option<usize> = None;
            let mut first: Option<usize> = None;
            for nc in needle.chars() {
                let mut found = None;
                while hi < hay.len() {
                    let here = hi;
                    hi += 1;
                    if hay[here] == nc {
                        found = Some(here);
                        break;
                    }
                }
                let idx = found?;
                if first.is_none() {
                    first = Some(idx);
                }
                if prev.is_some_and(|p| p + 1 == idx) {
                    score += 15;
                }
                if idx == 0 || !hay[idx - 1].is_alphanumeric() {
                    score += 10;
                }
                prev = Some(idx);
            }
            score -= i32::try_from(first.unwrap_or(0)).unwrap_or(0);
            score -= i32::try_from(hay.len()).unwrap_or(0) / 4;
            // The best contiguous occurrence, scored position by position.
            let needle: Vec<char> = needle.chars().collect();
            let starts = hay
                .len()
                .checked_sub(needle.len())
                .map_or(0, |last| last + 1);
            let run = (0..starts)
                .filter(|&p| hay[p..p + needle.len()] == needle[..])
                .map(|p| {
                    let mut s = 0i32;
                    for i in 0..needle.len() {
                        if i > 0 {
                            s += 15;
                        }
                        let at = p + i;
                        if at == 0 || !hay[at - 1].is_alphanumeric() {
                            s += 10;
                        }
                    }
                    s - i32::try_from(p).unwrap_or(0) - i32::try_from(hay.len()).unwrap_or(0) / 4
                })
                .max();
            Some(run.map_or(score, |r| r.max(score)))
        }

        let hay: Vec<char> = haystack.to_lowercase().chars().collect();
        let mut total = 0;
        for t in query.split_whitespace() {
            total += term(&hay, &t.to_lowercase())?;
        }
        let q = query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if !q.is_empty() {
            let hs: String = hay.iter().collect();
            if hs == q {
                total += 100;
            } else if hs.starts_with(&q) {
                total += 40;
            } else if hs.contains(&q) {
                total += PHRASE_BONUS;
            }
        }
        Some(total)
    }

    /// Fixed cases the reference and the current implementation must agree on,
    /// including the ones that make the two walks differ if the rewrite is wrong:
    /// non-ASCII (byte index != char index), a match at offset 0, punctuation
    /// before a match, and a query that is the whole haystack.
    #[test]
    fn fuzzy_score_matches_the_reference() {
        const CASES: &[(&str, &str)] = &[
            ("Sort Lines", "sl"),
            ("Toggle Spellcheck", "sl"),
            ("crates/vix-editor/src/editor.rs", "edsrc"),
            ("crates/vix-org-table/src/lib.rs", "org tab"),
            ("Ünicode Ärger straße", "üä"),
            ("日本語のファイル.rs", "本語"),
            ("a", "a"),
            ("a-b-c", "abc"),
            ("", ""),
            ("", "x"),
            ("Sort Lines", ""),
            ("Sort Lines", "   "),
            ("sort lines", "sort lines"),
            ("sort lines extra", "sort lines"),
            ("no match here", "zzz"),
            ("Open/PKG0/Mod1/Item12.RS", "pkg mod item"),
            ("README.md", "readme.MD"),
            ("README.md", "READ"),
            ("a b", "a  b"),
            ("Tools › Language Server › Show Server Log", "server log"),
            ("Tools › Insert › Org › Verbatim =", "server log"),
            ("über straße", "straße"),
        ];
        for (haystack, query) in CASES {
            assert_eq!(
                fuzzy_score(haystack, query),
                reference_score(haystack, query),
                "diverged on ({haystack:?}, {query:?})"
            );
        }
    }

    proptest::proptest! {
        /// Over arbitrary text, the rewrite scores exactly what the reference
        /// scored — same ranking, same matches, same misses.
        #[test]
        fn fuzzy_score_matches_the_reference_for_any_input(
            haystack in ".{0,64}",
            query in ".{0,16}",
        ) {
            proptest::prop_assert_eq!(
                fuzzy_score(&haystack, &query),
                reference_score(&haystack, &query)
            );
        }

        /// The allocation-free ASCII path (T845) agrees with the reference
        /// on mixed-case paths, punctuation and multi-term queries.
        #[test]
        fn ascii_fuzzy_score_matches_the_reference(
            haystack in "[A-Za-z0-9_./ -]{0,48}",
            query in "[A-Za-z0-9_./ -]{0,12}",
        ) {
            proptest::prop_assert_eq!(
                fuzzy_score(&haystack, &query),
                reference_score(&haystack, &query)
            );
        }
    }

    #[test]
    fn from_input_distinguishes_at_and_double_at() {
        let p = Palette::default();
        assert_eq!(p.input, "");
        assert!(
            fuzzy_score("hello", "hello").unwrap() > fuzzy_score("hello world", "hello").unwrap()
        );
        assert!(matches!(Mode::from_input("@foo"), Mode::Symbols));
        assert!(matches!(Mode::from_input("@@foo"), Mode::WorkspaceSymbols));
        assert!(matches!(Mode::from_input("@@"), Mode::WorkspaceSymbols));
    }

    #[test]
    fn fuzzy_score_matches_like_fuzzy_match() {
        assert!(fuzzy_score("Sort Lines", "sl").is_some());
        assert!(fuzzy_score("Sort Lines", "xz").is_none());
        assert!(fuzzy_score("anything", "").is_some()); // empty query matches
        assert!(fuzzy_match("Sort Lines", "sl"));
        assert!(!fuzzy_match("Sort Lines", "qq"));
    }

    /// Typing the words of a command finds that command first: "server log"
    /// used to rank "Tools › Insert › Org › Verbatim =" (whose scattered
    /// letters the greedy walk found earlier) above "Show Server Log", so
    /// Enter ran the wrong command and typed into the buffer.
    #[test]
    fn whole_words_beat_letters_scattered_earlier() {
        let right = fuzzy_score("Tools › Language Server › Show Server Log", "server log").unwrap();
        let wrong = fuzzy_score("Tools › Insert › Org › Verbatim =", "server log").unwrap();
        assert!(right > wrong, "{right} <= {wrong}");
        let right = fuzzy_score("Run › Start", "run start").unwrap();
        let wrong = fuzzy_score("Select: Parameter (Around)", "run start");
        assert!(wrong.is_none_or(|w| right > w));
    }

    #[test]
    fn fuzzy_score_ranks_word_starts_above_mid_word() {
        // "sl" as word-initials of Sort Lines beats the mid-word run in Spellcheck.
        let a = fuzzy_score("Sort Lines", "sl").unwrap();
        let b = fuzzy_score("Toggle Spellcheck", "sl").unwrap();
        assert!(a > b, "word-start match {a} should beat mid-word {b}");
    }

    #[test]
    fn fuzzy_score_prefers_exact_and_prefix() {
        let exact = fuzzy_score("undo", "undo").unwrap();
        let prefix = fuzzy_score("undo selection", "undo").unwrap();
        let scattered = fuzzy_score("under do", "undo").unwrap();
        assert!(exact > prefix, "exact {exact} > prefix {prefix}");
        assert!(
            prefix > scattered,
            "prefix {prefix} > scattered {scattered}"
        );
    }

    #[test]
    fn query_strips_the_right_prefix_width() {
        let mut p = Palette::new();
        p.input = "@@Widget".into();
        assert!(matches!(p.mode(), Mode::WorkspaceSymbols));
        assert_eq!(p.query(), "Widget");
        p.input = "@local".into();
        assert!(matches!(p.mode(), Mode::Symbols));
        assert_eq!(p.query(), "local");
    }

    #[test]
    fn parse_path_target_splits_path_line_and_column() {
        assert_eq!(
            parse_path_target("src/lib.rs:12:5"),
            ("src/lib.rs".to_string(), Some((12, 5)))
        );
        assert_eq!(
            parse_path_target("src/lib.rs:12"),
            ("src/lib.rs".to_string(), Some((12, 1)))
        );
        assert_eq!(
            parse_path_target("src/lib.rs"),
            ("src/lib.rs".to_string(), None)
        );
    }

    #[test]
    fn parse_path_target_keeps_a_windows_drive_letter_out_of_the_split() {
        // T547: a real Windows CI run found `splitn(3, ':')` alone treated
        // the drive letter's own colon as the path:line separator, parsing
        // `C:\src\lib.rs:12` as path "C", line "\src\lib.rs:12" (not a
        // number, so no target at all) instead of the intended path/line.
        assert_eq!(
            parse_path_target(r"C:\src\lib.rs:12:5"),
            (r"C:\src\lib.rs".to_string(), Some((12, 5)))
        );
        assert_eq!(
            parse_path_target(r"C:\src\lib.rs:12"),
            (r"C:\src\lib.rs".to_string(), Some((12, 1)))
        );
        assert_eq!(
            parse_path_target(r"C:\src\lib.rs"),
            (r"C:\src\lib.rs".to_string(), None)
        );
        // Forward-slash form (also valid on Windows) works the same way.
        assert_eq!(
            parse_path_target("C:/src/lib.rs:12"),
            ("C:/src/lib.rs".to_string(), Some((12, 1)))
        );
        // A relative path that merely starts with a letter isn't mistaken
        // for a drive prefix -- there's no `:` right after the first char.
        assert_eq!(
            parse_path_target("a.rs:3"),
            ("a.rs".to_string(), Some((3, 1)))
        );
    }
}

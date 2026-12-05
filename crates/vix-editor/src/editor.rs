//! Tabbed editor: a stack of buffers, each backed by an `editor_core`
//! widget (Tree-sitter syntax highlighting, history, selection, clipboard).
//!
//! The code editor addresses the cursor as a flat character offset; this module
//! converts to/from 1-based line/column for the status bar and go-to-line.
//!
//! [`Editor`] owns the tab list and the display flags; each [`Tab`] owns one
//! `CodeEditor` plus file metadata. All disk access goes through
//! `vix_authority::current()` (T710) so remote workspaces behave like local
//! ones. Rendering lives in the App shell's `src/ui.rs`, not here.
//!
//! Spec: `crates/vix-editor/spec/index.md`.

use std::io;
use std::path::{Path, PathBuf};

use ratatui::layout::Rect;
use ratatui::style::Style;
#[cfg(feature = "image")]
pub use ratatui_image::protocol::StatefulProtocol as ImageProtocol;

/// Stand-in for the terminal-graphics protocol in a build without the `image`
/// feature: it can never be constructed, so `Tab::image` is always `None`.
#[cfg(not(feature = "image"))]
pub enum ImageProtocol {}
use vix_editor_core::actions::{Duplicate, InsertText, MoveDown, MoveUp, SelectAll};
use vix_editor_core::code::Code;
pub use vix_editor_core::editor::Editor as CodeEditor;
use vix_editor_core::utils::get_lang_for;
// Sentence boundaries are shared with the Edit → Transpose → Sentences command,
// so navigation and transposition split text the same way.
use vix_textops::{sentence_start_before, sentence_start_from};

use vix_theme as theme;

/// Whether line `row` is blank — empty or only whitespace. Out-of-range rows are
/// treated as blank.
fn line_is_blank(code: &Code, row: usize) -> bool {
    if row >= code.len_lines() {
        return true;
    }
    let start = code.line_to_char(row);
    let len = code.line_len(row);
    code.char_slice(start, start + len)
        .chars()
        .all(|c: char| c.is_whitespace())
}

/// Whether `row` is part of a section break: a run of two or more consecutive
/// blank lines. `n` is the total line count.
fn is_section_break(code: &Code, row: usize, n: usize) -> bool {
    line_is_blank(code, row)
        && ((row > 0 && line_is_blank(code, row - 1))
            || (row + 1 < n && line_is_blank(code, row + 1)))
}

/// Char offsets where each word begins: a word char whose predecessor is not a
/// word char. The Go → Word navigation's definition of a word start, as it
/// was computed before T851 (on a copy of the whole text); kept as the
/// tests' oracle.
#[cfg(test)]
fn word_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut prev_word = false;
    for (i, c) in text.chars().enumerate() {
        let word = is_word_char(c);
        if word && !prev_word {
            starts.push(i);
        }
        prev_word = word;
    }
    starts
}

/// What [`Editor::reload_clean_from_disk_checked`] did (T656).
#[derive(Debug, Default)]
pub struct Reload {
    /// How many buffers were replaced with their file's new content.
    pub reloaded: usize,
    /// Buffers whose file the open-time guard refused (a FIFO or device, too
    /// large, binary), kept unchanged: `(path, why)`.
    pub refused: Vec<(PathBuf, vix_fileops::TextReadError)>,
}

/// On-save text-normalization options (from `Settings` in `vix-settings`).
#[derive(Clone, Copy)]
pub struct SaveOptions {
    /// Strip trailing spaces/tabs from every line.
    pub trim_trailing_whitespace: bool,
    /// Append a final newline if the (non-empty) file lacks one.
    pub ensure_final_newline: bool,
}

/// What saving `text` with `opts` writes, and how it differs: the char ranges
/// of the trailing spaces and tabs removed (in order, not overlapping) and
/// whether a final newline is added. Line breaks, a CRLF line's `\r` included,
/// are kept. Lines in `keep` (0-based) are left as they are.
fn normalize_for_save(
    text: &str,
    opts: SaveOptions,
    keep: &[usize],
) -> (String, Vec<(usize, usize)>, bool) {
    let mut data = String::with_capacity(text.len());
    let mut removed = Vec::new();
    if opts.trim_trailing_whitespace {
        let mut at = 0usize;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                data.push('\n');
                at = at.saturating_add(1);
            }
            let (body, cr) = line
                .strip_suffix('\r')
                .map_or((line, ""), |body| (body, "\r"));
            let kept = if keep.contains(&i) {
                body
            } else {
                body.trim_end_matches([' ', '\t'])
            };
            let end = at.saturating_add(body.chars().count());
            if kept.len() < body.len() {
                removed.push((at.saturating_add(kept.chars().count()), end));
            }
            data.push_str(kept);
            data.push_str(cr);
            at = end.saturating_add(cr.len());
        }
    } else {
        data.push_str(text);
    }
    let newline = opts.ensure_final_newline && !data.is_empty() && !data.ends_with('\n');
    if newline {
        data.push('\n');
    }
    (data, removed, newline)
}

/// File extensions opened as images rather than text.
#[must_use]
pub fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tiff" | "tif")
    )
}

/// Whether `path` names a PDF, opened in a PDF tab (T803) rather than as text.
#[must_use]
pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Marker passed to the code editor for search hits. The monochrome theme
/// renders marks as underlines, so the specific value is not shown as a color.
pub const SEARCH_MARK: &str = "search";

/// The path prefix of a buffer that belongs to someone else's Cowork session
/// (`cowork:src/main.rs`). Such a path is synthetic: [`Editor::save_active`]
/// and [`Editor::save_active_as`] refuse it.
pub const REMOTE_PATH_PREFIX: &str = "cowork:";

/// Whether `path` is a synthetic Cowork path (see [`REMOTE_PATH_PREFIX`]).
#[must_use]
pub fn is_remote_path(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|p| p.starts_with(REMOTE_PATH_PREFIX))
}

/// Apply the current theme's styles to a code editor.
///
/// With a custom JSON theme active, the editor uses its per-region foreground,
/// its syntax colors, and its cursor color; otherwise everything is monochrome
/// (foreground only, no token colors) and the cursor is a reversed block.
fn apply_theme(ed: &mut CodeEditor) {
    ed.set_text_style(
        Style::default()
            .fg(theme::region_fg(theme::Region::Editor))
            .add_modifier(theme::region_modifiers(theme::Region::Editor)),
    );
    ed.set_line_number_style(theme::dim());
    ed.set_selection_style(theme::selected());
    ed.set_whitespace_style(theme::dim());
    ed.set_bracket_style(theme::selected());

    // Syntax token colors from the active custom theme (empty == monochrome).
    let syntax = theme::syntax_theme();
    let pairs: Vec<(&str, &str)> = syntax.iter().map(|(t, hex)| (*t, hex.as_str())).collect();
    ed.set_syntax_theme(&pairs);

    // Block cursor: the custom theme's cursor color (drawn as the cell bg, with
    // the editor background as fg so the glyph stays legible), else reversed.
    let cursor = match theme::editor_cursor() {
        Some(color) => Style::default()
            .bg(color)
            .fg(theme::region_bg(theme::Region::Editor)),
        None => theme::selected(),
    };
    ed.set_cursor_style(Some(cursor));
}

#[expect(
    clippy::expect_used,
    reason = "invariant established earlier in this function"
)]
/// Build a configured `CodeEditor` for `text`, choosing the grammar from `path`
/// (and a shebang in `text`). Unknown grammars fall back to plain text.
fn make_editor(path: Option<&Path>, text: &str, flags: Flags, indent: &str) -> CodeEditor {
    let lang = lang_for_path(path, text);
    // An empty syntax theme keeps the editor monochrome (no token colors), as the
    // theme spec requires. `CodeEditor::new` falls back to plain "text" on an
    // unknown grammar.
    let ed = CodeEditor::new(&lang, text, Vec::new())
        .or_else(|_| CodeEditor::new("text", text, Vec::new()))
        .expect("code editor init for plain text never fails");
    configure_editor(ed, flags, indent)
}

/// [`make_editor`] over text already in a rope, as a file open builds it
/// while reading (T749): the text is never copied into a `String`.
#[expect(
    clippy::expect_used,
    reason = "the plain-text grammar always initializes, as in make_editor"
)]
fn make_editor_from_rope(path: &Path, text: ropey::Rope, flags: Flags, indent: &str) -> CodeEditor {
    // Only the first line matters to language detection (a shebang).
    let first_line = text.lines().next().map_or_default(String::from);
    let lang = lang_for_path(Some(path), &first_line);
    let ed = CodeEditor::from_rope(&lang, text, Vec::new())
        .expect("code editor init for plain text never fails");
    configure_editor(ed, flags, indent)
}

/// The language of a buffer named by `path` whose text starts with `text`.
fn lang_for_path(path: Option<&Path>, text: &str) -> String {
    let name = path
        .and_then(|p| p.file_name())
        .map_or_default(|s| s.to_string_lossy().into_owned());
    if name.is_empty() {
        "text".to_string()
    } else {
        get_lang_for(&name, text)
    }
}

/// Apply the editor-wide display flags, indent, and theme to a new buffer.
fn configure_editor(mut ed: CodeEditor, flags: Flags, indent: &str) -> CodeEditor {
    ed.show_line_numbers(flags.contains(Flags::LINE_NUMBERS));
    ed.show_whitespace(flags.contains(Flags::SHOW_WHITESPACE));
    ed.set_soft_wrap(flags.contains(Flags::SOFT_WRAP));
    ed.set_indent(Some(indent.to_string()));
    apply_theme(&mut ed);
    ed
}

/// Build a small, theme-styled, single-line text field holding `content`. Used by
/// the Vix menu's Website/Email dialogs so the text is selectable and copyable
/// from inside the TUI (select with the mouse or keyboard, then `Ctrl+C`).
///
/// # Panics
///
/// Never in practice: the underlying `"text"` grammar always initializes.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "invariant established earlier in this function"
)]
pub fn text_field(content: &str) -> CodeEditor {
    let mut ed = CodeEditor::new("text", content, Vec::new())
        .expect("text field init for plain text never fails");
    ed.show_line_numbers(false);
    apply_theme(&mut ed);
    ed
}

/// Whether the OS lets this user write a tab's file (T572).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FsAccess {
    /// The file can be written (or has no file yet).
    #[default]
    Writable,
    /// The OS won't let this user write the file.
    ReadOnly,
}

/// Whether a tab's path matched the `read_only_paths` setting on open (T662).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PathAccess {
    /// An ordinary path.
    #[default]
    Normal,
    /// A dependency or toolchain path: the tab opened read-only.
    Protected,
}

/// One open buffer shown as one tab.
#[non_exhaustive]
pub struct Tab {
    /// The underlying code-editor widget/state.
    pub editor: CodeEditor,
    /// File path backing this buffer, or `None` for an untitled buffer.
    pub path: Option<PathBuf>,
    /// Set when the buffer has unsaved edits.
    pub dirty: bool,
    /// Ephemeral preview tab (single-click / arrow-scan from the explorer).
    pub preview: bool,
    /// When set, this tab shows an image instead of the text editor. A PDF
    /// tab keeps its current page crop here (T803).
    pub image: Option<ImageProtocol>,
    /// When set, this is a read-only PDF tab (T803): the document, its page
    /// view and rendered page. Its text view lives in `editor`.
    pub pdf: Option<Box<crate::pdf::PdfDoc>>,
    /// When set, the buffer is locked against edits (view-only).
    pub read_only: bool,
    /// When set, the file on disk isn't writable by this user (T572).
    /// Separate from `read_only`: edits stay allowed (so Save As works) and
    /// toggling View-only never clears it.
    pub fs_access: FsAccess,
    /// [`PathAccess::Protected`] when opened under a `read_only_paths` glob
    /// (T662), so it started locked; the title shows the lock until View →
    /// Read Only unlocks it.
    pub path_access: PathAccess,
    /// The encoding and BOM the file was read in, and is saved back in
    /// (T661). UTF-8 for a new buffer.
    pub encoding: vix_encoding::TextEncoding,
    /// The file's version on disk as this buffer last saw it (T713), for the
    /// save-conflict check. Only captured while [`Flags::CHECK_CONFLICTS`]
    /// is on; [`DiskStamp::Unknown`] otherwise.
    pub disk_stamp: DiskStamp,
    /// Hot-exit bookkeeping (T629): the untitled buffer's session id and
    /// what was last backed up, so an idle pass skips an unchanged buffer.
    pub backup: BackupMark,
    /// How long this buffer's text may live (T805): [`Retention::Ordinary`]
    /// for everything except sensitive results (a FHIR reply and what is
    /// opened from it), which stay in memory until saved.
    pub retention: Retention,
}

/// How long a [`Tab`]'s text may live (T805).
///
/// A sensitive result (protected health information from a FHIR server) is
/// held in memory only: hot exit never backs it up, so it is gone after a
/// crash or a quit unless the user saved it. Saving it (Save As) is the
/// deliberate export, after which the tab is an ordinary file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Retention {
    /// An ordinary buffer: unsaved text is backed up for crash recovery.
    #[default]
    Ordinary,
    /// In memory only until saved: never backed up, never restored.
    MemoryOnly,
}

/// What hot exit (T629) knows about a [`Tab`]'s backup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BackupMark {
    /// An untitled buffer's stable session id, given on its first backup
    /// (or kept from the backup it was recovered from).
    pub session_id: Option<String>,
    /// The edit revision whose text the backup holds; `None` when there is
    /// no backup of this buffer's current edits.
    pub revision: Option<u64>,
    /// When the backup was last written.
    pub written_at: Option<std::time::Instant>,
}

/// What a [`Tab`] knows about its file's version on disk (T713): captured
/// when the file is read and after each save, compared by
/// `vix_authority::same_version` before the next save.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiskStamp {
    /// Not captured (conflict checking is off, or the buffer has no file):
    /// a save writes without checking.
    #[default]
    Unknown,
    /// The file did not exist.
    Missing,
    /// The file's stat when last read or written.
    Seen(vix_authority::FileStat),
}

impl DiskStamp {
    /// The stamp for `path` as the current authority sees it now.
    #[must_use]
    pub fn capture(path: &Path) -> Self {
        vix_authority::current()
            .metadata(path)
            .map_or(Self::Missing, Self::Seen)
    }
}

impl Tab {
    /// Whether this tab displays an image rather than editable text: an
    /// image tab, or a PDF tab showing its page (not its text view).
    pub fn is_image(&self) -> bool {
        self.image.is_some()
            || self
                .pdf
                .as_ref()
                .is_some_and(|d| d.view.mode == crate::pdf::Mode::Page)
    }

    /// Whether this is a PDF tab (T803), in either view.
    pub fn is_pdf(&self) -> bool {
        self.pdf.is_some()
    }

    /// Whether this buffer's text lives in memory only until saved (T805):
    /// hot exit skips it and nothing restores it.
    pub fn is_memory_only(&self) -> bool {
        self.retention == Retention::MemoryOnly
    }

    /// Whether this buffer belongs to someone else's Cowork session (its path
    /// is the synthetic [`REMOTE_PATH_PREFIX`] form and it never reaches disk
    /// from here).
    pub fn is_remote(&self) -> bool {
        self.path.as_deref().is_some_and(is_remote_path)
    }

    /// Whether this is an untitled buffer that was never edited: no path,
    /// no unsaved changes, no text, and no edit ever made to it.
    #[must_use]
    pub fn is_pristine_scratch(&self) -> bool {
        self.path.is_none()
            && !self.dirty
            && self.editor.code_ref().len_chars() == 0
            && self.editor.code_ref().revision() == 0
    }

    /// Whole buffer text.
    pub fn text(&self) -> String {
        self.editor.get_content()
    }

    /// Buffer split into lines (no trailing empty element).
    pub fn lines(&self) -> Vec<String> {
        self.text()
            .lines()
            .map(std::string::ToString::to_string)
            .collect()
    }

    /// Title shown on the tab and in the buffer switcher.
    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map_or_else(
            || t!("ui.untitled").to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        let icon = theme::file_icon(&name);
        let flag = if self.dirty {
            format!(" {}", theme::icon::FILE_DIRTY)
        } else {
            String::new()
        };
        let lock = if self.fs_access == FsAccess::ReadOnly
            || (self.path_access == PathAccess::Protected && self.read_only)
        {
            " 🔒"
        } else {
            ""
        };
        format!("{icon} {name}{flag}{lock}")
    }

    /// Full path for display (status bar / buffer switcher), or the translated
    /// "untitled" (`ui.untitled`).
    pub fn display_path(&self) -> String {
        self.path.as_ref().map_or_else(
            || t!("ui.untitled").to_string(),
            |p| p.display().to_string(),
        )
    }

    /// 1-based (line, column) of the cursor.
    pub fn cursor_1based(&self) -> (usize, usize) {
        let cur = self.editor.get_cursor();
        let code = self.editor.code_ref();
        let row = code.char_to_line(cur);
        let col = cur - code.line_to_char(row);
        (row + 1, col + 1)
    }

    /// Total line count of this buffer (for the scrollbar).
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.editor.code_ref().len_lines()
    }
}

/// Orientation of an editor split.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitDir {
    /// Two panes side by side.
    Vertical,
    /// Two panes stacked top/bottom.
    Horizontal,
}

bitflags::bitflags! {
    /// [`Editor`]'s independent display toggles (T149): each bit is a
    /// distinct, freely-combinable preference, not one of several
    /// mutually-exclusive modes — a bitset with named accessors is what
    /// actually satisfies `clippy::struct_excessive_bools` here (grouping
    /// the same bools into a sub-struct would not: the lint counts `bool`
    /// fields anywhere, not just on `Editor` itself).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Flags: u8 {
        /// The line-number gutter is shown.
        const LINE_NUMBERS = 1 << 0;
        /// Line numbers are shown relative to the cursor line.
        const RELATIVE_LINE_NUMBERS = 1 << 1;
        /// Visible-whitespace glyphs are shown.
        const SHOW_WHITESPACE = 1 << 2;
        /// Long lines soft-wrap.
        const SOFT_WRAP = 1 << 3;
        /// Saves refuse to overwrite a file that changed on disk since the
        /// buffer last read or wrote it (T713): the tab's [`DiskStamp`] is
        /// captured on open, reload and save, and a save goes through
        /// `Authority::write_atomic_if_unchanged`. On for a remote workspace.
        const CHECK_CONFLICTS = 1 << 4;
        /// The save under way was not asked for (auto-save): a line holding a
        /// caret keeps its trailing blanks, which are still being typed
        /// (T966). The host sets it around such a save.
        const AUTOMATIC_SAVE = 1 << 5;
    }
}

/// The tab strip: a stack of open buffers and the active index.
#[non_exhaustive]
pub struct Editor {
    /// Open buffers, left to right.
    pub tabs: Vec<Tab>,
    /// Index of the active tab.
    pub active: usize,
    /// Display toggles (line numbers, relative line numbers, whitespace,
    /// soft wrap) — see [`Flags`] for what each bit means.
    pub flags: Flags,
    /// String Tab inserts in every buffer (spaces or a tab).
    pub indent: String,
    /// Split layout (a binary tree of panes), when the editor area is divided.
    /// `None` is the normal single-pane case.
    pub split_root: Option<crate::pane_tree::Pane>,
    /// In-order index of the focused leaf within `split_root` (0 when unsplit).
    pub focused_leaf: usize,
    /// The largest file [`Editor::open`] reads without being told to (T571); a
    /// bigger one is refused with a typed error the host can turn into a
    /// confirmation, then reopen with [`Editor::open_unbounded`].
    pub max_text_bytes: u64,
    /// Paths that open read-only (the `read_only_paths` setting, T662).
    pub read_only_paths: vix_fileops::PathPatterns,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new(Flags::LINE_NUMBERS, "    ".to_string())
    }
}

impl Editor {
    /// Create an editor with one empty buffer and the given display /
    /// indentation settings.
    #[must_use]
    pub fn new(flags: Flags, indent: String) -> Self {
        let mut e = Editor {
            tabs: Vec::new(),
            active: 0,
            flags,
            indent,
            split_root: None,
            focused_leaf: 0,
            max_text_bytes: vix_fileops::MAX_TEXT_BYTES,
            read_only_paths: vix_fileops::PathPatterns::default(),
        };
        e.new_tab();
        e
    }

    /// The active tab, if any.
    #[must_use]
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// Mutable access to the active tab, if any.
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// Whether the editor area is split into more than one pane.
    #[must_use]
    pub fn is_split(&self) -> bool {
        self.split_root.is_some()
    }

    /// Split the focused pane in `dir`, showing another tab (the next one, else
    /// the active tab) in the new pane. Creates the split on the first call; later
    /// calls split the currently focused pane. Capped at `MAX_LEAVES` panes.
    pub fn set_split(&mut self, dir: SplitDir) {
        let other = (0..self.tabs.len())
            .find(|&i| i != self.active)
            .unwrap_or(self.active);
        match self.split_root.as_mut() {
            None => {
                self.split_root = Some(crate::pane_tree::Pane::Split {
                    dir,
                    ratio: 50,
                    first: Box::new(crate::pane_tree::Pane::Leaf(self.active)),
                    second: Box::new(crate::pane_tree::Pane::Leaf(other)),
                });
                self.focused_leaf = 0;
            }
            Some(root) => {
                root.set_leaf_tab(self.focused_leaf, self.active);
                root.split_leaf(self.focused_leaf, dir, other);
            }
        }
    }

    /// Remove the focused pane, collapsing the split; a single remaining pane
    /// returns to the unsplit state.
    pub fn unsplit(&mut self) {
        let Some(root) = self.split_root.take() else {
            return;
        };
        match root.remove_leaf(self.focused_leaf) {
            Some(tree) if tree.leaf_count() > 1 => {
                self.focused_leaf = self.focused_leaf.min(tree.leaf_count() - 1);
                if let Some(tab) = tree.leaf_tab(self.focused_leaf) {
                    self.active = tab.min(self.tabs.len().saturating_sub(1));
                }
                self.split_root = Some(tree);
            }
            Some(tree) => {
                if let Some(tab) = tree.leaf_tab(0) {
                    self.active = tab.min(self.tabs.len().saturating_sub(1));
                }
                self.split_root = None;
                self.focused_leaf = 0;
            }
            None => {
                self.split_root = None;
                self.focused_leaf = 0;
            }
        }
    }

    /// Sync the focused leaf to the active tab and clamp every leaf to the open
    /// tabs. Call before reading the layout so the focused pane follows `active`.
    fn sync_split(&mut self) {
        let count = self.tabs.len();
        if let Some(root) = self.split_root.as_mut() {
            root.set_leaf_tab(self.focused_leaf, self.active);
            root.clamp_tabs(count);
            self.focused_leaf = self.focused_leaf.min(root.leaf_count().saturating_sub(1));
        }
    }

    /// Focus the leaf at in-order index `i`, making its tab active.
    pub fn focus_leaf(&mut self, i: usize) {
        self.sync_split();
        let Some(root) = self.split_root.as_ref() else {
            return;
        };
        if let Some(tab) = root.leaf_tab(i) {
            self.focused_leaf = i;
            self.active = tab.min(self.tabs.len().saturating_sub(1));
        }
    }

    /// Move focus to the next pane (wrapping), making its tab active.
    pub fn focus_other_pane(&mut self) {
        self.sync_split();
        let Some(root) = self.split_root.as_ref() else {
            return;
        };
        let n = root.leaf_count();
        if n > 0 {
            self.focus_leaf((self.focused_leaf + 1) % n);
        }
    }

    /// The in-order index of the focused pane.
    #[must_use]
    pub fn focused_leaf(&self) -> usize {
        self.focused_leaf
    }

    /// Lay out the split panes into `area` (focused leaf synced to `active`).
    /// Empty when unsplit.
    pub fn split_layout(&mut self, area: Rect) -> Vec<crate::pane_tree::LeafBox> {
        self.sync_split();
        self.split_root.as_ref().map_or_default(|r| r.layout(area))
    }

    /// The split divider rectangles for drawing, given the editor `area`.
    #[must_use]
    pub fn split_dividers(&self, area: Rect) -> Vec<(SplitDir, Rect)> {
        self.split_root
            .as_ref()
            .map_or_default(|r| r.dividers(area))
    }

    /// Focus the pane under `(col, row)` within `area`; returns whether a pane was
    /// hit.
    pub fn focus_pane_at(&mut self, area: Rect, col: u16, row: u16) -> bool {
        self.sync_split();
        let Some(leaf) = self
            .split_root
            .as_ref()
            .and_then(|r| r.leaf_at(area, col, row))
        else {
            return false;
        };
        self.focus_leaf(leaf);
        true
    }

    /// Drag a split divider under `(col, row)` within `area`; returns whether one
    /// was resized.
    pub fn resize_split_at(&mut self, area: Rect, col: u16, row: u16) -> bool {
        self.split_root
            .as_mut()
            .is_some_and(|r| r.resize_at(area, col, row))
    }

    /// Create an empty untitled buffer and focus it.
    pub fn new_tab(&mut self) {
        let editor = make_editor(None, "", self.flags, &self.indent);
        self.tabs.push(Tab {
            editor,
            path: None,
            dirty: false,
            preview: false,
            image: None,
            pdf: None,
            read_only: false,
            fs_access: FsAccess::Writable,
            path_access: PathAccess::Normal,
            encoding: vix_encoding::TextEncoding::UTF8,
            disk_stamp: DiskStamp::Unknown,
            backup: BackupMark::default(),
            retention: Retention::Ordinary,
        });
        self.active = self.tabs.len() - 1;
    }

    /// Open a new untitled tab pre-filled with `content` (e.g. AI output), marked
    /// dirty so the user is reminded to save it. Becomes the active tab.
    pub fn new_tab_with_content(&mut self, content: &str) {
        self.new_tab_with_content_as(content, None);
    }

    /// Like [`Editor::new_tab_with_content`], but highlighted as the language of
    /// `name_hint` (a file name such as `response.json`) while the tab stays
    /// untitled. Like any unsaved buffer it is backed up for crash recovery
    /// (hot exit) unless its [`Tab::retention`] is [`Retention::MemoryOnly`]
    /// (see [`Editor::new_memory_only_tab`]).
    pub fn new_tab_with_content_as(&mut self, content: &str, name_hint: Option<&str>) {
        let editor = make_editor(name_hint.map(Path::new), content, self.flags, &self.indent);
        self.tabs.push(Tab {
            editor,
            path: None,
            dirty: true,
            preview: false,
            image: None,
            pdf: None,
            read_only: false,
            fs_access: FsAccess::Writable,
            path_access: PathAccess::Normal,
            encoding: vix_encoding::TextEncoding::UTF8,
            disk_stamp: DiskStamp::Unknown,
            backup: BackupMark::default(),
            retention: Retention::Ordinary,
        });
        self.active = self.tabs.len() - 1;
    }

    /// Like [`Editor::new_tab_with_content_as`], but the tab's text lives in
    /// memory only until it is saved (T805: a sensitive result, never backed
    /// up or restored). Becomes the active tab.
    pub fn new_memory_only_tab(&mut self, content: &str, name_hint: Option<&str>) {
        self.new_tab_with_content_as(content, name_hint);
        if let Some(tab) = self.tabs.last_mut() {
            tab.retention = Retention::MemoryOnly;
        }
    }

    /// Open an image file in a tab, rendered with the given protocol.
    #[cfg(feature = "image")]
    pub fn open_image(&mut self, path: &Path, proto: ImageProtocol) {
        let canon = vix_authority::current()
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(canon.as_path()))
        {
            self.tabs[i].image = Some(proto);
            self.active = i;
            return;
        }
        let editor = make_editor(Some(&canon), "", self.flags, &self.indent);
        self.tabs.push(Tab {
            editor,
            path: Some(canon),
            dirty: false,
            preview: false,
            image: Some(proto),
            pdf: None,
            read_only: false,
            fs_access: FsAccess::Writable,
            path_access: PathAccess::Normal,
            encoding: vix_encoding::TextEncoding::UTF8,
            disk_stamp: DiskStamp::Unknown,
            backup: BackupMark::default(),
            retention: Retention::Ordinary,
        });
        self.active = self.tabs.len() - 1;
    }

    /// Open `doc` in a read-only PDF tab for `path` (T803), or replace the
    /// document of the tab already showing it, and focus that tab.
    pub fn open_pdf(&mut self, path: &Path, doc: crate::pdf::PdfDoc) {
        let canon = vix_authority::current()
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(canon.as_path()))
            && let Some(tab) = self.tabs.get_mut(i)
        {
            tab.pdf = Some(Box::new(doc));
            tab.image = None;
            tab.read_only = true;
            tab.dirty = false;
            self.active = i;
            return;
        }
        let editor = make_editor(None, "", self.flags, &self.indent);
        let tab = Tab {
            editor,
            path: Some(canon),
            dirty: false,
            preview: false,
            image: None,
            pdf: Some(Box::new(doc)),
            read_only: true,
            fs_access: FsAccess::Writable,
            path_access: PathAccess::Normal,
            encoding: vix_encoding::TextEncoding::UTF8,
            disk_stamp: DiskStamp::Unknown,
            backup: BackupMark::default(),
            retention: Retention::Ordinary,
        };
        // The starting empty "untitled" tab gives way, as for any file.
        if self.tabs.len() == 1
            && let Some(first) = self.tabs.first_mut()
            && first.is_pristine_scratch()
        {
            *first = tab;
            self.active = 0;
            return;
        }
        self.tabs.push(tab);
        self.active = self.tabs.len().saturating_sub(1);
    }

    /// Put `text` (a PDF's extracted text) in tab `index`'s read-only buffer
    /// and mark it loaded (T803). No-op unless that tab is a PDF tab.
    pub fn set_pdf_text(&mut self, index: usize, text: &str) {
        let (flags, indent) = (self.flags, self.indent.clone());
        let Some(tab) = self.tabs.get_mut(index).filter(|t| t.is_pdf()) else {
            return;
        };
        tab.editor = make_editor(None, text, flags, &indent);
        tab.read_only = true;
        if let Some(doc) = tab.pdf.as_mut() {
            doc.text = crate::pdf::TextState::Loaded;
        }
    }

    /// Apply the current line-number settings (visibility + relative) to every
    /// buffer.
    pub fn refresh_line_numbers(&mut self) {
        for tab in &mut self.tabs {
            tab.editor
                .show_line_numbers(self.flags.contains(Flags::LINE_NUMBERS));
            tab.editor
                .set_relative_line_numbers(self.flags.contains(Flags::RELATIVE_LINE_NUMBERS));
        }
    }

    /// Apply the current visible-whitespace setting to every buffer.
    pub fn refresh_whitespace(&mut self) {
        for tab in &mut self.tabs {
            tab.editor
                .show_whitespace(self.flags.contains(Flags::SHOW_WHITESPACE));
        }
    }

    /// Apply the current soft-wrap setting to every buffer.
    pub fn refresh_soft_wrap(&mut self) {
        for tab in &mut self.tabs {
            tab.editor
                .set_soft_wrap(self.flags.contains(Flags::SOFT_WRAP));
        }
    }

    /// Re-apply the current theme's styles to every buffer (after a theme switch).
    pub fn refresh_theme(&mut self) {
        for tab in &mut self.tabs {
            apply_theme(&mut tab.editor);
        }
    }

    /// Open a file: focus it if already open, otherwise load it. `preview`
    /// requests an ephemeral tab that the next preview reuses.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read.
    pub fn open(&mut self, path: &Path, preview: bool) -> io::Result<()> {
        self.open_with_limit(path, preview, self.max_text_bytes)
    }

    /// [`Editor::open`] past the size limit the user confirmed: only the hard
    /// ceiling (`vix_fileops::HARD_MAX_TEXT_BYTES`) still applies (T571).
    ///
    /// # Errors
    /// As [`Editor::open`].
    pub fn open_unbounded(&mut self, path: &Path, preview: bool) -> io::Result<()> {
        self.open_with_limit(path, preview, vix_fileops::HARD_MAX_TEXT_BYTES)
    }

    /// Shared body of [`Editor::open`] and [`Editor::open_unbounded`]: focus an
    /// already-open tab for the same canonical path, else read the file
    /// (refusing anything over `max_bytes`) into a new tab.
    ///
    /// # Errors
    ///
    /// As [`Editor::open`].
    fn open_with_limit(&mut self, path: &Path, preview: bool, max_bytes: u64) -> io::Result<()> {
        // Through the authority slot (T710): the workspace may not be local.
        let auth = vix_authority::current();
        let canon = auth
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(canon.as_path()))
        {
            self.active = i;
            if !preview {
                self.tabs[i].preview = false;
            }
            return Ok(());
        }

        // Guarded (T571): a FIFO, huge file, or binary refuses with a typed
        // error; non-UTF-8 text opens lossily and read-only.
        let fs_read_only = auth.is_unwritable(&canon);
        let protected = self.read_only_paths.matches(&canon);
        // Stat before reading: a change in between then shows up as a
        // (spurious, safe) conflict rather than a missed one.
        let disk_stamp = self.stamp(&canon);
        // Plain UTF-8 streams straight into the buffer's rope, so no
        // file-sized `String` is held on the way (T749).
        let mut rope = ropey::RopeBuilder::new();
        let (editor, lossy, encoding) =
            match auth.stream_text_guarded(&canon, max_bytes, &mut |chunk| rope.append(chunk))? {
                vix_fileops::TextStream::Streamed => (
                    make_editor_from_rope(&canon, rope.finish(), self.flags, &self.indent),
                    false,
                    vix_encoding::TextEncoding::UTF8,
                ),
                vix_fileops::TextStream::Whole(file) => (
                    make_editor(Some(&canon), &file.text, self.flags, &self.indent),
                    file.lossy,
                    file.encoding,
                ),
            };
        let tab = Tab {
            editor,
            path: Some(canon),
            dirty: false,
            preview,
            image: None,
            pdf: None,
            read_only: lossy || protected,
            fs_access: if fs_read_only {
                FsAccess::ReadOnly
            } else {
                FsAccess::Writable
            },
            path_access: if protected {
                PathAccess::Protected
            } else {
                PathAccess::Normal
            },
            encoding,
            disk_stamp,
            backup: BackupMark::default(),
            retention: Retention::Ordinary,
        };

        if preview && let Some(i) = self.tabs.iter().position(|t| t.preview) {
            self.tabs[i] = tab;
            self.active = i;
            return Ok(());
        }
        // The empty "untitled" tab Vix starts with gives way to the first file
        // opened, as in other editors, rather than lingering beside it: only
        // when it is the one tab, never edited, and empty.
        if self.tabs.len() == 1 && self.tabs[0].is_pristine_scratch() {
            self.tabs[0] = tab;
            self.active = 0;
            return Ok(());
        }
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        Ok(())
    }

    /// Reload every clean (non-dirty) file-backed buffer from disk, preserving the
    /// cursor where it still fits. Used after an external change to the working
    /// tree (e.g. a git branch switch). Dirty buffers are left untouched so unsaved
    /// edits are never discarded.
    ///
    /// Each file is read through the same guard as [`Editor::open`]
    /// (`vix_fileops::read_text_guarded`, T571/T656): a path a checkout replaced
    /// with a FIFO or device, a file that grew past the size limit, or one that
    /// turned binary is *not* reloaded — its buffer is kept as it was and the
    /// refusal is returned for the host to report. Non-UTF-8 text reloads
    /// lossily and marks the buffer read-only, as on open. A buffer that was
    /// already past the limit (the user confirmed opening it large) keeps that
    /// confirmation: it is re-read under the hard ceiling instead. Other read
    /// errors (the file vanished) skip the buffer silently, as before.
    pub fn reload_clean_from_disk_checked(&mut self) -> Reload {
        let mut out = Reload::default();
        let auth = vix_authority::current();
        let check = self.flags.contains(Flags::CHECK_CONFLICTS);
        for tab in &mut self.tabs {
            if tab.dirty || tab.image.is_some() || tab.pdf.is_some() {
                continue;
            }
            let Some(path) = tab.path.clone() else {
                continue;
            };
            if check {
                tab.disk_stamp = DiskStamp::capture(&path);
            }
            let current = tab.editor.get_content();
            let limit = if current.len() as u64 > self.max_text_bytes {
                vix_fileops::HARD_MAX_TEXT_BYTES
            } else {
                self.max_text_bytes
            };
            let (content, lossy) = match auth.read_text_guarded(&path, limit) {
                Ok(read) => {
                    tab.encoding = read.encoding;
                    (read.text, read.lossy)
                }
                Err(e) => {
                    if let Some(why) = vix_fileops::TextReadError::from_io(&e) {
                        out.refused.push((path, why));
                    }
                    continue;
                }
            };
            if content == current {
                continue;
            }
            let cursor = tab.editor.get_cursor();
            tab.editor.set_content(&content);
            tab.editor.set_cursor(cursor.min(content.chars().count()));
            tab.dirty = false;
            if lossy {
                tab.read_only = true;
            }
            out.reloaded += 1;
        }
        out
    }

    /// [`Editor::reload_clean_from_disk_checked`], returning only how many
    /// buffers were reloaded. Refusals are still applied (the buffer is kept)
    /// but not reported. Kept for API compatibility; hosts that should tell
    /// the user why a file was not reloaded call the checked variant.
    pub fn reload_clean_from_disk(&mut self) -> usize {
        self.reload_clean_from_disk_checked().reloaded
    }

    /// Re-read the active tab's file as `encoding` (File → Reopen with
    /// Encoding, T661), replacing its text and adopting `encoding` for later
    /// saves. Bytes `encoding` can't decode become U+FFFD and the tab turns
    /// read-only; a clean decode clears a read-only that only came from a
    /// lossy read. Returns whether the decode was lossy.
    ///
    /// # Errors
    ///
    /// `NotFound` for a tab without a file, `InvalidInput` for one with
    /// unsaved edits (reopening would discard them), a [`TextReadError`] for
    /// a FIFO or a file over the 1 GiB ceiling (T571), or the read error.
    ///
    /// [`TextReadError`]: vix_fileops::TextReadError
    pub fn reopen_active_with_encoding(
        &mut self,
        encoding: vix_encoding::TextEncoding,
    ) -> io::Result<bool> {
        let limit = vix_fileops::HARD_MAX_TEXT_BYTES;
        let protected_paths = &self.read_only_paths;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let Some(path) = tab
            .path
            .clone()
            .filter(|_| tab.image.is_none() && tab.pdf.is_none())
        else {
            return Err(io::ErrorKind::NotFound.into());
        };
        if tab.dirty {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // The guards of `read_text_guarded` (T571) minus its binary check: the
        // user picked this encoding on purpose, and UTF-16 without a BOM looks
        // binary.
        let auth = vix_authority::current();
        let meta = auth.metadata(&path)?;
        if self.flags.contains(Flags::CHECK_CONFLICTS) {
            tab.disk_stamp = DiskStamp::Seen(meta);
        }
        let refuse = |why| Err(io::Error::new(io::ErrorKind::InvalidData, why));
        if !meta.is_file() {
            return refuse(vix_fileops::TextReadError::NotRegular);
        }
        if meta.len > limit {
            return refuse(vix_fileops::TextReadError::TooLarge);
        }
        let bytes = auth.read(&path)?;
        let (text, lossy) = vix_encoding::decode_lossy(&bytes, encoding);
        let cursor = tab.editor.get_cursor();
        tab.editor.set_content(&text);
        tab.editor.set_cursor(cursor.min(text.chars().count()));
        tab.encoding = encoding;
        tab.dirty = false;
        tab.read_only = lossy || protected_paths.matches(&path);
        Ok(lossy)
    }

    /// Promote the active preview tab to a permanent tab.
    pub fn promote_active(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            t.preview = false;
        }
    }

    /// Save the active buffer to its existing path.
    ///
    /// # Errors
    ///
    /// Returns an error if the buffer has no path, or the write fails.
    pub fn save_active(&mut self, opts: SaveOptions) -> io::Result<PathBuf> {
        self.save_active_checked(opts, true)
    }

    /// [`Editor::save_active`] without the save-conflict check (T713): the
    /// user chose to overwrite a file that changed on disk.
    ///
    /// # Errors
    ///
    /// As [`Editor::save_active`], except never a `WriteConflict`.
    pub fn save_active_overwriting(&mut self, opts: SaveOptions) -> io::Result<PathBuf> {
        self.save_active_checked(opts, false)
    }

    /// [`Editor::save_active`] (or, with `overwrite`,
    /// [`Editor::save_active_overwriting`]) for a file that must stay inside
    /// `root` (T832): an edit an ACP agent proposed. The write goes through
    /// [`vix_authority::Authority::write_atomic_within`], which checks and
    /// writes in one step, so a symlink swapped in since the agent asked is
    /// refused rather than followed out of the workspace.
    ///
    /// # Errors
    ///
    /// As [`Editor::save_active`], or `PermissionDenied` for a path that
    /// leads out of `root`.
    pub fn save_active_within(
        &mut self,
        opts: SaveOptions,
        root: &Path,
        overwrite: bool,
    ) -> io::Result<PathBuf> {
        let idx = self.active;
        let path = self.tabs[idx]
            .path
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "buffer has no path"))?;
        let expected = if overwrite {
            DiskStamp::Unknown
        } else {
            self.tabs[idx].disk_stamp
        };
        self.write_to_within(idx, &path, opts, expected, Some(root))?;
        Ok(path)
    }

    /// Save the active buffer to its own path. With `check` the tab's recorded
    /// [`DiskStamp`] is compared against the file first; without it the write is
    /// unconditional.
    ///
    /// # Errors
    ///
    /// `NotFound` when the buffer has no path, otherwise as [`Editor::save_active`].
    fn save_active_checked(&mut self, opts: SaveOptions, check: bool) -> io::Result<PathBuf> {
        let idx = self.active;
        let path = self.tabs[idx]
            .path
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "buffer has no path"))?;
        let expected = if check {
            self.tabs[idx].disk_stamp
        } else {
            DiskStamp::Unknown
        };
        self.write_to(idx, &path, opts, expected)?;
        Ok(path)
    }

    /// The stamp to record for `path`: captured only while
    /// [`Flags::CHECK_CONFLICTS`] is on, so a local workspace pays nothing.
    fn stamp(&self, path: &Path) -> DiskStamp {
        if self.flags.contains(Flags::CHECK_CONFLICTS) {
            DiskStamp::capture(path)
        } else {
            DiskStamp::Unknown
        }
    }

    /// Save the active buffer to `path` and adopt it as the buffer's path.
    ///
    /// # Errors
    ///
    /// Returns an error if the write fails.
    pub fn save_active_as(&mut self, path: PathBuf, opts: SaveOptions) -> io::Result<PathBuf> {
        let idx = self.active;
        // Save As has its own overwrite question; no version check.
        self.write_to(idx, &path, opts, DiskStamp::Unknown)?;
        self.tabs[idx].path = Some(path.clone());
        // Saved under a name the user chose: the deliberate export (T805),
        // after which the buffer is an ordinary file.
        self.tabs[idx].retention = Retention::Ordinary;
        Ok(path)
    }

    /// Write tab `idx` to `path`. With `expected` known (and
    /// [`Flags::CHECK_CONFLICTS`] on), only if the file is still that
    /// version: a `WriteConflict` error otherwise, and nothing is written.
    fn write_to(
        &mut self,
        idx: usize,
        path: &Path,
        opts: SaveOptions,
        expected: DiskStamp,
    ) -> io::Result<()> {
        self.write_to_within(idx, path, opts, expected, None)
    }

    /// [`Editor::write_to`]; with `within`, through the authority's
    /// contained writer, so the file must stay inside that root (T832).
    fn write_to_within(
        &mut self,
        idx: usize,
        path: &Path,
        opts: SaveOptions,
        expected: DiskStamp,
        within: Option<&Path>,
    ) -> io::Result<()> {
        // A buffer shared by someone else's Cowork session is saved by that
        // host, never by us: its synthetic path must not become a local file.
        if is_remote_path(path) || self.tabs[idx].path.as_deref().is_some_and(is_remote_path) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "shared buffer: the host saves it",
            ));
        }
        let keep = if self.flags.contains(Flags::AUTOMATIC_SAVE) {
            self.tabs[idx].editor.caret_lines()
        } else {
            Vec::new()
        };
        let (data, removed, newline) = normalize_for_save(&self.tabs[idx].text(), opts, &keep);
        // In the encoding the file was read in (T661). A character that
        // encoding can't hold fails the save, with the `Unmappable` inside the
        // `InvalidData` error, rather than writing a substitute.
        let bytes = vix_encoding::encode(&data, self.tabs[idx].encoding)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        // Atomic, crash-safe save: a temp file is flushed and renamed over the
        // target, so a crash or full disk mid-write can't truncate the user's
        // file, and a concurrent reader never sees a half-written buffer.
        let auth = vix_authority::current();
        let check = self.flags.contains(Flags::CHECK_CONFLICTS);
        match (expected, within) {
            (DiskStamp::Seen(stat), None) if check => {
                auth.write_atomic_if_unchanged(path, &bytes, Some(&stat))?;
            }
            (DiskStamp::Missing, None) if check => {
                auth.write_atomic_if_unchanged(path, &bytes, None)?;
            }
            (_, None) => auth.write_atomic(path, &bytes)?,
            (DiskStamp::Seen(stat), Some(root)) if check => {
                auth.write_atomic_within_if_unchanged(root, path, &bytes, Some(&stat))?;
            }
            (DiskStamp::Missing, Some(root)) if check => {
                auth.write_atomic_within_if_unchanged(root, path, &bytes, None)?;
            }
            (_, Some(root)) => auth.write_atomic_within(root, path, &bytes)?,
        }
        // The buffer becomes what was written (T966), as one undo step. Only
        // after the write: a failed save changes nothing.
        let suffix = if newline { "\n" } else { "" };
        self.tabs[idx]
            .editor
            .delete_ranges_and_append(&removed, suffix);
        self.tabs[idx].dirty = false;
        self.tabs[idx].preview = false;
        self.tabs[idx].disk_stamp = self.stamp(path);
        Ok(())
    }

    /// Close the active tab; keeps at least one empty buffer open. Returns the
    /// closed tab's file path, if it had one (for "reopen closed tab").
    pub fn close_active(&mut self) -> Option<PathBuf> {
        if self.tabs.is_empty() {
            return None;
        }
        let closed = self.tabs.remove(self.active).path;
        if self.tabs.is_empty() {
            self.new_tab();
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        closed
    }

    /// Close every tab, leaving a single empty untitled buffer. Returns the file
    /// paths of the closed tabs, oldest first (for "reopen closed tab").
    pub fn close_all(&mut self) -> Vec<PathBuf> {
        let closed: Vec<PathBuf> = self.tabs.drain(..).filter_map(|t| t.path).collect();
        self.active = 0;
        self.new_tab();
        closed
    }

    /// Activate the next tab, wrapping around.
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    /// Activate the previous tab, wrapping around.
    pub fn prev_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        }
    }

    /// 1-based (line, column) of the active cursor, for the status bar.
    #[must_use]
    pub fn cursor_1based(&self) -> (usize, usize) {
        self.active_tab().map_or((1, 1), Tab::cursor_1based)
    }

    /// Total line count of the active buffer (for the scrollbar).
    #[must_use]
    pub fn active_line_count(&self) -> usize {
        self.active_tab()
            .map_or(1, |t| t.editor.code_ref().len_lines())
    }

    /// Jump the active buffer to a 1-based line and optional 1-based column,
    /// keeping the target visible within `area`. The line is clamped to the
    /// buffer's range (an out-of-range line would otherwise panic).
    pub fn goto(&mut self, line: usize, col: Option<usize>, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let code = t.editor.code_ref();
            let line = line.clamp(1, code.len_lines().max(1));
            // A column past the line's end means its end, not a later line.
            let col = col
                .unwrap_or(1)
                .saturating_sub(1)
                .min(code.line_len(line - 1));
            let off = code.offset(line - 1, col);
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the start of its current line.
    /// Smart Home: jump to the first non-blank character of the line; if already
    /// there (or the line is blank), jump to column 0. Pressing Home repeatedly
    /// toggles between the two. With extra carets, every caret moves (T622).
    pub fn cursor_line_home(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.editor.has_multi_carets() {
                t.editor
                    .multi_move(vix_editor_core::multicursor::CaretMove::Home, false);
                return;
            }
            let cur = t.editor.get_cursor();
            let code = t.editor.code_ref();
            let row = code.char_to_line(cur);
            let line_start = code.line_to_char(row);
            let line_len = code.line_len(row);
            let cur_col = cur - line_start;
            let indent = code
                .char_slice(line_start, line_start + line_len)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            // A blank/all-whitespace line has no first non-blank: treat it as 0.
            let indent = if indent >= line_len { 0 } else { indent };
            let target = if cur_col == indent { 0 } else { indent };
            t.editor.set_cursor(line_start + target);
        }
    }

    /// Move the active cursor to the very start of the buffer and scroll it into
    /// `area`.
    pub fn cursor_document_start(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.set_cursor(0);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the very end of the buffer (past the last
    /// character) and scroll it into `area`.
    pub fn cursor_document_end(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let code = t.editor.code_ref();
            let last = code.len_lines().saturating_sub(1);
            let off = code.line_to_char(last) + code.line_len(last);
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the end of its current line.
    pub fn cursor_line_end(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.editor.has_multi_carets() {
                t.editor
                    .multi_move(vix_editor_core::multicursor::CaretMove::LineEnd, false);
                return;
            }
            let cur = t.editor.get_cursor();
            let code = t.editor.code_ref();
            let row = code.char_to_line(cur);
            let off = code.line_to_char(row) + code.line_len(row);
            t.editor.set_cursor(off);
        }
    }

    /// Move the active cursor to column 0 of its current line (the literal line
    /// start, unlike the smart-Home [`cursor_line_home`](Self::cursor_line_home)).
    pub fn cursor_line_start(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.editor.has_multi_carets() {
                t.editor
                    .multi_move(vix_editor_core::multicursor::CaretMove::LineStart, false);
                return;
            }
            let cur = t.editor.get_cursor();
            let code = t.editor.code_ref();
            let row = code.char_to_line(cur);
            let off = code.line_to_char(row);
            t.editor.set_cursor(off);
        }
    }

    /// Move the active cursor to the first line of the current paragraph and
    /// scroll it into `area`. Paragraphs are delimited by blank (empty or
    /// whitespace-only) lines; from a blank line, climbs to the paragraph above.
    pub fn cursor_paragraph_start(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let cur = t.editor.get_cursor();
            let off = {
                let code = t.editor.code_ref();
                let is_blank = |r: usize| line_is_blank(code, r);
                let mut r = code.char_to_line(cur);
                while r > 0 && is_blank(r) {
                    r -= 1;
                }
                while r > 0 && !is_blank(r - 1) {
                    r -= 1;
                }
                code.line_to_char(r)
            };
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the end of the last line of the current
    /// paragraph and scroll it into `area`. See [`Self::cursor_paragraph_start`].
    pub fn cursor_paragraph_end(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let cur = t.editor.get_cursor();
            let off = {
                let code = t.editor.code_ref();
                let n = code.len_lines().max(1);
                let is_blank = |r: usize| line_is_blank(code, r);
                let mut r = code.char_to_line(cur);
                while r + 1 < n && is_blank(r) {
                    r += 1;
                }
                while r + 1 < n && !is_blank(r + 1) {
                    r += 1;
                }
                code.line_to_char(r) + code.line_len(r)
            };
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the first line of the current section and scroll
    /// it into `area`. Sections are delimited by a run of two or more consecutive
    /// blank lines (a larger break than a paragraph).
    pub fn cursor_section_start(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let cur = t.editor.get_cursor();
            let off = {
                let code = t.editor.code_ref();
                let n = code.len_lines().max(1);
                let sep = |r: usize| is_section_break(code, r, n);
                let mut r = code.char_to_line(cur);
                while r > 0 && !sep(r - 1) {
                    r -= 1;
                }
                code.line_to_char(r)
            };
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor to the end of the last line of the current section
    /// and scroll it into `area`. See [`Self::cursor_section_start`].
    pub fn cursor_section_end(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let cur = t.editor.get_cursor();
            let off = {
                let code = t.editor.code_ref();
                let n = code.len_lines().max(1);
                let sep = |r: usize| is_section_break(code, r, n);
                let mut r = code.char_to_line(cur);
                while r + 1 < n && !sep(r + 1) {
                    r += 1;
                }
                code.line_to_char(r) + code.line_len(r)
            };
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor down one line (Go → Line → Next).
    pub fn cursor_line_down(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.cursor_down();
            t.editor.focus(&area);
        }
    }

    /// Move the active cursor up one line (Go → Line → Previous).
    pub fn cursor_line_up(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.cursor_up();
            t.editor.focus(&area);
        }
    }

    /// 0-based row of the active cursor (0 when there is no buffer).
    fn cursor_row(&self) -> usize {
        self.active_tab().map_or(0, |t| {
            let code = t.editor.code_ref();
            code.char_to_line(t.editor.get_cursor())
        })
    }

    /// 0-based line of the active cursor (0 when there is no buffer).
    #[must_use]
    pub fn cursor_line(&self) -> usize {
        self.cursor_row()
    }

    /// Install any completed background reparse for the active buffer (large
    /// files). Returns `true` if the syntax tree changed (request a redraw).
    pub fn poll_parse(&mut self) -> bool {
        self.active_tab_mut().is_some_and(|t| t.editor.poll_parse())
    }

    /// Whether a background reparse is in flight for the active buffer.
    #[must_use]
    pub fn parse_pending(&self) -> bool {
        self.active_tab().is_some_and(|t| t.editor.parse_pending())
    }

    /// Cycle which undo-tree branch the next redo follows in the active buffer.
    /// Returns `true` if the current state has more than one branch.
    pub fn switch_undo_branch(&mut self) -> bool {
        self.active_tab_mut()
            .is_some_and(|t| t.editor.switch_undo_branch())
    }

    /// The 0-based index of the active buffer's first visible line (vertical
    /// scroll offset), or 0 when there is no buffer.
    #[must_use]
    pub fn top_visible_line(&self) -> usize {
        self.active_tab().map_or(0, |t| t.editor.top_line())
    }

    /// Set the passive word-occurrence marks on the active buffer.
    pub fn set_word_marks(&mut self, marks: Vec<(usize, usize)>) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.set_word_marks(marks);
        }
    }

    /// The 0-based start rows of every paragraph (`section == false`) or section
    /// (`section == true`) in the active buffer. A paragraph is a run of non-blank
    /// lines; a section is a run separated by a section break (2+ blank lines).
    fn block_starts(&self, section: bool) -> Vec<usize> {
        let Some(t) = self.active_tab() else {
            return Vec::new();
        };
        let code = t.editor.code_ref();
        let n = code.len_lines().max(1);
        (0..n)
            .filter(|&r| {
                if section {
                    !is_section_break(code, r, n) && (r == 0 || is_section_break(code, r - 1, n))
                } else {
                    !line_is_blank(code, r) && (r == 0 || line_is_blank(code, r - 1))
                }
            })
            .collect()
    }

    /// Move the active cursor to the start of line `row` and scroll it into view.
    fn goto_row(&mut self, row: usize, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let off = t.editor.code_ref().line_to_char(row);
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move to the start of the next paragraph (Go → Paragraph → Next).
    pub fn cursor_paragraph_next(&mut self, area: Rect) {
        let row = self.cursor_row();
        if let Some(&next) = self.block_starts(false).iter().find(|&&r| r > row) {
            self.goto_row(next, area);
        }
    }

    /// Move to the start of the previous paragraph (Go → Paragraph → Previous).
    pub fn cursor_paragraph_prev(&mut self, area: Rect) {
        let row = self.cursor_row();
        if let Some(&prev) = self.block_starts(false).iter().rev().find(|&&r| r < row) {
            self.goto_row(prev, area);
        }
    }

    /// Jump to the 1-based `n`th paragraph (Go → Paragraph → Number).
    pub fn goto_paragraph(&mut self, n: usize, area: Rect) {
        if let Some(&row) = self.block_starts(false).get(n.saturating_sub(1)) {
            self.goto_row(row, area);
        }
    }

    /// Move to the start of the next section (Go → Section → Next).
    pub fn cursor_section_next(&mut self, area: Rect) {
        let row = self.cursor_row();
        if let Some(&next) = self.block_starts(true).iter().find(|&&r| r > row) {
            self.goto_row(next, area);
        }
    }

    /// Move to the start of the previous section (Go → Section → Previous).
    pub fn cursor_section_prev(&mut self, area: Rect) {
        let row = self.cursor_row();
        if let Some(&prev) = self.block_starts(true).iter().rev().find(|&&r| r < row) {
            self.goto_row(prev, area);
        }
    }

    /// Jump to the 1-based `n`th section (Go → Section → Number).
    pub fn goto_section(&mut self, n: usize, area: Rect) {
        if let Some(&row) = self.block_starts(true).get(n.saturating_sub(1)) {
            self.goto_row(row, area);
        }
    }

    /// Move the active cursor to char offset `off` and scroll it into view.
    /// Move the active cursor to char offset `off` and scroll it into view.
    pub fn goto_offset(&mut self, off: usize, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Move to the start of the current sentence (Go → Sentence → Start):
    /// the last sentence start at or before the cursor, read back from it
    /// on the rope (T851).
    pub fn cursor_sentence_start(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let off = sentence_start_at_or_before(t.editor.code_ref().rope(), t.editor.get_cursor());
        self.goto_offset(off, area);
    }

    /// Move to the end of the current sentence — its last non-blank char (Go →
    /// Sentence → End). Reads the rope forward to the next sentence start,
    /// then back over the whitespace before it (T851).
    pub fn cursor_sentence_end(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let off = sentence_end_after(t.editor.code_ref().rope(), t.editor.get_cursor());
        self.goto_offset(off, area);
    }

    /// Move to the start of the next sentence (Go → Sentence → Next). Reads
    /// the rope from just behind the cursor to the start it lands on, not
    /// the whole buffer (T830).
    pub fn cursor_sentence_next(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let cur = t.editor.get_cursor();
        if let Some(next) = next_sentence_start(t.editor.code_ref().rope(), cur) {
            self.goto_offset(next, area);
        }
    }

    /// Move to the start of the previous sentence (Go → Sentence →
    /// Previous). Reads the rope back from the cursor only to the start it
    /// lands on (T830).
    pub fn cursor_sentence_prev(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let cur = t.editor.get_cursor();
        if let Some(prev) = prev_sentence_start(t.editor.code_ref().rope(), cur) {
            self.goto_offset(prev, area);
        }
    }

    /// Jump to the 1-based `n`th sentence (Go → Sentence → Number). Counts
    /// sentence starts on the rope from the top, reading only up to the
    /// one it lands on (T851).
    pub fn goto_sentence(&mut self, n: usize, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        if let Some(off) = nth_sentence_start(t.editor.code_ref().rope(), n.saturating_sub(1)) {
            self.goto_offset(off, area);
        }
    }

    /// Move to the start of the current word — or the previous word's start if the
    /// cursor is not on a word (Go → Word → Start). Reads the rope back from
    /// the cursor (T851).
    pub fn cursor_word_start(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let cur = t.editor.get_cursor();
        let off = word_start_at_or_before(t.editor.code_ref().rope(), cur);
        self.goto_offset(off, area);
    }

    /// Move to the end of the current word (Go → Word → End). Reads the rope
    /// forward from the cursor (T851).
    pub fn cursor_word_end(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let off = word_end_from(t.editor.code_ref().rope(), t.editor.get_cursor());
        self.goto_offset(off, area);
    }

    /// Move to the start of the next word (Go → Word → Next). Reads the rope
    /// forward from the cursor to the start it lands on (T851).
    pub fn cursor_word_next(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let cur = t.editor.get_cursor();
        if let Some(next) = next_word_start(t.editor.code_ref().rope(), cur) {
            self.goto_offset(next, area);
        }
    }

    /// Move to the start of the previous word (Go → Word → Previous). Reads
    /// the rope back from the cursor to the start it lands on (T851).
    pub fn cursor_word_prev(&mut self, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let cur = t.editor.get_cursor();
        if let Some(prev) = prev_word_start(t.editor.code_ref().rope(), cur) {
            self.goto_offset(prev, area);
        }
    }

    /// Jump to the 1-based `n`th word (Go → Word → Number). Counts word
    /// starts on the rope from the top, reading only up to the one it lands
    /// on (T851).
    pub fn goto_word(&mut self, n: usize, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        if let Some(off) = nth_word_start(t.editor.code_ref().rope(), n.saturating_sub(1)) {
            self.goto_offset(off, area);
        }
    }

    /// Jump to `pct`% through the file (by line), clamped to 0..=100.
    pub fn goto_percent(&mut self, pct: usize, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let total = t.editor.code_ref().len_lines().max(1);
        let line = pct.min(100) * total.saturating_sub(1) / 100;
        self.goto(line + 1, None, area); // goto is 1-based
    }

    /// Jump to the character at byte offset `byte` (clamped to the buffer end).
    pub fn goto_byte(&mut self, byte: usize, area: Rect) {
        let Some(t) = self.active_tab() else { return };
        let code = t.editor.code_ref();
        let off = code.byte_to_char(byte.min(code.len_bytes()));
        self.goto_offset(off, area);
    }

    /// Select the current line, including its trailing newline (so it can be cut
    /// as a whole line), and scroll it into `area`.
    pub fn select_line(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let (start, end) = {
                let code = t.editor.code_ref();
                let row = code.char_to_line(t.editor.get_cursor());
                let start = code.line_to_char(row);
                let end = if row + 1 < code.len_lines() {
                    code.line_to_char(row + 1)
                } else {
                    start + code.line_len(row)
                };
                (start, end)
            };
            t.editor.set_selection_range(start, end);
            t.editor.focus(&area);
        }
    }

    /// Select the whole paragraph under the cursor (blank-line delimited) and
    /// scroll it into `area`.
    pub fn select_paragraph(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let (start, end) = {
                let code = t.editor.code_ref();
                let n = code.len_lines().max(1);
                let is_blank = |r: usize| line_is_blank(code, r);
                let row = code.char_to_line(t.editor.get_cursor());
                let mut s = row;
                while s > 0 && is_blank(s) {
                    s -= 1;
                }
                while s > 0 && !is_blank(s - 1) {
                    s -= 1;
                }
                let mut e = row;
                while e + 1 < n && is_blank(e) {
                    e += 1;
                }
                while e + 1 < n && !is_blank(e + 1) {
                    e += 1;
                }
                (
                    code.line_to_char(s),
                    code.line_to_char(e) + code.line_len(e),
                )
            };
            t.editor.set_selection_range(start, end);
            t.editor.focus(&area);
        }
    }

    /// Select the whole section under the cursor (delimited by runs of two or
    /// more blank lines) and scroll it into `area`.
    pub fn select_section(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            let (start, end) = {
                let code = t.editor.code_ref();
                let n = code.len_lines().max(1);
                let sep = |r: usize| is_section_break(code, r, n);
                let row = code.char_to_line(t.editor.get_cursor());
                let mut s = row;
                while s > 0 && !sep(s - 1) {
                    s -= 1;
                }
                let mut e = row;
                while e + 1 < n && !sep(e + 1) {
                    e += 1;
                }
                (
                    code.line_to_char(s),
                    code.line_to_char(e) + code.line_len(e),
                )
            };
            t.editor.set_selection_range(start, end);
            t.editor.focus(&area);
        }
    }

    /// Insert `text` at the active buffer's cursor and scroll it into `area`.
    /// Returns whether the text was inserted (false when there is no editable
    /// buffer, e.g. an image tab). Marks the buffer dirty and promotes a preview.
    pub fn insert_str(&mut self, text: &str, area: Rect) -> bool {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() || t.read_only {
                return false;
            }
            t.editor.apply(InsertText {
                text: text.to_string(),
            });
            t.editor.focus(&area);
            t.dirty = true;
            t.preview = false;
            return true;
        }
        false
    }

    /// Paste `text` into the active buffer at the cursor as **one** edit — one
    /// undo step — replacing the selection and re-indenting the block to the
    /// cursor, exactly as pasting the clipboard does. Scrolls the cursor into
    /// `area`. Returns whether the text was pasted (false when there is no
    /// editable buffer: no tab, an image, or a read-only one). Used for the
    /// terminal's bracketed paste.
    pub fn paste_str(&mut self, text: &str, area: Rect) -> bool {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() || t.read_only {
                return false;
            }
            t.editor.paste_text(text);
            t.editor.focus(&area);
            t.dirty = true;
            t.preview = false;
            return true;
        }
        false
    }

    /// Select the entire active buffer.
    pub fn select_all(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.apply(SelectAll {});
        }
    }

    /// Duplicate the cursor line (or the selection) in the active buffer.
    pub fn duplicate_line(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            t.editor.apply(Duplicate {});
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Join the active buffer's current line with the next (or all selected
    /// lines into one).
    pub fn join_lines(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            t.editor.join_lines();
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Sort the active buffer's selected lines ascending, or the whole buffer
    /// when nothing is selected.
    pub fn sort_lines(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            t.editor.sort_lines();
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Strip trailing whitespace from the selected lines (or the whole buffer).
    pub fn trim_trailing_whitespace(&mut self) {
        self.edit_active_lines(CodeEditor::trim_trailing_whitespace);
    }

    /// Remove duplicate lines in the selection (or the whole buffer).
    pub fn remove_duplicate_lines(&mut self) {
        self.edit_active_lines(CodeEditor::remove_duplicate_lines);
    }

    /// Reverse the order of the selected lines (or the whole buffer).
    pub fn reverse_lines(&mut self) {
        self.edit_active_lines(CodeEditor::reverse_lines);
    }

    /// Sort the selected lines ascending and drop duplicates (or the whole buffer).
    pub fn sort_unique(&mut self) {
        self.edit_active_lines(CodeEditor::sort_unique);
    }

    /// Randomly reorder the selected lines (or the whole buffer).
    pub fn shuffle_lines(&mut self) {
        self.edit_active_lines(CodeEditor::shuffle_lines);
    }

    /// Run a line-editing op on the active (non-image) buffer, marking it dirty.
    fn edit_active_lines(&mut self, f: impl FnOnce(&mut CodeEditor)) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            f(&mut t.editor);
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Move the active buffer's cursor line up or down by one row, scrolling it
    /// into `area`.
    pub fn move_line(&mut self, down: bool, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            if down {
                t.editor.move_line_down();
            } else {
                t.editor.move_line_up();
            }
            t.editor.focus(&area);
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Extend the selection by one word: `forward` grows the active end to the
    /// next word boundary on the right ("Select More"), otherwise to the previous
    /// word boundary on the left ("Select Less").
    pub fn select_word(&mut self, forward: bool, area: Rect) {
        if let Some(t) = self.active_tab_mut() {
            if t.is_image() {
                return;
            }
            let text: Vec<char> = t.text().chars().collect();
            let cur = t.editor.get_cursor();
            let target = if forward {
                next_word(&text, cur)
            } else {
                prev_word(&text, cur)
            };
            if target != cur {
                t.editor.extend_selection(target);
                t.editor.set_cursor(target);
                t.editor.focus(&area);
            }
        }
    }

    /// Jump the cursor to the partner of the bracket at (or just before) it,
    /// scrolling it into `area`. No-op when the cursor is not on a bracket.
    pub fn jump_matching_bracket(&mut self, area: Rect) {
        if let Some(t) = self.active_tab_mut()
            && let Some(off) = t.editor.matching_bracket_offset()
        {
            t.editor.set_cursor(off);
            t.editor.focus(&area);
        }
    }

    /// Forward-delete (the `Delete` key): at every caret, delete its pending
    /// selection, else exactly the one character ahead (never a whole indent
    /// unit); a no-op at the end of the buffer. One undo step, which puts the
    /// cursor and selection back where they were. This is the core
    /// [`CodeEditor::delete`], so the app, the GUIs and this
    /// crate share one forward delete.
    pub fn delete_forward(&mut self) {
        if let Some(t) = self.active_tab_mut() {
            t.editor.delete();
        }
    }

    /// Move the cursor up by `lines` (`PageUp`).
    pub fn page_up(&mut self, lines: usize) {
        if let Some(t) = self.active_tab_mut() {
            for _ in 0..lines.max(1) {
                t.editor.apply(MoveUp { shift: false });
            }
        }
    }

    /// Move the cursor down by `lines` (`PageDown`).
    pub fn page_down(&mut self, lines: usize) {
        if let Some(t) = self.active_tab_mut() {
            for _ in 0..lines.max(1) {
                t.editor.apply(MoveDown { shift: false });
            }
        }
    }
}

/// Whether `c` is part of a word (alphanumeric or underscore).
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The next word-boundary char index at or after `pos`: skip any non-word
/// characters, then the following word run.
fn next_word(text: &[char], pos: usize) -> usize {
    let n = text.len();
    let mut i = pos.min(n);
    while i < n && !is_word_char(text[i]) {
        i += 1;
    }
    while i < n && is_word_char(text[i]) {
        i += 1;
    }
    i
}

/// The previous word-boundary char index at or before `pos`: skip any non-word
/// characters to the left, then the preceding word run.
fn prev_word(text: &[char], pos: usize) -> usize {
    let mut i = pos.min(text.len());
    while i > 0 && !is_word_char(text[i - 1]) {
        i -= 1;
    }
    while i > 0 && is_word_char(text[i - 1]) {
        i -= 1;
    }
    i
}

/// The chars of `rope` before char offset `at` (clamped to its end),
/// nearest first: `at - 1`, `at - 2`, …, `0`.
fn rope_chars_before(rope: &ropey::Rope, at: usize) -> impl Iterator<Item = char> + '_ {
    let mut chars = rope.chars_at(at.min(rope.len_chars()));
    std::iter::from_fn(move || chars.prev())
}

/// The first sentence start ([`vix_textops::sentence_starts`]'s definition) after char
/// offset `cur` in `rope`, read from just behind `cur + 1` onward
/// (T830). `None` when no sentence starts after `cur`.
fn next_sentence_start(rope: &ropey::Rope, cur: usize) -> Option<usize> {
    let at = cur.checked_add(1)?;
    if at > rope.len_chars() {
        return None;
    }
    sentence_start_from(rope_chars_before(rope, at), rope.chars_at(at), at)
}

/// The last sentence start ([`vix_textops::sentence_starts`]'s definition) before char
/// offset `cur` (clamped to the end) in `rope`, read backward from `cur`
/// (T830). `None` when no sentence starts before it.
fn prev_sentence_start(rope: &ropey::Rope, cur: usize) -> Option<usize> {
    let at = cur.min(rope.len_chars());
    sentence_start_before(rope_chars_before(rope, at), at)
}

/// The last sentence start at or before char offset `cur` in `rope` (0
/// when there is none): Go → Sentence → Start, read back from `cur` (T851).
fn sentence_start_at_or_before(rope: &ropey::Rope, cur: usize) -> usize {
    // "At or before cur" is "before cur + 1"; past the end, both clamp.
    prev_sentence_start(rope, cur.checked_add(1).unwrap_or(cur)).unwrap_or(0)
}

/// Go → Sentence → End from char offset `cur` in `rope`: the next sentence
/// start after `cur`, moved back over the whitespace before it, or the end
/// of the text when no sentence starts after `cur` (T851).
fn sentence_end_after(rope: &ropey::Rope, cur: usize) -> usize {
    match next_sentence_start(rope, cur) {
        Some(e) => {
            let blank = rope_chars_before(rope, e)
                .take_while(|c| c.is_whitespace())
                .count();
            // `blank` counts chars before `e`, so it is at most `e`.
            e.checked_sub(blank).unwrap_or(e)
        }
        None => rope.len_chars(),
    }
}

/// The `index`th (0-based) sentence start in `rope`, counted from the top
/// and read only up to it (T851). `None` when there are fewer.
fn nth_sentence_start(rope: &ropey::Rope, index: usize) -> Option<usize> {
    let mut start = sentence_start_from(std::iter::empty(), rope.chars(), 0)?;
    for _ in 0..index {
        start = next_sentence_start(rope, start)?;
    }
    Some(start)
}

/// The last word start (a word char whose predecessor is not one) before char offset
/// `cur` (clamped to the end) in `rope`, read back from `cur` (T851):
/// past any non-word chars, then to the start of the word before them.
fn prev_word_start(rope: &ropey::Rope, cur: usize) -> Option<usize> {
    let at = cur.min(rope.len_chars());
    let mut start = None;
    for (k, c) in rope_chars_before(rope, at).enumerate() {
        let word = is_word_char(c);
        if !word && start.is_some() {
            break;
        }
        if word {
            // `k` counts chars before `at`, so `k < at`.
            start = at.checked_sub(k).and_then(|i| i.checked_sub(1));
        }
    }
    start
}

/// The last word start at or before char offset `cur` in `rope` (0 when
/// there is none): Go → Word → Start (T851).
fn word_start_at_or_before(rope: &ropey::Rope, cur: usize) -> usize {
    prev_word_start(rope, cur.checked_add(1).unwrap_or(cur)).unwrap_or(0)
}

/// The first word start (a word char whose predecessor is not one) after char offset
/// `cur` in `rope`, read forward from `cur` (T851). `None` when no word
/// starts after it.
fn next_word_start(rope: &ropey::Rope, cur: usize) -> Option<usize> {
    if cur >= rope.len_chars() {
        return None;
    }
    let mut chars = rope.chars_at(cur);
    let mut prev_word = chars.next().is_some_and(is_word_char);
    for (k, c) in chars.enumerate() {
        let word = is_word_char(c);
        if word && !prev_word {
            return cur.checked_add(k)?.checked_add(1);
        }
        prev_word = word;
    }
    None
}

/// Go → Word → End from char offset `cur` in `rope`: past any non-word
/// chars under the cursor, then to the end of the word after them (T851).
fn word_end_from(rope: &ropey::Rope, cur: usize) -> usize {
    if cur > rope.len_chars() {
        return cur;
    }
    let mut chars = rope.chars_at(cur).peekable();
    let gap = count_while(&mut chars, |c| !is_word_char(c));
    let word = count_while(&mut chars, is_word_char);
    // Both count chars after `cur` within the text, so the sum fits.
    cur.checked_add(gap)
        .and_then(|e| e.checked_add(word))
        .unwrap_or(cur)
}

/// The `index`th (0-based) word start in `rope`, counted from the top and
/// read only up to it (T851). `None` when there are fewer.
fn nth_word_start(rope: &ropey::Rope, index: usize) -> Option<usize> {
    let mut seen = 0usize;
    let mut prev_word = false;
    for (i, c) in rope.chars().enumerate() {
        let word = is_word_char(c);
        if word && !prev_word {
            if seen == index {
                return Some(i);
            }
            seen = seen.checked_add(1)?;
        }
        prev_word = word;
    }
    None
}

/// Take chars from `chars` while `keep` holds, leaving the first that does
/// not in place, and return how many were taken.
fn count_while(
    chars: &mut std::iter::Peekable<impl Iterator<Item = char>>,
    keep: impl Fn(char) -> bool,
) -> usize {
    let mut n = 0usize;
    while chars.next_if(|&c| keep(c)).is_some() {
        n = n.checked_add(1).unwrap_or(n);
    }
    n
}

#[cfg(test)]
mod nav_tests {
    use super::{
        is_word_char, next_sentence_start, next_word_start, nth_sentence_start, nth_word_start,
        prev_sentence_start, prev_word_start, sentence_end_after, sentence_start_at_or_before,
        word_end_from, word_start_at_or_before, word_starts,
    };
    use proptest::prelude::*;
    use vix_textops::sentence_starts;

    /// Go → Sentence → Next/Previous as they were before T830: copy the
    /// buffer, list every start, pick the nearest one.
    fn old_next_prev(text: &str, cur: usize) -> (Option<usize>, Option<usize>) {
        let starts = sentence_starts(text);
        let next = starts.iter().copied().find(|&s| s > cur);
        let prev = starts.iter().copied().rev().find(|&s| s < cur);
        (next, prev)
    }

    /// The rope scans give the old answer at every cursor position of
    /// `text`, and one past its end.
    fn assert_matches_old(text: &str) {
        let rope = ropey::Rope::from_str(text);
        let len = rope.len_chars();
        for cur in 0..=len.saturating_add(1) {
            let (next, prev) = old_next_prev(text, cur);
            assert_eq!(
                next_sentence_start(&rope, cur),
                next,
                "next from {cur} in {text:?}"
            );
            assert_eq!(
                prev_sentence_start(&rope, cur),
                prev,
                "prev from {cur} in {text:?}"
            );
        }
    }

    #[test]
    fn rope_sentence_scans_match_the_old_whole_text_scan_on_a_table() {
        for text in [
            "",
            " ",
            "   ",
            "One. Two! Three?  Four.",
            "  Hi. Yo.",
            "He said \"Hi.\" Then.",
            "Hi. ",
            "a. . b",
            ". b",
            "pi is 3.14 today",
            "End (really).) Next\n\nPara two? Yes!\n",
            "日本語。 Ünïcode. ok! \"q?\"  'r.' (s.) [t!] {u?} v",
            "no ends at all, just words\n",
            ".!?\"')]}",
            "\n\n\t. x.\ty!\r\nz",
        ] {
            assert_matches_old(text);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
        #[test]
        fn rope_sentence_scans_match_the_old_whole_text_scan(
            chars in proptest::collection::vec(
                proptest::sample::select(vec![
                    'a', 'B', 'é', '日', ' ', ' ', '\n', '\t', '.', '!', '?', '"', '\'', ')',
                    ']', '}', '(',
                ]),
                0..60,
            )
        ) {
            let text: String = chars.into_iter().collect();
            assert_matches_old(&text);
        }
    }

    /// Go → Sentence → Start/End/Number and Go → Word → Start/End/Next/
    /// Previous/Number as they were before T851: copy the buffer, list
    /// every start, pick one. Returns, for cursor `cur`, each answer in
    /// that order (Number uses `cur` as the 0-based index).
    fn old_nav(text: &str, cur: usize) -> [Option<usize>; 8] {
        let chars: Vec<char> = text.chars().collect();
        let sentences = sentence_starts(text);
        let words = word_starts(text);
        let sentence_start = sentences
            .iter()
            .copied()
            .rev()
            .find(|&s| s <= cur)
            .unwrap_or(0);
        let sentence_end = match sentences.iter().copied().find(|&s| s > cur) {
            Some(mut e) => {
                while e > 0 && chars.get(e - 1).is_some_and(|c| c.is_whitespace()) {
                    e -= 1;
                }
                e
            }
            None => chars.len(),
        };
        let word_start = words.iter().copied().rev().find(|&s| s <= cur).unwrap_or(0);
        let mut word_end = cur;
        while word_end < chars.len() && !is_word_char(chars[word_end]) {
            word_end += 1;
        }
        while word_end < chars.len() && is_word_char(chars[word_end]) {
            word_end += 1;
        }
        [
            Some(sentence_start),
            Some(sentence_end),
            sentences.get(cur).copied(),
            Some(word_start),
            Some(word_end),
            words.iter().copied().find(|&s| s > cur),
            words.iter().copied().rev().find(|&s| s < cur),
            words.get(cur).copied(),
        ]
    }

    /// The T851 rope scans give the old answers at every cursor position of
    /// `text`, and one past its end.
    fn assert_nav_matches_old(text: &str) {
        let rope = ropey::Rope::from_str(text);
        for cur in 0..=rope.len_chars().saturating_add(1) {
            let new = [
                Some(sentence_start_at_or_before(&rope, cur)),
                Some(sentence_end_after(&rope, cur)),
                nth_sentence_start(&rope, cur),
                Some(word_start_at_or_before(&rope, cur)),
                Some(word_end_from(&rope, cur)),
                next_word_start(&rope, cur),
                prev_word_start(&rope, cur),
                nth_word_start(&rope, cur),
            ];
            assert_eq!(new, old_nav(text, cur), "at {cur} in {text:?}");
        }
    }

    #[test]
    fn rope_word_and_sentence_navigation_matches_the_old_whole_text_scan_on_a_table() {
        for text in [
            "",
            " ",
            "word",
            "foo  bar_baz qux",
            "   leading",
            "...",
            "One. Two! Three?  Four.",
            "He said \"Hi.\" Then.\n\nNext para. ",
            "日本語 x2 Ünïcode_9, ok!\n\t(a.) [b]",
            "trailing   \n\n",
        ] {
            assert_nav_matches_old(text);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
        #[test]
        fn rope_word_and_sentence_navigation_matches_the_old_whole_text_scan(
            chars in proptest::collection::vec(
                proptest::sample::select(vec![
                    'a', 'B', '_', '7', 'é', '日', ' ', ' ', '\n', '\t', '.', '!', '?', '"',
                    ')', '(', '-',
                ]),
                0..60,
            )
        ) {
            let text: String = chars.into_iter().collect();
            assert_nav_matches_old(&text);
        }
    }

    /// The rope scans give the same answers on a rope of many chunks (a
    /// large generated text), spot-checked across it.
    #[test]
    fn rope_word_and_sentence_navigation_matches_across_rope_chunks() {
        let text = "Alpha beta_1, gamma. Délta?  Epsilon (zeta)!\n\n".repeat(400);
        let rope = ropey::Rope::from_str(&text);
        assert!(rope.chunks().count() > 10);
        for cur in (0..=rope.len_chars()).step_by(37) {
            let new = [
                Some(sentence_start_at_or_before(&rope, cur)),
                Some(sentence_end_after(&rope, cur)),
                nth_sentence_start(&rope, cur),
                Some(word_start_at_or_before(&rope, cur)),
                Some(word_end_from(&rope, cur)),
                next_word_start(&rope, cur),
                prev_word_start(&rope, cur),
                nth_word_start(&rope, cur),
            ];
            assert_eq!(new, old_nav(&text, cur), "at {cur}");
        }
    }

    #[test]
    fn word_starts_finds_each_word() {
        // "foo  bar_baz qux" — words at 0, 5, 13 (underscore stays in one word).
        assert_eq!(word_starts("foo  bar_baz qux"), vec![0, 5, 13]);
        assert_eq!(word_starts("   leading"), vec![3]);
        assert_eq!(word_starts("..."), [] as [usize; 0]);
    }

    #[test]
    fn sentence_starts_splits_on_terminators() {
        let text = "One. Two! Three?  Four.";
        // Starts at "One"(0), "Two"(5), "Three"(10), "Four"(18).
        assert_eq!(sentence_starts(text), vec![0, 5, 10, 18]);
        // A period not followed by whitespace (e.g. a decimal) is not a boundary.
        assert_eq!(sentence_starts("pi is 3.14 today"), vec![0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// T832: an ACP-proposed file is saved through the contained writer: it
    /// saves inside the root, keeps the conflict check, and refuses a path
    /// that a symlink now leads out of the root.
    #[cfg(unix)]
    #[test]
    fn save_active_within_stays_inside_the_root() {
        let base = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-editor-within-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, outside) = (base.join("root"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let opts = SaveOptions {
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
        };
        let path = root.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        let mut e = Editor::new(Flags::CHECK_CONFLICTS, "    ".into());
        e.open(&path, false).unwrap();
        e.active_tab_mut().unwrap().editor.set_content("mine\n");
        fs::write(&path, "theirs\n").unwrap();
        let err = e.save_active_within(opts, &root, false).unwrap_err();
        assert!(vix_authority::WriteConflict::is(&err));
        e.save_active_within(opts, &root, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine\n");
        e.active_tab_mut().unwrap().editor.set_content("again\n");
        e.save_active_within(opts, &root, false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "again\n");
        // A new file, whose stamp says it was missing.
        let fresh = root.join("fresh.txt");
        e.new_tab();
        e.active_tab_mut().unwrap().path = Some(fresh.clone());
        e.active_tab_mut().unwrap().disk_stamp = DiskStamp::Missing;
        e.active_tab_mut().unwrap().editor.set_content("new\n");
        e.save_active_within(opts, &root, false).unwrap();
        assert_eq!(fs::read_to_string(&fresh).unwrap(), "new\n");
        // Swapped for a link out of the root: refused, the target untouched.
        let victim = outside.join("victim.txt");
        fs::write(&victim, "precious\n").unwrap();
        fs::remove_file(&fresh).unwrap();
        std::os::unix::fs::symlink(&victim, &fresh).unwrap();
        let err = e.save_active_within(opts, &root, true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "precious\n");
        e.active_tab_mut().unwrap().path = None;
        assert!(e.save_active_within(opts, &root, false).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    /// T572: a filesystem-read-only tab shows a lock in its title; a
    /// writable one doesn't, and toggling View-only doesn't touch it.
    #[test]
    fn title_shows_a_lock_only_for_filesystem_read_only_tabs() {
        let mut e = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        let tab = e.active_tab_mut().unwrap();
        assert!(!tab.title().contains('🔒'));
        tab.fs_access = FsAccess::ReadOnly;
        assert!(tab.title().contains('🔒'));
        tab.read_only = true;
        tab.read_only = false;
        assert_eq!(tab.fs_access, FsAccess::ReadOnly);
    }

    /// A fresh scratch directory for one reload test.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vix-editor-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dunce::canonicalize(&dir).unwrap()
    }

    /// An editor with `path` open (clean) and `limit` as its open/reload cap.
    fn editor_with(path: &Path, limit: u64) -> Editor {
        let mut e = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        e.max_text_bytes = limit;
        e.open(path, false).unwrap();
        e
    }

    #[test]
    fn reload_picks_up_a_changed_clean_file() {
        let dir = scratch("reload-ok");
        let path = dir.join("a.txt");
        fs::write(&path, "old\n").unwrap();
        let mut e = editor_with(&path, 1024);
        fs::write(&path, "new\n").unwrap();
        let out = e.reload_clean_from_disk_checked();
        assert_eq!(out.reloaded, 1);
        assert_eq!(out.refused, []);
        assert_eq!(e.active_tab().unwrap().text(), "new\n");
        fs::remove_dir_all(&dir).ok();
    }

    /// T656: a file a checkout grew past the limit is refused, not read, and
    /// the buffer keeps its old text.
    #[test]
    fn reload_refuses_a_file_that_grew_past_the_limit() {
        let dir = scratch("reload-big");
        let path = dir.join("a.txt");
        fs::write(&path, "small\n").unwrap();
        let mut e = editor_with(&path, 16);
        fs::write(&path, "x".repeat(64)).unwrap();
        let out = e.reload_clean_from_disk_checked();
        assert_eq!(out.reloaded, 0);
        assert_eq!(
            out.refused,
            vec![(path, vix_fileops::TextReadError::TooLarge)]
        );
        assert_eq!(e.active_tab().unwrap().text(), "small\n");
        fs::remove_dir_all(&dir).ok();
    }

    /// T656: an undecodable file reloads lossily and read-only, as on open.
    #[test]
    fn reload_of_non_utf8_text_marks_the_buffer_read_only() {
        let dir = scratch("reload-lossy");
        let path = dir.join("a.txt");
        fs::write(&path, "ok\n").unwrap();
        let mut e = editor_with(&path, 1024);
        // A UTF-8 BOM over invalid UTF-8: no encoding decodes it losslessly.
        fs::write(&path, b"\xEF\xBB\xBFcaf\xe9\n").unwrap();
        let out = e.reload_clean_from_disk_checked();
        assert_eq!(out.reloaded, 1);
        let tab = e.active_tab().unwrap();
        assert!(
            tab.read_only,
            "lossy text must not be saved back over the file"
        );
        assert!(!tab.dirty);
        fs::remove_dir_all(&dir).ok();
    }

    /// T662: a file under a `read_only_paths` glob opens read-only with a lock
    /// in its title; unlocking it (View → Read Only) drops the lock.
    #[test]
    fn read_only_paths_open_locked() {
        let dir = scratch("read-only-paths");
        let dep = dir.join("node_modules/pkg/index.js");
        let own = dir.join("src/main.js");
        for p in [&dep, &own] {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x\n").unwrap();
        }
        let mut e = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        e.read_only_paths = vix_fileops::PathPatterns::new(&["**/node_modules/**"]);
        e.open(&dep, false).unwrap();
        let tab = e.active_tab_mut().unwrap();
        assert!(
            tab.read_only && tab.path_access == PathAccess::Protected && tab.title().contains('🔒')
        );
        tab.read_only = false;
        assert!(!tab.title().contains('🔒'));
        e.open(&own, false).unwrap();
        assert!(!e.active_tab().unwrap().read_only);
        fs::remove_dir_all(&dir).ok();
    }

    /// T661: a file is saved back in the encoding and BOM it was read in,
    /// byte for byte when untouched; a character that encoding can't hold
    /// fails the save and leaves the file alone.
    #[test]
    fn save_keeps_the_file_encoding() {
        let dir = scratch("encoding");
        let opts = SaveOptions {
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
        };
        for (name, label, text) in [
            (
                "sjis.txt",
                "Shift_JIS",
                "日本語のテキストファイルです。改行もあります。\n",
            ),
            ("utf16.txt", "UTF-16LE BOM", "héllo 𝄞\n"),
            ("bom.txt", "UTF-8 BOM", "héllo\n"),
        ] {
            let enc = vix_encoding::TextEncoding::from_label(label).unwrap();
            let bytes = vix_encoding::encode(text, enc).unwrap();
            let path = dir.join(name);
            fs::write(&path, &bytes).unwrap();
            let mut e = editor_with(&path, 1024);
            let tab = e.active_tab().unwrap();
            assert_eq!(
                (tab.text(), tab.encoding, tab.read_only),
                (text.to_string(), enc, false)
            );
            e.save_active(opts).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes, "{label}");
        }
        let path = dir.join("latin.txt");
        fs::write(&path, b"caf\xe9\n").unwrap();
        let mut e = editor_with(&path, 1024);
        e.active_tab_mut()
            .unwrap()
            .editor
            .set_content("snow \u{2603}\n");
        let err = e.save_active(opts).unwrap_err();
        let inner = err.into_inner().expect("the encode error is kept");
        assert!(inner.is::<vix_encoding::Unmappable>());
        assert_eq!(fs::read(&path).unwrap(), b"caf\xe9\n");
        fs::remove_dir_all(&dir).ok();
    }

    /// T713: with conflict checking on, a save refuses a file that changed
    /// on disk since it was read, `save_active_overwriting` writes anyway,
    /// and the stamp then follows the buffer's own saves.
    #[test]
    fn a_save_refuses_a_file_changed_on_disk_when_checking() {
        let dir = scratch("conflict");
        let opts = SaveOptions {
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
        };
        let path = dir.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        let mut e = Editor::new(Flags::CHECK_CONFLICTS, "    ".into());
        e.open(&path, false).unwrap();
        assert!(matches!(
            e.active_tab().unwrap().disk_stamp,
            DiskStamp::Seen(_)
        ));
        e.active_tab_mut().unwrap().editor.set_content("mine\n");
        fs::write(&path, "someone else's\n").unwrap();
        let err = e.save_active(opts).unwrap_err();
        assert!(vix_authority::WriteConflict::is(&err));
        assert_eq!(fs::read_to_string(&path).unwrap(), "someone else's\n");
        e.save_active_overwriting(opts).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine\n");
        // Our own save moved the stamp along, so the next save is clean.
        e.active_tab_mut()
            .unwrap()
            .editor
            .set_content("mine again\n");
        e.save_active(opts).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine again\n");

        // Without the flag nothing is captured and nothing is checked.
        let mut plain = Editor::new(Flags::empty(), "    ".into());
        plain.open(&path, false).unwrap();
        assert_eq!(plain.active_tab().unwrap().disk_stamp, DiskStamp::Unknown);
        fs::write(&path, "changed again, longer\n").unwrap();
        plain.save_active(opts).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine again\n");
        fs::remove_dir_all(&dir).ok();
    }

    /// T661: Reopen with Encoding re-decodes the file, adopts the encoding
    /// for saves, and refuses a tab with unsaved edits.
    #[test]
    fn reopen_with_encoding_redecodes_and_saves_back() {
        let dir = scratch("reopen-encoding");
        let path = dir.join("a.txt");
        let koi8 = vix_encoding::TextEncoding::from_label("KOI8-R").unwrap();
        let bytes = vix_encoding::encode("Привет\n", koi8).unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut e = editor_with(&path, 1024);
        assert!(
            !e.reopen_active_with_encoding(koi8).unwrap(),
            "KOI8-R decodes cleanly"
        );
        let tab = e.active_tab().unwrap();
        assert_eq!(
            (tab.text(), tab.encoding, tab.read_only),
            ("Привет\n".into(), koi8, false)
        );
        e.save_active(SaveOptions {
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        // Invalid as UTF-8: decoded with replacements and locked.
        assert!(
            e.reopen_active_with_encoding(vix_encoding::TextEncoding::UTF8)
                .unwrap()
        );
        assert!(e.active_tab().unwrap().read_only);
        e.active_tab_mut().unwrap().dirty = true;
        let err = e.reopen_active_with_encoding(koi8).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        fs::remove_dir_all(&dir).ok();
    }

    /// A buffer shared in from someone else's Cowork session has a synthetic
    /// path and must never be written to disk from here.
    #[test]
    fn remote_buffers_refuse_to_save() {
        const NO_TRIM: SaveOptions = SaveOptions {
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
        };
        let dir = scratch("remote-save");
        let mut e = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        let tab = e.active_tab_mut().unwrap();
        tab.path = Some(PathBuf::from(format!("{REMOTE_PATH_PREFIX}src/a.rs")));
        assert!(tab.is_remote());
        let err = e.save_active(NO_TRIM).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        let err = e.save_active_as(dir.join("real.txt"), NO_TRIM).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(!dir.join("real.txt").exists());
        assert!(!Path::new("cowork:src/a.rs").exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn splits_blank_line_prev_word_and_no_tab_guards() {
        let code = Code::new("hello\n", "text", None).unwrap();
        assert!(line_is_blank(&code, 999));
        assert_eq!(prev_word(&['a', ' ', 'b', 'c'], 4), 2);
        assert_eq!(prev_word(&['a', ' ', ' ', ' '], 4), 0);

        let dir = scratch("split-edge");
        let mut e = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        // `focus_other_pane` with no split is a no-op.
        e.focus_other_pane();
        e.set_split(SplitDir::Vertical);
        assert!(e.is_split());
        e.focus_other_pane();
        e.unsplit();
        assert!(!e.is_split());
        // A single-leaf split tree collapses via the `None` branch of `unsplit`.
        e.split_root = Some(crate::pane_tree::Pane::Leaf(0));
        e.unsplit();
        assert!(!e.is_split());
        // Clear tabs and test `goto`, `goto_row`, `promote_active` with no open tab.
        e.tabs.clear();
        let area = ratatui_core::layout::Rect::new(0, 0, 80, 24);
        e.goto(1, None, area);
        e.goto_row(0, area);
        e.promote_active();
        // Saving a brand-new path with CHECK_CONFLICTS uses the `DiskStamp::Missing` branch.
        e.flags.insert(Flags::CHECK_CONFLICTS);
        e.new_tab_with_content("fresh\n");
        let new_file = dir.join("brand_new.txt");
        e.save_active_as(
            new_file.clone(),
            SaveOptions {
                trim_trailing_whitespace: false,
                ensure_final_newline: false,
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&new_file).unwrap(), "fresh\n");

        // Reload with CHECK_CONFLICTS and buffer exceeding `max_text_bytes` uses HARD_MAX_TEXT_BYTES.
        e.max_text_bytes = 2;
        fs::write(&new_file, "updated\n").unwrap();
        let rel = e.reload_clean_from_disk_checked();
        assert_eq!(rel.reloaded, 1);

        // `reopen_active_with_encoding` refuses files larger than HARD_MAX_TEXT_BYTES.
        // A sparse file reports > 1 GiB metadata without allocating disk blocks
        // (Unix file systems; NTFS would allocate the whole length).
        #[cfg(unix)]
        {
            fs::File::create(&new_file)
                .unwrap()
                .set_len(vix_fileops::HARD_MAX_TEXT_BYTES + 1)
                .unwrap();
            let err = e
                .reopen_active_with_encoding(vix_encoding::TextEncoding::UTF8)
                .unwrap_err();
            assert_eq!(
                vix_fileops::TextReadError::from_io(&err),
                Some(vix_fileops::TextReadError::TooLarge)
            );
        }
        fs::remove_dir_all(&dir).ok();
    }
}

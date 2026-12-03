//! The notebook view (T804, `spec/jupyter`, "Notebooks"): an `.ipynb`
//! file shown as its cells, each with its saved outputs, instead of as raw
//! JSON.
//!
//! The view sits over the notebook's own buffer. Every change is made to a
//! [`Notebook`] (`vix_jupyter_core::notebook`), which keeps the file's bytes
//! for everything not edited; the view writes the notebook's text back into
//! the buffer when it closes or saves, and the buffer is saved like any
//! other (without format-on-save or whitespace trimming, which would damage
//! the file). A cell is edited in an editor tab of its own and written back
//! with **Save** (or **Edit → Mode → Notebook…** again). Running a cell
//! needs the `jupyter` capability: the code goes to the workspace kernel
//! for the notebook's language (`App::jupyter_run_notebook`), and its
//! outputs and execution count land in the cell as they arrive.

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

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use vix_input::{KeyCode, KeyEvent, KeyModifiers};
#[cfg(feature = "jupyter")]
use vix_jupyter_core::Output;
use vix_jupyter_core::notebook::{self, Cell, CellKind, Notebook, NotebookError, Shown};

use super::{App, Focus};
use crate::geo::Geo;

/// The most undo steps kept.
const UNDO_CAP: usize = 100;
/// The most source lines drawn for one cell.
const SOURCE_ROWS: usize = 40;
/// The most lines drawn for one output.
const OUTPUT_ROWS: usize = 20;
/// How many cells `PageUp` and `PageDown` move.
const PAGE_CELLS: usize = 5;

/// The open notebook view.
pub(crate) struct View {
    /// The notebook.
    pub(crate) nb: Notebook,
    /// The notebook's file (`None` for an unsaved buffer).
    path: Option<PathBuf>,
    /// Its buffer's tab index when opened (finds an unsaved buffer).
    tab: usize,
    /// The selected cell.
    pub(crate) sel: usize,
    /// The first cell drawn.
    pub(crate) scroll: usize,
    /// Cell lists to go back to, newest last.
    undo: Vec<Vec<Cell>>,
    /// Cell lists undone, newest last.
    redo: Vec<Vec<Cell>>,
    /// Changed since the text was last written into the buffer.
    pub(crate) dirty: bool,
    /// Split mode: the source line the selected cell would be split before.
    pub(crate) split: Option<usize>,
    /// Cells (by session key) whose run has not replied yet.
    pub(crate) running: HashSet<u64>,
    /// Whether the view is drawn (it stays alive, hidden, while a cell is
    /// edited in a tab or an output image is viewed).
    pub(crate) shown: bool,
    /// A hash of the buffer text last read from or written to the buffer.
    synced: u64,
    /// Where opened images are written, removed with the view.
    #[cfg(feature = "image")]
    images: Option<PrivateDir>,
}

/// A cell being edited in its own tab.
pub(crate) struct CellEdit {
    /// The cell's session key.
    key: u64,
    /// The tab index of the cell's editor.
    tab: usize,
}

/// How a drawn row looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKind {
    /// A cell's header line.
    Header,
    /// A source line.
    Source,
    /// The line split mode would split before.
    Split,
    /// An output line.
    Output,
    /// An error output line.
    Error,
    /// A note (a cut, an image, nothing to show).
    Note,
}

/// One drawn row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// The cell it belongs to.
    pub(crate) cell: usize,
    /// How it looks.
    pub(crate) kind: RowKind,
    /// Its text.
    pub(crate) text: String,
}

/// A hash of a buffer's text, to notice it changed outside the view.
fn text_hash(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Whether `path` names a notebook (`.ipynb`).
pub(crate) fn is_notebook_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

/// The translated reason a notebook could not be read.
fn error_text(e: &NotebookError) -> String {
    match e {
        NotebookError::TooLarge => t!(
            "msg.notebook_too_large",
            mb = notebook::MAX_NOTEBOOK_BYTES >> 20
        )
        .to_string(),
        NotebookError::NoVersion => t!("msg.notebook_no_version").to_string(),
        NotebookError::Unsupported { major, minor } => {
            t!("msg.notebook_unsupported", major = major, minor = minor).to_string()
        }
        NotebookError::Invalid(why) => t!("msg.notebook_invalid", error = why).to_string(),
        _ => e.to_string(),
    }
}

/// The translated name of a cell type.
fn kind_name(kind: &CellKind) -> String {
    match kind {
        CellKind::Code => t!("ui.notebook_kind_code").to_string(),
        CellKind::Markdown => t!("ui.notebook_kind_markdown").to_string(),
        CellKind::Raw => t!("ui.notebook_kind_raw").to_string(),
        other => other.as_str().to_owned(),
    }
}

/// A file name whose extension highlights a cell's source in its tab.
fn name_hint(kind: &CellKind, language: &str) -> Option<String> {
    match kind {
        CellKind::Markdown => Some("cell.md".to_owned()),
        CellKind::Code => {
            let ext = match language.to_ascii_lowercase().as_str() {
                "python" | "ipython" | "python3" => "py",
                "r" => "r",
                "julia" => "jl",
                "rust" => "rs",
                "javascript" | "typescript" => "ts",
                "bash" | "sh" => "sh",
                "scala" => "scala",
                "sql" => "sql",
                _ => return None,
            };
            Some(format!("cell.{ext}"))
        }
        _ => None,
    }
}

impl View {
    /// A view of `nb`, read from a buffer whose text hashes to `synced`.
    fn new(nb: Notebook, path: Option<PathBuf>, tab: usize, synced: u64) -> Self {
        Self {
            nb,
            path,
            tab,
            sel: 0,
            scroll: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            split: None,
            running: HashSet::new(),
            shown: true,
            synced,
            #[cfg(feature = "image")]
            images: None,
        }
    }

    /// The kernel language: the notebook's, else Python (Jupyter's default).
    pub(crate) fn language(&self) -> String {
        self.nb.language().unwrap_or_else(|| "python".to_owned())
    }

    /// Apply `change` as one undo step; nothing is recorded when it changes
    /// nothing.
    fn edit(&mut self, change: impl FnOnce(&mut Notebook) -> bool) -> bool {
        let before = self.nb.snapshot();
        if !change(&mut self.nb) {
            return false;
        }
        if self.undo.len() >= UNDO_CAP {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        self.dirty = true;
        self.clamp();
        true
    }

    /// Undo (or, with `redo`, redo) one step.
    fn undo(&mut self, redo: bool) -> bool {
        let popped = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        let Some(cells) = popped else {
            return false;
        };
        let now = self.nb.snapshot();
        if redo {
            self.undo.push(now);
        } else {
            self.redo.push(now);
        }
        self.nb.restore(cells);
        self.dirty = true;
        self.clamp();
        true
    }

    /// Keep the selection on a cell.
    fn clamp(&mut self) {
        self.sel = self.sel.min(self.nb.len().minus(1));
        self.scroll = self.scroll.min(self.sel);
    }

    /// The rows of cell `i`.
    pub(crate) fn cell_rows(&self, i: usize) -> Vec<Row> {
        let Some(cell) = self.nb.cell(i) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        let row = |kind, text: String| Row {
            cell: i,
            kind,
            text,
        };
        let kind = cell.kind();
        let mut header = format!("[{}] {}", i.plus(1), kind_name(&kind));
        if kind == CellKind::Code {
            let count = if self.running.contains(&cell.key()) {
                "*".to_owned()
            } else {
                cell.execution_count()
                    .map_or_else(|| " ".to_owned(), |n| n.to_string())
            };
            let _ = write!(header, "  In [{count}]:");
        }
        rows.push(row(RowKind::Header, header));
        let source = cell.source();
        let lines: Vec<&str> = source.split('\n').collect();
        let split = (i == self.sel).then_some(self.split).flatten();
        for (n, line) in lines.iter().enumerate().take(SOURCE_ROWS) {
            let (kind, mark) = if split == Some(n) {
                (RowKind::Split, "✂ ")
            } else {
                (RowKind::Source, "  ")
            };
            rows.push(row(kind, format!("{mark}{line}")));
        }
        if lines.len() > SOURCE_ROWS {
            let more = lines.len().minus(SOURCE_ROWS);
            rows.push(row(
                RowKind::Note,
                format!("  {}", t!("ui.notebook_more_lines", count = more)),
            ));
        }
        for output in cell.outputs() {
            output_rows(output, &mut |kind, text| rows.push(row(kind, text)));
        }
        rows
    }

    /// Rows for the cells from `self.scroll` on, at most `max` of them,
    /// with a blank row between cells.
    pub(crate) fn rows(&self, max: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut i = self.scroll;
        while rows.len() < max && i < self.nb.len() {
            if i > self.scroll {
                rows.push(Row {
                    cell: i,
                    kind: RowKind::Note,
                    text: String::new(),
                });
            }
            rows.extend(self.cell_rows(i));
            i = i.plus(1);
        }
        rows.truncate(max);
        rows
    }

    /// Scroll so the selected cell's header (and as much of it as fits)
    /// is within `height` rows.
    pub(crate) fn ensure_visible(&mut self, height: usize) {
        if self.sel < self.scroll {
            self.scroll = self.sel;
        }
        while self.scroll < self.sel {
            let used: usize = (self.scroll..=self.sel)
                .map(|i| self.cell_rows(i).len().plus(1))
                .sum();
            if used <= height {
                break;
            }
            self.scroll = self.scroll.plus(1);
        }
    }
}

/// An output's rows: its text (at most `OUTPUT_ROWS` lines), an image note,
/// or a note that it cannot be shown.
fn output_rows(output: &serde_json::Value, push: &mut dyn FnMut(RowKind, String)) {
    match notebook::shown(output) {
        Shown::Text {
            lines,
            cut,
            richer,
            error,
        } => {
            let kind = if error {
                RowKind::Error
            } else {
                RowKind::Output
            };
            for line in lines.iter().take(OUTPUT_ROWS) {
                push(kind, format!("  │ {line}"));
            }
            if lines.len() > OUTPUT_ROWS || cut {
                let more = lines.len().minus(OUTPUT_ROWS);
                push(
                    RowKind::Note,
                    format!("  │ {}", t!("ui.notebook_more_lines", count = more)),
                );
            }
            if richer {
                push(
                    RowKind::Note,
                    format!("  │ {}", t!("ui.jupyter_richer_dropped")),
                );
            }
        }
        Shown::Image { mime, plain, .. } => {
            push(
                RowKind::Note,
                format!("  │ {}", t!("ui.notebook_image", mime = mime)),
            );
            if let Some(plain) = plain {
                for line in plain.lines().take(OUTPUT_ROWS) {
                    push(RowKind::Output, format!("  │ {line}"));
                }
            }
        }
        _ => {
            let kind = output
                .get("output_type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?");
            push(
                RowKind::Note,
                format!("  │ {}", t!("ui.notebook_output_hidden", kind = kind)),
            );
        }
    }
}

/// A directory only this user can enter, removed with everything in it
/// when dropped: where an output image is written to open it in a tab.
#[cfg(feature = "image")]
struct PrivateDir(PathBuf);

#[cfg(feature = "image")]
impl PrivateDir {
    /// Create `vix-notebook-<pid>-<n>` in the temporary directory (mode
    /// `0700` on Unix), never reusing an existing path.
    fn create() -> std::io::Result<Self> {
        let base = vix_fileops::user_dirs::temp_dir();
        let mut last = None;
        for n in 0u32..16 {
            let path = base.join(format!("vix-notebook-{}-{n}", std::process::id()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("no directory")))
    }
}

#[cfg(feature = "image")]
impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl App {
    /// `tools.edit_notebook`: from a cell's tab, write the cell back; else
    /// show the active buffer as a notebook (reusing its view when the
    /// buffer has not changed since), or the hidden view, if there is one.
    pub(super) fn open_edit_notebook(&mut self) {
        if self.notebook_cell_finish() {
            return;
        }
        let active = self.editor.active;
        let Some((text, path)) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| (t.text(), t.path.clone()))
        else {
            if !self.notebook_show_hidden() {
                self.messages.warn(t!("msg.notebook_no_buffer").to_string());
            }
            return;
        };
        let hash = text_hash(&text);
        if let Some(view) = self.notebook.as_mut()
            && view.path == path
            && (path.is_some() || view.tab == active)
            && (view.dirty || view.synced == hash)
        {
            view.shown = true;
            self.notebook_cell = None;
            return;
        }
        self.notebook_flush();
        match Notebook::parse(&text) {
            Ok(nb) => {
                self.notebook_cell = None;
                self.notebook = Some(View::new(nb, path, active, hash));
                self.status = t!("status.notebook_opened").to_string();
            }
            Err(e) => self
                .messages
                .warn(t!("msg.notebook_open_failed", error = error_text(&e)).to_string()),
        }
    }

    /// After a file opened: show an `.ipynb` as a notebook. One that does
    /// not parse stays open as JSON, with a warning.
    pub(super) fn notebook_after_open(&mut self, path: &Path) {
        if is_notebook_path(path) {
            self.open_edit_notebook();
        }
    }

    /// Show the hidden view on its own buffer. Returns whether there was one.
    fn notebook_show_hidden(&mut self) -> bool {
        let Some(i) = self.notebook_tab() else {
            return false;
        };
        self.editor.active = i;
        if let Some(view) = self.notebook.as_mut() {
            view.shown = true;
        }
        self.notebook_cell = None;
        true
    }

    /// The tab of the view's buffer, if it is still open.
    fn notebook_tab(&self) -> Option<usize> {
        let view = self.notebook.as_ref()?;
        match &view.path {
            Some(path) => self
                .editor
                .tabs
                .iter()
                .position(|t| t.path.as_ref() == Some(path)),
            None => self
                .editor
                .tabs
                .get(view.tab)
                .is_some_and(|t| t.path.is_none() && !t.is_image())
                .then_some(view.tab),
        }
    }

    /// Write the view's notebook into its buffer if it changed. A buffer
    /// that changed outside the view (a reload from disk) wins: the view is
    /// read again from it and its changes are dropped, with a warning.
    /// Returns whether the buffer now holds the view's notebook.
    fn notebook_flush(&mut self) -> bool {
        let Some(i) = self.notebook_tab() else {
            self.notebook = None;
            return false;
        };
        let Some(view) = self.notebook.as_mut() else {
            return false;
        };
        if !view.dirty {
            return true;
        }
        let Some(tab) = self.editor.tabs.get_mut(i) else {
            return false;
        };
        let current = tab.text();
        if text_hash(&current) != view.synced {
            self.messages
                .warn(t!("msg.notebook_buffer_changed").to_string());
            match Notebook::parse(&current) {
                Ok(nb) => {
                    let sel = view.sel;
                    *view = View::new(nb, view.path.clone(), i, text_hash(&current));
                    view.sel = sel;
                    view.clamp();
                }
                Err(_) => self.notebook = None,
            }
            return false;
        }
        let text = view.nb.to_text();
        if text != current {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        view.synced = text_hash(&text);
        view.dirty = false;
        true
    }

    /// Close the view, writing it into the buffer, which becomes active.
    fn notebook_close(&mut self) {
        self.notebook_flush();
        if let Some(i) = self.notebook_tab() {
            self.editor.active = i;
        }
        if let Some(view) = self.notebook.as_mut() {
            view.shown = false;
            view.split = None;
        }
        // The focus stays on the pane that had it (T925, spec/accessibility
        // § 5): closing the view is not a reason to move it.
    }

    /// Write the view into its buffer and save the buffer.
    fn notebook_save(&mut self) {
        if !self.notebook_flush() {
            return;
        }
        let Some(i) = self.notebook_tab() else {
            return;
        };
        self.editor.active = i;
        self.run_action("file.save");
    }

    /// Route a key to the open view.
    pub(super) fn notebook_key(&mut self, key: KeyEvent) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        if view.split.is_some() {
            self.notebook_split_key(key);
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let last = view.nb.len().minus(1);
        let sel = view.sel;
        match key.code {
            KeyCode::Char('s') if ctrl => self.notebook_save(),
            KeyCode::Char('r') if ctrl => {
                view.undo(true);
            }
            KeyCode::Esc | KeyCode::Char('q') => self.notebook_close(),
            KeyCode::Up if alt => self.notebook_move(true),
            KeyCode::Down if alt => self.notebook_move(false),
            KeyCode::Char('K') => self.notebook_move(true),
            KeyCode::Char('J') => self.notebook_move(false),
            KeyCode::Up | KeyCode::Char('k') => view.sel = sel.minus(1),
            KeyCode::Down | KeyCode::Char('j') => view.sel = sel.plus(1).min(last),
            KeyCode::PageUp => view.sel = sel.minus(PAGE_CELLS),
            KeyCode::PageDown => view.sel = sel.plus(PAGE_CELLS).min(last),
            KeyCode::Home => view.sel = 0,
            KeyCode::End => view.sel = last,
            KeyCode::Enter if ctrl => self.notebook_run(false, false),
            KeyCode::Enter if shift => self.notebook_run(false, true),
            KeyCode::Enter | KeyCode::Char('e') => self.notebook_edit_cell(),
            KeyCode::Char('x') => self.notebook_run(false, false),
            KeyCode::Char('n') => self.notebook_run(false, true),
            KeyCode::Char('R') => self.notebook_run(true, false),
            KeyCode::Char('I') => self.run_action("jupyter.interrupt"),
            KeyCode::Char('a') => self.notebook_insert(sel),
            KeyCode::Char('b') => self.notebook_insert(sel.plus(1)),
            KeyCode::Char('d') | KeyCode::Delete => {
                view.edit(|nb| nb.remove(sel).is_some());
            }
            KeyCode::Char('y') => {
                view.edit(|nb| nb.set_kind(sel, &CellKind::Code));
            }
            KeyCode::Char('m') => {
                view.edit(|nb| nb.set_kind(sel, &CellKind::Markdown));
            }
            KeyCode::Char('r') => {
                view.edit(|nb| nb.set_kind(sel, &CellKind::Raw));
            }
            KeyCode::Char('M') => {
                if !view.edit(|nb| nb.merge_next(sel)) {
                    self.status = t!("status.notebook_nothing_below").to_string();
                }
            }
            KeyCode::Char('s') => {
                let lines = view
                    .nb
                    .cell(sel)
                    .map_or(0, |c| c.source().split('\n').count());
                if lines < 2 {
                    self.status = t!("status.notebook_cannot_split").to_string();
                } else {
                    view.split = Some(1);
                }
            }
            KeyCode::Char('c') => {
                view.edit(|nb| nb.clear_outputs(sel));
            }
            KeyCode::Char('C') => {
                if view.edit(Notebook::clear_all_outputs) {
                    self.status = t!("status.notebook_outputs_cleared").to_string();
                }
            }
            KeyCode::Char('u') => {
                view.undo(false);
            }
            KeyCode::Char('o') => self.notebook_open_image(),
            KeyCode::Char('v') => self.notebook_plain_text(),
            _ => {}
        }
    }

    /// Keys in split mode: Up and Down choose the line, Enter splits before
    /// it, Esc leaves the mode.
    fn notebook_split_key(&mut self, key: KeyEvent) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        let sel = view.sel;
        let lines = view
            .nb
            .cell(sel)
            .map_or(0, |c| c.source().split('\n').count());
        let line = view.split.unwrap_or(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => view.split = Some(line.minus(1).max(1)),
            KeyCode::Down | KeyCode::Char('j') => {
                view.split = Some(line.plus(1).min(lines.minus(1).max(1)));
            }
            KeyCode::Enter | KeyCode::Char('s') => {
                view.split = None;
                if !view.edit(|nb| nb.split(sel, line)) {
                    self.status = t!("status.notebook_cannot_split").to_string();
                }
            }
            KeyCode::Esc => view.split = None,
            _ => {}
        }
    }

    /// Move the selected cell up or down.
    fn notebook_move(&mut self, up: bool) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        let sel = view.sel;
        let mut to = None;
        view.edit(|nb| {
            to = nb.move_cell(sel, up);
            to.is_some()
        });
        if let Some(to) = to {
            view.sel = to;
        }
    }

    /// Insert a code cell at `at` and select it.
    fn notebook_insert(&mut self, at: usize) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        let mut index = at;
        view.edit(|nb| {
            index = nb.insert(at, &CellKind::Code);
            true
        });
        view.sel = index;
    }

    /// Edit the selected cell's source in a tab of its own; **Save** there
    /// (or `tools.edit_notebook`) writes it back.
    fn notebook_edit_cell(&mut self) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        let Some(cell) = view.nb.cell(view.sel) else {
            return;
        };
        let key = cell.key();
        let source = cell.source();
        let hint = name_hint(&cell.kind(), &view.language());
        view.shown = false;
        self.editor
            .new_tab_with_content_as(&source, hint.as_deref());
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.dirty = false;
        }
        self.notebook_cell = Some(CellEdit {
            key,
            tab: self.editor.active,
        });
        self.focus = Focus::Editor;
        self.status = t!("status.notebook_cell_editing").to_string();
    }

    /// From a cell's tab: write its text into the cell, close the tab and
    /// show the view again. Returns `false` when the active tab is not a
    /// cell's (and does nothing).
    pub(super) fn notebook_cell_finish(&mut self) -> bool {
        let Some(edit) = self.notebook_cell.as_ref() else {
            return false;
        };
        let is_cell_tab = self.editor.active == edit.tab
            && self
                .editor
                .active_tab()
                .is_some_and(|t| t.path.is_none() && !t.is_image());
        if !is_cell_tab {
            return false;
        }
        let key = edit.key;
        let text = self
            .editor
            .active_tab()
            .map_or_default(crate::editor::Tab::text);
        // The text goes into the notebook's own buffer (backed up as that
        // file): a crash backup of the cell's untitled tab would come back
        // after a restart as a stray untitled buffer.
        self.drop_active_backup(None);
        let _ = self.editor.close_active();
        self.notebook_cell = None;
        let Some(view) = self.notebook.as_mut() else {
            self.status = t!("status.notebook_cell_gone").to_string();
            return true;
        };
        let Some(i) = view.nb.index_of(key) else {
            self.status = t!("status.notebook_cell_gone").to_string();
            return true;
        };
        // The tab may have gained a final newline the cell did not have.
        let had_newline = view.nb.cell(i).is_some_and(|c| c.source().ends_with('\n'));
        let text = if had_newline {
            text
        } else {
            text.strip_suffix('\n')
                .map_or_else(|| text.clone(), str::to_owned)
        };
        view.edit(|nb| nb.set_source(i, &text));
        view.sel = i;
        self.notebook_show_hidden();
        self.status = t!("status.notebook_cell_applied").to_string();
        true
    }

    /// Run the selected code cell (`advance`: then select the next), or
    /// every code cell, on the notebook's kernel.
    fn notebook_run(&mut self, all: bool, advance: bool) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        let cells: Vec<(u64, String)> = view
            .nb
            .cells()
            .iter()
            .enumerate()
            .filter(|(i, c)| (all || *i == view.sel) && c.kind() == CellKind::Code)
            .map(|(_, c)| (c.key(), c.source()))
            .filter(|(_, code)| !code.trim().is_empty())
            .collect();
        if advance {
            view.sel = view.sel.plus(1).min(view.nb.len().minus(1));
        }
        if cells.is_empty() {
            self.status = t!("status.notebook_nothing_to_run").to_string();
            return;
        }
        let language = view.language();
        let spec = view.nb.kernel_name();
        let path = view.path.clone();
        let fallback = view.tab;
        let tab = self.notebook_tab().unwrap_or(fallback);
        self.jupyter_run_notebook(cells, &language, spec.as_deref(), path.as_ref(), tab);
    }

    /// The view for a run's notebook (by file, or an unsaved buffer's tab).
    #[cfg(feature = "jupyter")]
    fn notebook_for_run(&mut self, path: Option<&PathBuf>, tab: usize) -> Option<&mut View> {
        let view = self.notebook.as_mut()?;
        let same = match (path, &view.path) {
            (Some(a), Some(b)) => a == b,
            (None, None) => view.tab == tab,
            _ => false,
        };
        same.then_some(view)
    }

    /// A notebook cell's run was sent: clear its outputs and mark it running.
    #[cfg(feature = "jupyter")]
    pub(super) fn notebook_run_started(&mut self, path: Option<&PathBuf>, tab: usize, key: u64) {
        let Some(view) = self.notebook_for_run(path, tab) else {
            return;
        };
        if let Some(i) = view.nb.index_of(key) {
            view.dirty |= view.nb.clear_outputs(i);
            view.running.insert(key);
        }
        self.notebook_settle();
    }

    /// One output of a notebook cell's run: append it to the cell.
    #[cfg(feature = "jupyter")]
    pub(super) fn notebook_run_output(
        &mut self,
        path: Option<&PathBuf>,
        tab: usize,
        key: u64,
        output: &Output,
    ) {
        let Some(view) = self.notebook_for_run(path, tab) else {
            return;
        };
        if let Some(i) = view.nb.index_of(key) {
            view.dirty |= view.nb.push_output(i, output);
        }
        self.notebook_settle();
    }

    /// A notebook cell's run replied: its execution count, and no longer
    /// running.
    #[cfg(feature = "jupyter")]
    pub(super) fn notebook_run_done(
        &mut self,
        path: Option<&PathBuf>,
        tab: usize,
        key: u64,
        count: Option<u64>,
    ) {
        let Some(view) = self.notebook_for_run(path, tab) else {
            return;
        };
        view.running.remove(&key);
        if let Some(i) = view.nb.index_of(key)
            && count.is_some()
        {
            view.dirty |= view.nb.set_execution_count(i, count);
        }
        self.notebook_settle();
    }

    /// The kernel restarted or died: no cell of the view is running.
    #[cfg(feature = "jupyter")]
    pub(super) fn notebook_runs_lost(&mut self) {
        if let Some(view) = self.notebook.as_mut() {
            view.running.clear();
        }
    }

    /// While the view is hidden, a run's results go into the buffer at once.
    #[cfg(feature = "jupyter")]
    fn notebook_settle(&mut self) {
        if self.notebook.as_ref().is_some_and(|v| !v.shown) && self.notebook_cell.is_none() {
            self.notebook_flush();
        }
    }

    /// Open the selected cell's first image output in an image tab.
    fn notebook_open_image(&mut self) {
        let Some(view) = self.notebook.as_ref() else {
            return;
        };
        let image = view.nb.cell(view.sel).and_then(|c| {
            c.outputs().iter().find_map(|o| match notebook::shown(o) {
                Shown::Image { mime, base64, .. } => Some((mime, base64)),
                _ => None,
            })
        });
        let Some((mime, base64)) = image else {
            self.status = t!("status.notebook_no_image").to_string();
            return;
        };
        match vix_jupyter_core::image::decode(mime, &base64) {
            Ok(image) => self.notebook_show_image(&image),
            Err(e) => self.messages.warn(
                t!(
                    "msg.notebook_image_refused",
                    mime = mime,
                    error = e.to_string()
                )
                .to_string(),
            ),
        }
    }

    /// Write `image` to the view's private directory and open it in a tab.
    #[cfg(feature = "image")]
    fn notebook_show_image(&mut self, image: &vix_jupyter_core::image::Image) {
        let Some(view) = self.notebook.as_mut() else {
            return;
        };
        if view.images.is_none() {
            match PrivateDir::create() {
                Ok(dir) => view.images = Some(dir),
                Err(e) => {
                    self.messages
                        .error(t!("msg.image_open_failed", error = e).to_string());
                    return;
                }
            }
        }
        let Some(dir) = view.images.as_ref() else {
            return;
        };
        let path = dir.0.join(image.file_name());
        if let Err(e) = std::fs::write(&path, &image.bytes) {
            self.messages
                .error(t!("msg.image_open_failed", error = e).to_string());
            return;
        }
        self.notebook_close();
        self.open_image(&path);
    }

    /// Without the `image` capability an image cannot be shown.
    #[cfg(not(feature = "image"))]
    fn notebook_show_image(&mut self, _image: &vix_jupyter_core::image::Image) {
        self.messages
            .warn(t!("msg.capability_missing", name = "image").to_string());
    }

    /// Open the notebook as plain text (cells, outputs) in a read-only tab.
    fn notebook_plain_text(&mut self) {
        let Some(text) = self.notebook.as_ref().map(|v| notebook::plain_text(&v.nb)) else {
            return;
        };
        self.notebook_close();
        self.editor.new_tab_with_content(&text);
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.dirty = false;
            tab.read_only = true;
        }
    }

    /// Whether the view is open and drawn.
    #[must_use]
    pub fn notebook_open(&self) -> bool {
        self.notebook.as_ref().is_some_and(|v| v.shown)
    }

    /// The open view's cell count, selected cell and whether it has changes
    /// not yet written into the buffer (tests).
    #[must_use]
    pub fn notebook_state(&self) -> Option<(usize, usize, bool)> {
        self.notebook.as_ref().map(|v| (v.nb.len(), v.sel, v.dirty))
    }

    /// The open view's cell `i`: its type, source, execution count and
    /// outputs as JSON (tests).
    #[must_use]
    pub fn notebook_cell_at(
        &self,
        i: usize,
    ) -> Option<(String, String, Option<u64>, Vec<serde_json::Value>)> {
        let cell = self.notebook.as_ref()?.nb.cell(i)?;
        Some((
            cell.kind().as_str().to_owned(),
            cell.source(),
            cell.execution_count(),
            cell.outputs().to_vec(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NB: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": 1,\n   \"id\": \"a\",\n   \"metadata\": {},\n   \"outputs\": [\n    {\n     \"name\": \"stdout\",\n     \"output_type\": \"stream\",\n     \"text\": [\n      \"hi\\n\"\n     ]\n    }\n   ],\n   \"source\": [\n    \"print('hi')\"\n   ]\n  },\n  {\n   \"cell_type\": \"markdown\",\n   \"id\": \"b\",\n   \"metadata\": {},\n   \"source\": [\n    \"# T\"\n   ]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";

    fn view() -> View {
        View::new(Notebook::parse(NB).unwrap(), None, 0, text_hash(NB))
    }

    #[test]
    fn rows_show_headers_sources_and_outputs() {
        let v = view();
        let rows = v.rows(100);
        let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
        assert!(
            texts[0].starts_with("[1] ") && texts[0].ends_with("In [1]:"),
            "{texts:?}"
        );
        assert_eq!(texts[1], "  print('hi')");
        assert_eq!(texts[2], "  │ hi");
        assert_eq!(texts[3], "");
        assert!(texts[4].starts_with("[2] "), "{texts:?}");
        assert_eq!(rows[2].kind, RowKind::Output);
        assert_eq!(v.rows(2).len(), 2);
    }

    #[test]
    fn edits_undo_and_redo() {
        let mut v = view();
        assert!(v.edit(|nb| nb.remove(0).is_some()));
        assert_eq!(v.nb.len(), 1);
        assert!(!v.edit(|nb| nb.remove(9).is_some()));
        assert!(v.undo(false));
        assert_eq!(v.nb.len(), 2);
        assert!(v.nb.is_unchanged());
        assert!(v.undo(true));
        assert_eq!(v.nb.len(), 1);
        assert!(!v.undo(true));
    }

    #[test]
    fn scrolling_keeps_the_selection_visible() {
        let mut v = view();
        v.sel = 1;
        v.ensure_visible(3);
        assert_eq!(v.scroll, 1);
        v.sel = 0;
        v.ensure_visible(3);
        assert_eq!(v.scroll, 0);
    }

    #[test]
    fn running_cells_show_a_star_and_split_mode_marks_its_line() {
        let mut v = view();
        v.running.insert(0);
        assert!(v.cell_rows(0)[0].text.ends_with("In [*]:"));
        v.nb.set_source(0, "a\nb");
        v.split = Some(1);
        let rows = v.cell_rows(0);
        assert_eq!(rows[2].kind, RowKind::Split);
        assert_eq!(rows[2].text, "✂ b");
    }

    #[test]
    fn hints_and_paths() {
        assert_eq!(
            name_hint(&CellKind::Code, "Python").as_deref(),
            Some("cell.py")
        );
        assert_eq!(
            name_hint(&CellKind::Markdown, "python").as_deref(),
            Some("cell.md")
        );
        assert_eq!(name_hint(&CellKind::Raw, "python"), None);
        assert_eq!(name_hint(&CellKind::Code, "cobol"), None);
        assert!(is_notebook_path(Path::new("a/b.IPYNB")));
        assert!(!is_notebook_path(Path::new("a/b.json")));
    }
}

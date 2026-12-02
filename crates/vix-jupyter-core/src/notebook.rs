//! Jupyter notebooks (`.ipynb`, nbformat 4; T804): read, edit and write
//! a notebook without damaging it.
//!
//! A [`Notebook`] keeps the file's text. Every top-level field but `cells`
//! is kept as the exact bytes it was read from, and so is every cell until
//! it is edited. Saving ([`Notebook::to_text`]) gives back the original text
//! when nothing changed; otherwise it writes the way Jupyter does
//! (`json.dumps(nb, sort_keys=True, indent=1, ensure_ascii=False)` and a final
//! newline, with the file's own indentation and line ending), pasting the
//! untouched parts back byte for byte, so a diff shows only the change.
//!
//! nbformat 4.0 to 4.5 is supported (a newer 4.x minor is read the same way:
//! its unknown fields are kept). Cells get an `id` only from 4.5, as
//! Jupyter does. Any other major version is refused rather than guessed at.
//!
//! Owning spec: `spec/jupyter/index.md`, "Notebooks (T804)".

use std::collections::HashSet;
use std::fmt;
use std::fmt::Write as _;
use std::sync::Arc;

use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::ansi::strip_ansi;
use crate::output::{MimeBundle, Output, Payload, StreamName};

/// The largest notebook file read, in bytes (64 MiB).
pub const MAX_NOTEBOOK_BYTES: usize = 64 * 1024 * 1024;

/// The most bytes of one output's text a view shows (4 MiB, the same cap an
/// Org run keeps for its results); the file keeps all of it.
pub const MAX_OUTPUT_TEXT_BYTES: usize = 4 * 1024 * 1024;

/// The newest nbformat minor version whose fields Vix knows.
pub const NEWEST_MINOR: u64 = 5;

/// `a + b`, or the declared `fallback` when the sum does not fit.
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a - b`, or the declared `fallback` when it would go below zero (a
/// parameter, so each call names its declaration; see `add_or`).
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// Why a notebook could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotebookError {
    /// The file is larger than [`MAX_NOTEBOOK_BYTES`].
    TooLarge,
    /// The file is not valid JSON, or not a JSON object with a `cells` list.
    Invalid(String),
    /// `nbformat` or `nbformat_minor` is missing or not a number.
    NoVersion,
    /// An nbformat major version other than 4.
    Unsupported {
        /// The file's `nbformat`.
        major: u64,
        /// The file's `nbformat_minor`.
        minor: u64,
    },
}

impl fmt::Display for NotebookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "the notebook is larger than {MAX_NOTEBOOK_BYTES} bytes"),
            Self::Invalid(why) => write!(f, "not a notebook: {why}"),
            Self::NoVersion => f.write_str("the notebook has no nbformat version"),
            Self::Unsupported { major, minor } => {
                write!(f, "nbformat {major}.{minor} is not supported (only 4.x)")
            }
        }
    }
}

impl std::error::Error for NotebookError {}

/// A cell's type.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellKind {
    /// `code`: source a kernel runs, with outputs.
    Code,
    /// `markdown`: prose.
    Markdown,
    /// `raw`: text passed through untouched (for nbconvert).
    Raw,
    /// A `cell_type` nbformat does not define, kept as written.
    Other(String),
}

impl CellKind {
    /// The `cell_type` string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Code => "code",
            Self::Markdown => "markdown",
            Self::Raw => "raw",
            Self::Other(s) => s,
        }
    }

    /// The kind named by a `cell_type` string.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "code" => Self::Code,
            "markdown" => Self::Markdown,
            "raw" => Self::Raw,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// One cell: its JSON, and its original bytes while it is unedited. Cheap
/// to clone (shared until changed), so an undo history of whole cell lists
/// costs little.
#[derive(Debug, Clone)]
pub struct Cell {
    /// Identifies the cell for this session (not saved): stays with the
    /// cell when others are added, removed or moved.
    key: u64,
    /// The cell object.
    value: Arc<Value>,
    /// The cell's original text, until it is edited.
    raw: Option<Arc<str>>,
}

impl Cell {
    /// The session key: stable while the cell exists, never saved.
    #[must_use]
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The cell's JSON object.
    #[must_use]
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The `cell_type`.
    #[must_use]
    pub fn kind(&self) -> CellKind {
        CellKind::parse(
            self.value
                .get("cell_type")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )
    }

    /// The source text (a list of lines is joined).
    #[must_use]
    pub fn source(&self) -> String {
        multiline(self.value.get("source"))
    }

    /// The cell `id` (nbformat 4.5+), if any.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.value.get("id").and_then(Value::as_str)
    }

    /// The `execution_count` of a code cell that ran.
    #[must_use]
    pub fn execution_count(&self) -> Option<u64> {
        self.value.get("execution_count").and_then(Value::as_u64)
    }

    /// The saved outputs (empty for a cell that has none).
    #[must_use]
    pub fn outputs(&self) -> &[Value] {
        self.value
            .get("outputs")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Whether the cell is exactly as read from the file.
    #[must_use]
    pub fn is_unedited(&self) -> bool {
        self.raw.is_some()
    }

    /// The cell object to change, dropping the original bytes.
    fn object_mut(&mut self) -> Option<&mut Map<String, Value>> {
        self.raw = None;
        Arc::make_mut(&mut self.value).as_object_mut()
    }
}

/// How the file was written, so a save keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Style {
    /// Spaces per level (Jupyter: 1).
    indent: usize,
    /// A line feed, or carriage return and line feed.
    newline: &'static str,
    /// Whether the text ends with a newline (Jupyter: yes).
    final_newline: bool,
}

/// A notebook read from text. See the [module documentation](self).
#[derive(Debug, Clone)]
pub struct Notebook {
    /// The text it was read from.
    original: String,
    /// The file's layout.
    style: Style,
    /// Top-level fields in file order; `None` marks `cells`.
    top: Vec<(String, Option<Arc<str>>)>,
    /// The notebook `metadata`, parsed (read-only).
    metadata: Value,
    /// The cells.
    cells: Vec<Cell>,
    /// How many cells the file had (their keys are `0..original_cells`).
    original_cells: usize,
    /// `nbformat`.
    major: u64,
    /// `nbformat_minor`.
    minor: u64,
    /// The next cell key to hand out.
    next_key: u64,
}

/// The top level of a notebook as `(key, raw value)` pairs in file order.
struct TopLevel(Vec<(String, Box<RawValue>)>);

impl<'de> serde::Deserialize<'de> for TopLevel {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        /// Collects the pairs in order.
        struct Pairs;
        impl<'de> Visitor<'de> for Pairs {
            type Value = TopLevel;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TopLevel, A::Error> {
                let mut pairs = Vec::new();
                while let Some((k, v)) = map.next_entry::<String, Box<RawValue>>()? {
                    pairs.push((k, v));
                }
                Ok(TopLevel(pairs))
            }
        }
        d.deserialize_map(Pairs)
    }
}

impl Notebook {
    /// Read a notebook from its file text.
    ///
    /// # Errors
    ///
    /// [`NotebookError`]: too large, not JSON or not a notebook, no version,
    /// or a major version other than 4.
    pub fn parse(text: &str) -> Result<Self, NotebookError> {
        if text.len() > MAX_NOTEBOOK_BYTES {
            return Err(NotebookError::TooLarge);
        }
        let top: TopLevel =
            serde_json::from_str(text).map_err(|e| NotebookError::Invalid(e.to_string()))?;
        let field = |name: &str| top.0.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        let number = |name: &str| {
            field(name).and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok()?.as_u64())
        };
        let (Some(major), Some(minor)) = (number("nbformat"), number("nbformat_minor")) else {
            return Err(NotebookError::NoVersion);
        };
        if major != 4 {
            return Err(NotebookError::Unsupported { major, minor });
        }
        let Some(cells_raw) = field("cells") else {
            return Err(NotebookError::Invalid("no cells".to_owned()));
        };
        let raw_cells: Vec<Box<RawValue>> = serde_json::from_str(cells_raw.get())
            .map_err(|e| NotebookError::Invalid(e.to_string()))?;
        let mut cells = Vec::with_capacity(raw_cells.len());
        let mut key = 0u64;
        for raw in raw_cells {
            let value: Value = serde_json::from_str(raw.get())
                .map_err(|e| NotebookError::Invalid(e.to_string()))?;
            if !value.is_object() {
                return Err(NotebookError::Invalid("a cell is not an object".to_owned()));
            }
            cells.push(Cell {
                key,
                value: Arc::new(value),
                raw: Some(Arc::from(raw.get())),
            });
            key = key.checked_add(1).unwrap_or(key);
        }
        let metadata = field("metadata")
            .and_then(|raw| serde_json::from_str(raw.get()).ok())
            .unwrap_or(Value::Null);
        let style = detect_style(text);
        let top = top
            .0
            .into_iter()
            .map(|(k, v)| {
                let raw = (k != "cells").then(|| Arc::from(v.get()));
                (k, raw)
            })
            .collect();
        Ok(Self {
            original: text.to_owned(),
            style,
            top,
            metadata,
            original_cells: cells.len(),
            cells,
            major,
            minor,
            next_key: key,
        })
    }

    /// `(nbformat, nbformat_minor)`.
    #[must_use]
    pub fn version(&self) -> (u64, u64) {
        (self.major, self.minor)
    }

    /// The notebook's `metadata` (read-only).
    #[must_use]
    pub fn metadata(&self) -> &Value {
        &self.metadata
    }

    /// The kernel's language: `metadata.kernelspec.language`, else
    /// `metadata.language_info.name`, else `None`.
    #[must_use]
    pub fn language(&self) -> Option<String> {
        let spec = self.metadata.pointer("/kernelspec/language");
        let info = self.metadata.pointer("/language_info/name");
        spec.or(info)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// `metadata.kernelspec.name`, the kernelspec the notebook last ran on.
    #[must_use]
    pub fn kernel_name(&self) -> Option<String> {
        self.metadata
            .pointer("/kernelspec/name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// The cells.
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The cell at `i`.
    #[must_use]
    pub fn cell(&self, i: usize) -> Option<&Cell> {
        self.cells.get(i)
    }

    /// How many cells there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether there are no cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The index of the cell with session key `key`.
    #[must_use]
    pub fn index_of(&self, key: u64) -> Option<usize> {
        self.cells.iter().position(|c| c.key == key)
    }

    /// Whether saving would give back the original text.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        self.cells.len() == self.original_cells
            && self
                .cells
                .iter()
                .zip(0u64..)
                .all(|(c, k)| c.key == k && c.raw.is_some())
    }

    /// A copy of the cell list, for an undo history (cheap: cells are
    /// shared until changed).
    #[must_use]
    pub fn snapshot(&self) -> Vec<Cell> {
        self.cells.clone()
    }

    /// Put back a list from [`Notebook::snapshot`].
    pub fn restore(&mut self, cells: Vec<Cell>) {
        self.cells = cells;
    }

    /// The notebook's text: the original when nothing changed, otherwise
    /// written the way Jupyter writes, with untouched parts copied as read.
    #[must_use]
    pub fn to_text(&self) -> String {
        if self.is_unchanged() {
            return self.original.clone();
        }
        let style = &self.style;
        let mut out = String::with_capacity(self.original.len());
        out.push('{');
        for (n, (key, raw)) in self.top.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            out.push_str(style.newline);
            indent(&mut out, style, 1);
            write_string(&mut out, key);
            out.push_str(": ");
            match raw {
                Some(raw) => out.push_str(raw),
                None => self.write_cells(&mut out),
            }
        }
        if !self.top.is_empty() {
            out.push_str(style.newline);
        }
        out.push('}');
        if style.final_newline {
            out.push_str(style.newline);
        }
        out
    }

    /// The `cells` list at depth 1.
    fn write_cells(&self, out: &mut String) {
        if self.cells.is_empty() {
            out.push_str("[]");
            return;
        }
        out.push('[');
        for (n, cell) in self.cells.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            out.push_str(self.style.newline);
            indent(out, &self.style, 2);
            match &cell.raw {
                Some(raw) => out.push_str(raw),
                None => write_value(out, &cell.value, 2, &self.style),
            }
        }
        out.push_str(self.style.newline);
        indent(out, &self.style, 1);
        out.push(']');
    }

    // ----- edits -------------------------------------------------------------

    /// Replace cell `i`'s source. Returns whether anything changed. The
    /// source keeps its form: a list of lines (Jupyter's), or one string if
    /// the file had one.
    pub fn set_source(&mut self, i: usize, source: &str) -> bool {
        let Some(cell) = self.cells.get_mut(i) else {
            return false;
        };
        if cell.source() == source {
            return false;
        }
        let as_string = matches!(cell.value.get("source"), Some(Value::String(_)));
        let Some(obj) = cell.object_mut() else {
            return false;
        };
        let value = if as_string {
            Value::String(source.to_owned())
        } else {
            lines_value(source)
        };
        obj.insert("source".to_owned(), value);
        true
    }

    /// Change cell `i`'s type. A code cell loses its outputs and execution
    /// count; a cell that becomes code loses its attachments (nbformat
    /// allows them only on Markdown and raw cells) and gains empty outputs.
    pub fn set_kind(&mut self, i: usize, kind: &CellKind) -> bool {
        let Some(cell) = self.cells.get_mut(i) else {
            return false;
        };
        if &cell.kind() == kind {
            return false;
        }
        let Some(obj) = cell.object_mut() else {
            return false;
        };
        obj.insert(
            "cell_type".to_owned(),
            Value::String(kind.as_str().to_owned()),
        );
        if *kind == CellKind::Code {
            obj.remove("attachments");
            obj.insert("execution_count".to_owned(), Value::Null);
            obj.insert("outputs".to_owned(), Value::Array(Vec::new()));
        } else {
            obj.remove("execution_count");
            obj.remove("outputs");
        }
        true
    }

    /// Insert a new, empty cell of `kind` at `at` (clamped to the end).
    /// Returns its index.
    pub fn insert(&mut self, at: usize, kind: &CellKind) -> usize {
        let at = at.min(self.cells.len());
        let mut obj = Map::new();
        obj.insert(
            "cell_type".to_owned(),
            Value::String(kind.as_str().to_owned()),
        );
        if *kind == CellKind::Code {
            obj.insert("execution_count".to_owned(), Value::Null);
            obj.insert("outputs".to_owned(), Value::Array(Vec::new()));
        }
        if self.minor >= 5 {
            obj.insert("id".to_owned(), Value::String(self.fresh_id()));
        }
        obj.insert("metadata".to_owned(), Value::Object(Map::new()));
        obj.insert("source".to_owned(), Value::Array(Vec::new()));
        let cell = self.new_cell(Value::Object(obj));
        self.cells.insert(at, cell);
        at
    }

    /// Remove cell `i`.
    pub fn remove(&mut self, i: usize) -> Option<Cell> {
        (i < self.cells.len()).then(|| self.cells.remove(i))
    }

    /// Move cell `i` one place up or down. Returns its new index.
    pub fn move_cell(&mut self, i: usize, up: bool) -> Option<usize> {
        let to = if up {
            i.checked_sub(1)?
        } else {
            let to = i.checked_add(1)?;
            (to < self.cells.len()).then_some(to)?
        };
        (i < self.cells.len()).then(|| self.cells.swap(i, to))?;
        Some(to)
    }

    /// Split cell `i` before its 0-based source line `line`: the cell keeps
    /// the lines above (and its id, metadata and outputs); a new cell of the
    /// same type below gets the rest. Returns whether it split (`line` must
    /// leave text on both sides of the cut).
    pub fn split(&mut self, i: usize, line: usize) -> bool {
        let Some(cell) = self.cells.get(i) else {
            return false;
        };
        let source = cell.source();
        let kind = cell.kind();
        let Some(cut) = line_start(&source, line).filter(|&c| c > 0 && c < source.len()) else {
            return false;
        };
        let (Some(head), Some(tail)) = (source.get(..cut), source.get(cut..)) else {
            return false;
        };
        let head = head.strip_suffix('\n').unwrap_or(head).to_owned();
        let tail = tail.to_owned();
        self.set_source(i, &head);
        let below = self.insert(add_or(i, 1, usize::MAX), &kind);
        self.set_source(below, &tail);
        true
    }

    /// Merge cell `i + 1` into cell `i`: the sources are joined with a
    /// blank line between them; the cell keeps its id, type and metadata;
    /// a code cell's outputs are cleared (they belonged to other code).
    pub fn merge_next(&mut self, i: usize) -> bool {
        let next = add_or(i, 1, usize::MAX);
        let (Some(a), Some(b)) = (self.cells.get(i), self.cells.get(next)) else {
            return false;
        };
        let (a_src, b_src) = (a.source(), b.source());
        let attachments = b
            .value
            .get("attachments")
            .and_then(Value::as_object)
            .cloned();
        let joined = match (a_src.is_empty(), b_src.is_empty()) {
            (true, _) => b_src,
            (_, true) => a_src,
            _ => format!("{}\n\n{}", a_src.trim_end_matches('\n'), b_src),
        };
        self.cells.remove(next);
        self.set_source(i, &joined);
        self.clear_outputs(i);
        if let Some(extra) = attachments
            && let Some(obj) = self.cells.get_mut(i).and_then(Cell::object_mut)
            && obj.get("cell_type").and_then(Value::as_str) != Some("code")
        {
            let entry = obj
                .entry("attachments")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(map) = entry.as_object_mut() {
                for (k, v) in extra {
                    map.entry(k).or_insert(v);
                }
            }
        }
        true
    }

    /// Clear a code cell's outputs and execution count. Returns whether
    /// anything changed (a cell with neither is left untouched).
    pub fn clear_outputs(&mut self, i: usize) -> bool {
        let Some(cell) = self.cells.get_mut(i) else {
            return false;
        };
        if cell.kind() != CellKind::Code
            || (cell.outputs().is_empty()
                && cell.value.get("execution_count").is_none_or(Value::is_null))
        {
            return false;
        }
        let Some(obj) = cell.object_mut() else {
            return false;
        };
        obj.insert("outputs".to_owned(), Value::Array(Vec::new()));
        obj.insert("execution_count".to_owned(), Value::Null);
        true
    }

    /// Clear every code cell's outputs and execution count.
    pub fn clear_all_outputs(&mut self) -> bool {
        let mut any = false;
        for i in 0..self.cells.len() {
            any |= self.clear_outputs(i);
        }
        any
    }

    /// Append a kernel output to cell `i` as nbformat writes it. A stream
    /// output continues the cell's last output when that is the same
    /// stream, as Jupyter does. An `update_display_data` is not appended.
    pub fn push_output(&mut self, i: usize, output: &Output) -> bool {
        let Some(json) = output_json(output) else {
            return false;
        };
        let Some(obj) = self.cells.get_mut(i).and_then(Cell::object_mut) else {
            return false;
        };
        let outputs = obj
            .entry("outputs")
            .or_insert_with(|| Value::Array(Vec::new()));
        let Some(list) = outputs.as_array_mut() else {
            return false;
        };
        if let Output::Stream { name, text } = output
            && let Some(last) = list.last_mut()
            && last.get("output_type").and_then(Value::as_str) == Some("stream")
            && last.get("name").and_then(Value::as_str) == Some(stream_name(*name))
            && let Some(last) = last.as_object_mut()
        {
            let mut joined = multiline(last.get("text"));
            joined.push_str(text);
            last.insert("text".to_owned(), lines_value(&joined));
            return true;
        }
        list.push(json);
        true
    }

    /// Set (or clear) cell `i`'s execution count.
    pub fn set_execution_count(&mut self, i: usize, count: Option<u64>) -> bool {
        let Some(cell) = self.cells.get_mut(i) else {
            return false;
        };
        if cell.kind() != CellKind::Code || cell.execution_count() == count {
            return false;
        }
        let Some(obj) = cell.object_mut() else {
            return false;
        };
        obj.insert(
            "execution_count".to_owned(),
            count.map_or(Value::Null, Value::from),
        );
        true
    }

    /// Set cell `i`'s `id` (nbformat 4.5+; tests and imports).
    pub fn set_id(&mut self, i: usize, id: &str) -> bool {
        let Some(obj) = self.cells.get_mut(i).and_then(Cell::object_mut) else {
            return false;
        };
        obj.insert("id".to_owned(), Value::String(id.to_owned()));
        true
    }

    /// A new cell with the next session key.
    fn new_cell(&mut self, value: Value) -> Cell {
        let key = self.next_key;
        self.next_key = self.next_key.checked_add(1).unwrap_or(self.next_key);
        Cell {
            key,
            value: Arc::new(value),
            raw: None,
        }
    }

    /// An 8-hex-digit cell id no cell has (Jupyter uses 8 random hex digits).
    fn fresh_id(&self) -> String {
        let used: HashSet<&str> = self.cells.iter().filter_map(Cell::id).collect();
        let mut n = self.next_key;
        loop {
            let digest =
                Sha256::digest(format!("{}:{}:{n}", self.original.len(), self.cells.len()));
            let id: String = digest.iter().take(4).fold(String::new(), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            });
            if !used.contains(id.as_str()) {
                return id;
            }
            n = n.wrapping_add(1);
        }
    }
}

/// The layout of `text`: indentation (the first indented line's leading
/// spaces, else 1), line ending and whether it ends with a newline.
fn detect_style(text: &str) -> Style {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let indent = text
        .lines()
        .nth(1)
        .map(|l| sub_or(l.len(), l.trim_start_matches(' ').len(), 0))
        .filter(|&n| n > 0)
        .unwrap_or(1);
    Style {
        indent,
        newline,
        final_newline: text.ends_with('\n'),
    }
}

/// `depth` levels of indentation.
fn indent(out: &mut String, style: &Style, depth: usize) {
    for _ in 0..depth {
        for _ in 0..style.indent {
            out.push(' ');
        }
    }
}

/// A JSON string as Python's `json.dumps(..., ensure_ascii=False)` writes it.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => {
                out.push('\\');
                let _ = write!(out, "u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `v` as Python's `json.dumps(sort_keys=True, indent=n,
/// ensure_ascii=False)` writes it at `depth`. Numbers are written the way
/// `serde_json` prints them (the same as Python for integers and ordinary
/// decimals).
fn write_value(out: &mut String, v: &Value, depth: usize, style: &Style) {
    let inner = add_or(depth, 1, depth);
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (n, item) in items.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                out.push_str(style.newline);
                indent(out, style, inner);
                write_value(out, item, inner, style);
            }
            out.push_str(style.newline);
            indent(out, style, depth);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (n, key) in keys.into_iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                out.push_str(style.newline);
                indent(out, style, inner);
                write_string(out, key);
                out.push_str(": ");
                if let Some(value) = map.get(key) {
                    write_value(out, value, inner, style);
                }
            }
            out.push_str(style.newline);
            indent(out, style, depth);
            out.push('}');
        }
    }
}

/// A string or list of strings (nbformat's multiline string), joined.
fn multiline(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

/// `text` as nbformat's list of lines, each keeping its line ending.
fn lines_value(text: &str) -> Value {
    Value::Array(split_lines(text).into_iter().map(Value::String).collect())
}

/// Python's `str.splitlines(keepends=True)`, which nbformat uses: split
/// after a line feed, a carriage return (a CR LF pair stays together), a
/// vertical tab, a form feed, U+001C to U+001E, U+0085, U+2028 and U+2029,
/// keeping each ending.
#[must_use]
pub fn split_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        line.push(c);
        let ends = match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    line.push('\n');
                    chars.next();
                }
                true
            }
            '\n' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}'
            | '\u{2029}' => true,
            _ => false,
        };
        if ends {
            lines.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The byte offset where 0-based line `line` of `text` starts.
fn line_start(text: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    text.match_indices('\n')
        .nth(line.checked_sub(1)?)
        .and_then(|(at, _)| at.checked_add(1))
}

/// nbformat's name for a stream.
fn stream_name(name: StreamName) -> &'static str {
    match name {
        StreamName::Stdout => "stdout",
        StreamName::Stderr => "stderr",
    }
}

/// Whether nbformat splits `mime`'s string data into lines (`text/*`,
/// JavaScript and SVG; never JSON or base64 images).
fn splits_lines(mime: &str) -> bool {
    let json = mime == "application/json" || mime.ends_with("+json");
    !json
        && (mime.starts_with("text/")
            || mime == "application/javascript"
            || mime == "image/svg+xml")
}

/// A MIME bundle as nbformat writes it.
fn bundle_json(data: &MimeBundle) -> Value {
    let map = data
        .0
        .iter()
        .map(|(mime, value)| {
            let value = match value {
                Value::String(s) if splits_lines(mime) => lines_value(s),
                other => other.clone(),
            };
            (mime.clone(), value)
        })
        .collect();
    Value::Object(map)
}

/// A kernel output as the nbformat output object Jupyter saves, or `None`
/// for an `update_display_data` (shown, not saved as a new output).
#[must_use]
pub fn output_json(output: &Output) -> Option<Value> {
    let mut obj = Map::new();
    match output {
        Output::Stream { name, text } => {
            obj.insert(
                "name".to_owned(),
                Value::String(stream_name(*name).to_owned()),
            );
            obj.insert("output_type".to_owned(), Value::String("stream".to_owned()));
            obj.insert("text".to_owned(), lines_value(text));
        }
        Output::Result {
            execution_count,
            data,
        } => {
            obj.insert("data".to_owned(), bundle_json(data));
            obj.insert(
                "execution_count".to_owned(),
                execution_count.map_or(Value::Null, Value::from),
            );
            obj.insert("metadata".to_owned(), Value::Object(Map::new()));
            obj.insert(
                "output_type".to_owned(),
                Value::String("execute_result".to_owned()),
            );
        }
        Output::Display { data, update, .. } => {
            if *update {
                return None;
            }
            obj.insert("data".to_owned(), bundle_json(data));
            obj.insert("metadata".to_owned(), Value::Object(Map::new()));
            obj.insert(
                "output_type".to_owned(),
                Value::String("display_data".to_owned()),
            );
        }
        Output::Error {
            ename,
            evalue,
            traceback,
        } => {
            obj.insert("ename".to_owned(), Value::String(ename.clone()));
            obj.insert("evalue".to_owned(), Value::String(evalue.clone()));
            obj.insert("output_type".to_owned(), Value::String("error".to_owned()));
            obj.insert(
                "traceback".to_owned(),
                Value::Array(traceback.iter().cloned().map(Value::String).collect()),
            );
        }
    }
    Some(Value::Object(obj))
}

/// A saved nbformat output as an [`Output`], for showing it; `None` for an
/// unknown `output_type`.
#[must_use]
pub fn output_of(value: &Value) -> Option<Output> {
    let kind = value.get("output_type").and_then(Value::as_str)?;
    let data = || {
        value
            .get("data")
            .and_then(Value::as_object)
            .map_or_default(|m| MimeBundle(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()))
    };
    Some(match kind {
        "stream" => Output::Stream {
            name: if value.get("name").and_then(Value::as_str) == Some("stderr") {
                StreamName::Stderr
            } else {
                StreamName::Stdout
            },
            text: multiline(value.get("text")),
        },
        "execute_result" => Output::Result {
            execution_count: value.get("execution_count").and_then(Value::as_u64),
            data: data(),
        },
        "display_data" => Output::Display {
            data: data(),
            display_id: None,
            update: false,
        },
        "error" => Output::Error {
            ename: value
                .get("ename")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            evalue: value
                .get("evalue")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            traceback: value
                .get("traceback")
                .and_then(Value::as_array)
                .map_or_default(|t| {
                    t.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                }),
        },
        _ => return None,
    })
}

/// What to show for one saved output: text lines (ANSI removed, cut to
/// [`MAX_OUTPUT_TEXT_BYTES`]), or an image's MIME type, base64 data and
/// its `text/plain` form.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shown {
    /// Text.
    Text {
        /// The lines.
        lines: Vec<String>,
        /// Whether the text was longer than [`MAX_OUTPUT_TEXT_BYTES`] and cut.
        cut: bool,
        /// Whether a form Vix cannot show (such as HTML) was skipped.
        richer: bool,
        /// Whether this is an error.
        error: bool,
    },
    /// A PNG or JPEG image.
    Image {
        /// `image/png` or `image/jpeg`.
        mime: &'static str,
        /// The base64 data, whitespace removed.
        base64: String,
        /// The bundle's `text/plain` form.
        plain: Option<String>,
    },
    /// Nothing Vix can show (such as a widget view alone).
    Nothing,
}

/// How to show a saved output.
#[must_use]
pub fn shown(value: &Value) -> Shown {
    let Some(output) = output_of(value) else {
        return Shown::Nothing;
    };
    let (text, richer, error) = match &output {
        Output::Result { data, .. } | Output::Display { data, .. } => {
            let Some(choice) = data.choose() else {
                return Shown::Nothing;
            };
            match choice.payload {
                Payload::Base64(base64) => {
                    return Shown::Image {
                        mime: choice.mime,
                        base64,
                        plain: data.text("text/plain"),
                    };
                }
                Payload::Text(text) => (text, choice.dropped_richer, false),
            }
        }
        Output::Error { .. } => (output.plain_text(), false, true),
        other => (other.plain_text(), false, false),
    };
    let cut = text.len() > MAX_OUTPUT_TEXT_BYTES;
    let mut end = text.len().min(MAX_OUTPUT_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end = sub_or(end, 1, 0);
    }
    let text = strip_ansi(text.get(..end).unwrap_or(""));
    let lines = text
        .trim_end_matches('\n')
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_owned())
        .collect();
    Shown::Text {
        lines,
        cut,
        richer,
        error,
    }
}

/// The notebook as plain text, for reading and for `git diff` (a
/// `textconv` driver): each cell starts with a `# %%` line naming its type,
/// execution count and id (the jupytext "percent" style), then its source,
/// then each output's lines after `# > ` (an image as `<image/png, ~N bytes>`).
/// Metadata is not shown.
#[must_use]
pub fn plain_text(nb: &Notebook) -> String {
    let mut out = String::new();
    for (n, cell) in nb.cells().iter().enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let _ = write!(out, "# %% [{}]", cell.kind().as_str());
        if let Some(count) = cell.execution_count() {
            let _ = write!(out, " In[{count}]");
        }
        if let Some(id) = cell.id() {
            let _ = write!(out, " id={id}");
        }
        out.push('\n');
        let source = cell.source();
        if !source.is_empty() {
            out.push_str(&source);
            if !source.ends_with('\n') {
                out.push('\n');
            }
        }
        for output in cell.outputs() {
            match shown(output) {
                Shown::Text { lines, cut, .. } => {
                    for line in lines {
                        let _ = writeln!(out, "# > {line}");
                    }
                    if cut {
                        out.push_str("# > …\n");
                    }
                }
                Shown::Image { mime, base64, .. } => {
                    let bytes = base64
                        .len()
                        .checked_div(4)
                        .unwrap_or(0)
                        .checked_mul(3)
                        .unwrap_or(0);
                    let _ = writeln!(out, "# > <{mime}, ~{bytes} bytes>");
                }
                Shown::Nothing => {
                    let kind = output
                        .get("output_type")
                        .and_then(Value::as_str)
                        .unwrap_or("?");
                    let _ = writeln!(out, "# > <{kind}>");
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MINIMAL: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": null,\n   \"id\": \"a1\",\n   \"metadata\": {},\n   \"outputs\": [],\n   \"source\": [\n    \"print(1)\\n\",\n    \"x\"\n   ]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";

    fn nb(text: &str) -> Notebook {
        Notebook::parse(text).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn unchanged_gives_back_the_original() {
        let n = nb(MINIMAL);
        assert!(n.is_unchanged());
        assert_eq!(n.to_text(), MINIMAL);
        assert_eq!(n.cell(0).map(Cell::source).as_deref(), Some("print(1)\nx"));
    }

    #[test]
    fn rewriting_an_untouched_cell_is_byte_identical() {
        let mut n = nb(MINIMAL);
        // Changing a cell and back still rewrites it: Jupyter's layout.
        assert!(n.set_source(0, "y"));
        assert!(n.set_source(0, "print(1)\nx"));
        assert!(!n.is_unchanged());
        assert_eq!(n.to_text(), MINIMAL);
    }

    #[test]
    fn versions() {
        let v3 = "{\"cells\": [], \"metadata\": {}, \"nbformat\": 3, \"nbformat_minor\": 0}";
        assert_eq!(
            Notebook::parse(v3).err(),
            Some(NotebookError::Unsupported { major: 3, minor: 0 })
        );
        let v5 = "{\"cells\": [], \"metadata\": {}, \"nbformat\": 5, \"nbformat_minor\": 0}";
        assert!(matches!(
            Notebook::parse(v5),
            Err(NotebookError::Unsupported { major: 5, .. })
        ));
        assert_eq!(
            Notebook::parse("{\"cells\": []}").err(),
            Some(NotebookError::NoVersion)
        );
        assert!(matches!(
            Notebook::parse("[1]"),
            Err(NotebookError::Invalid(_))
        ));
        assert!(matches!(
            Notebook::parse("{\"nbformat\": 4, \"nbformat_minor\": 2}"),
            Err(NotebookError::Invalid(_))
        ));
        let new_minor = "{\"cells\": [], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 9}";
        assert_eq!(nb(new_minor).version(), (4, 9));
    }

    #[test]
    fn cell_ids_only_from_4_5() {
        let mut n = nb(
            "{\n \"cells\": [],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 4\n}\n",
        );
        let i = n.insert(0, &CellKind::Markdown);
        assert!(n.cell(i).and_then(Cell::id).is_none());
        let mut n = nb(MINIMAL);
        let i = n.insert(5, &CellKind::Code);
        assert_eq!(i, 1);
        let id = n.cell(1).and_then(Cell::id).map(str::to_owned);
        assert!(
            id.as_ref().is_some_and(|id| id.len() == 8 && id != "a1"),
            "{id:?}"
        );
        let j = n.insert(0, &CellKind::Raw);
        assert_ne!(n.cell(j).and_then(Cell::id).map(str::to_owned), id);
    }

    #[test]
    fn kinds_change_their_fields() {
        let mut n = nb(MINIMAL);
        assert!(n.push_output(
            0,
            &Output::Stream {
                name: StreamName::Stdout,
                text: "1\n".into()
            }
        ));
        assert!(n.set_kind(0, &CellKind::Markdown));
        let v = n.cell(0).map(Cell::value).cloned().unwrap_or_default();
        assert!(v.get("outputs").is_none() && v.get("execution_count").is_none());
        assert!(!n.set_kind(0, &CellKind::Markdown));
        assert!(n.set_kind(0, &CellKind::Code));
        let v = n.cell(0).map(Cell::value).cloned().unwrap_or_default();
        assert_eq!(v.get("outputs"), Some(&json!([])));
        assert_eq!(v.get("execution_count"), Some(&Value::Null));
    }

    #[test]
    fn split_and_merge() {
        let mut n = nb(MINIMAL);
        assert!(!n.split(0, 0));
        assert!(!n.split(0, 7));
        assert!(n.split(0, 1));
        assert_eq!(n.len(), 2);
        assert_eq!(n.cell(0).map(Cell::source).as_deref(), Some("print(1)"));
        assert_eq!(n.cell(1).map(Cell::source).as_deref(), Some("x"));
        assert_eq!(n.cell(0).and_then(Cell::id), Some("a1"));
        assert!(n.merge_next(0));
        assert_eq!(n.len(), 1);
        assert_eq!(
            n.cell(0).map(Cell::source).as_deref(),
            Some("print(1)\n\nx")
        );
        assert!(!n.merge_next(0));
    }

    #[test]
    fn move_and_remove() {
        let mut n = nb(MINIMAL);
        n.insert(1, &CellKind::Markdown);
        assert_eq!(n.move_cell(0, true), None);
        assert_eq!(n.move_cell(1, false), None);
        assert_eq!(n.move_cell(0, false), Some(1));
        assert_eq!(n.cell(1).and_then(Cell::id), Some("a1"));
        assert!(n.remove(0).is_some());
        assert!(n.remove(3).is_none());
        // Back to the one original cell in its place: unchanged again.
        assert!(n.is_unchanged());
        assert_eq!(n.to_text(), MINIMAL);
    }

    #[test]
    fn streams_merge_and_results_keep_their_count() {
        let mut n = nb(MINIMAL);
        let out = |t: &str| Output::Stream {
            name: StreamName::Stdout,
            text: t.into(),
        };
        n.push_output(0, &out("a\nb"));
        n.push_output(0, &out("c\n"));
        n.push_output(
            0,
            &Output::Stream {
                name: StreamName::Stderr,
                text: "e\n".into(),
            },
        );
        let result = Output::Result {
            execution_count: Some(3),
            data: MimeBundle(
                [("text/plain".to_owned(), json!("1\n2"))]
                    .into_iter()
                    .collect(),
            ),
        };
        n.push_output(0, &result);
        n.set_execution_count(0, Some(3));
        let outputs = n.cell(0).map_or_default(|c| c.outputs().to_vec());
        assert_eq!(outputs.len(), 3);
        assert_eq!(outputs[0]["text"], json!(["a\n", "bc\n"]));
        assert_eq!(outputs[2]["data"]["text/plain"], json!(["1\n", "2"]));
        assert_eq!(outputs[2]["execution_count"], json!(3));
        assert_eq!(n.cell(0).and_then(Cell::execution_count), Some(3));
        assert!(n.clear_all_outputs());
        assert!(!n.clear_all_outputs());
        let update = Output::Display {
            data: MimeBundle::default(),
            display_id: None,
            update: true,
        };
        assert!(!n.push_output(0, &update));
    }

    #[test]
    fn python_splitlines() {
        assert_eq!(split_lines("a\nb\r\nc\rd"), ["a\n", "b\r\n", "c\r", "d"]);
        assert_eq!(split_lines(""), Vec::<String>::new());
        assert_eq!(split_lines("x\u{2028}y\n"), ["x\u{2028}", "y\n"]);
    }

    #[test]
    fn strings_escape_like_python() {
        let mut s = String::new();
        write_string(&mut s, "q\"\\\n\t\u{1}é\u{7f}");
        let bs = '\\';
        assert_eq!(s, format!("\"q{bs}\"{bs}{bs}{bs}n{bs}t{bs}u0001é\u{7f}\""));
    }

    #[test]
    fn a_string_source_stays_a_string() {
        let text = "{\"cells\": [{\"cell_type\": \"markdown\", \"metadata\": {}, \"source\": \"a\\nb\"}], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 2}";
        let mut n = nb(text);
        assert!(n.set_source(0, "c"));
        assert_eq!(
            n.cell(0).map(|c| c.value()["source"].clone()),
            Some(json!("c"))
        );
    }

    #[test]
    fn plain_text_lists_cells_and_outputs() {
        let mut n = nb(MINIMAL);
        n.push_output(
            0,
            &Output::Stream {
                name: StreamName::Stdout,
                text: "1\n".into(),
            },
        );
        n.set_execution_count(0, Some(1));
        let i = n.insert(1, &CellKind::Markdown);
        n.set_id(i, "m");
        n.set_source(i, "# Title");
        assert_eq!(
            plain_text(&n),
            "# %% [code] In[1] id=a1\nprint(1)\nx\n# > 1\n\n# %% [markdown] id=m\n# Title\n"
        );
    }

    #[test]
    fn shown_outputs() {
        let err = json!({"output_type": "error", "ename": "E", "evalue": "v", "traceback": ["\u{1b}[31mt\u{1b}[0m"]});
        assert_eq!(
            shown(&err),
            Shown::Text {
                lines: vec!["E: v".into(), "t".into()],
                cut: false,
                richer: false,
                error: true
            }
        );
        let img = json!({"output_type": "display_data", "data": {"image/png": "iVBO\n", "text/plain": "<img>"}, "metadata": {}});
        assert!(matches!(
            shown(&img),
            Shown::Image {
                mime: "image/png",
                ..
            }
        ));
        let widget = json!({"output_type": "display_data", "data": {"application/vnd.jupyter.widget-view+json": {}}, "metadata": {}});
        assert_eq!(shown(&widget), Shown::Nothing);
        let big = "x".repeat(MAX_OUTPUT_TEXT_BYTES + 10);
        let s = json!({"output_type": "stream", "name": "stdout", "text": big});
        assert!(matches!(shown(&s), Shown::Text { cut: true, .. }));
    }
}

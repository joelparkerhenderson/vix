//! What one [`FileOp::Edit`](crate::FileOp::Edit) does to a file's text.

/// What a range's `character` column counts, as a language server
/// negotiates it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Encoding {
    /// UTF-8 code units (bytes).
    Utf8,
    /// UTF-16 code units, the Language Server Protocol default.
    #[default]
    Utf16,
    /// UTF-32 code units (one per character).
    Utf32,
}

impl Encoding {
    /// How many code units `ch` takes.
    #[must_use]
    pub fn units(self, ch: char) -> u32 {
        let n = match self {
            Self::Utf8 => ch.len_utf8(),
            Self::Utf16 => ch.len_utf16(),
            Self::Utf32 => 1,
        };
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// A zero-based line and column, the column counted in an [`Encoding`]'s
/// units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Position {
    /// Zero-based line.
    pub line: u32,
    /// Zero-based column, in code units.
    pub character: u32,
}

impl Position {
    /// The position `character` units into line `line`.
    #[must_use]
    pub fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// One range of a file and the text that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RangeEdit {
    /// Where the range starts.
    pub start: Position,
    /// Where it ends (exclusive).
    pub end: Position,
    /// The replacement.
    pub text: String,
}

impl RangeEdit {
    /// Replace `start..end` with `text`.
    #[must_use]
    pub fn new(start: Position, end: Position, text: impl Into<String>) -> Self {
        Self {
            start,
            end,
            text: text.into(),
        }
    }
}

/// How an edit changes a file's text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change {
    /// The whole new text (Replace in Files, Structural Replace, the
    /// editable results, a coding agent's write).
    Whole(String),
    /// Ranges with their new text (a language server's workspace edit).
    Ranges {
        /// What the ranges' columns count.
        encoding: Encoding,
        /// The ranges, in any order; none may overlap.
        edits: Vec<RangeEdit>,
    },
}

impl Change {
    /// The text `text` becomes. Ranges resolve against `text`: a line past
    /// the end means the end, a column past a line's end means that line's
    /// end (before its `\n` or `\r\n`), and the edits apply from the last to
    /// the first so earlier positions stay valid. Edits that start at the
    /// same position read in their order in the array.
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        match self {
            Self::Whole(new) => new.clone(),
            Self::Ranges { encoding, edits } => apply_ranges(text, *encoding, edits),
        }
    }
}

/// The character index of column `col` (in `enc` units) within `line`;
/// a column inside a character resolves to the character after it, and one
/// past the end to the line's length.
#[must_use]
fn col_to_char(line: &str, col: u32, enc: Encoding) -> usize {
    let mut units = 0u32;
    for (char_idx, ch) in line.chars().enumerate() {
        if units >= col {
            return char_idx;
        }
        units = units.saturating_add(enc.units(ch));
    }
    line.chars().count()
}

/// `text` with `edits` applied (see [`Change::apply`]).
fn apply_ranges(text: &str, enc: Encoding, edits: &[RangeEdit]) -> String {
    // The character offset where each line starts, plus the line texts, so a
    // position resolves to `line_start[line] + col_to_char(..)`.
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut line_start = Vec::with_capacity(lines.len().saturating_add(1));
    let mut acc = 0usize;
    for l in &lines {
        line_start.push(acc);
        acc = acc.saturating_add(l.chars().count());
    }
    let resolve = |p: Position| -> usize {
        let li = usize::try_from(p.line).unwrap_or(usize::MAX);
        let (Some(start), Some(text)) = (line_start.get(li), lines.get(li)) else {
            return acc;
        };
        // The line break is not part of the line's columns (T960).
        let line = text.strip_suffix('\n').unwrap_or(text);
        let line = line.strip_suffix('\r').unwrap_or(line);
        start.saturating_add(col_to_char(line, p.character, enc))
    };
    let mut resolved: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            let s = resolve(e.start);
            let t = resolve(e.end);
            (s.min(t), s.max(t), e.text.as_str())
        })
        .collect();
    // Last first. At one start a replacement goes before an insertion (so it
    // cannot consume the inserted text), and equal ranges go in reverse array
    // order, which leaves them in array order in the result.
    resolved.reverse();
    resolved.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    let mut chars: Vec<char> = text.chars().collect();
    for (start, end, new_text) in resolved {
        let (a, b) = (start.min(chars.len()), end.min(chars.len()));
        chars.splice(a..b, new_text.chars());
    }
    chars.into_iter().collect()
}

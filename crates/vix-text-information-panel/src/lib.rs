//! Statistics about a span of text, plus the panel's row-selection state.
//!
//! Vix's Tools → About → Text… panel reports counts for the selection (or the
//! whole buffer when nothing is selected): characters, words, lines, sentences,
//! and paragraphs. The host gathers the text and opens a [`Panel`]; this crate
//! computes the [`Stats`], formats them into [`Row`]s, and tracks the selection
//! so a value can be inserted into the editor.
//!
//! The heuristics are deliberately simple and language-agnostic:
//! - **characters**: Unicode scalar values.
//! - **words**: whitespace-separated runs.
//! - **lines**: newline-separated lines ([`str::lines`] semantics).
//! - **sentences**: runs of sentence-ending punctuation (`.`, `!`, `?`); text
//!   with content but no terminator counts as one sentence.
//! - **paragraphs**: maximal runs of non-blank lines.
//!
//! Spec: `crates/vix-text-information-panel/spec/index.md`.
//!
//! # Examples
//! ```
//! let s = vix_text_information_panel::analyze("Hi there. Bye!\n\nNext.");
//! assert_eq!((s.words, s.sentences, s.paragraphs), (4, 3, 2));
//! ```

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
// translation lookup fns at this crate root (see the vix_i18n crate). T563:
// this crate originally called `t!` zero times -- every row label was
// hardcoded English, shown in the real Tools -> About -> Text... panel.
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

/// Computed statistics for a span of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Number of Unicode characters.
    pub characters: usize,
    /// Number of whitespace-separated words.
    pub words: usize,
    /// Number of lines.
    pub lines: usize,
    /// Number of sentences.
    pub sentences: usize,
    /// Number of paragraphs.
    pub paragraphs: usize,
}

/// Compute [`Stats`] for `text`.
#[must_use]
pub fn analyze(text: &str) -> Stats {
    Stats {
        characters: text.chars().count(),
        words: text.split_whitespace().count(),
        lines: text.lines().count(),
        sentences: count_sentences(text),
        paragraphs: count_paragraphs(text),
    }
}

/// Count sentences as runs of `.`/`!`/`?`. Text that has content but no
/// terminator counts as a single sentence.
fn count_sentences(text: &str) -> usize {
    let is_term = |c: char| matches!(c, '.' | '!' | '?');
    let mut runs = 0usize;
    let mut prev_term = false;
    for c in text.chars() {
        let term = is_term(c);
        if term && !prev_term {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "RCA-EXC-2: runs counts characters of an in-memory string, so it is far below usize::MAX"
            )]
            {
                runs += 1;
            }
        }
        prev_term = term;
    }
    // Consecutive terminators ("?!", "...") are one run, so ellipses count once.
    // Unterminated non-blank text is still one sentence.
    if runs == 0 && text.chars().any(|c| !c.is_whitespace()) {
        1
    } else {
        runs
    }
}

/// Count paragraphs as maximal runs of non-blank lines (blank = empty or only
/// whitespace).
fn count_paragraphs(text: &str) -> usize {
    let mut paragraphs = 0usize;
    let mut in_paragraph = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            in_paragraph = false;
        } else if !in_paragraph {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "RCA-EXC-2: paragraphs counts lines of an in-memory string, so it is far below usize::MAX"
            )]
            {
                paragraphs += 1;
            }
            in_paragraph = true;
        }
    }
    paragraphs
}

/// One row of the table: a `label` and its `value`.
#[derive(Clone, Debug)]
pub struct Row {
    /// Left-hand label.
    pub label: String,
    /// Right-hand value.
    pub value: String,
}

/// Build the display rows for `stats`.
#[must_use]
pub fn rows(stats: &Stats) -> Vec<Row> {
    let row = |label: &str, n: usize| Row {
        label: label.to_string(),
        value: n.to_string(),
    };
    vec![
        row(&t!("info.characters"), stats.characters),
        row(&t!("info.words"), stats.words),
        row(&t!("info.lines"), stats.lines),
        row(&t!("info.sentences"), stats.sentences),
        row(&t!("info.paragraphs"), stats.paragraphs),
    ]
}

/// Row-selection state for the Text Information overlay.
pub struct Panel {
    /// The rows, in display order.
    pub rows: Vec<Row>,
    /// Index of the highlighted row.
    pub selected: usize,
}

impl Panel {
    /// Open the panel over the rows built from `stats`.
    #[must_use]
    pub fn open(stats: &Stats) -> Self {
        Panel {
            rows: rows(stats),
            selected: 0,
        }
    }

    /// Number of rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the table has no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Move the highlight up one row.
    pub fn up(&mut self) {
        self.selected = sub_or(self.selected, 1, 0); // TEXT-F2: stop at the first row
    }

    /// Move the highlight down one row.
    pub fn down(&mut self) {
        if let Some(next) = self.selected.checked_add(1)
            && next < self.rows.len()
        {
            self.selected = next;
        }
    }

    /// Select a row directly (e.g. from a click); returns whether `idx` was real.
    pub fn select_index(&mut self, idx: usize) -> bool {
        if idx < self.rows.len() {
            self.selected = idx;
            true
        } else {
            false
        }
    }

    /// The highlighted row's value (what insertion uses).
    #[must_use]
    pub fn selected_value(&self) -> String {
        self.rows
            .get(self.selected)
            .map_or_default(|r| r.value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_basic_text() {
        let s = analyze("Hello world.\nHow are you?");
        assert_eq!(s.characters, 25);
        assert_eq!(s.words, 5);
        assert_eq!(s.lines, 2);
        assert_eq!(s.sentences, 2);
        assert_eq!(s.paragraphs, 1);
    }

    #[test]
    fn empty_text_is_all_zero() {
        assert_eq!(analyze(""), Stats::default());
    }

    #[test]
    fn content_without_terminator_is_one_sentence() {
        assert_eq!(analyze("just some words").sentences, 1);
    }

    #[test]
    fn consecutive_terminators_count_once() {
        assert_eq!(count_sentences("Wait... really?!"), 2);
    }

    #[test]
    fn paragraphs_split_on_blank_lines() {
        let text = "Para one\nstill one\n\nPara two\n\n\nPara three";
        assert_eq!(count_paragraphs(text), 3);
    }

    #[test]
    fn rows_and_panel_selection() {
        let s = analyze("a b c");
        let mut p = Panel::open(&s);
        assert_eq!(p.len(), 5);
        // Never assert on translated text directly (the active locale is
        // process-global and races other tests) -- compare against the same
        // t! call the code under test made.
        assert_eq!(p.rows[1].label, t!("info.words").to_string());
        assert_eq!(p.selected_value(), "5"); // Characters row: "a b c" = 5 chars
        p.down();
        assert_eq!(p.selected_value(), "3"); // Words = 3
        assert!(!p.is_empty());
        assert!(!p.select_index(999));
    }
}

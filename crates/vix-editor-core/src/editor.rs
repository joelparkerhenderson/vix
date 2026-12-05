//! The editor widget's state: [`Editor`] owns the [`Code`] buffer, the cursor
//! and selection, scroll offsets, the syntax theme, and every decoration
//! channel the host can feed it (search marks, spell/diagnostic underlines,
//! gutter signs, folds, inlay hints, semantic tokens, filler rows, ...).
//!
//! This file is the state and the plain accessors/setters. Behaviour lives in
//! sibling modules that add `impl Editor` blocks: [`crate::editor_input`] (keys
//! and mouse), [`crate::named`] (named actions), [`crate::render`] and the
//! private `wrap` module (drawing), the private `brackets` and `lines`
//! modules, and [`crate::multicursor`]/[`crate::remote`]. Cursor, selection and
//! all range arguments are *character* offsets into the rope. Rendering is
//! `&self` only, so caches the renderer fills sit behind `Cell`/`RefCell`. See
//! `crates/vix-editor-core/spec/index.md`.

use crate::actions::Action;
use crate::click::{ClickKind, ClickTracker};
use crate::code::Code;
use crate::code::{EditBatch, EditKind};
use crate::code::{RopeGraphemes, grapheme_width, grapheme_width_and_chars_len};
use crate::selection::{Selection, SelectionSnap};
use crate::utils;
use anyhow::{Result, anyhow};
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Modifier, Style};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Syntax theme: tree-sitter capture name (keyword) to ratatui style.
type Theme = HashMap<String, Style>;

/// Buffers at least this large (in bytes) let [`Editor::max_line_width`]
/// reuse a slightly stale width while typing.
pub const MAX_WIDTH_LAZY_BYTES: usize = 4 * 1024 * 1024;

/// How long [`Editor::max_line_width`] may reuse a width after an edit in a
/// large buffer before it rescans.
pub const MAX_WIDTH_STALE: Duration = Duration::from_millis(250);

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

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_u64_or(a: u64, b: u64, fallback: u64) -> u64 {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a + b` for screen columns; a column past the top of `u16` is past the right edge.
fn add_u16(a: u16, b: u16) -> u16 {
    add_u16_or(a, b, u16::MAX)
}

/// `a + b`, or the declared `fallback` when the sum does not fit.
fn add_u16_or(a: u16, b: u16, fallback: u16) -> u16 {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a - b` for screen columns; below zero is zero columns.
fn sub_u16(a: u16, b: u16) -> u16 {
    sub_u16_or(a, b, 0)
}

/// `a - b`, or the declared `fallback` when it would go below zero.
fn sub_u16_or(a: u16, b: u16, fallback: u16) -> u16 {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `theme` with the Org entries [`crate::org_highlight`] names, derived from
/// the four syntax colors a theme has (each kept if the theme sets it
/// already): a bold `keyword` headline, a bold `number` TODO keyword, a
/// `comment` DONE keyword, an underlined `string` link and dim `comment`
/// markup. With no colors (the monochrome default) the bold, underline and
/// dim still apply. A host that passes its own `org.markup` (Vix passes a
/// theme's semantic dim color) keeps it, with no dim attribute.
fn with_org_styles(mut theme: Theme) -> Theme {
    let base = |theme: &Theme, key: &str| {
        // A theme with no entry for the key has no style for it.
        let Some(&style) = theme.get(key) else {
            return Style::default();
        };
        style
    };
    let derived = [
        (
            "org.heading",
            base(&theme, "keyword").add_modifier(Modifier::BOLD),
        ),
        (
            "org.todo",
            base(&theme, "number").add_modifier(Modifier::BOLD),
        ),
        ("org.done", base(&theme, "comment")),
        (
            "org.link",
            base(&theme, "string").add_modifier(Modifier::UNDERLINED),
        ),
        (
            "org.markup",
            base(&theme, "comment").add_modifier(Modifier::DIM),
        ),
    ];
    for (name, style) in derived {
        theme.entry(name.to_string()).or_insert(style);
    }
    theme
}
/// One highlighted span: start byte, end byte, style. (The identifier's
/// spelling is historical.)
type Hightlight = (usize, usize, Style);
/// Most highlight results [`Editor::highlight_interval`] keeps (T830). One
/// entry is a whole viewport (one per visual row with soft wrap on), so this
/// covers every row of any real screen while scrolling through a long file
/// no longer keeps one entry per scroll position until the next edit.
pub const HIGHLIGHT_CACHE_ENTRIES: usize = 256;

/// Memo of highlight results keyed by the `(start, end)` range queried, so a
/// frame that re-asks for the same viewport does not re-run Tree-sitter.
/// Bounded at [`HIGHLIGHT_CACHE_ENTRIES`]: inserting past it evicts the entry
/// used least recently (T830).
#[derive(Default)]
pub(crate) struct HightlightCache {
    /// Each range's highlights and the use stamp it was last read or stored at.
    entries: HashMap<(usize, usize), (Vec<Hightlight>, u64)>,
    /// The use stamp of the latest read or store.
    clock: u64,
}

impl HightlightCache {
    /// The next use stamp. At `u64::MAX` (never, in practice) stamps stop
    /// increasing, which only makes the eviction order arbitrary.
    fn stamp(&mut self) -> u64 {
        self.clock = add_u64_or(self.clock, 1, u64::MAX);
        self.clock
    }

    /// The cached highlights for `key`, marking them used.
    fn get(&mut self, key: (usize, usize)) -> Option<Vec<Hightlight>> {
        let now = self.stamp();
        let (spans, used) = self.entries.get_mut(&key)?;
        *used = now;
        Some(spans.clone())
    }

    /// Store `spans` for `key`, first evicting the least recently used
    /// entry when the cache is full.
    fn insert(&mut self, key: (usize, usize), spans: Vec<Hightlight>) {
        if self.entries.len() >= HIGHLIGHT_CACHE_ENTRIES
            && !self.entries.contains_key(&key)
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(k, _)| *k)
        {
            self.entries.remove(&oldest);
        }
        let now = self.stamp();
        self.entries.insert(key, (spans, now));
    }

    /// Drop every entry (an edit or a theme change invalidates them all).
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// How many ranges are cached.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is cached.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

bitflags::bitflags! {
    /// [`Editor`]'s independent display/editing toggles (T149): each bit is
    /// a distinct, freely-combinable preference, not one of several
    /// mutually-exclusive modes — a bitset with named accessors is what
    /// actually satisfies `clippy::struct_excessive_bools` here (grouping
    /// the same bools into a sub-struct would not: the lint counts `bool`
    /// fields anywhere, not just on `Editor` itself).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Flags: u8 {
        /// Show the line-number gutter.
        const SHOW_LINE_NUMBERS = 1 << 0;
        /// When line numbers are shown, non-current lines display their
        /// distance from the cursor line; the cursor line shows its
        /// absolute number.
        const RELATIVE_LINE_NUMBERS = 1 << 1;
        /// Render visible glyphs for whitespace (space, tab, line ending).
        const SHOW_WHITESPACE = 1 << 2;
        /// Wrap long logical lines across several screen rows instead of
        /// scrolling horizontally.
        const SOFT_WRAP = 1 << 3;
        /// Auto-insert the matching closer when an opening bracket/quote is
        /// typed (and delete both with Backspace inside an empty pair).
        const AUTO_PAIR = 1 << 4;
        /// Color matching brackets by nesting depth (rainbow brackets).
        const RAINBOW_BRACKETS = 1 << 5;
    }
}

/// A comment-thread marker in the gutter-sign column (T753's anchored IM
/// threads; usable by any host feature that attaches a discussion to a
/// line). Drawn without color, so it reads in a monochrome theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommentMark {
    /// An open thread: `◆` at full intensity.
    Open,
    /// A resolved thread: `◇` in the line-number style.
    Resolved,
}

/// Represents the text editor, which holds the code buffer, cursor, selection,
/// theme, scroll offsets, highlight cache, clipboard, and user mark intervals.
pub struct Editor {
    /// Code buffer and editing/highlighting logic for the current language
    pub(crate) code: Code,
    /// Current cursor position as a character index in the document
    pub(crate) cursor: usize,

    /// Vertical scroll offset: index of the first visible line
    pub(crate) offset_y: usize,

    /// Horizontal scroll offset in characters (visual columns)
    pub(crate) offset_x: usize,

    /// Syntax theme: mapping of token name to ratatui Style
    pub(crate) theme: Theme,

    /// Current text selection, if any
    pub(crate) selection: Option<Selection>,

    /// Click tracker to detect single/double/triple clicks
    pub(crate) clicks: ClickTracker,

    /// Selection snapping mode (to word, to line, or none)
    pub(crate) selection_snap: SelectionSnap,

    /// Last pointer position `(column, row)` of an in-progress left-drag, for
    /// [`Editor::autoscroll_tick`] (T581): a terminal only reports drag on
    /// motion, so a held, still pointer outside the view needs a timer.
    pub(crate) drag_pointer: Option<(u16, u16)>,

    /// Fallback clipboard storage when the system clipboard is unavailable
    pub(crate) clipboard: Option<String>,

    /// User marks for intervals: (start, end, color)
    pub(crate) marks: Option<Vec<(usize, usize, Color)>>,

    /// Spell-check marks: char ranges of misspelled words, drawn as a red
    /// underline on a separate channel from `marks` (which the host uses for
    /// search hits).
    pub(crate) spell_marks: Option<Vec<(usize, usize)>>,

    /// LSP diagnostic marks: `(start char, end char, color)`, drawn as a colored
    /// underline. A separate channel from `spell_marks` so the two coexist.
    pub(crate) diagnostic_marks: Option<Vec<(usize, usize, Color)>>,

    /// Passive "word under cursor" occurrence marks: char ranges highlighted with
    /// a subtle background. A separate channel from search `marks` so it never
    /// clobbers (sticky) search highlights.
    pub(crate) word_marks: Option<Vec<(usize, usize)>>,

    /// Git diff gutter marks: `(line index, color)`, drawn as a colored bar in
    /// the line-number gutter.
    pub(crate) gutter_marks: Option<Vec<(usize, Color)>>,
    /// The glyph per gutter-marked line when it is not the plain `▎` bar
    /// (`(line index, glyph)`), so a change kind is told by shape, not only
    /// by color. Set with [`Editor::set_gutter_signs`].
    pub(crate) gutter_glyphs: Vec<(usize, &'static str)>,

    /// Comment-thread marks: `(line index, mark)`. They share the
    /// gutter-sign column with the diff/coverage bar and the debugger
    /// markers; see [`Editor::set_comment_marks`] for the priority.
    pub(crate) comment_marks: Vec<(usize, CommentMark)>,

    /// Virtual blank rows (T671): `(line, count)` draws `count` filler rows
    /// just before real line `line`. Sorted by line, one entry per line, no
    /// zero counts. Drawn by the unwrapped renderer only.
    pub(crate) fillers: Vec<(usize, usize)>,

    /// Foldable line ranges (from the language server): `(start_line, end_line)`,
    /// both 0-based. A range can be folded by its start line.
    pub(crate) fold_ranges: Vec<(usize, usize)>,

    /// Currently-folded ranges: `(start_line, end_line)`. The start line stays
    /// visible (with a marker); lines `start+1..=end` are hidden.
    pub(crate) folds: Vec<(usize, usize)>,

    /// LSP inlay hints: `(line, char column within line, label)`, 0-based. Drawn
    /// inline (dimmed), shifting the real glyphs at/after the column to the right.
    pub(crate) inlay_hints: Vec<(usize, usize, String)>,

    /// LSP semantic tokens (T123a): `(start char, end char, theme capture
    /// name)`, a second highlight layer over Tree-sitter's purely syntactic
    /// one. Like `inlay_hints`, computed once against the buffer state at
    /// the moment the response arrived — an edit before a token can leave
    /// it stale until the next request/response round trip replaces the
    /// whole list, the same accepted risk `inlay_hints`/`fold_ranges`
    /// already carry.
    pub(crate) semantic_tokens: Vec<(usize, usize, String)>,

    /// Code lenses (T726): `(line, label)`, sorted by line, one entry per
    /// line (same-line labels already joined). Each is drawn as a virtual,
    /// dimmed row above its line -- never buffer text. Like `inlay_hints`, a
    /// lens can go stale after an edit until the host refreshes it; one past
    /// the buffer's end is skipped. See `lens.rs`.
    pub(crate) code_lenses: Vec<(usize, String)>,

    /// Syntax highlight cache by intervals to speed up rendering
    pub(crate) highlights_cache: RefCell<HightlightCache>,

    /// [`Editor::max_line_width`]'s last answer (the widest line, at the
    /// buffer revision it was measured for), and when it was last measured
    /// by a whole-buffer pass.
    pub(crate) max_width_cache: Cell<Option<(crate::code::WidestLineAt, Instant)>>,
    /// The screen cell the primary caret was drawn at by the last render, or
    /// `None` when it was scrolled out of view (or no cursor is drawn). The
    /// host puts the terminal's own cursor there, so a screen reader follows
    /// the caret (`spec/accessibility`).
    pub(crate) drawn_caret: Cell<Option<(u16, u16)>>,

    /// Independent display/editing toggles (line numbers, whitespace, soft
    /// wrap, auto-pair, rainbow brackets) — see [`Flags`] for what each bit
    /// means.
    pub(crate) flags: Flags,

    /// Optional end-of-line virtual note `(line, text)` drawn dimmed after that
    /// line's content (e.g. inline git blame for the cursor line). Non-wrapped
    /// view only.
    pub(crate) eol_note: Option<(usize, String)>,

    /// End-of-line virtual text per producer, sorted by layer (T614) — see
    /// [`crate::virtual_text`].
    pub(crate) eol_texts: Vec<(
        crate::virtual_text::VirtualTextLayer,
        Vec<crate::virtual_text::EolText>,
    )>,

    /// Debugger breakpoint lines (0-based), drawn as a marker in the gutter.
    pub(crate) breakpoints: Vec<usize>,

    /// The debugger's currently-stopped line (0-based), drawn as a gutter arrow.
    pub(crate) debug_line: Option<usize>,

    /// Style for the visible-whitespace glyphs (typically dimmed).
    pub(crate) whitespace_style: Style,

    /// Style for the bracket matching the one at the cursor.
    pub(crate) bracket_style: Style,

    /// Controls the left padding before writing the code
    pub(crate) left_code_padding: usize,

    /// Style for ordinary (untokenized) text. Configurable so the host can
    /// match its own theme (e.g. white-on-dark vs. black-on-light).
    pub(crate) text_style: Style,

    /// Style for the line-number gutter.
    pub(crate) line_number_style: Style,

    /// Style applied to the active selection. Defaults to reversed video, which
    /// reads correctly on any background.
    pub(crate) selection_style: Style,

    /// Style for the one-cell block cursor at the caret. `None` draws no cursor
    /// (the original behavior); `Some` draws a visible block cursor so the host
    /// can theme it (e.g. a custom cursor color).
    pub(crate) cursor_style: Option<Style>,

    /// Extra cursors beyond the primary one (multiple-cursor editing). Empty for
    /// the normal single-cursor case. See `multicursor.rs`.
    pub(crate) carets: Vec<crate::multicursor::Caret>,

    /// "Goal column" for vertical movement: the char column the caret tries to
    /// keep as it moves up/down across lines of differing length. `None` until a
    /// vertical move establishes it; cleared by any other cursor move (every
    /// non-vertical motion routes through [`Editor::set_cursor`]). This stops the
    /// classic drift where moving through a short line snaps the column inward.
    pub(crate) goal_col: Option<usize>,
    /// Other participants' carets and selections (Cowork, T693), drawn under
    /// the local cursor.
    pub(crate) remote_carets: Vec<crate::remote::RemoteCaret>,
}

impl Editor {
    /// Create an editor for the given language, text, and syntax theme.
    ///
    /// # Errors
    /// Returns an error when neither the requested language grammar nor the
    /// `text` fallback grammar can be loaded.
    pub fn new(lang: &str, text: &str, theme: Vec<(&str, &str)>) -> Result<Self> {
        Self::new_with_highlights(lang, text, theme, None)
    }

    /// Create an editor with optional custom highlight overrides.
    ///
    /// # Errors
    /// Returns an error when neither the requested language grammar nor the
    /// `text` fallback grammar can be loaded.
    pub fn new_with_highlights(
        lang: &str,
        text: &str,
        theme: Vec<(&str, &str)>,
        custom_highlights: Option<HashMap<String, String>>,
    ) -> Result<Self> {
        let code = Code::new(text, lang, custom_highlights.clone())
            .or_else(|_| Code::new(text, "text", custom_highlights))?;
        Ok(Self::with_code(code, theme))
    }

    /// [`Editor::new`] over text already in a rope (built while reading a
    /// file), so opening it needs no `String` copy of the text (T749).
    ///
    /// # Errors
    /// As [`Editor::new`].
    pub fn from_rope(lang: &str, text: ropey::Rope, theme: Vec<(&str, &str)>) -> Result<Self> {
        // A rope clone shares its chunks: the fallback costs no copy.
        let code = Code::from_rope(text.clone(), lang, None)
            .or_else(|_| Code::from_rope(text, "text", None))?;
        Ok(Self::with_code(code, theme))
    }

    /// Shared constructor tail: wrap an already-built [`Code`] with default
    /// editor state (cursor 0, no selection, 700 ms multi-click window, empty
    /// decoration channels) and the converted theme.
    fn with_code(code: Code, theme: Vec<(&str, &str)>) -> Self {
        let theme = Self::build_theme(theme);
        let highlights_cache = RefCell::new(HightlightCache::default());

        Self {
            code,
            cursor: 0,
            offset_y: 0,
            offset_x: 0,
            theme,
            selection: None,
            clicks: ClickTracker::new(Duration::from_millis(700)),
            selection_snap: SelectionSnap::None,
            drag_pointer: None,
            clipboard: None,
            marks: None,
            spell_marks: None,
            diagnostic_marks: None,
            word_marks: None,
            gutter_marks: None,
            gutter_glyphs: Vec::new(),
            comment_marks: Vec::new(),
            fillers: Vec::new(),
            fold_ranges: Vec::new(),
            folds: Vec::new(),
            inlay_hints: Vec::new(),
            semantic_tokens: Vec::new(),
            code_lenses: Vec::new(),
            highlights_cache,
            max_width_cache: Cell::new(None),
            drawn_caret: Cell::new(None),
            flags: Flags::SHOW_LINE_NUMBERS | Flags::AUTO_PAIR,
            eol_note: None,
            eol_texts: Vec::new(),
            breakpoints: Vec::new(),
            debug_line: None,
            whitespace_style: Style::default().fg(Color::DarkGray),
            bracket_style: Style::default().add_modifier(Modifier::REVERSED),
            left_code_padding: 2,
            text_style: Style::default().fg(Color::White),
            line_number_style: Style::default().fg(Color::DarkGray),
            selection_style: Style::default().add_modifier(Modifier::REVERSED),
            cursor_style: None,
            carets: Vec::new(),
            goal_col: None,
            remote_carets: Vec::new(),
        }
    }

    /// Set the style for ordinary text (the foreground of unhighlighted code).
    pub fn set_text_style(&mut self, style: Style) {
        self.text_style = style;
    }

    /// Set the style for the line-number gutter.
    pub fn set_line_number_style(&mut self, style: Style) {
        self.line_number_style = style;
    }

    /// Enable or disable relative (hybrid) line numbering.
    pub fn set_relative_line_numbers(&mut self, on: bool) {
        self.flags.set(Flags::RELATIVE_LINE_NUMBERS, on);
    }

    /// Set the block-cursor style. Pass `Some(style)` to draw a visible cursor
    /// cell (its `bg` is the cursor color), or `None` to draw no cursor.
    pub fn set_cursor_style(&mut self, style: Option<Style>) {
        self.cursor_style = style;
    }

    /// Replace the syntax-highlight theme (token name -> `#rrggbb`) and drop the
    /// cached highlights so the new colors take effect on the next render.
    pub fn set_syntax_theme(&mut self, theme: &[(&str, &str)]) {
        self.theme = with_org_styles(
            theme
                .iter()
                .map(|(name, hex)| {
                    let (r, g, b) = utils::rgb(hex);
                    (
                        (*name).to_string(),
                        Style::default().fg(Color::Rgb(r, g, b)),
                    )
                })
                .collect(),
        );
        self.highlights_cache.borrow_mut().clear();
    }

    /// Set the style applied to the active selection.
    pub fn set_selection_style(&mut self, style: Style) {
        self.selection_style = style;
    }

    /// Width in cells of the gutter: line-number digits (at least 5) plus the
    /// left padding when line numbers are shown, otherwise just the padding.
    pub(crate) fn get_line_number_width(&self) -> usize {
        if self.flags.contains(Flags::SHOW_LINE_NUMBERS) {
            let total_lines = self.code.len_lines();
            let max_line_number = total_lines.max(1);
            let line_number_digits = max_line_number.to_string().len().max(5);
            add_or(line_number_digits, self.left_code_padding, usize::MAX)
        } else {
            self.left_code_padding
        }
    }

    /// Scroll the viewport so the cursor is visible within `area`.
    pub fn focus(&mut self, area: &Rect) {
        let width = usize::from(area.width);
        let height = usize::from(area.height);
        let line_number_width = self.get_line_number_width();

        let line = self.code.char_to_line(self.cursor);
        let col = sub_or(self.cursor, self.code.line_to_char(line), 0);

        if self.flags.contains(Flags::SOFT_WRAP) {
            // No horizontal scroll; scroll vertically by logical line until the
            // cursor's visual row is within the viewport.
            self.offset_x = 0;
            if line < self.offset_y {
                self.offset_y = line;
            }
            let text_width = sub_or(width, line_number_width, 0);
            // Without folds every logical line occupies at least one visual
            // row, so `line` cannot possibly be visible from more than `height`
            // logical lines above it. Jump straight there to avoid an O(L * H)
            // loop when jumping to the bottom of a large file.
            if !self.has_folds() && line > add_or(self.offset_y, height, usize::MAX) {
                self.offset_y = sub_or(line, height, 0);
            }
            while self.offset_y < line {
                let rows = self.visual_rows(text_width, height.max(1));
                let visible = rows
                    .iter()
                    .any(|r| !r.lens && self.cursor >= r.start && self.cursor <= r.end);
                if visible {
                    break;
                }
                self.offset_y = add_or(self.offset_y, 1, usize::MAX);
            }
            return;
        }

        let visible_width = sub_or(width, line_number_width, 0);
        let visible_height = height;

        let step_size = 10;
        if col < self.offset_x {
            self.offset_x = sub_or(col, step_size, 0);
        } else if col >= add_or(self.offset_x, visible_width, usize::MAX) {
            self.offset_x = sub_or(col, sub_or(visible_width, step_size, 0), 0);
        }

        if line < self.offset_y {
            self.offset_y = line;
        } else if line >= add_or(self.offset_y, visible_height, usize::MAX) {
            self.offset_y = sub_or(line, sub_or(visible_height, 1, 0), 0);
        }
        // Lens rows (T726) and folds change how many screen rows sit above
        // the cursor's line: scroll on until its text row is inside the view.
        if self.has_code_lenses() || self.has_folds() || !self.fillers.is_empty() {
            while self.offset_y < line {
                match self.rows_to_text(line) {
                    Some(r) if r >= visible_height => {
                        self.offset_y = add_or(self.offset_y, 1, usize::MAX);
                    }
                    _ => break,
                }
            }
        }
    }

    /// Handles a mouse button press at the given cursor position, updating selection and click state.
    pub fn handle_mouse_down(&mut self, cursor: usize) {
        let kind = self.clicks.register(cursor);
        let (start, end, snap) = match kind {
            ClickKind::Triple => {
                let (line_start, line_end) = self.code.line_boundaries(cursor);
                (line_start, line_end, SelectionSnap::Line { anchor: cursor })
            }
            ClickKind::Double => {
                let (word_start, word_end) = self.code.word_boundaries(cursor);
                (word_start, word_end, SelectionSnap::Word { anchor: cursor })
            }
            ClickKind::Single => (cursor, cursor, SelectionSnap::None),
        };

        self.selection = Some(Selection::from_anchor_and_cursor(start, end));
        self.cursor = end;
        self.selection_snap = snap;
    }

    /// Handles a mouse drag event at the given cursor position, extending the selection.
    pub fn handle_mouse_drag(&mut self, cursor: usize) {
        match self.selection_snap {
            SelectionSnap::Line { anchor } => {
                let (anchor_start, anchor_end) = self.code.line_boundaries(anchor);
                let (cur_start, cur_end) = self.code.line_boundaries(cursor);

                let (sel_start, sel_end, new_cursor) = match cursor.cmp(&anchor) {
                    Ordering::Greater => (anchor_start, cur_end, cur_end), // forward
                    Ordering::Less => (cur_start, anchor_end, cur_start),  // backward
                    Ordering::Equal => (anchor_start, anchor_end, anchor_end),
                };

                self.selection = Some(Selection::from_anchor_and_cursor(sel_start, sel_end));
                self.cursor = new_cursor;
            }
            SelectionSnap::Word { anchor } => {
                let (anchor_start, anchor_end) = self.code.word_boundaries(anchor);
                let (cur_start, cur_end) = self.code.word_boundaries(cursor);

                let (sel_start, sel_end, new_cursor) = match cursor.cmp(&anchor) {
                    Ordering::Greater => (anchor_start, cur_end, cur_end), // forward
                    Ordering::Less => (cur_start, anchor_end, cur_start),  // backward
                    Ordering::Equal => (anchor_start, anchor_end, anchor_end),
                };

                self.selection = Some(Selection::from_anchor_and_cursor(sel_start, sel_end));
                self.cursor = new_cursor;
            }
            SelectionSnap::None => {
                let anchor = self.selection_anchor();
                self.selection = Some(Selection::from_anchor_and_cursor(anchor, cursor));
                self.cursor = cursor;
            }
        }
    }

    /// Converts mouse coordinates to a cursor position within the editor area, returning `None` if outside.
    pub fn cursor_from_mouse(&self, mouse_x: u16, mouse_y: u16, area: &Rect) -> Option<usize> {
        let line_number_width = u16::try_from(self.get_line_number_width()).unwrap_or(u16::MAX);

        if mouse_y < area.top()
            || mouse_y >= area.bottom()
            || mouse_x < add_u16(area.left(), line_number_width)
        {
            return None;
        }

        if self.flags.contains(Flags::SOFT_WRAP) {
            let screen_row = usize::from(sub_u16(mouse_y, area.top()));
            let text_width = sub_or(usize::from(area.width), usize::from(line_number_width), 0);
            let rows = self.visual_rows(text_width, add_or(screen_row, 1, usize::MAX));
            let vr = rows.get(screen_row)?;
            if vr.lens {
                // A lens row (T726) maps to the start of the line it annotates.
                return Some(vr.start);
            }
            let clicked_col =
                usize::from(sub_u16(sub_u16(mouse_x, area.left()), line_number_width));
            let slice = self.code.char_slice(vr.start, vr.end);
            let mut cur_col = 0usize;
            let mut ch = vr.start;
            for g in RopeGraphemes::new(&slice) {
                let (gw0, gc) = grapheme_width_and_chars_len(g);
                let gw = if g.chars().next() == Some('\t') {
                    1
                } else {
                    gw0
                };
                if add_or(cur_col, gw, usize::MAX) > clicked_col {
                    break;
                }
                cur_col = add_or(cur_col, gw, usize::MAX);
                ch = add_or(ch, gc, usize::MAX);
            }
            return Some(ch);
        }

        // Map the screen row through the layout (folds and lens rows, T726);
        // a lens row maps to the line it annotates.
        let screen_row = usize::from(sub_u16(mouse_y, area.top()));
        let clicked_row = match self
            .view_rows(add_or(screen_row, 1, usize::MAX))
            .get(screen_row)
        {
            Some(
                crate::lens::ViewRow::Text(line)
                | crate::lens::ViewRow::Lens(line)
                | crate::lens::ViewRow::Filler(line),
            ) => *line,
            None => return None,
        };
        if clicked_row >= self.code.len_lines() {
            return None;
        }

        let clicked_col = usize::from(sub_u16(sub_u16(mouse_x, area.left()), line_number_width));

        let line_start_char = self.code.line_to_char(clicked_row);
        let line_len = self.code.line_len(clicked_row);

        let start_col = self.offset_x.min(line_len);
        let end_col = line_len;

        let char_start = add_or(line_start_char, start_col, usize::MAX);
        let char_end = add_or(line_start_char, end_col, usize::MAX);

        let mut current_col = 0;
        let mut char_idx = start_col;
        let visible_chars = self.code.char_slice(char_start, char_end);
        for g in RopeGraphemes::new(&visible_chars) {
            let (g_width, g_chars) = grapheme_width_and_chars_len(g);
            if add_or(current_col, g_width, usize::MAX) > clicked_col {
                break;
            }
            current_col = add_or(current_col, g_width, usize::MAX);
            char_idx = add_or(char_idx, g_chars, usize::MAX);
        }

        let line = self.code.char_slice(
            line_start_char,
            add_or(line_start_char, line_len, usize::MAX),
        );
        let visual_width: usize = RopeGraphemes::new(&line)
            .map(grapheme_width)
            .fold(0, |total, w| add_or(total, w, usize::MAX));

        if add_or(clicked_col, self.offset_x, usize::MAX) >= visual_width {
            // `line` is already sliced to `line_len`, which excludes any trailing `\n`.
            char_idx = line.len_chars();
        }

        Some(add_or(line_start_char, char_idx, usize::MAX))
    }

    /// Clears any active selection.
    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    /// Extends or starts a selection from the current cursor to `new_cursor`.
    pub fn extend_selection(&mut self, new_cursor: usize) {
        // If there was already a selection, preserve the anchor (start point)
        // otherwise, use the current cursor as the anchor.
        let anchor = self.selection_anchor();
        self.selection = Some(Selection::from_anchor_and_cursor(anchor, new_cursor));
    }

    /// Returns the selection anchor position, or the cursor if no selection exists.
    pub fn selection_anchor(&self) -> usize {
        self.selection.as_ref().map_or(self.cursor, |s| {
            if self.cursor == s.start {
                s.end
            } else {
                s.start
            }
        })
    }

    /// Apply an editing action to the buffer.
    pub fn apply<A: Action>(&mut self, mut action: A) {
        action.apply(self);
    }

    /// Replace the entire buffer contents with `content` as a single undo step.
    pub fn set_content(&mut self, content: &str) {
        self.code.tx();
        self.code.set_state_before(self.cursor, self.selection);
        self.code.remove(0, self.code.len());
        self.code.insert(0, content);
        // The new text can be shorter than the old (Replace All with an empty
        // replacement empties it): keep the cursor, selection and extra carets
        // inside it rather than pointing past the end (T575).
        let len = self.code.len();
        self.cursor = self.cursor.min(len);
        self.selection = self.selection.filter(|s| s.start <= len && s.end <= len);
        for caret in &mut self.carets {
            caret.pos = caret.pos.min(len);
            caret.anchor = caret.anchor.map(|a| a.min(len));
        }
        self.code.set_state_after(self.cursor, self.selection);
        self.code.commit();
        self.reset_highlight_cache();
    }

    /// The 0-based lines holding the cursor and any extra carets.
    #[must_use]
    pub fn caret_lines(&self) -> Vec<usize> {
        std::iter::once(self.cursor)
            .chain(self.carets.iter().map(|c| c.pos))
            .map(|pos| self.code.char_to_line(pos.min(self.code.len_chars())))
            .collect()
    }

    /// Delete the char `ranges` (in order, not overlapping) and append `suffix`,
    /// as a single undo step. The cursor, selection, carets and scroll stay on
    /// the same text. Does nothing when there is nothing to change.
    pub fn delete_ranges_and_append(&mut self, ranges: &[(usize, usize)], suffix: &str) {
        if ranges.is_empty() && suffix.is_empty() {
            return;
        }
        // Where the char at `pos` lands once the ranges are gone.
        let moved = |pos: usize| {
            let gone = ranges.iter().fold(0usize, |n, &(start, end)| {
                n.saturating_add(pos.min(end).saturating_sub(start))
            });
            pos.saturating_sub(gone)
        };
        self.code.tx();
        self.code.set_state_before(self.cursor, self.selection);
        for &(start, end) in ranges.iter().rev() {
            self.code.remove(start, end);
        }
        if !suffix.is_empty() {
            self.code.insert(self.code.len(), suffix);
        }
        self.cursor = moved(self.cursor);
        self.selection = self
            .selection
            .map(|s| Selection::new(moved(s.start), moved(s.end)))
            .filter(|s| !s.is_empty());
        for caret in &mut self.carets {
            caret.pos = moved(caret.pos);
            caret.anchor = caret.anchor.map(moved);
        }
        self.code.set_state_after(self.cursor, self.selection);
        self.code.commit();
        self.reset_highlight_cache();
    }

    /// Apply a batch of edits as a single undo step.
    pub fn apply_batch(&mut self, batch: &EditBatch) {
        self.code.tx();

        if let Some(state) = &batch.state_before {
            self.code.set_state_before(state.offset, state.selection);
        }
        if let Some(state) = &batch.state_after {
            self.code.set_state_after(state.offset, state.selection);
        }

        for edit in &batch.edits {
            match &edit.kind {
                EditKind::Insert { offset, text } => {
                    self.code.insert(*offset, text);
                }
                EditKind::Remove { offset, text } => {
                    self.code
                        .remove(*offset, add_or(*offset, text.chars().count(), usize::MAX));
                }
            }
        }
        self.code.commit();
        self.reset_highlight_cache();
    }

    /// Move the cursor to the given char offset, clamped to the buffer. Clears the
    /// vertical-movement goal column; line up/down re-establish it afterward.
    pub fn set_cursor(&mut self, cursor: usize) {
        self.goal_col = None;
        self.cursor = cursor;
        self.fit_cursor();
    }

    /// Select the range `[anchor, cursor)`, putting the caret at `cursor`. An
    /// empty range (`anchor == cursor`) just clears the selection.
    pub fn set_selection_range(&mut self, anchor: usize, cursor: usize) {
        if anchor == cursor {
            self.selection = None;
        } else {
            self.selection = Some(Selection::from_anchor_and_cursor(anchor, cursor));
        }
        self.selection_snap = SelectionSnap::None;
        self.goal_col = None;
        self.cursor = cursor;
        self.fit_cursor();
    }

    /// Clamp the cursor so it stays within the buffer.
    pub fn fit_cursor(&mut self) {
        let len = self.code.len_chars();
        self.cursor = self.cursor.min(len);
    }

    /// Scroll the viewport up one line.
    pub fn scroll_up(&mut self) {
        self.offset_y = sub_or(self.offset_y, 1, 0);
    }

    /// Scroll the viewport down one line, bounded by the last line. With code
    /// lens rows (T726) the bound is the last line's text row reaching the
    /// view, since lens rows make the document taller than its line count.
    pub fn scroll_down(&mut self, area_height: usize) {
        let len_lines = self.code.len_lines();
        let more_below = if self.has_code_lenses() {
            self.rows_to_text(sub_or(len_lines, 1, 0))
                .is_some_and(|r| r >= area_height)
        } else {
            self.offset_y < sub_or(len_lines, area_height, 0)
        };
        if more_below {
            self.offset_y = add_or(self.offset_y, 1, usize::MAX);
        }
    }

    /// Convert the host's `(capture name, "#RRGGBB")` pairs into foreground-only
    /// ratatui styles; malformed hex degrades to black via [`utils::rgb`].
    fn build_theme(theme: Vec<(&str, &str)>) -> Theme {
        with_org_styles(
            theme
                .into_iter()
                .map(|(name, hex)| {
                    let (r, g, b) = utils::rgb(hex);
                    (name.to_string(), Style::default().fg(Color::Rgb(r, g, b)))
                })
                .collect(),
        )
    }

    /// Return the entire buffer contents as an owned string.
    pub fn get_content(&self) -> String {
        self.code.get_content()
    }

    /// Return the text of the char range `[start, end)` as an owned string.
    pub fn get_content_slice(&self, start: usize, end: usize) -> String {
        self.code.slice(start, end)
    }

    /// Return the cursor's char offset.
    pub fn get_cursor(&self) -> usize {
        self.cursor
    }

    /// The 0-based line (row) the cursor is on.
    #[must_use]
    pub fn cursor_line(&self) -> usize {
        self.code.char_to_line(self.cursor)
    }

    /// The line-comment prefix for this buffer's language (e.g. `//` or `#`).
    #[must_use]
    pub fn comment_prefix(&self) -> String {
        self.code.comment()
    }

    /// Move the cursor to the start of 0-based `line` and clear any
    /// selection. Returns `false`, changing nothing, when the buffer has no
    /// such line (it is not moved to the last line).
    pub fn set_cursor_line(&mut self, line: usize) -> bool {
        if line >= self.code.len_lines() {
            return false;
        }
        self.cursor = self.code.line_to_char(line);
        self.selection = None;
        true
    }

    /// Copy `text` to the clipboard, falling back to an in-memory clipboard
    /// when the system clipboard is unavailable. Cannot fail.
    pub fn copy_to_clipboard(&mut self, text: &str) {
        // Route through the shared, lock-guarded clipboard helper so every crate
        // accesses the (non-thread-safe) platform backend sequentially. Fall back
        // to the in-memory clipboard if the system clipboard is unavailable.
        if vix_clipboard::set(text).is_err() {
            self.clipboard = Some(text.to_string());
        }
    }

    /// Return the clipboard text, preferring the system clipboard and falling
    /// back to the in-memory clipboard.
    ///
    /// # Errors
    /// Returns an error when neither the system nor in-memory clipboard has text.
    pub fn get_clipboard(&self) -> Result<String> {
        vix_clipboard::get()
            .ok()
            .or_else(|| self.clipboard.clone())
            .ok_or_else(|| anyhow!("cant get clipboard"))
    }

    /// Insert `text` at the cursor as **one** edit — one undo step — replacing
    /// the selection if there is one and re-indenting the pasted block to the
    /// cursor's level (see [`Code::smart_paste`]).
    ///
    /// Shared by the [`Paste`](crate::actions::Paste) action, which pastes the
    /// clipboard, and the host's bracketed-paste handler, which pastes the text
    /// the terminal hands over. Going through one path is what keeps a terminal
    /// paste undoable in a single step: replayed as individual key events it
    /// would leave one undo entry per character.
    ///
    /// With extra carets it pastes at every caret instead (see
    /// [`Editor::multi_paste`]: one line per caret when the counts match),
    /// without re-indenting.
    pub fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.has_multi_carets() {
            self.multi_paste(text);
            return;
        }
        let mut cursor = self.get_cursor();
        let mut selection = self.get_selection();
        let code = self.code_mut();

        code.tx();
        code.set_state_before(cursor, selection);

        // Replace the selection, if any.
        if let Some(sel) = &selection
            && !sel.is_empty()
        {
            let (start, end) = sel.sorted();
            code.remove(start, end);
            cursor = start;
            selection = None;
        }

        let inserted = code.smart_paste(cursor, text);
        cursor = add_or(cursor, inserted, usize::MAX);

        code.set_state_after(cursor, selection);
        code.commit();

        self.set_cursor(cursor);
        self.set_selection(selection);
        self.reset_highlight_cache();
    }

    /// Set the highlight marks as `(start char, end char, hex color)` ranges.
    pub fn set_marks(&mut self, marks: Vec<(usize, usize, &str)>) {
        self.marks = Some(
            marks
                .into_iter()
                .map(|(start, end, color)| {
                    let (r, g, b) = utils::rgb(color);
                    (start, end, Color::Rgb(r, g, b))
                })
                .collect(),
        );
    }

    /// The current highlight marks (search matches and similar), as
    /// `(start char, end char, color)` ranges, if any.
    #[must_use]
    pub fn marks(&self) -> Option<&Vec<(usize, usize, Color)>> {
        self.marks.as_ref()
    }

    /// Clear all highlight marks.
    pub fn remove_marks(&mut self) {
        self.marks = None;
    }

    /// Record the foldable line ranges reported by the language server. Drops any
    /// active fold whose range is no longer offered.
    pub fn set_fold_ranges(&mut self, ranges: Vec<(usize, usize)>) {
        self.folds
            .retain(|f| ranges.iter().any(|r| r.0 == f.0 && r.1 == f.1));
        self.fold_ranges = ranges;
    }

    /// Toggle the fold whose start is `line`: unfold it if folded, else fold it
    /// if a foldable range starts there. Returns `true` if anything changed.
    pub fn toggle_fold(&mut self, line: usize) -> bool {
        if let Some(i) = self.folds.iter().position(|f| f.0 == line) {
            self.folds.remove(i);
            return true;
        }
        if let Some(&range) = self.fold_ranges.iter().find(|r| r.0 == line && r.1 > r.0) {
            self.folds.push(range);
            // Keep the caret out of the now-hidden region.
            let cursor_line = self.code_ref().char_to_line(self.cursor);
            if self.is_line_hidden(cursor_line) {
                let start = self.code_ref().line_to_char(range.0);
                self.set_cursor(start);
            }
            return true;
        }
        false
    }

    /// Fold the innermost open foldable range that contains `line` (T658).
    /// Unlike [`Self::toggle_fold`], it never unfolds, and the cursor need not
    /// be on the range's first line. Returns `true` if a fold was added.
    pub fn fold(&mut self, line: usize) -> bool {
        let Some(range) = self
            .fold_ranges
            .iter()
            .copied()
            .filter(|&(s, e)| s <= line && line <= e && e > s && !self.folds.contains(&(s, e)))
            .min_by_key(|&(s, e)| sub_or(e, s, 0))
        else {
            return false;
        };
        self.folds.push(range);
        let cursor_line = self.code_ref().char_to_line(self.cursor);
        if self.is_line_hidden(cursor_line) {
            let start = self.code_ref().line_to_char(range.0);
            self.set_cursor(start);
        }
        true
    }

    /// Unfold the innermost active fold that starts at or contains `line`
    /// (T658). Unlike [`Self::toggle_fold`], it never folds. Returns `true` if
    /// a fold was removed.
    pub fn unfold(&mut self, line: usize) -> bool {
        let Some(i) = self
            .folds
            .iter()
            .enumerate()
            .filter(|&(_, &(s, e))| s <= line && line <= e)
            .min_by_key(|&(_, &(s, e))| sub_or(e, s, 0))
            .map(|(i, _)| i)
        else {
            return false;
        };
        self.folds.remove(i);
        true
    }

    /// Toggle a fold over the explicit inclusive `(start, end)` line range,
    /// without a language server having reported it — used for Org drawer
    /// folding, where the range is computed on the fly. Folds the range if it is
    /// open, unfolds it if already folded, keeping the caret out of the hidden
    /// region. Returns `true` if the fold state changed (always, unless the
    /// range is empty). The folded start line renders the ▸ marker and a
    /// trailing `...`, matching code folding.
    pub fn toggle_manual_fold(&mut self, start: usize, end: usize) -> bool {
        if end <= start {
            return false;
        }
        if let Some(i) = self.folds.iter().position(|f| f.0 == start) {
            self.folds.remove(i);
            return true;
        }
        self.folds.push((start, end));
        // Keep the caret out of the now-hidden region.
        let cursor_line = self.code_ref().char_to_line(self.cursor);
        if self.is_line_hidden(cursor_line) {
            let start_char = self.code_ref().line_to_char(start);
            self.set_cursor(start_char);
        }
        true
    }

    /// Whether `line` is hidden inside a currently-folded range
    /// (`start < line <= end`).
    #[must_use]
    pub fn is_line_hidden(&self, line: usize) -> bool {
        self.folds.iter().any(|&(s, e)| s < line && line <= e)
    }

    /// Whether any fold is currently active.
    #[must_use]
    pub fn has_folds(&self) -> bool {
        !self.folds.is_empty()
    }

    /// Fold every foldable range.
    pub fn fold_all(&mut self) {
        self.folds = self
            .fold_ranges
            .iter()
            .copied()
            .filter(|r| r.1 > r.0)
            .collect();
    }

    /// Unfold every active fold.
    pub fn unfold_all(&mut self) {
        self.folds.clear();
    }

    /// Set the inline hints to display: `(line, char column within line, label)`.
    pub fn set_inlay_hints(&mut self, hints: Vec<(usize, usize, String)>) {
        self.inlay_hints = hints;
    }

    /// Replace the LSP semantic-token overlay (T123a): `(start char, end
    /// char, theme capture name)` spans, merged into Tree-sitter's own
    /// highlighting at render time (`draw_syntax_layer`).
    pub fn set_semantic_tokens(&mut self, tokens: Vec<(usize, usize, String)>) {
        self.semantic_tokens = tokens;
    }

    /// Whether any inline hints are set.
    #[must_use]
    pub fn has_inlay_hints(&self) -> bool {
        !self.inlay_hints.is_empty()
    }

    /// The fold marker for `line`: `Some(true)` if a folded range starts here,
    /// `Some(false)` if a foldable (but open) range starts here, else `None`.
    #[must_use]
    pub fn fold_marker(&self, line: usize) -> Option<bool> {
        if self.folds.iter().any(|f| f.0 == line) {
            Some(true)
        } else if self.fold_ranges.iter().any(|r| r.0 == line && r.1 > r.0) {
            Some(false)
        } else {
            None
        }
    }

    /// Set the spell-check underline marks (char ranges of misspelled words).
    pub fn set_spell_marks(&mut self, marks: Vec<(usize, usize)>) {
        self.spell_marks = if marks.is_empty() { None } else { Some(marks) };
    }

    /// Clear all spell-check underline marks.
    pub fn clear_spell_marks(&mut self) {
        self.spell_marks = None;
    }

    /// The current spell-check underline marks (char ranges), if any.
    #[must_use]
    pub fn spell_marks(&self) -> Option<&Vec<(usize, usize)>> {
        self.spell_marks.as_ref()
    }

    /// Set the passive word-occurrence marks (char ranges); empty clears them.
    pub fn set_word_marks(&mut self, marks: Vec<(usize, usize)>) {
        self.word_marks = if marks.is_empty() { None } else { Some(marks) };
    }

    /// The current word-occurrence marks (char ranges), if any.
    #[must_use]
    pub fn word_marks(&self) -> Option<&Vec<(usize, usize)>> {
        self.word_marks.as_ref()
    }

    /// Set the LSP diagnostic underline marks: `(start char, end char, color)`.
    pub fn set_diagnostic_marks(&mut self, marks: Vec<(usize, usize, Color)>) {
        self.diagnostic_marks = if marks.is_empty() { None } else { Some(marks) };
    }

    /// Clear all LSP diagnostic underline marks.
    pub fn clear_diagnostic_marks(&mut self) {
        self.diagnostic_marks = None;
    }

    /// The current LSP diagnostic underline marks, if any.
    #[must_use]
    pub fn diagnostic_marks(&self) -> Option<&Vec<(usize, usize, Color)>> {
        self.diagnostic_marks.as_ref()
    }

    /// Set the gutter marks with a glyph each: `(line index, hex color,
    /// glyph)` per marked line. The glyph tells the kind of mark apart
    /// without its color (a color-blind reader, a single-color theme); see
    /// [`Editor::set_gutter_marks`] for marks that are all the plain bar.
    pub fn set_gutter_signs(&mut self, marks: Vec<(usize, &str, &'static str)>) {
        let glyphs = marks
            .iter()
            .map(|&(line, _, glyph)| (line, glyph))
            .collect();
        self.set_gutter_marks(
            marks
                .into_iter()
                .map(|(line, color, _)| (line, color))
                .collect(),
        );
        self.gutter_glyphs = glyphs;
    }

    /// The glyph [`Editor::set_gutter_signs`] gave `line`, else the plain bar.
    #[must_use]
    pub fn gutter_glyph(&self, line: usize) -> &'static str {
        self.gutter_glyphs
            .iter()
            .find(|&&(l, _)| l == line)
            .map_or("\u{258e}", |&(_, g)| g)
    }

    /// Set the git diff gutter marks: `(line index, hex color)` per changed
    /// line, each drawn as the plain `▎` bar.
    pub fn set_gutter_marks(&mut self, marks: Vec<(usize, &str)>) {
        self.gutter_glyphs.clear();
        self.gutter_marks = if marks.is_empty() {
            None
        } else {
            Some(
                marks
                    .into_iter()
                    .map(|(line, color)| {
                        let (r, g, b) = utils::rgb(color);
                        (line, Color::Rgb(r, g, b))
                    })
                    .collect(),
            )
        };
    }

    /// Set the virtual filler rows (T671): each `(line, count)` draws `count`
    /// blank rows just before real line `line` (`line` may equal the line count,
    /// for rows after the last line). Used by side-by-side Compare Files to
    /// keep the shorter side of a change row-aligned. Fillers are not text: the
    /// cursor never enters one, a click on one lands on the next real line, and
    /// they take part in scrolling. Unwrapped views only; with soft wrap on they
    /// are ignored. Duplicates are merged and zero counts dropped.
    pub fn set_filler_rows(&mut self, rows: Vec<(usize, usize)>) {
        let mut merged: Vec<(usize, usize)> = Vec::new();
        let mut rows = rows;
        rows.sort_by_key(|&(l, _)| l);
        for (line, count) in rows {
            if count == 0 {
                continue;
            }
            match merged.last_mut() {
                Some(last) if last.0 == line => last.1 = add_or(last.1, count, usize::MAX),
                _ => merged.push((line, count)),
            }
        }
        self.fillers = merged;
    }

    /// Remove all filler rows.
    pub fn clear_filler_rows(&mut self) {
        self.fillers.clear();
    }

    /// The filler rows, as `(line, count)` pairs sorted by line.
    #[must_use]
    pub fn filler_rows(&self) -> &[(usize, usize)] {
        &self.fillers
    }

    /// How many filler rows are drawn just before `line` (0 in soft-wrap mode).
    #[must_use]
    pub fn filler_before(&self, line: usize) -> usize {
        if self.fillers.is_empty() || self.flags.contains(Flags::SOFT_WRAP) {
            return 0;
        }
        self.fillers
            .binary_search_by_key(&line, |&(l, _)| l)
            .ok()
            .and_then(|i| self.fillers.get(i))
            .map_or(0, |filler| filler.1)
    }

    /// The row of `line` within the view (0 is the top), counting fold-hidden
    /// lines as absent and filler rows as present. `line` is assumed to be at or
    /// below the top line and not hidden.
    #[must_use]
    pub fn display_row(&self, line: usize) -> usize {
        if line < self.offset_y {
            return 0;
        }
        let mut row = 0;
        for l in self.offset_y..=line {
            if self.is_line_hidden(l) {
                continue;
            }
            row = add_or(row, self.filler_before(l), usize::MAX);
            if l < line {
                row = add_or(row, 1, usize::MAX);
            }
        }
        row
    }

    /// Clear all git diff gutter marks.
    pub fn clear_gutter_marks(&mut self) {
        self.gutter_marks = None;
        self.gutter_glyphs.clear();
    }

    /// The current git diff gutter marks (`line index`, color), if any.
    #[must_use]
    pub fn gutter_marks(&self) -> Option<&Vec<(usize, Color)>> {
        self.gutter_marks.as_ref()
    }

    /// Set the comment-thread marks: `(line index, mark)`, 0-based. The
    /// gutter-sign column holds one glyph per line, chosen in this order:
    /// the debugger's stopped line (`▶`), a breakpoint (`●`), a comment
    /// thread (`◆` open, `◇` resolved), then the diff or coverage bar
    /// (`▎`). A thread is something a person put on that line on purpose,
    /// so it wins over the ambient change bar; the bar is still visible on
    /// every other changed line. When two threads share a line, an open
    /// one wins.
    pub fn set_comment_marks(&mut self, mut marks: Vec<(usize, CommentMark)>) {
        marks.sort_by_key(|&(line, mark)| (line, mark != CommentMark::Open));
        marks.dedup_by_key(|&mut (line, _)| line);
        self.comment_marks = marks;
    }

    /// Remove every comment-thread mark.
    pub fn clear_comment_marks(&mut self) {
        self.comment_marks.clear();
    }

    /// The comment-thread marks, sorted by line, one per line.
    #[must_use]
    pub fn comment_marks(&self) -> &[(usize, CommentMark)] {
        &self.comment_marks
    }

    /// The comment-thread mark on `line` (0-based), if any.
    #[must_use]
    pub fn comment_mark(&self, line: usize) -> Option<CommentMark> {
        self.comment_marks
            .binary_search_by_key(&line, |&(l, _)| l)
            .ok()
            .and_then(|i| self.comment_marks.get(i))
            .map(|mark| mark.1)
    }

    /// Char ranges of comment and string tokens in the buffer, for the host's
    /// spell checker to scan. Empty when the language has no Tree-sitter query.
    #[must_use]
    pub fn comment_string_ranges(&self) -> Vec<(usize, usize)> {
        self.code.comment_string_ranges()
    }

    /// The text of the char range `[start, end)` as an owned string.
    #[must_use]
    pub fn char_text(&self, start: usize, end: usize) -> String {
        self.code.slice(start, end)
    }

    /// The word (and its char range) at `pos`, using the buffer's word
    /// boundaries; `None` when `pos` is not inside a word.
    #[must_use]
    pub fn word_at(&self, pos: usize) -> Option<(usize, usize, String)> {
        let (start, end) = self.code.word_boundaries(pos);
        if start >= end {
            return None;
        }
        Some((start, end, self.code.slice(start, end)))
    }

    /// Whether any highlight marks are set.
    pub fn has_marks(&self) -> bool {
        self.marks.is_some()
    }

    /// Return the highlight marks as `(start, end, color)` ranges, if any.
    pub fn get_marks(&self) -> Option<&Vec<(usize, usize, Color)>> {
        self.marks.as_ref()
    }

    /// Return the text of the current selection, or `None` when empty.
    pub fn get_selection_text(&mut self) -> Option<String> {
        if let Some(selection) = &self.selection
            && !selection.is_empty()
        {
            let text = self.code.slice(selection.start, selection.end);
            return Some(text);
        }
        None
    }

    /// Return the current selection, if any.
    pub fn get_selection(&mut self) -> Option<Selection> {
        self.selection
    }

    /// Set (or clear) the current selection.
    pub fn set_selection(&mut self, selection: Option<Selection>) {
        self.selection = selection;
    }

    /// Set the vertical scroll offset (first visible line).
    pub fn set_offset_y(&mut self, offset_y: usize) {
        self.offset_y = offset_y;
    }

    /// Set the horizontal scroll offset (first visible column).
    pub fn set_offset_x(&mut self, offset_x: usize) {
        self.offset_x = offset_x;
    }

    /// Return the vertical scroll offset (first visible line).
    pub fn get_offset_y(&self) -> usize {
        self.offset_y
    }

    /// Return the horizontal scroll offset (first visible column).
    pub fn get_offset_x(&self) -> usize {
        self.offset_x
    }

    /// Whether soft wrap is on (no horizontal scrolling when it is).
    #[must_use]
    pub fn soft_wrap_enabled(&self) -> bool {
        self.flags.contains(Flags::SOFT_WRAP)
    }

    /// Width (columns) of the line-number gutter, so the host can compute the
    /// visible text width for a horizontal scrollbar.
    #[must_use]
    pub fn gutter_width(&self) -> usize {
        self.get_line_number_width()
    }

    /// The longest line's width in characters (used to size a horizontal
    /// scrollbar). A tab counts as one character.
    #[must_use]
    ///
    /// Cached on the buffer's [`Editor::revision`]: the host asks on every
    /// frame (to decide whether a horizontal scrollbar is needed), and the
    /// scan is O(n) — on a 100 MB file, recomputing it per frame was the
    /// whole of Vix's idle CPU use (T749).
    ///
    /// In a buffer of [`MAX_WIDTH_LAZY_BYTES`] or more, an edit within
    /// [`MAX_WIDTH_STALE`] of the last scan keeps the previous width: typing
    /// would otherwise rescan the whole buffer on every keystroke, and a
    /// scrollbar thumb one keystroke out of date is harmless. The first frame
    /// after a pause in typing rescans.
    ///
    /// Before either, an edit is measured where it happened (T858): the
    /// changed lines are measured, every other line is known to be no wider
    /// than the cached widest one, so the width stays exact without a
    /// whole-buffer pass — unless the edit narrowed the widest line itself
    /// (or changed more than 1 MiB of lines), which falls back to the above.
    pub fn max_line_width(&self) -> usize {
        let rev = self.code.revision();
        let cached = self.max_width_cache.get();
        if let Some((old, at)) = cached {
            if old.revision == rev {
                return old.line.width;
            }
            if let Some(line) = self.code.widest_line_after(&old) {
                self.max_width_cache.set(Some((
                    crate::code::WidestLineAt {
                        line,
                        revision: rev,
                        len_chars: self.code.len_chars(),
                    },
                    at,
                )));
                return line.width;
            }
            if self.code.len_bytes() >= MAX_WIDTH_LAZY_BYTES && at.elapsed() < MAX_WIDTH_STALE {
                return old.line.width;
            }
        }
        let line = self.code.widest_line();
        self.max_width_cache.set(Some((
            crate::code::WidestLineAt {
                line,
                revision: rev,
                len_chars: self.code.len_chars(),
            },
            Instant::now(),
        )));
        line.width
    }

    /// Return a mutable reference to the underlying code buffer.
    pub fn code_mut(&mut self) -> &mut Code {
        &mut self.code
    }

    /// Return a shared reference to the underlying code buffer.
    pub fn code_ref(&self) -> &Code {
        &self.code
    }

    /// The 0-based index of the first visible line (the vertical scroll offset).
    #[must_use]
    pub fn top_line(&self) -> usize {
        self.offset_y
    }

    /// Install any completed background reparse (large buffers). Returns `true`
    /// when the syntax tree was updated, so the host can redraw.
    pub fn poll_parse(&mut self) -> bool {
        if self.code.poll_parse() {
            self.reset_highlight_cache();
            true
        } else {
            false
        }
    }

    /// Whether a background reparse is in flight for this buffer.
    #[must_use]
    pub fn parse_pending(&self) -> bool {
        self.code.parse_pending()
    }

    /// Whether Tree-sitter is off for this buffer because it was too large
    /// when opened ([`crate::code::SYNTAX_MAX_BYTES`], T830).
    #[must_use]
    pub const fn syntax_off_for_size(&self) -> bool {
        self.code.syntax_off_for_size()
    }

    /// Cycle which undo-tree branch the next `redo` will follow. Returns `true`
    /// when the current state has more than one branch.
    pub fn switch_undo_branch(&mut self) -> bool {
        self.code.switch_undo_branch()
    }

    /// Move the buffer to undo-tree state `seq` (see
    /// [`History::nodes`](crate::history::History::nodes)): undo up to the
    /// common ancestor, then redo down `seq`'s branch, so the text and the
    /// history's current state move together. The cursor lands where the last
    /// step's undo or redo puts it.
    ///
    /// Returns `false` and changes nothing when `seq` is not a live state, or
    /// while the edit log is on (a shared buffer, where local undo is off).
    pub fn goto_undo_state(&mut self, seq: usize) -> bool {
        if self.code.is_edit_logging() {
            return false;
        }
        let Some(path) = self.code.history().path_to(seq) else {
            return false;
        };
        while !path.contains(&self.code.history().current()) {
            let before = self.code.history().current();
            self.apply(crate::actions::Undo {});
            if self.code.history().current() == before {
                return false;
            }
        }
        let here = self.code.history().current();
        let Some(pos) = path.iter().position(|&n| n == here) else {
            return false;
        };
        for &next in path.iter().skip(add_or(pos, 1, usize::MAX)) {
            if !self.code.select_redo_branch(next) {
                return false;
            }
            self.apply(crate::actions::Redo {});
        }
        true
    }

    /// A counter that increases on every content edit, for cheap change detection
    /// (e.g. deciding when to push a `didChange` to a language server).
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.code.revision()
    }

    /// The buffer's language identifier (e.g. `"rust"`, `"text"`).
    pub fn language(&self) -> &str {
        self.code.lang()
    }

    /// The buffer's line ending: `"LF"` or `"CRLF"`.
    pub fn line_ending(&self) -> &'static str {
        self.code.first_line_ending()
    }

    /// The current selection as a sorted `(start, end)` char range, or `None`
    /// when there is no (non-empty) selection.
    pub fn selection_span(&self) -> Option<(usize, usize)> {
        self.selection
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| (s.start.min(s.end), s.start.max(s.end)))
    }

    /// Set the change callback function for handling document changes
    pub fn set_change_callback(&mut self, callback: Box<dyn Fn(Vec<crate::code::ChangeEvent>)>) {
        self.code.set_change_callback(callback);
    }

    /// Return cached syntax highlights for the char range `[start, end)`.
    pub fn highlight_interval(
        &self,
        start: usize,
        end: usize,
        theme: &Theme,
    ) -> Vec<(usize, usize, Style)> {
        let mut cache = self.highlights_cache.borrow_mut();
        let key = (start, end);
        if let Some(v) = cache.get(key) {
            return v;
        }

        let highlights = self.code.highlight_interval(start, end, theme);
        cache.insert(key, highlights.clone());
        highlights
    }

    /// Clear the cached syntax highlights so they are recomputed on next render.
    pub fn reset_highlight_cache(&self) {
        self.highlights_cache.borrow_mut().clear();
    }

    /// The screen cell the primary caret was drawn at by the most recent
    /// render, in soft-wrap and unwrapped layouts alike; `None` when the
    /// caret was out of view, no cursor style is set, or nothing has been
    /// rendered yet. Hosts put the terminal's own cursor here so a screen
    /// reader or magnifier follows the caret.
    #[must_use]
    pub fn drawn_caret(&self) -> Option<(u16, u16)> {
        self.drawn_caret.get()
    }

    /// Compute the cursor's visible `(x, y)` cell within `area`, or `None` when
    /// the cursor is scrolled out of view.
    pub fn get_visible_cursor(&self, area: &Rect) -> Option<(u16, u16)> {
        let line_number_width = self.get_line_number_width();

        let (cursor_line, cursor_char_col) = self.code.point(self.cursor);

        // Rows above the cursor's text, folds and lens rows (T726) counted.
        let text_row = self
            .rows_to_text(cursor_line)
            .filter(|&r| r < usize::from(area.height));
        if let Some(text_row) = text_row {
            let line_start_char = self.code.line_to_char(cursor_line);
            let line_len = self.code.line_len(cursor_line);

            let max_x = sub_or(usize::from(area.width), line_number_width, 0);
            let start_col = self.offset_x;

            let cursor_visual_col: usize = {
                let slice = self.code.char_slice(
                    line_start_char,
                    add_or(line_start_char, cursor_char_col.min(line_len), usize::MAX),
                );
                RopeGraphemes::new(&slice)
                    .map(grapheme_width)
                    .fold(0, |total, w| add_or(total, w, usize::MAX))
            };

            let offset_visual_col: usize = {
                let slice = self.code.char_slice(
                    line_start_char,
                    add_or(line_start_char, start_col.min(line_len), usize::MAX),
                );
                RopeGraphemes::new(&slice)
                    .map(grapheme_width)
                    .fold(0, |total, w| add_or(total, w, usize::MAX))
            };

            let relative_visual_col = sub_or(cursor_visual_col, offset_visual_col, 0);
            let visible_x = relative_visual_col.min(max_x);

            let cursor_x = add_u16(
                area.left(),
                u16::try_from(add_or(line_number_width, visible_x, usize::MAX)).unwrap_or(u16::MAX),
            );
            let cursor_y = add_u16(area.top(), u16::try_from(text_row).unwrap_or(u16::MAX));

            if cursor_x < area.right() && cursor_y < area.bottom() {
                return Some((cursor_x, cursor_y));
            }
        }

        None
    }

    /// Show or hide the line-number gutter.
    pub fn show_line_numbers(&mut self, show: bool) {
        self.flags.set(Flags::SHOW_LINE_NUMBERS, show);
    }

    /// Toggle the line-number gutter; returns the new visibility.
    pub fn toggle_line_numbers(&mut self) -> bool {
        self.flags.toggle(Flags::SHOW_LINE_NUMBERS);
        self.flags.contains(Flags::SHOW_LINE_NUMBERS)
    }

    /// Show or hide visible-whitespace glyphs (space, tab, line ending).
    pub fn show_whitespace(&mut self, show: bool) {
        self.flags.set(Flags::SHOW_WHITESPACE, show);
    }

    /// Enable or disable bracket/quote auto-pairing.
    pub fn set_auto_pair(&mut self, on: bool) {
        self.flags.set(Flags::AUTO_PAIR, on);
    }

    /// Enable or disable rainbow (depth-colored) brackets.
    pub fn set_rainbow_brackets(&mut self, on: bool) {
        self.flags.set(Flags::RAINBOW_BRACKETS, on);
    }

    /// Set (or clear with `None`) the end-of-line virtual note: `(line, text)`
    /// drawn dimmed after that line's content. Used for inline git blame.
    pub fn set_eol_note(&mut self, note: Option<(usize, String)>) {
        self.eol_note = note;
    }

    /// Set the debugger breakpoint lines (0-based) drawn in the gutter.
    pub fn set_breakpoints(&mut self, lines: Vec<usize>) {
        self.breakpoints = lines;
    }

    /// Set (or clear) the debugger's currently-stopped line (0-based).
    pub fn set_debug_line(&mut self, line: Option<usize>) {
        self.debug_line = line;
    }

    /// Enable or disable soft wrap (long lines wrap instead of scrolling).
    pub fn set_soft_wrap(&mut self, on: bool) {
        self.flags.set(Flags::SOFT_WRAP, on);
        if on {
            self.offset_x = 0;
        }
    }

    /// Toggle soft wrap; returns the new state.
    pub fn toggle_soft_wrap(&mut self) -> bool {
        self.set_soft_wrap(!self.flags.contains(Flags::SOFT_WRAP));
        self.flags.contains(Flags::SOFT_WRAP)
    }

    /// Set the indent string inserted by Tab / the `Indent` action (spaces or a
    /// tab). `None` restores the per-language default.
    pub fn set_indent(&mut self, indent: Option<String>) {
        self.code.set_indent(indent);
    }

    /// Toggle visible-whitespace glyphs; returns the new visibility.
    pub fn toggle_whitespace(&mut self) -> bool {
        self.flags.toggle(Flags::SHOW_WHITESPACE);
        self.flags.contains(Flags::SHOW_WHITESPACE)
    }

    /// Set the style used for visible-whitespace glyphs (typically dimmed).
    pub fn set_whitespace_style(&mut self, style: Style) {
        self.whitespace_style = style;
    }

    /// Set the style used to highlight the bracket matching the one at the cursor.
    pub fn set_bracket_style(&mut self, style: Style) {
        self.bracket_style = style;
    }

    /// Set the left padding (in characters) between the gutter and the code.
    pub fn set_left_code_padding(&mut self, char_count: usize) {
        self.left_code_padding = char_count;
    }
}

#[cfg(test)]
mod tests {
    use super::Editor;

    /// A large buffer reuses its width while typing, and rescans once the
    /// width is older than `MAX_WIDTH_STALE`; a small buffer rescans on
    /// every edit.
    #[test]
    fn max_line_width_is_lazy_only_in_large_buffers() {
        use crate::actions::Delete;
        use crate::actions::InsertText;
        use crate::code::full_text_scans;
        let line = "x".repeat(99) + "\n";
        // One line wider than the rest, first.
        let big =
            "w".repeat(200) + "\n" + &line.repeat(super::MAX_WIDTH_LAZY_BYTES / line.len() + 1);
        let mut e = Editor::new("text", &big, Vec::new()).unwrap();
        assert_eq!(e.max_line_width(), 200);
        let before = full_text_scans();
        // Typing elsewhere is measured where it happened (T858): exact, and
        // no whole-buffer pass, however long since the last one.
        let age = |e: &Editor| {
            let (w, at) = e.max_width_cache.get().unwrap();
            let old = at.checked_sub(super::MAX_WIDTH_STALE * 2).unwrap();
            e.max_width_cache.set(Some((w, old)));
        };
        age(&e);
        e.set_cursor(300);
        e.apply(InsertText {
            text: "y".to_string(),
        });
        assert_eq!(e.max_line_width(), 200, "a narrower line changed");
        e.apply(InsertText {
            text: "y".repeat(150),
        });
        assert_eq!(e.max_line_width(), 250, "that line is now the widest");
        assert_eq!(full_text_scans(), before, "no rescan for either edit");
        // Narrowing the widest line itself needs a whole-buffer pass, so a
        // fresh width is reused while typing...
        e.max_width_cache.set(
            e.max_width_cache
                .get()
                .map(|(w, _)| (w, std::time::Instant::now())),
        );
        e.apply(Delete);
        assert_eq!(
            e.max_line_width(),
            250,
            "a fresh width is reused while typing"
        );
        assert_eq!(full_text_scans(), before, "no rescan right after an edit");
        // ...until it is older than the limit: the next call rescans.
        age(&e);
        assert_eq!(e.max_line_width(), 249);
        assert_eq!(full_text_scans(), before + 1);

        let mut small = Editor::new("text", "abc\n", Vec::new()).unwrap();
        assert_eq!(small.max_line_width(), 3);
        small.set_cursor(0);
        small.apply(InsertText {
            text: "z".to_string(),
        });
        assert_eq!(small.max_line_width(), 4, "a small buffer rescans at once");
    }

    /// T658: `fold` folds the innermost open range around a line and never
    /// unfolds; `unfold` removes the innermost fold around it and never folds.
    #[test]
    fn fold_and_unfold_never_toggle() {
        let mut e = Editor::new("text", "a\nb\nc\nd\ne\n", Vec::new()).unwrap();
        e.set_fold_ranges(vec![(0, 4), (1, 3)]);
        assert!(!e.unfold(2), "nothing folded yet");
        assert!(e.fold(2), "inner range (1, 3) folds from inside it");
        assert!(e.is_line_hidden(2) && !e.is_line_hidden(4));
        assert!(e.fold(2), "the next fold is the outer range");
        assert!(e.is_line_hidden(4));
        assert!(!e.fold(2), "everything around line 2 is already folded");
        assert!(e.unfold(1), "innermost fold around line 1 is (1, 3)");
        assert!(e.is_line_hidden(4), "outer fold stays");
        assert!(e.unfold(0) && !e.has_folds());
        assert!(!e.fold(5), "no range covers line 5");
    }

    /// T638: `goto_undo_state` reaches any state in the tree, across branches,
    /// and keeps the history's current state in step with the text.
    #[test]
    fn goto_undo_state_crosses_branches() {
        let mut e = Editor::new("text", "x", Vec::new()).unwrap();
        e.set_content("a"); // 1
        e.set_content("ab"); // 2
        e.apply(crate::actions::Undo);
        e.set_content("ac"); // 3, a sibling branch of 2
        assert!(e.goto_undo_state(2));
        assert_eq!(e.get_content(), "ab");
        assert_eq!(e.code_ref().history().current(), 2);
        assert!(e.goto_undo_state(0));
        assert_eq!(e.get_content(), "x");
        assert!(e.goto_undo_state(3));
        assert_eq!(e.get_content(), "ac");
        assert!(!e.goto_undo_state(42), "no such state");
        assert_eq!(e.get_content(), "ac");
    }

    /// Time-travel is refused while a collaboration edit log is active, since
    /// jumping history would desynchronize the log from the buffer.
    #[test]
    fn goto_undo_state_refuses_while_shared() {
        let mut e = Editor::new("text", "x", Vec::new()).unwrap();
        e.set_content("y");
        e.start_edit_log();
        assert!(!e.goto_undo_state(0));
        assert_eq!(e.get_content(), "y");
    }

    #[test]
    fn a_line_the_buffer_lacks_is_refused_not_clamped() {
        let mut e = Editor::new("text", "one\ntwo\nthree", Vec::new()).unwrap();
        assert!(e.set_cursor_line(2));
        assert_eq!(e.cursor_line(), 2);
        let before = e.get_cursor();
        assert!(!e.set_cursor_line(3));
        assert!(!e.set_cursor_line(usize::MAX));
        assert_eq!(e.get_cursor(), before, "the cursor did not move");
    }
}

#[cfg(test)]
mod state_tests {
    //! Editor state accessors, decoration channels, folds, mouse mapping,
    //! scrolling and batch edits.

    use super::{CommentMark, Editor, HIGHLIGHT_CACHE_ENTRIES};
    use crate::code::{Edit, EditBatch, EditKind, EditState};
    use crate::selection::Selection;
    use ratatui_core::layout::Rect;
    use ratatui_core::style::{Color, Style};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn ed(text: &str) -> Editor {
        Editor::new("text", text, Vec::new()).unwrap()
    }

    #[test]
    fn from_rope_matches_new_and_falls_back_to_text_for_unknown_language() {
        let e = Editor::from_rope("text", ropey::Rope::from_str("abc"), Vec::new()).unwrap();
        assert_eq!(e.get_content(), "abc");
        let e = Editor::from_rope("no-such-language", ropey::Rope::from_str("abc"), Vec::new())
            .unwrap();
        assert_eq!(e.get_content(), "abc");
        let e = Editor::new("no-such-language", "x", Vec::new()).unwrap();
        assert_eq!(e.get_content(), "x");
    }

    #[test]
    fn style_setters_take_effect_in_the_render() {
        let mut e = ed("ab");
        e.show_line_numbers(false);
        e.set_left_code_padding(0);
        e.set_text_style(Style::default().fg(Color::Rgb(1, 2, 3)));
        e.set_cursor_style(Some(Style::default().bg(Color::Rgb(9, 9, 9))));
        let area = Rect::new(0, 0, 10, 2);
        let mut buf = ratatui_core::buffer::Buffer::empty(area);
        ratatui_core::widgets::Widget::render(&e, area, &mut buf);
        assert_eq!(buf[(1, 0)].fg, Color::Rgb(1, 2, 3));
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(9, 9, 9), "cursor cell");
        e.set_cursor_style(None);
        let mut buf = ratatui_core::buffer::Buffer::empty(area);
        ratatui_core::widgets::Widget::render(&e, area, &mut buf);
        assert_ne!(buf[(0, 0)].bg, Color::Rgb(9, 9, 9));
        // Selection style paints selected cells.
        e.set_selection_style(Style::default().bg(Color::Rgb(7, 7, 7)));
        e.set_selection_range(0, 1);
        let mut buf = ratatui_core::buffer::Buffer::empty(area);
        ratatui_core::widgets::Widget::render(&e, area, &mut buf);
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(7, 7, 7));
    }

    #[test]
    fn gutter_width_follows_line_numbers_and_padding() {
        let mut e = ed("a\nb");
        assert_eq!(e.gutter_width(), 5 + 2);
        e.set_left_code_padding(4);
        assert_eq!(e.gutter_width(), 9);
        e.show_line_numbers(false);
        assert_eq!(e.gutter_width(), 4);
        assert!(e.toggle_line_numbers());
        assert!(!e.toggle_line_numbers());
        e.set_relative_line_numbers(true);
        assert!(e.flags.contains(super::Flags::RELATIVE_LINE_NUMBERS));
        // More than five digits of line numbers widen the gutter.
        let big = ed(&"x\n".repeat(123_456));
        assert_eq!(big.gutter_width(), 6 + 2);
    }

    #[test]
    fn highlight_cache_is_bounded_and_rebuilds_what_it_evicted() {
        use ratatui_core::buffer::Buffer;
        use ratatui_core::widgets::Widget;
        // Scrolling through a long file without editing used to keep one
        // entry per scroll position until the next edit (T830).
        let src = "fn f() {}\n".repeat(2_000);
        let mut e = Editor::new("rust", &src, vec![("keyword", "ff0000")]).unwrap();
        let area = Rect::new(0, 0, 60, 20);
        for top in 0..2_000 {
            e.set_offset_y(top);
            let mut buf = Buffer::empty(area);
            (&e).render(area, &mut buf);
        }
        let held = e.highlights_cache.borrow().len();
        eprintln!("highlight cache after scrolling 2,000 positions: {held} entries");
        assert!(held <= HIGHLIGHT_CACHE_ENTRIES, "{held}");
        // An entry evicted long ago is recomputed to the same answer.
        let fresh = Editor::new("rust", &src, vec![("keyword", "ff0000")]).unwrap();
        let first_line = src.find('\n').unwrap();
        let want = fresh.highlight_interval(0, first_line, &fresh.theme);
        assert_eq!(e.highlight_interval(0, first_line, &e.theme), want);
        assert_ne!(want.len(), 0);
    }

    #[test]
    fn highlight_cache_evicts_the_least_recently_used_range() {
        let e = Editor::new("rust", "fn main() {}\n", vec![("keyword", "ff0000")]).unwrap();
        let hot = e.highlight_interval(0, 2, &e.theme);
        for i in 0..HIGHLIGHT_CACHE_ENTRIES * 2 {
            // Keep the hot range in use while cold ones stream past it.
            assert_eq!(e.highlight_interval(0, 2, &e.theme), hot);
            let _ = e.highlight_interval(3, 4 + i, &e.theme);
            assert!(e.highlights_cache.borrow().len() <= HIGHLIGHT_CACHE_ENTRIES);
        }
        let mut cache = e.highlights_cache.borrow_mut();
        assert_eq!(cache.len(), HIGHLIGHT_CACHE_ENTRIES);
        assert!(
            cache.get((0, 2)).is_some(),
            "the range used every frame stays"
        );
        assert!(
            cache.get((3, 4)).is_none(),
            "the oldest cold range went first"
        );
    }

    #[test]
    fn org_markup_takes_a_given_color_instead_of_the_dim_attribute() {
        // With no `org.markup` entry, markup is the comment color dimmed by
        // the terminal (whose contrast no theme controls)...
        let src = "#+title: Notes";
        let mut e = Editor::new("org", src, vec![("comment", "808080")]).unwrap();
        let markup = |e: &Editor| {
            let spans = e.highlight_interval(0, src.len(), &e.theme);
            spans
                .into_iter()
                .find(|&(s, _, _)| s == 0)
                .map(|(_, _, style)| style)
                .expect("a #+ keyword line is markup")
        };
        assert!(
            markup(&e)
                .add_modifier
                .contains(ratatui_core::style::Modifier::DIM)
        );
        // ...while a theme's dim color, passed as `org.markup`, is used as is:
        // a known color, no dim attribute (High Contrast keeps 7:1).
        e.set_syntax_theme(&[("comment", "808080"), ("org.markup", "bebebe")]);
        let style = markup(&e);
        assert_eq!(style.fg, Some(Color::Rgb(0xbe, 0xbe, 0xbe)));
        assert!(
            !style
                .add_modifier
                .contains(ratatui_core::style::Modifier::DIM),
            "{style:?}"
        );
    }

    #[test]
    fn set_syntax_theme_replaces_theme_and_clears_the_cache() {
        let mut e = Editor::new("rust", "fn main() {}", vec![("keyword", "ff0000")]).unwrap();
        let first = e.highlight_interval(0, 12, &e.theme);
        // The cached answer is returned for the same range.
        assert_eq!(first, e.highlight_interval(0, 12, &e.theme));
        e.set_syntax_theme(&[("keyword", "00ff00")]);
        assert!(e.highlights_cache.borrow().is_empty());
        let second = e.highlight_interval(0, 12, &e.theme);
        assert_ne!(second.len(), 0);
        assert_ne!(first, second, "new colours are used");
        e.reset_highlight_cache();
        assert!(e.highlights_cache.borrow().is_empty());
    }

    #[test]
    fn set_cursor_clamps_to_the_buffer_and_selection_range_orders() {
        let mut e = ed("ab\ncd");
        e.set_cursor(99);
        assert_eq!(e.get_cursor(), 5);
        e.set_selection_range(4, 1);
        assert_eq!(e.get_cursor(), 1);
        assert_eq!(e.selection_span(), Some((1, 4)));
        assert_eq!(e.get_selection_text().as_deref(), Some("b\nc"));
        e.set_selection_range(2, 2);
        assert_eq!(e.selection_span(), None);
        assert_eq!(e.get_selection_text(), None);
        e.set_selection(Some(Selection::new(1, 1)));
        assert_eq!(e.selection_span(), None);
        assert_eq!(e.get_selection_text(), None);
        assert!(e.set_cursor_line(1));
        assert_eq!((e.get_cursor(), e.cursor_line()), (3, 1));
        assert!(!e.set_cursor_line(9));
        assert_eq!(e.get_cursor(), 3);
    }

    #[test]
    fn scrolling_is_bounded_by_the_buffer() {
        let body = "x\n".repeat(20); // 21 lines
        let mut e = ed(&body);
        e.scroll_up();
        assert_eq!(e.get_offset_y(), 0);
        for _ in 0..50 {
            e.scroll_down(5);
        }
        assert_eq!(e.get_offset_y(), 16);
        assert_eq!(e.top_line(), 16);
        e.scroll_up();
        assert_eq!(e.get_offset_y(), 15);
        e.set_offset_x(7);
        assert_eq!(e.get_offset_x(), 7);
        // With code lenses the bound is the last text row reaching the view.
        let mut e = ed("a\nb\nc\nd\n");
        e.set_code_lenses(vec![(0, "L".into())]);
        e.scroll_down(2);
        assert_eq!(e.get_offset_y(), 1);
    }

    #[test]
    fn focus_scrolls_the_cursor_into_view() {
        let area = Rect::new(0, 0, 30, 5);
        let mut e = ed(&"line\n".repeat(30));
        e.set_cursor(e.code_ref().line_to_char(20));
        e.focus(&area);
        assert_eq!(e.get_offset_y(), 16, "cursor on the bottom row");
        e.set_cursor(0);
        e.focus(&area);
        assert_eq!(e.get_offset_y(), 0);
        // Horizontal: a far-right cursor scrolls, and returning scrolls back.
        let mut e = ed(&"x".repeat(100));
        e.set_cursor(80);
        e.focus(&area);
        assert!(e.get_offset_x() > 0);
        e.set_cursor(0);
        e.focus(&area);
        assert_eq!(e.get_offset_x(), 0);
        // Folds / fillers / lenses: the cursor's text row ends up in view.
        let mut e = ed(&"line\n".repeat(30));
        e.set_code_lenses((0..30).map(|l| (l, "lens".to_string())).collect());
        e.set_cursor(e.code_ref().line_to_char(4));
        e.focus(&area);
        let (_, y) = e.get_visible_cursor(&area).expect("cursor visible");
        assert!(y < 5);
        // Soft wrap: vertical only, offset_x forced to 0.
        let mut e = ed(&"word ".repeat(60));
        e.set_soft_wrap(true);
        e.set_offset_x(5);
        e.focus(&area);
        assert_eq!(e.get_offset_x(), 0);
        let mut e = ed(&"line\n".repeat(30));
        e.set_soft_wrap(true);
        e.set_cursor(e.code_ref().line_to_char(20));
        e.focus(&area);
        assert!(e.get_offset_y() > 0 && e.get_offset_y() <= 20);
        e.set_cursor(0);
        e.focus(&area);
        assert_eq!(e.get_offset_y(), 0);
    }

    #[test]
    fn mouse_down_and_drag_snap_by_character_word_and_line() {
        let mut e = ed("hello world\nsecond line");
        e.handle_mouse_down(7);
        assert_eq!(e.selection_span(), None);
        e.handle_mouse_drag(9);
        assert_eq!(e.selection_span(), Some((7, 9)));
        // A double click selects the word, and dragging snaps by words.
        let mut e = ed("hello world again");
        e.handle_mouse_down(1);
        e.handle_mouse_down(1);
        assert_eq!(e.selection_span(), Some((0, 5)));
        e.handle_mouse_drag(8);
        assert_eq!(e.selection_span(), Some((0, 11)));
        e.handle_mouse_drag(1);
        assert_eq!(e.selection_span(), Some((0, 5)));
        let mut e = ed("hello world again");
        e.handle_mouse_down(14);
        e.handle_mouse_down(14);
        e.handle_mouse_drag(2);
        assert_eq!(e.selection_span(), Some((0, 17)));
        // A triple click selects the line, and dragging snaps by lines.
        let mut e = ed("one\ntwo\nthree");
        e.handle_mouse_down(5);
        e.handle_mouse_down(5);
        e.handle_mouse_down(5);
        assert_eq!(e.selection_span(), Some((4, 8)));
        e.handle_mouse_drag(10);
        assert_eq!(e.selection_span(), Some((4, 13)));
        e.handle_mouse_drag(1);
        assert_eq!(e.selection_span(), Some((0, 8)));
        e.handle_mouse_drag(5);
        assert_eq!(e.selection_span(), Some((4, 8)));
    }

    #[test]
    fn cursor_from_mouse_maps_cells_to_offsets() {
        let area = Rect::new(2, 1, 30, 5);
        let mut e = ed("abc\n\u{4e2d}\u{6587}x\n\tz");
        let g = u16::try_from(e.gutter_width()).unwrap();
        let at = |e: &Editor, x: u16, y: u16| e.cursor_from_mouse(x, y, &area);
        // Outside: above, below, left of the text.
        assert_eq!(at(&e, 2 + g, 0), None);
        assert_eq!(at(&e, 2 + g, 6), None);
        assert_eq!(at(&e, 1 + g, 1), None);
        assert_eq!(at(&e, 2 + g + 1, 1), Some(1));
        // Past the end of a line clamps to the line end (before the newline).
        assert_eq!(at(&e, 2 + g + 20, 1), Some(3));
        // A double-width char occupies two cells.
        assert_eq!(at(&e, 2 + g, 2), Some(4));
        assert_eq!(at(&e, 2 + g + 2, 2), Some(5));
        assert_eq!(at(&e, 2 + g + 4, 2), Some(6));
        // A row past the last line.
        assert_eq!(at(&e, 2 + g, 5), None);
        // Horizontal scroll shifts the mapping.
        e.set_offset_x(1);
        assert_eq!(at(&e, 2 + g, 1), Some(1));
    }

    #[test]
    fn cursor_from_mouse_in_soft_wrap_and_with_lens_rows() {
        let area = Rect::new(0, 0, 12, 6);
        let mut e = ed(&"abcdefghij".repeat(3));
        e.set_soft_wrap(true);
        let g = u16::try_from(e.gutter_width()).unwrap();
        // 12 - 7 = 5 text columns per visual row.
        assert_eq!(e.cursor_from_mouse(g, 0, &area), Some(0));
        assert_eq!(e.cursor_from_mouse(g + 2, 1, &area), Some(7));
        assert_eq!(e.cursor_from_mouse(g, 20, &area), None);
        // The last visual row of the third segment.
        assert_eq!(e.cursor_from_mouse(g, 5, &area), Some(25));
        // A row past the wrapped text (the buffer has only six visual rows).
        let tall = Rect::new(0, 0, 12, 9);
        assert_eq!(e.cursor_from_mouse(g, 8, &tall), None);
        // A lens row maps to the start of the line it annotates (wrapped mode).
        let mut e = ed("abc\ndef");
        e.set_soft_wrap(true);
        e.set_code_lenses(vec![(1, "lens".into())]);
        let g = u16::try_from(e.gutter_width()).unwrap();
        assert_eq!(e.cursor_from_mouse(g + 1, 1, &area), Some(4));
        // Tabs count as one cell when wrapped.
        let mut e = ed("\t\tab");
        e.set_soft_wrap(true);
        let g = u16::try_from(e.gutter_width()).unwrap();
        assert_eq!(e.cursor_from_mouse(g + 2, 0, &area), Some(2));
    }

    #[test]
    fn selection_anchor_and_extend_selection() {
        let mut e = ed("abcdef");
        assert_eq!(e.selection_anchor(), 0);
        e.set_cursor(2);
        e.extend_selection(4);
        assert_eq!(e.selection_span(), Some((2, 4)));
        e.set_cursor(4);
        assert_eq!(e.selection_anchor(), 2);
        e.set_cursor(2);
        assert_eq!(e.selection_anchor(), 4);
        e.clear_selection();
        assert_eq!(e.selection_span(), None);
    }

    #[test]
    fn set_content_replaces_everything_as_one_undo_step_and_clamps_state() {
        let mut e = ed("hello world");
        e.set_cursor(8);
        e.set_selection_range(2, 8);
        e.add_caret_at(10);
        e.set_content("hi");
        assert_eq!(e.get_content(), "hi");
        assert!(e.get_cursor() <= 2);
        assert!(e.selection_span().is_none_or(|(_, b)| b <= 2));
        assert!(e.caret_positions().iter().all(|&p| p <= 2));
        e.undo();
        assert_eq!(e.get_content(), "hello world");
        e.redo();
        assert_eq!(e.get_content(), "hi");
    }

    #[test]
    fn apply_batch_applies_edits_and_records_state() {
        let mut e = ed("abcdef");
        let batch = EditBatch {
            edits: vec![
                Edit {
                    kind: EditKind::Remove {
                        offset: 1,
                        text: "bc".into(),
                    },
                },
                Edit {
                    kind: EditKind::Insert {
                        offset: 0,
                        text: "XY".into(),
                    },
                },
            ],
            state_before: Some(EditState {
                offset: 3,
                selection: None,
            }),
            state_after: Some(EditState {
                offset: 2,
                selection: None,
            }),
        };
        e.apply_batch(&batch);
        assert_eq!(e.get_content(), "XYadef");
        e.undo();
        assert_eq!(e.get_content(), "abcdef");
        assert_eq!(e.get_cursor(), 3);
        e.redo();
        assert_eq!(e.get_content(), "XYadef");
        assert_eq!(e.get_cursor(), 2);
        // Without state the batch still applies.
        e.apply_batch(&EditBatch {
            edits: vec![Edit {
                kind: EditKind::Insert {
                    offset: 0,
                    text: "-".into(),
                },
            }],
            state_before: None,
            state_after: None,
        });
        assert_eq!(e.get_content(), "-XYadef");
    }

    #[test]
    fn mark_channels_set_get_and_clear() {
        let mut e = ed("hello");
        assert!(!e.has_marks());
        e.set_marks(vec![(0, 2, "#ff0000")]);
        assert!(e.has_marks());
        assert_eq!(e.marks(), Some(&vec![(0, 2, Color::Rgb(255, 0, 0))]));
        assert_eq!(e.get_marks().map(Vec::len), Some(1));
        e.remove_marks();
        assert!(!e.has_marks());

        assert!(e.spell_marks().is_none());
        e.set_spell_marks(vec![(0, 1)]);
        assert_eq!(e.spell_marks(), Some(&vec![(0, 1)]));
        e.set_spell_marks(vec![]);
        assert!(e.spell_marks().is_none());
        e.set_spell_marks(vec![(1, 2)]);
        e.clear_spell_marks();
        assert!(e.spell_marks().is_none());

        e.set_word_marks(vec![(0, 1)]);
        assert_eq!(e.word_marks(), Some(&vec![(0, 1)]));
        e.set_word_marks(vec![]);
        assert!(e.word_marks().is_none());

        e.set_diagnostic_marks(vec![(0, 1, Color::Red)]);
        assert_eq!(e.diagnostic_marks().map(Vec::len), Some(1));
        e.clear_diagnostic_marks();
        assert!(e.diagnostic_marks().is_none());
        e.set_diagnostic_marks(vec![]);
        assert!(e.diagnostic_marks().is_none());

        e.set_gutter_marks(vec![(2, "#00ff00")]);
        assert_eq!(e.gutter_marks(), Some(&vec![(2, Color::Rgb(0, 255, 0))]));
        e.clear_gutter_marks();
        assert!(e.gutter_marks().is_none());
        e.set_gutter_marks(vec![]);
        assert!(e.gutter_marks().is_none());
    }

    #[test]
    fn filler_rows_merge_sort_and_drive_display_rows() {
        let mut e = ed("a\nb\nc\nd");
        e.set_filler_rows(vec![(2, 1), (0, 0), (1, 2), (2, 3)]);
        assert_eq!(e.filler_rows(), &[(1, 2), (2, 4)]);
        assert_eq!(e.filler_before(0), 0);
        assert_eq!(e.filler_before(1), 2);
        assert_eq!(e.filler_before(2), 4);
        assert_eq!(e.filler_before(3), 0);
        // Line 3 sits after: line0 (1) + 2 fillers + line1 (1) + 4 fillers + line2 (1).
        assert_eq!(e.display_row(3), 9);
        assert_eq!(e.display_row(0), 0);
        e.set_offset_y(2);
        assert_eq!(e.display_row(1), 0, "above the top line");
        // Hidden (folded) lines take no row.
        e.set_offset_y(0);
        e.set_fold_ranges(vec![(1, 2)]);
        assert!(e.fold(1));
        assert_eq!(e.display_row(3), 1 + 2 + 1);
        // Soft wrap ignores fillers.
        e.set_soft_wrap(true);
        assert_eq!(e.filler_before(1), 0);
        e.set_soft_wrap(false);
        e.clear_filler_rows();
        assert_eq!(e.filler_rows().len(), 0);
        assert_eq!(e.filler_before(1), 0);
    }

    #[test]
    fn comment_marks_are_sorted_with_open_winning() {
        let mut e = ed("a\nb\nc");
        e.set_comment_marks(vec![
            (2, CommentMark::Resolved),
            (0, CommentMark::Resolved),
            (0, CommentMark::Open),
        ]);
        assert_eq!(e.comment_mark(0), Some(CommentMark::Open));
        assert_eq!(e.comment_mark(1), None);
        assert_eq!(e.comment_marks().len(), 2);
    }

    #[test]
    fn folds_toggle_fold_unfold_and_move_the_cursor_out() {
        let mut e = ed("a\n b\n c\nd\ne\n f\ng");
        e.set_fold_ranges(vec![(0, 2), (4, 5), (3, 3)]);
        assert_eq!(e.fold_marker(0), Some(false));
        assert_eq!(e.fold_marker(3), None, "empty range is not foldable");
        assert_eq!(e.fold_marker(6), None);
        assert!(!e.has_folds());
        e.set_cursor(e.code_ref().line_to_char(1));
        assert!(e.toggle_fold(0));
        assert_eq!(e.fold_marker(0), Some(true));
        assert!(e.is_line_hidden(1) && e.is_line_hidden(2) && !e.is_line_hidden(3));
        assert_eq!(e.cursor_line(), 0, "cursor leaves the hidden region");
        assert!(e.toggle_fold(0), "toggling again unfolds");
        assert!(!e.has_folds());
        assert!(!e.toggle_fold(6), "no range starts there");
        // `fold` picks the innermost range containing the line; never unfolds.
        e.set_fold_ranges(vec![(0, 6), (1, 2)]);
        assert!(e.fold(1));
        assert!(e.folds.contains(&(1, 2)));
        assert!(e.fold(1), "the enclosing range folds next");
        assert!(!e.fold(1), "everything containing the line is folded");
        assert!(!e.fold(99));
        assert!(e.unfold(2), "innermost first");
        assert_eq!(e.folds, vec![(0, 6)]);
        assert!(e.unfold(2));
        assert!(!e.unfold(2));
        // fold_all / unfold_all.
        e.set_fold_ranges(vec![(0, 2), (4, 5), (3, 3)]);
        e.fold_all();
        assert_eq!(e.folds, vec![(0, 2), (4, 5)]);
        e.unfold_all();
        assert!(!e.has_folds());
        // Re-reporting ranges drops folds no longer offered.
        e.fold_all();
        e.set_fold_ranges(vec![(0, 2)]);
        assert_eq!(e.folds, vec![(0, 2)]);
        // Manual folds.
        assert!(!e.toggle_manual_fold(3, 3));
        e.unfold_all();
        e.set_cursor(e.code_ref().line_to_char(5));
        assert!(e.toggle_manual_fold(4, 6));
        assert_eq!(e.cursor_line(), 4);
        assert!(e.toggle_manual_fold(4, 6));
        assert!(!e.has_folds());
        // `fold` also moves a hidden cursor out.
        e.set_fold_ranges(vec![(0, 2)]);
        e.set_cursor(e.code_ref().line_to_char(2));
        assert!(e.fold(2));
        assert_eq!(e.cursor_line(), 0);
    }

    #[test]
    fn small_accessors() {
        let mut e = Editor::new("rust", "fn x() {}\r\nlet a;\r\n", Vec::new()).unwrap();
        assert_eq!(e.language(), "rust");
        assert_eq!(e.line_ending(), "CRLF");
        assert_eq!(e.comment_prefix(), "//");
        assert_eq!(e.char_text(3, 4), "x");
        assert_eq!(e.word_at(3), Some((3, 4, "x".to_string())));
        assert_eq!(e.word_at(5), None);
        assert!(!e.has_inlay_hints());
        e.set_inlay_hints(vec![(0, 1, "h".into())]);
        assert!(e.has_inlay_hints());
        let r0 = e.revision();
        e.insert_str_action("z");
        assert!(e.revision() > r0);
        assert!(e.comment_string_ranges().iter().all(|r| r.0 <= r.1));
        e.set_rainbow_brackets(true);
        assert!(e.flags.contains(super::Flags::RAINBOW_BRACKETS));
        e.set_eol_note(Some((0, "note".into())));
        e.set_breakpoints(vec![1]);
        e.set_debug_line(Some(0));
        e.show_whitespace(true);
        assert!(e.toggle_whitespace() ^ true);
        assert!(e.toggle_soft_wrap());
        assert!(e.soft_wrap_enabled());
        assert!(!e.toggle_soft_wrap());
        e.set_whitespace_style(Style::default());
        e.set_bracket_style(Style::default());
        e.set_indent(Some("\t".into()));
        e.set_indent(None);
        assert!(!e.parse_pending());
        assert!(!e.poll_parse());
        assert!(!e.switch_undo_branch());
    }

    #[test]
    fn clipboard_falls_back_to_the_in_memory_copy() {
        let _g = crate::editor_input::tests_support::CLIP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut e = ed("");
        e.copy_to_clipboard("round trip");
        assert_eq!(e.get_clipboard().unwrap(), "round trip");
        // paste_text: empty is a no-op; text replaces a selection; multi-caret
        // routes to multi_paste.
        let mut e = ed("abcd");
        e.paste_text("");
        assert_eq!(e.get_content(), "abcd");
        e.set_selection_range(1, 3);
        e.paste_text("XY");
        assert_eq!(e.get_content(), "aXYd");
        assert_eq!(e.get_cursor(), 3);
        e.undo();
        assert_eq!(e.get_content(), "abcd");
        let mut e = ed("a\nb");
        e.set_cursor(0);
        e.add_caret_at(2);
        e.paste_text("1\n2");
        assert_eq!(e.get_content(), "1a\n2b");
    }

    #[test]
    fn visible_cursor_is_none_when_scrolled_away() {
        let area = Rect::new(0, 0, 30, 4);
        let mut e = ed(&"line\n".repeat(20));
        let g = u16::try_from(e.gutter_width()).unwrap();
        assert_eq!(e.get_visible_cursor(&area), Some((g, 0)));
        e.set_cursor(e.code_ref().line_to_char(10));
        assert_eq!(e.get_visible_cursor(&area), None);
        e.set_offset_y(9);
        assert_eq!(e.get_visible_cursor(&area), Some((g, 1)));
        // A horizontally scrolled cursor shifts left by the offset's width.
        let mut e = ed("abcdef");
        e.set_cursor(4);
        e.set_offset_x(2);
        assert_eq!(e.get_visible_cursor(&area), Some((g + 2, 0)));
    }

    #[test]
    fn goto_undo_state_walks_the_history_tree() {
        let mut e = ed("");
        e.insert_str_action("a");
        e.insert_str_action("b");
        let tip = e.code_ref().history().current();
        e.undo();
        e.undo();
        let root = e.code_ref().history().current();
        assert!(e.goto_undo_state(tip));
        assert_eq!(e.get_content(), "ab");
        assert!(e.goto_undo_state(root));
        assert_eq!(e.get_content(), "");
        assert!(!e.goto_undo_state(9999), "not a live state");
    }

    #[test]
    fn max_line_width_tracks_the_longest_line() {
        let mut e = ed("ab\nabcde\nabc");
        assert_eq!(e.max_line_width(), 5);
        e.insert_str_action("zzzzzzzz");
        assert_eq!(e.max_line_width(), 10);
    }

    #[test]
    fn line_number_style_and_change_callback_take_effect() {
        let mut e = ed("a\nb");
        e.set_line_number_style(Style::default().fg(Color::Rgb(5, 6, 7)));
        let area = Rect::new(0, 0, 12, 2);
        let mut buf = ratatui_core::buffer::Buffer::empty(area);
        ratatui_core::widgets::Widget::render(&e, area, &mut buf);
        assert_eq!(buf[(4, 0)].symbol(), "1");
        assert_eq!(buf[(4, 0)].fg, Color::Rgb(5, 6, 7));

        let seen: Rc<RefCell<usize>> = Rc::default();
        let sink = Rc::clone(&seen);
        e.set_change_callback(Box::new(move |changes| {
            *sink.borrow_mut() += changes.len();
        }));
        e.insert_str_action("zz");
        assert_eq!(*seen.borrow(), 1, "one insert reported");
    }

    #[test]
    fn fit_cursor_clamps_into_the_line_and_the_buffer() {
        // The line length counts a `\r`, so the offset between the `\r` and the
        // `\n` of a CRLF line is a valid cursor position.
        let mut e = ed("ab\r\ncd");
        e.set_cursor(3);
        assert_eq!(e.get_cursor(), 3);
        e.set_cursor(4);
        assert_eq!(e.get_cursor(), 4, "the start of the next line");
        e.set_cursor(99);
        assert_eq!(e.get_cursor(), 6, "clamped to the buffer end");
    }

    #[test]
    fn visible_cursor_is_none_past_the_right_edge() {
        let area = Rect::new(0, 0, 12, 2);
        let mut e = ed(&"x".repeat(50));
        e.set_cursor(40);
        assert_eq!(e.get_visible_cursor(&area), None);
        // Focus scrolls it back into view.
        e.focus(&area);
        assert!(e.get_visible_cursor(&area).is_some());
    }

    #[test]
    fn a_background_parse_is_polled_in_and_reported_once() {
        let big = "fn f() { let x = 1; }\n".repeat(3000);
        let mut e = Editor::new("rust", &big, Vec::new()).unwrap();
        assert!(e.parse_pending());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut installed = false;
        while std::time::Instant::now() < deadline {
            if e.poll_parse() {
                installed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(installed, "the parse tree arrived");
        assert!(!e.parse_pending());
        assert!(!e.poll_parse(), "nothing further to install");
    }

    #[test]
    fn click_below_the_last_line_and_triple_click_clamp() {
        let area = Rect::new(0, 0, 30, 10);
        let e = ed("ab");
        let g = u16::try_from(e.gutter_width()).unwrap();
        // The row after the last line is not part of the text.
        assert_eq!(e.cursor_from_mouse(g, 1, &area), None);
        // Clicking past the end of a line lands at its end, before the newline.
        let e = ed("ab\ncd");
        assert_eq!(e.cursor_from_mouse(g + 10, 0, &area), Some(2));
        assert_eq!(e.cursor_from_mouse(g + 10, 1, &area), Some(5));
        // `fit_cursor` clamps a cursor landing on `\r\n` onto the line end.
        let mut crlf = ed("a\r\nb");
        crlf.set_cursor(2);
        assert!(crlf.get_cursor() <= 2);
        // `goto_undo_state` on an unknown seq returns false without altering text.
        assert!(!crlf.goto_undo_state(999_999));

        // Clicking a trailing diff filler row (after the last real line) returns None.
        let mut with_filler = ed("ab");
        with_filler.set_filler_rows(vec![(1, 1)]);
        assert_eq!(with_filler.cursor_from_mouse(g, 1, &area), None);

        // Invalid custom highlight query falls back cleanly to plain text.
        #[cfg(feature = "lang-rust")]
        {
            let mut bad = std::collections::HashMap::new();
            bad.insert("rust".to_string(), "((not_a_valid_node".to_string());
            let fallback =
                Editor::new_with_highlights("rust", "fn main() {}", Vec::new(), Some(bad)).unwrap();
            assert_eq!(fallback.get_content(), "fn main() {}");
        }

        // `from_rope` falls back to `"text"` when given an unknown language name.
        let from_rope_ed = Editor::from_rope(
            "nonexistent-lang-l4",
            ropey::Rope::from_str("hi"),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(from_rope_ed.get_content(), "hi");
    }
}

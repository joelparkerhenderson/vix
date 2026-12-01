//! Code lenses (T726): one dimmed, virtual row drawn *above* a line, holding
//! that line's lens titles (`▸ Run | 3 references`). A lens row is not buffer
//! text: the cursor, selections, line numbers and every buffer coordinate are
//! unchanged; only the mapping between logical lines and screen rows grows a
//! row per lensed, visible line. That mapping lives here ([`Editor::view_rows`]
//! for the classic no-wrap view, `wrap.rs`'s `visual_rows` for soft wrap) so
//! every render layer, the cursor scroll and mouse hit-testing agree on it.
//!
//! The same no-wrap layout also carries the other virtual rows: folded-away
//! lines are skipped and blank *filler* rows (T671, used to line up side-by-side
//! diffs) are inserted; see [`ViewRow`]. Soft-wrap mode builds its own layout
//! in `wrap.rs`, which handles lens rows but not fillers
//! ([`Editor::filler_before`] is `0` there) and does not consult folds.
//! See `crates/vix-editor-core/spec/index.md`.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;

use crate::editor::{Editor, Flags};

/// One screen row of the no-wrap view. A view is a `Vec<ViewRow>` top to
/// bottom; for a lensed line the order is filler rows, then its lens row, then
/// its text row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewRow {
    /// The virtual lens row above logical line `.0`.
    Lens(usize),
    /// A virtual blank filler row (T671) before logical line `.0` (which may
    /// be the line count, for fillers after the last line).
    Filler(usize),
    /// Logical line `.0`'s own text.
    Text(usize),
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

impl Editor {
    /// Set the code lenses to draw: `(line, label)`, 0-based lines. Labels on
    /// the same line are joined with ` | ` into one row; the list is kept
    /// sorted by line. An empty list removes every lens row.
    pub fn set_code_lenses(&mut self, lenses: Vec<(usize, String)>) {
        let mut lenses = lenses;
        // Stable sort: labels on one line keep the caller's order when merged
        // below. The result stays sorted because `code_lens_at` binary-searches.
        lenses.sort_by_key(|l| l.0);
        let mut merged: Vec<(usize, String)> = Vec::with_capacity(lenses.len());
        for (line, label) in lenses {
            // An empty label would draw an empty row; drop it.
            if label.is_empty() {
                continue;
            }
            match merged.last_mut() {
                Some((l, text)) if *l == line => {
                    text.push_str(" | ");
                    text.push_str(&label);
                }
                _ => merged.push((line, label)),
            }
        }
        self.code_lenses = merged;
    }

    /// Remove every code lens row.
    pub fn clear_code_lenses(&mut self) {
        self.code_lenses.clear();
    }

    /// Whether any code lens is set.
    #[must_use]
    pub fn has_code_lenses(&self) -> bool {
        !self.code_lenses.is_empty()
    }

    /// The lens label drawn above `line`, if any.
    #[must_use]
    pub fn code_lens_at(&self, line: usize) -> Option<&str> {
        let i = self.code_lenses.binary_search_by_key(&line, |l| l.0).ok()?;
        self.code_lenses.get(i).map(|lens| lens.1.as_str())
    }

    /// Whether a lens row is drawn above `line` (it has a lens and the line
    /// still exists: lenses can go stale after an edit until refreshed).
    pub(crate) fn lens_row_above(&self, line: usize) -> bool {
        line < self.code.len_lines() && self.code_lens_at(line).is_some()
    }

    /// The no-wrap layout: up to `max_rows` screen rows from the top of the
    /// view, skipping folded-away lines and inserting a lens row before each
    /// visible lensed line.
    ///
    /// Folding hides a fold's body lines but not the header, and fillers sit
    /// before the line they precede even when that line is the first visible
    /// one. `max_rows` caps the work to roughly one screenful.
    pub(crate) fn view_rows(&self, max_rows: usize) -> Vec<ViewRow> {
        let total = self.code.len_lines();
        // At most one text row plus one lens row per line, so `2 * total`
        // bounds the allocation when the view is taller than the buffer.
        let mut rows = Vec::new();
        let mut line = self.offset_y;
        while line < total && rows.len() < max_rows {
            if !self.is_line_hidden(line) {
                for _ in 0..self.filler_before(line) {
                    if rows.len() >= max_rows {
                        return rows;
                    }
                    rows.push(ViewRow::Filler(line));
                }
                if rows.len() >= max_rows {
                    break;
                }
                if self.lens_row_above(line) {
                    rows.push(ViewRow::Lens(line));
                    if rows.len() >= max_rows {
                        break;
                    }
                }
                rows.push(ViewRow::Text(line));
            }
            line = add_or(line, 1, usize::MAX);
        }
        if line >= total {
            // Filler rows after the last line (the other side ends with more).
            for _ in 0..self.filler_before(total) {
                if rows.len() >= max_rows {
                    break;
                }
                rows.push(ViewRow::Filler(total));
            }
        }
        rows
    }

    /// `(screen row, line)` for each text row of the no-wrap layout, top to
    /// bottom, up to `max_rows` screen rows.
    pub(crate) fn text_rows(&self, max_rows: usize) -> Vec<(usize, usize)> {
        self.view_rows(max_rows)
            .into_iter()
            .enumerate()
            .filter_map(|(row, r)| match r {
                ViewRow::Text(line) => Some((row, line)),
                ViewRow::Lens(_) | ViewRow::Filler(_) => None,
            })
            .collect()
    }

    /// In the no-wrap layout, how many screen rows below the top of the view
    /// `line`'s text sits (folds and lens rows counted), or `None` when the
    /// line is above the view or folded away. Unbounded: the caller compares
    /// it with the view height.
    pub(crate) fn rows_to_text(&self, line: usize) -> Option<usize> {
        if line < self.offset_y || line >= self.code.len_lines().max(1) {
            return None;
        }
        // Fast path: with no virtual rows or folds, rows map 1:1 to lines.
        if !self.has_folds() && self.code_lenses.is_empty() && self.fillers.is_empty() {
            return Some(sub_or(line, self.offset_y, 0));
        }
        if self.is_line_hidden(line) {
            return None;
        }
        let rows = if self.has_folds() || !self.fillers.is_empty() {
            (self.offset_y..line)
                .filter(|&l| !self.is_line_hidden(l))
                .map(|l| {
                    add_or(
                        add_or(1, usize::from(self.lens_row_above(l)), usize::MAX),
                        self.filler_before(l),
                        usize::MAX,
                    )
                })
                .fold(0, |total, n| add_or(total, n, usize::MAX))
        } else {
            // Only lenses (sorted by line): count those in
            // `[offset_y, line)` by binary search instead of walking lines.
            let lo = self.code_lenses.partition_point(|l| l.0 < self.offset_y);
            let hi = self.code_lenses.partition_point(|l| l.0 < line);
            add_or(
                sub_or(line, self.offset_y, 0),
                sub_or(hi, lo, 0),
                usize::MAX,
            )
        };
        Some(add_or(
            add_or(rows, usize::from(self.lens_row_above(line)), usize::MAX),
            self.filler_before(line),
            usize::MAX,
        ))
    }

    /// The row (0-based, within a view of `area`'s size) where `line`'s text
    /// is drawn, or `None` when it is scrolled out of view or folded away.
    /// Accounts for folds and lens rows; in soft-wrap mode it is the line's
    /// first visual row. Hosts use it to anchor overlays (popups, jump
    /// labels) to a line.
    #[must_use]
    pub fn text_screen_row(&self, line: usize, area: Rect) -> Option<usize> {
        let height = usize::from(area.height);
        if self.flags.contains(Flags::SOFT_WRAP) {
            let text_width = sub_or(usize::from(area.width), self.get_line_number_width(), 0);
            return self
                .visual_rows(text_width, height)
                .iter()
                .position(|r| !r.lens && r.line == line);
        }
        self.rows_to_text(line).filter(|&r| r < height)
    }

    /// Draw the lens row above `line` at screen row `y`: the label, dimmed
    /// like inlay hints, indented to the line's own indentation and clipped
    /// to the view. The gutter stays blank.
    pub(crate) fn draw_lens_row(
        &self,
        buf: &mut Buffer,
        line: usize,
        text_x: u16,
        right: u16,
        y: u16,
    ) {
        let Some(label) = self.code_lens_at(line) else {
            return;
        };
        if text_x >= right {
            return;
        }
        let start = self.code.line_to_char(line);
        let len = self.code.line_len(line);
        let indent: usize = self
            .code
            .char_slice(start, add_or(start, len, usize::MAX))
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .count();
        // Follow horizontal scroll so the label stays above its line's text.
        let indent = sub_or(indent, self.offset_x, 0);
        // A column past the top of `u16` is past the right edge: nothing to draw.
        let Some(x) = text_x.checked_add(u16::try_from(indent).unwrap_or(u16::MAX)) else {
            return;
        };
        let Some(room) = right.checked_sub(x).filter(|room| *room > 0) else {
            return;
        };
        let width = usize::from(room);
        buf.set_stringn(x, y, label, width, self.whitespace_style);
    }
}

#[cfg(test)]
mod tests {
    use super::ViewRow;
    use crate::editor::Editor;
    use ratatui_core::buffer::Buffer;
    use ratatui_core::layout::Rect;
    use ratatui_core::widgets::Widget;

    fn editor(text: &str) -> Editor {
        let mut ed = Editor::new("text", text, Vec::new()).unwrap();
        ed.show_line_numbers(false);
        ed.set_left_code_padding(0);
        ed
    }

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn same_line_lenses_merge_and_sort() {
        let mut ed = editor("a\nb\nc\n");
        ed.set_code_lenses(vec![
            (2, "Run".into()),
            (0, "1 reference".into()),
            (2, "Debug".into()),
        ]);
        assert_eq!(ed.code_lens_at(0), Some("1 reference"));
        assert_eq!(ed.code_lens_at(1), None);
        assert_eq!(ed.code_lens_at(2), Some("Run | Debug"));
    }

    #[test]
    fn layout_inserts_a_lens_row_before_its_line() {
        let mut ed = editor("a\nb\nc\nd");
        ed.set_code_lenses(vec![(1, "Run".into())]);
        assert_eq!(
            ed.view_rows(10),
            vec![
                ViewRow::Text(0),
                ViewRow::Lens(1),
                ViewRow::Text(1),
                ViewRow::Text(2),
                ViewRow::Text(3),
            ]
        );
        assert_eq!(ed.rows_to_text(0), Some(0));
        assert_eq!(ed.rows_to_text(1), Some(2), "below its lens row");
        assert_eq!(ed.rows_to_text(3), Some(4));
        // The view is cut at max_rows, lens rows included.
        assert_eq!(ed.view_rows(2), vec![ViewRow::Text(0), ViewRow::Lens(1)]);
    }

    #[test]
    fn layout_skips_folded_lines_and_their_lenses() {
        let mut ed = editor("a\nb\nc\nd\ne");
        ed.set_fold_ranges(vec![(0, 2)]);
        assert!(ed.fold(0));
        ed.set_code_lenses(vec![(1, "hidden".into()), (3, "Run".into())]);
        assert_eq!(
            ed.view_rows(10),
            vec![
                ViewRow::Text(0),
                ViewRow::Lens(3),
                ViewRow::Text(3),
                ViewRow::Text(4),
            ]
        );
        assert_eq!(ed.rows_to_text(1), None, "folded away");
        assert_eq!(ed.rows_to_text(3), Some(2));
        assert_eq!(ed.rows_to_text(4), Some(3));
    }

    #[test]
    fn stale_lens_past_the_end_is_ignored() {
        let mut ed = editor("a\nb");
        ed.set_code_lenses(vec![(9, "gone".into())]);
        assert_eq!(ed.view_rows(10), vec![ViewRow::Text(0), ViewRow::Text(1)]);
        assert_eq!(ed.rows_to_text(1), Some(1));
    }

    #[test]
    fn lens_row_renders_above_the_line_indented_and_text_shifts_down() {
        let mut ed = editor("fn a() {}\n    fn b() {}\n");
        ed.set_code_lenses(vec![(1, "Run".into())]);
        let area = Rect::new(0, 0, 20, 4);
        let mut buf = Buffer::empty(area);
        (&ed).render(area, &mut buf);
        assert_eq!(row(&buf, 0), "fn a() {}");
        assert_eq!(row(&buf, 1), "    Run", "indented like its line");
        // (Indent guides may draw in the leading spaces.)
        assert!(row(&buf, 2).ends_with("    fn b() {}".trim_start()));
        assert_eq!(buf[(4, 2)].symbol(), "f", "the text keeps its column");
    }

    #[test]
    fn cursor_and_mouse_map_through_the_lens_row() {
        let mut ed = editor("a\nb\nc");
        ed.set_code_lenses(vec![(1, "Run".into())]);
        let area = Rect::new(0, 0, 10, 5);
        ed.set_cursor(2); // line 1, "b"
        assert_eq!(ed.get_visible_cursor(&area), Some((0, 2)));
        // Clicking line 2's text row (screen row 3) lands on "c".
        assert_eq!(ed.cursor_from_mouse(0, 3, &area), Some(4));
        // Clicking the lens row lands on the start of the line it annotates.
        assert_eq!(ed.cursor_from_mouse(0, 1, &area), Some(2));
        assert_eq!(ed.text_screen_row(1, area), Some(2));
    }

    #[test]
    fn focus_scrolls_far_enough_for_lens_rows() {
        let text = "l\n".repeat(10);
        let mut ed = editor(&text);
        ed.set_code_lenses((0..10).map(|l| (l, "lens".to_string())).collect());
        let area = Rect::new(0, 0, 10, 4);
        ed.set_cursor(2 * 3); // line 3
        ed.focus(&area);
        let r = ed.rows_to_text(3).unwrap();
        assert!(r < 4, "line 3's text row ({r}) is inside the 4-row view");
    }

    #[test]
    fn wheel_scroll_reaches_the_last_line_below_lens_rows() {
        let mut ed = editor("a\nb\nc\nd");
        ed.set_code_lenses((0..4).map(|l| (l, "lens".to_string())).collect());
        // 8 rows of content in a 4-row view: scrolling must be possible.
        ed.scroll_down(4);
        assert_eq!(ed.get_offset_y(), 1);
        ed.scroll_down(4);
        ed.scroll_down(4);
        ed.scroll_down(4);
        assert!(
            ed.rows_to_text(3).is_some_and(|r| r < 4),
            "last line in view"
        );
        let at = ed.get_offset_y();
        ed.scroll_down(4);
        assert_eq!(ed.get_offset_y(), at, "and no further");
    }

    #[test]
    fn soft_wrap_draws_the_lens_row_too() {
        let mut ed = editor("abcdefgh\nxy");
        ed.set_soft_wrap(true);
        ed.set_code_lenses(vec![(1, "Run".into())]);
        let area = Rect::new(0, 0, 4, 5);
        let mut buf = Buffer::empty(area);
        (&ed).render(area, &mut buf);
        assert_eq!(row(&buf, 0), "abcd");
        assert_eq!(row(&buf, 1), "efgh");
        assert_eq!(row(&buf, 2), "Run");
        assert_eq!(row(&buf, 3), "xy");
        assert_eq!(ed.text_screen_row(1, area), Some(3));
        // Clicking the lens row lands on its line's start.
        assert_eq!(ed.cursor_from_mouse(0, 2, &area), Some(9));
    }
}

#[cfg(test)]
mod lens_edge_tests {
    use crate::editor::Editor;
    use ratatui_core::buffer::Buffer;
    use ratatui_core::layout::Rect;
    use ratatui_core::widgets::Widget;

    fn bare(text: &str) -> Editor {
        let mut e = Editor::new("text", text, Vec::new()).unwrap();
        e.show_line_numbers(false);
        e.set_left_code_padding(0);
        e
    }

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
            .collect()
    }

    #[test]
    fn empty_labels_are_dropped_and_same_line_labels_join() {
        let mut e = bare("a\nb\nc");
        e.set_code_lenses(vec![
            (2, "second".into()),
            (0, String::new()),
            (2, "first-added-later".into()),
            (1, "one".into()),
        ]);
        assert_eq!(e.code_lens_at(0), None, "the empty label vanished");
        assert_eq!(e.code_lens_at(1), Some("one"));
        assert_eq!(e.code_lens_at(2), Some("second | first-added-later"));
        assert!(e.has_code_lenses());
        e.clear_code_lenses();
        assert!(!e.has_code_lenses());
        assert_eq!(e.code_lens_at(1), None);
    }

    #[test]
    fn filler_rows_after_the_last_line_are_part_of_the_layout() {
        let mut e = bare("a\nb");
        e.set_filler_rows(vec![(2, 2)]);
        let rows = e.view_rows(10);
        let kinds: Vec<String> = rows.iter().map(|r| format!("{r:?}")).collect();
        assert_eq!(kinds.len(), 4, "{kinds:?}");
        // The cap applies to fillers too.
        assert_eq!(e.view_rows(3).len(), 3);
        let area = Rect::new(0, 0, 6, 4);
        let mut buf = Buffer::empty(area);
        (&e).render(area, &mut buf);
        assert_eq!(buf[(0, 2)].symbol(), "\u{2571}");
        assert_eq!(buf[(0, 3)].symbol(), "\u{2571}");
    }

    #[test]
    fn a_lens_label_follows_indent_and_scroll_and_is_clipped() {
        let mut e = bare("    code");
        e.set_code_lenses(vec![(0, "Run | Debug".into())]);
        let area = Rect::new(0, 0, 10, 2);
        let mut buf = Buffer::empty(area);
        (&e).render(area, &mut buf);
        // Indented to the line's own indent, clipped at the right edge.
        assert_eq!(row(&buf, 0), "    Run | ");
        assert!(
            row(&buf, 1).trim_end().ends_with("code"),
            "{:?}",
            row(&buf, 1)
        );
        // Scrolled past the indent: the label starts at the left edge.
        e.set_offset_x(6);
        let mut buf = Buffer::empty(area);
        (&e).render(area, &mut buf);
        assert!(row(&buf, 0).starts_with("Run | Debu"));
        // A view with no room beyond the label's start draws nothing.
        let mut e = bare("        x");
        e.set_code_lenses(vec![(0, "L".into())]);
        let narrow = Rect::new(0, 0, 8, 2);
        let mut buf = Buffer::empty(narrow);
        (&e).render(narrow, &mut buf);
        assert_eq!(row(&buf, 0).trim_end(), "");
    }

    #[test]
    fn a_lens_in_a_gutter_wider_than_the_view_is_skipped() {
        let mut e = Editor::new("text", "a\nb", Vec::new()).unwrap();
        e.set_code_lenses(vec![(0, "L".into())]);
        let area = Rect::new(0, 0, 4, 3);
        let mut buf = Buffer::empty(area);
        (&e).render(area, &mut buf);
        assert!(!row(&buf, 0).contains('L'));
        // Calling `draw_lens_row` directly for a line with no lens is a no-op,
        // as is a line whose indentation overflows `u16` when added to `text_x`.
        e.draw_lens_row(&mut buf, 1, 0, 4, 0);
        let huge_indent = format!("{}x", " ".repeat(usize::from(u16::MAX)));
        let mut huge = bare(&huge_indent);
        huge.set_code_lenses(vec![(0, "L".into())]);
        huge.draw_lens_row(&mut buf, 0, 1, 4, 0);
        assert!(!row(&buf, 0).contains('L'));
    }
}

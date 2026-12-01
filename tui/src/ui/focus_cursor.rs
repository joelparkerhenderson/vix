//! The terminal's own cursor follows the logical focus (`spec/accessibility`).
//!
//! Terminal screen readers and magnifiers track the hardware cursor, not
//! the reversed cell Vix paints as its caret, so a frame that leaves the
//! cursor hidden (ratatui hides it unless a frame places it) leaves them
//! with no idea where the user is. Each frame therefore records one
//! position, and [`finish`] puts the cursor there:
//!
//! 1. A surface that knows its caret places it explicitly ([`place`]): the
//!    editor's drawn caret, the integrated terminal's cursor, a database
//!    field.
//! 2. The topmost key-taking overlay replaces whatever the layers under it
//!    placed. When it does not place a caret itself, the cells it drew are
//!    scanned ([`locate`]): its drawn text caret (`█` or `▏`), else the
//!    first row of its reversed-video selection (the one selection style
//!    every Vix list, menu and chooser uses), else the top-left of its
//!    content inside the border.
//! 3. With no overlay open, the focused pane decides: the editor's caret, or
//!    the same scan over the focused dock.
//!
//! The position lives in a thread-local because many draw functions take
//! `&App` or no app at all; [`begin`] resets it at the start of every
//! frame.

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

use std::cell::Cell;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;

use crate::geo::Geo;

thread_local! {
    /// This frame's focus position, if a surface placed one.
    static FOCUS: Cell<Option<Position>> = const { Cell::new(None) };
}

/// The glyphs Vix draws as a text field's caret.
const CARET_GLYPHS: [&str; 2] = ["\u{2588}", "\u{258f}"];

/// Start a frame with no focus position.
pub(super) fn begin() {
    FOCUS.with(|f| f.set(None));
}

/// Record `(x, y)` as this frame's focus; a later call wins, as a later
/// layer is drawn on top.
pub(super) fn place(x: u16, y: u16) {
    FOCUS.with(|f| f.set(Some(Position::new(x, y))));
}

/// Show the terminal cursor at a position now, whatever the setting, and
/// record it as this frame's focus: for a surface whose own content is a
/// cursor, such as the integrated terminal or a database field.
#[cfg(any(feature = "terminal", feature = "sql"))]
pub(super) trait FocusAt {
    /// Show the cursor at `pos` and record it as the focus.
    fn focus_at(&mut self, pos: (u16, u16));
}

#[cfg(any(feature = "terminal", feature = "sql"))]
impl FocusAt for Frame<'_> {
    fn focus_at(&mut self, pos: (u16, u16)) {
        self.set_cursor_position(pos);
        place(pos.0, pos.1);
    }
}

/// Forget the focus recorded so far (an overlay is about to cover it).
pub(super) fn clear() {
    FOCUS.with(|f| f.set(None));
}

/// The focus recorded so far this frame.
pub(super) fn current() -> Option<Position> {
    FOCUS.with(Cell::get)
}

/// Put the terminal cursor at this frame's focus when `follow` is on; with
/// nothing recorded (or `follow` off) the cursor stays hidden.
pub(super) fn finish(frame: &mut Frame, follow: bool) {
    if !follow {
        return;
    }
    if let Some(p) = current()
        && frame.area().contains(p)
    {
        frame.set_cursor_position(p);
    }
}

/// The focus inside `area` of `buf`: a drawn text caret, else the start of
/// the first reversed-video (selected) row, else the top-left of the content
/// inside a one-cell border (or of `area` itself when too small for one).
/// `None` for an empty area.
#[must_use]
pub(super) fn locate(buf: &Buffer, area: Rect) -> Option<Position> {
    locate_where(buf, area, |_| true)
}

/// [`locate`] over an overlay just drawn: only the cells that differ from
/// `before` (the frame under the overlay) count as its caret or selection,
/// so a selection left on a pane it does not cover is not mistaken for its.
#[must_use]
pub(super) fn locate_drawn(before: &Buffer, after: &Buffer) -> Option<Position> {
    let area = changed_region(before, after)?;
    locate_where(after, area, |p| before.cell(p) != after.cell(p))
}

/// [`locate`], considering only the cells `counts` accepts for the caret and
/// selection steps.
fn locate_where(buf: &Buffer, area: Rect, counts: impl Fn(Position) -> bool) -> Option<Position> {
    let area = area.intersection(buf.area);
    if area.is_empty() {
        return None;
    }
    let cells = || {
        (area.y..area.bottom())
            .flat_map(move |y| (area.x..area.right()).map(move |x| Position::new(x, y)))
            .filter(|&p| counts(p))
    };
    let caret = cells().find(|&p| {
        buf.cell(p)
            .is_some_and(|c| CARET_GLYPHS.contains(&c.symbol()))
    });
    if caret.is_some() {
        return caret;
    }
    let selected = cells().find(|&p| {
        buf.cell(p)
            .is_some_and(|c| c.modifier.contains(Modifier::REVERSED))
    });
    if selected.is_some() {
        return selected;
    }
    if area.width > 2 && area.height > 2 {
        Some(Position::new(area.x.plus(1), area.y.plus(1)))
    } else {
        Some(Position::new(area.x, area.y))
    }
}

/// The smallest rectangle holding every cell that differs between `before`
/// and `after` (same area), or `None` when nothing changed.
#[must_use]
pub(super) fn changed_region(before: &Buffer, after: &Buffer) -> Option<Rect> {
    if before.area != after.area {
        return Some(after.area);
    }
    let mut bounds: Option<(u16, u16, u16, u16)> = None;
    for (x, y, _) in before.diff(after) {
        bounds = Some(match bounds {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        });
    }
    bounds.map(|(x0, y0, x1, y1)| Rect {
        x: x0,
        y: y0,
        width: x1.minus(x0).plus(1),
        height: y1.minus(y0).plus(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    #[test]
    fn a_drawn_caret_wins_over_a_selection() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 4));
        buf.set_string(
            1,
            2,
            "row",
            Style::default().add_modifier(Modifier::REVERSED),
        );
        buf.set_string(4, 1, "\u{2588}", Style::default());
        assert_eq!(locate(&buf, buf.area), Some(Position::new(4, 1)));
    }

    #[test]
    fn the_first_selected_row_is_next() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 4));
        buf.set_string(
            2,
            2,
            "item",
            Style::default().add_modifier(Modifier::REVERSED),
        );
        assert_eq!(locate(&buf, buf.area), Some(Position::new(2, 2)));
    }

    #[test]
    fn otherwise_the_top_left_inside_the_border() {
        let buf = Buffer::empty(Rect::new(3, 3, 10, 4));
        assert_eq!(locate(&buf, buf.area), Some(Position::new(4, 4)));
        let row = Rect::new(3, 3, 10, 1);
        assert_eq!(locate(&buf, row), Some(Position::new(3, 3)));
        assert_eq!(
            locate(&buf, Rect::new(50, 50, 4, 4)),
            None,
            "off the buffer"
        );
    }

    #[test]
    fn the_changed_region_bounds_every_changed_cell() {
        let before = Buffer::empty(Rect::new(0, 0, 20, 10));
        let mut after = before.clone();
        assert_eq!(changed_region(&before, &after), None);
        after.set_string(5, 2, "ab", Style::default());
        after.set_string(3, 6, "c", Style::default());
        assert_eq!(changed_region(&before, &after), Some(Rect::new(3, 2, 4, 5)));
    }

    #[test]
    fn an_overlay_s_scan_ignores_selections_it_did_not_draw() {
        let mut before = Buffer::empty(Rect::new(0, 0, 20, 6));
        // A pane's selected row the overlay's bounding box overlaps but does
        // not cover.
        before.set_string(
            12,
            1,
            "pane",
            Style::default().add_modifier(Modifier::REVERSED),
        );
        let mut after = before.clone();
        after.set_string(0, 0, "+---------+", Style::default());
        after.set_string(0, 4, "+---------+------+", Style::default());
        after.set_string(
            1,
            2,
            "item",
            Style::default().add_modifier(Modifier::REVERSED),
        );
        assert_eq!(locate_drawn(&before, &after), Some(Position::new(1, 2)));
        assert_eq!(locate_drawn(&before, &before), None, "nothing drawn");
    }

    #[test]
    fn the_last_placement_wins_and_clear_forgets_it() {
        begin();
        assert_eq!(current(), None);
        place(1, 1);
        place(2, 3);
        assert_eq!(current(), Some(Position::new(2, 3)));
        clear();
        assert_eq!(current(), None);
    }
}

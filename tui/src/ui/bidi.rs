//! Right-to-left reordering of the drawn frame (T564).
//!
//! Terminals paint cells left to right, so Arabic arrives in logical order and
//! reads backwards. After a frame is drawn this pass finds each stretch of text
//! that contains a right-to-left character and permutes its cells into UAX #9
//! visual order, in place. Stretches end at box-drawing characters and at runs
//! of two or more spaces, so borders, panes and column gaps stay put. A cell
//! keeps its style when it moves; a wide character keeps its trailing cell.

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

use crate::geo::Geo;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use vix_locale_model::visual_order;

/// Whether the pass should run: `bidi = "on"`, or `"auto"` with a
/// right-to-left UI language.
pub(super) fn enabled(setting: &str, locale: &str) -> bool {
    match setting {
        "on" => true,
        "off" => false,
        _ => vix_locale_model::is_rtl(locale),
    }
}

/// Whether the layout is mirrored: `mirror_layout = "on"`, or `"auto"` with a
/// right-to-left UI language.
pub(super) fn mirrored(setting: &str, locale: &str) -> bool {
    enabled(setting, locale)
}

/// Whether `c` is a box-drawing or block-element glyph (U+2500..=U+259F).
fn is_border(c: char) -> bool {
    ('\u{2500}'..='\u{259F}').contains(&c)
}

/// The character of the screen unit starting at `at`: a cell plus the empty
/// continuation cells of a wide glyph. A blank for a position off the row.
fn unit_char(cells: &[Cell], at: usize) -> char {
    cells
        .get(at)
        .and_then(|c| c.symbol().chars().next())
        .unwrap_or(' ')
}

/// Reorder every right-to-left stretch in `buf`.
pub(super) fn reorder_buffer(buf: &mut Buffer) {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        let cells: Vec<Cell> = (area.left()..area.right())
            .map(|x| buf[(x, y)].clone())
            .collect();
        let mut out = cells.clone();
        let mut changed = false;
        let mut x = 0;
        while x < cells.len() {
            if is_border(unit_char(&cells, x)) {
                x = x.plus(1);
                continue;
            }
            // Collect units of one stretch.
            let start = x;
            let mut units: Vec<(usize, usize)> = Vec::new();
            let mut spaces = 0;
            while x < cells.len() {
                let c = unit_char(&cells, x);
                if is_border(c) {
                    break;
                }
                spaces = if c == ' ' { spaces.plus(1) } else { 0 };
                if spaces >= 2 {
                    break;
                }
                let mut end = x.plus(1);
                while cells.get(end).is_some_and(|c| c.symbol().is_empty()) {
                    end = end.plus(1);
                }
                units.push((x, end));
                x = end;
            }
            let chars: Vec<char> = units.iter().map(|&(s, _)| unit_char(&cells, s)).collect();
            // The renderer cannot report an error; a row whose order cannot be
            // computed is left in logical order, and the library error is the
            // only reason it can happen.
            let Ok(order) = visual_order(&chars) else {
                continue;
            };
            if order.iter().enumerate().all(|(i, &o)| i == o) {
                continue;
            }
            changed = true;
            for (slot, cell) in out.get_mut(start..).unwrap_or(&mut []).iter_mut().zip(
                order
                    .iter()
                    .filter_map(|&src| units.get(src))
                    .flat_map(|&(s, e)| cells.get(s..e).unwrap_or(&[])),
            ) {
                *slot = cell.clone();
            }
        }
        if changed {
            for (i, cell) in out.into_iter().enumerate() {
                buf[(area.left().plus(u16::try_from(i).unwrap_or(0)), y)] = cell;
            }
        }
    }
}

/// Mirror each row's content inside the columns `x0..x1` of rows `y0..y1`: the
/// text block keeps its internal order but its distance from the left edge
/// becomes its distance from the right edge, so lines are right-aligned and tree
/// indentation grows from the right (T564). Rows that contain a border glyph
/// are left alone, as are rows that are blank. Cells keep their style.
pub(super) fn reflect_rows(buf: &mut Buffer, x0: u16, x1: u16, y0: u16, y1: u16) -> Reflection {
    let area = buf.area;
    let (x0, x1) = (x0.max(area.left()), x1.min(area.right()));
    let (y0, y1) = (y0.max(area.top()), y1.min(area.bottom()));
    let mut reflection = Reflection {
        y0,
        shifts: vec![0; usize::from(y1.minus(y0))],
    };
    if x1 <= x0 {
        return reflection;
    }
    let width = usize::from(x1.minus(x0));
    for (y, shift_slot) in (y0..y1).zip(reflection.shifts.iter_mut()) {
        let cells: Vec<Cell> = (x0..x1).map(|x| buf[(x, y)].clone()).collect();
        if cells
            .iter()
            .any(|c| c.symbol().chars().next().is_some_and(is_border))
        {
            continue;
        }
        let content = |c: &Cell| c.symbol() != " ";
        let (Some(start), Some(last)) = (
            cells.iter().position(content),
            cells.iter().rposition(content),
        ) else {
            continue;
        };
        let end = last.plus(1);
        let new_end = width.minus(start);
        let new_start = new_end.minus(end.minus(start));
        if new_start == start {
            continue;
        }
        *shift_slot = i32::try_from(new_start)
            .unwrap_or(0)
            .minus(i32::try_from(start).unwrap_or(0));
        let mut blank = cells
            .iter()
            .find(|c| c.symbol() == " ")
            .cloned()
            .unwrap_or_default();
        blank.set_symbol(" ");
        let mut out = vec![blank; width];
        for (dst, src) in out
            .iter_mut()
            .skip(new_start)
            .zip(cells.iter().skip(start).take(end.minus(start)))
        {
            *dst = src.clone();
        }
        for (i, cell) in out.into_iter().enumerate() {
            buf[(x0.plus(u16::try_from(i).unwrap_or(0)), y)] = cell;
        }
    }
    reflection
}

/// How far [`reflect_rows`] moved each row's content, so a panel can move the
/// click rectangles it recorded to follow the drawing (T564).
pub(super) struct Reflection {
    y0: u16,
    shifts: Vec<i32>,
}

impl Reflection {
    /// Move `rect` sideways by its row's shift; a rect on an untouched row stays.
    pub(super) fn shift(&self, rect: &mut Rect) {
        let Some(delta) = rect
            .y
            .checked_sub(self.y0)
            .and_then(|i| self.shifts.get(usize::from(i)))
        else {
            return;
        };
        let x = i32::from(rect.x).plus(*delta);
        rect.x = u16::try_from(x.max(0)).unwrap_or(rect.x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    fn row(buf: &Buffer) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect()
    }

    #[test]
    fn latin_row_is_untouched() {
        let mut b = Buffer::empty(Rect::new(0, 0, 10, 1));
        b.set_string(0, 0, "hello", ratatui::style::Style::default());
        reorder_buffer(&mut b);
        assert_eq!(row(&b).trim_end(), "hello");
    }

    #[test]
    fn arabic_stretch_reverses_but_borders_hold() {
        let mut b = Buffer::empty(Rect::new(0, 0, 12, 1));
        b.set_string(0, 0, "│ابج│", ratatui::style::Style::default());
        reorder_buffer(&mut b);
        assert_eq!(row(&b).trim_end(), "│جبا│");
    }

    #[test]
    fn reflect_right_aligns_and_mirrors_indent() {
        let mut b = Buffer::empty(Rect::new(0, 0, 12, 3));
        let st = ratatui::style::Style::default();
        b.set_string(0, 0, " ab", st); // one pad space -> one pad space on the right
        b.set_string(0, 1, "   cd", st); // deeper indent -> deeper right pad
        // A row with a border glyph is untouched.
        b.set_string(0, 2, "\u{2502}x", st);
        reflect_rows(&mut b, 0, 12, 0, 3);
        let line = |y: u16| -> String { (0..12).map(|x| b[(x, y)].symbol().to_string()).collect() };
        assert_eq!(line(0), "         ab ");
        assert_eq!(line(1), "       cd   ");
        assert!(line(2).starts_with("\u{2502}x"));
    }

    #[test]
    fn enabled_follows_setting_and_locale() {
        assert!(enabled("on", "en") && !enabled("off", "ar"));
        assert!(enabled("auto", "ar") && !enabled("auto", "en"));
    }

    #[test]
    fn a_reflection_moves_a_rect_with_its_row() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        buf.set_string(0, 0, "ab", ratatui::style::Style::default());
        let reflection = reflect_rows(&mut buf, 0, 10, 0, 1);
        let mut r = Rect::new(0, 0, 2, 1);
        reflection.shift(&mut r);
        assert_eq!(r.x, 8, "the rect follows the text to the right edge");
        assert_eq!(buf[(r.x, 0)].symbol(), "a");

        // Edge cases: empty x-range in `reflect_rows`, wide CJK + double-space border in `reorder_buffer`.
        let empty = reflect_rows(&mut buf, 5, 5, 0, 1);
        assert_eq!(empty.shifts, vec![0]);
        let mut wide = Buffer::empty(Rect::new(0, 0, 12, 1));
        wide.set_string(0, 0, "│  中ابج│", ratatui::style::Style::default());
        wide[(4, 0)].set_symbol("");
        reorder_buffer(&mut wide);
    }
}

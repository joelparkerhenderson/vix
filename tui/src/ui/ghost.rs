//! Inline ghost text (T618): the suggestion drawn dimmed after the cursor.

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
use ratatui::prelude::*;
use unicode_width::UnicodeWidthChar as _;

use crate::app::App;

/// Draw the active buffer's ghost-text suggestion after its cursor, inside
/// `area` (the rectangle the editor widget was just rendered into). Draws the
/// suggestion's first line, ending in `…` when more lines follow, cut at the
/// area's right edge. Draws nothing without a current suggestion, when the
/// cursor is out of view, or in a soft-wrapped view.
pub(super) fn draw_ghost(app: &App, frame: &mut Frame, area: Rect) {
    let Some((line, more)) = app.ghost_overlay() else {
        return;
    };
    let Some(tab) = app.editor.active_tab() else {
        return;
    };
    if tab.editor.soft_wrap_enabled() {
        return;
    }
    let Some((x, y)) = tab.editor.get_visible_cursor(&area) else {
        return;
    };
    let style = Style::default().add_modifier(Modifier::DIM | Modifier::ITALIC);
    let text = if more {
        format!("{line}\u{2026}")
    } else {
        line.to_string()
    };
    let buf = frame.buffer_mut();
    let mut col = x;
    for ch in text.chars() {
        let width = u16::try_from(ch.width().unwrap_or(0)).unwrap_or(0);
        if width == 0 {
            continue;
        }
        if col.plus(width) > area.right() {
            break;
        }
        let ch = if ch == '\t' { ' ' } else { ch };
        let mut utf8 = [0u8; 4];
        buf[(col, y)]
            .set_symbol(ch.encode_utf8(&mut utf8))
            .set_style(style);
        col = col.plus(width);
    }
}

#[cfg(test)]
mod tests {
    use super::draw_ghost;
    use crate::app::cov4::{app_at, temp};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    #[test]
    fn l2_draw_ghost_covers_multiline_zero_width_clip_softwrap_and_offscreen() {
        let dir = temp("l2-ghost");
        let mut app = app_at(&dir);
        app.editor.new_tab_with_content("hi ");
        let tab = app.editor.active_tab_mut().unwrap();
        let len = tab.editor.code_ref().len_chars();
        tab.editor.set_cursor(len);
        let rev = tab.editor.revision();
        app.ghost.ghost =
            crate::lsp::ghost::Ghost::new("a\u{200b}bcdefghijklmnopqrstuvwxyz\nsecond", rev, len);
        let row = |term: &Terminal<TestBackend>, y: u16| -> String {
            let buf = term.backend().buffer();
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect()
        };
        let blank = |term: &Terminal<TestBackend>| {
            term.backend()
                .buffer()
                .content
                .iter()
                .all(|c| c.symbol() == " ")
        };

        let mut term = Terminal::new(TestBackend::new(20, 4)).unwrap();
        // Normal draw: multiline (`more == true`), zero-width char skipped, clipped at right edge.
        term.draw(|f| draw_ghost(&app, f, Rect::new(0, 0, 12, 4)))
            .unwrap();
        let first = row(&term, 0);
        // The zero-width space is dropped, so the letters run on unbroken,
        // and the suggestion stops at the area's right edge (column 12).
        assert_eq!(first.trim(), "ab", "{first:?}");
        assert_eq!(first.find('b'), Some(11), "{first:?}");
        // Zero-height area: cursor not visible (`get_visible_cursor` returns None).
        term.draw(|f| draw_ghost(&app, f, Rect::new(0, 0, 12, 0)))
            .unwrap();
        assert!(blank(&term));
        // Soft wrap enabled: returns early.
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_soft_wrap(true);
        term.draw(|f| draw_ghost(&app, f, Rect::new(0, 0, 12, 4)))
            .unwrap();
        assert!(blank(&term));
    }
}

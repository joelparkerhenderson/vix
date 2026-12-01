//! Transient keyboard-mode overlays drawn over the editor: the which-key
//! popup (candidate keys for a pending prefix) and the jump-to-line labels
//! (leap-style navigation).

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
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::app::App;
use crate::theme;

/// Draw the which-key popup (candidate keys for a pending prefix) anchored at the
/// bottom of `area`. No-op when no prefix is pending or there are no candidates.
pub(super) fn draw_which_key(app: &App, frame: &mut Frame, area: Rect) {
    let Some((title, rows)) = app.which_key() else {
        return;
    };
    render_which_key(&title, &rows, frame, area);
}

fn render_which_key(title: &str, rows: &[(String, String)], frame: &mut Frame, area: Rect) {
    if rows.is_empty() {
        return;
    }
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, a)| {
            Line::from(vec![
                Span::styled(format!(" {k:<4}"), theme::selected()),
                Span::styled(format!(" {a} "), theme::dim()),
            ])
        })
        .collect();
    let width = rows
        .iter()
        .map(|(k, a)| k.len().plus(a.len()).plus(7))
        .max()
        .unwrap_or(20)
        .clamp(20, usize::from(area.width.max(20)));
    let width = u16::try_from(width).unwrap_or(20).min(area.width);
    let height = (u16::try_from(rows.len()).unwrap_or(1))
        .plus(2)
        .min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width)),
        y: area.y.plus(area.height.minus(height)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "));
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

/// Draw the jump-to-line labels at the left edge of each labeled visible row.
pub(super) fn draw_jump_labels(app: &App, frame: &mut Frame) {
    let Some(jm) = app.jump.as_ref() else { return };
    let ed = app.layout.editor;
    let Some(tab) = app.editor.active_tab() else {
        return;
    };
    let style = theme::selected();
    for (label, line) in &jm.labels {
        // The label's row within the editor viewport (folds and code-lens
        // rows, T726, counted).
        let Some(row_off) = tab.editor.text_screen_row(*line, ed) else {
            continue;
        };
        let y = ed.y.plus(u16::try_from(row_off).unwrap_or(u16::MAX));
        if y >= ed.y.plus(ed.height) {
            continue;
        }
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(label.clone(), style))),
            Rect {
                x: ed.x,
                y,
                width: u16::try_from(label.len()).unwrap_or(2).min(ed.width),
                height: 1,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{draw_jump_labels, render_which_key};
    use crate::app::cov4::{app_at, temp};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    #[test]
    fn l2_which_key_empty_rows_and_jump_label_edge_cases() {
        let mut app = app_at(&temp("l2-hints"));
        let blank = |term: &Terminal<TestBackend>| {
            term.backend()
                .buffer()
                .content
                .iter()
                .all(|c| c.symbol() == " ")
        };

        // No rows: no popup at all (not even an empty box).
        let mut term = Terminal::new(TestBackend::new(60, 12)).unwrap();
        term.draw(|f| render_which_key("SPC", &[], f, Rect::new(0, 0, 60, 12)))
            .unwrap();
        assert!(blank(&term));

        // Jump labels with an off-screen line and an empty height rect: only
        // the visible line gets its label, at the editor's left edge.
        app.editor.new_tab_with_content("a\nb\nc\n");
        app.layout.editor = Rect::new(0, 0, 40, 2);
        app.jump = Some(crate::app::JumpMode {
            labels: vec![("aa".into(), 999), ("bb".into(), 0)],
            typed: String::new(),
        });
        term.draw(|f| draw_jump_labels(&app, f)).unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(0, 0)].symbol(), "b");
        assert_eq!(buf[(1, 0)].symbol(), "b");
        assert!(
            !buf.content.iter().any(|c| c.symbol() == "a"),
            "off-screen label drawn"
        );

        // No active tab -> early return.
        app.editor.tabs.clear();
        term.draw(|f| draw_jump_labels(&app, f)).unwrap();
        assert!(blank(&term));
    }
}

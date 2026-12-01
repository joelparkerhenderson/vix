//! The file explorer (left dock): the directory tree, flattened to rows,
//! with git-status coloring, vertical and horizontal scroll.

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
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, ListState};

use super::{draw_hscrollbar, draw_scrollbar, git_change_color, hslice_spans, span_line_width};
use crate::app::{App, AppFlags, Focus};
use crate::theme::{self, icon};

/// Build the styled spans for explorer rows `top..end`: indent, type glyph,
/// optional cut-dimming and mark dot, and a trailing git-change letter. Split
/// out of [`draw_explorer`] to keep it within the line limit.
fn explorer_rows(app: &App, top: usize, end: usize) -> Vec<Vec<Span<'static>>> {
    app.explorer
        .nodes
        .get(top..end)
        .unwrap_or(&[])
        .iter()
        .zip(top..)
        .map(|(n, row)| {
            let indent = "  ".repeat(n.depth);
            if let Some(hidden) = app.explorer.hidden_at(row) {
                return vec![Span::raw(indent), more_row(hidden)];
            }
            let glyph = if n.is_symlink {
                icon::LINK
            } else if n.is_dir {
                if n.expanded {
                    icon::FOLDER_OPEN
                } else {
                    icon::FOLDER
                }
            } else {
                theme::file_icon(&n.name)
            };
            let mut style = Style::default();
            let cut_pending = app.flags.contains(AppFlags::CLIP_CUT) && app.clip.contains(&n.path);
            if cut_pending {
                style = style.add_modifier(Modifier::DIM);
            }
            let mark = if app.explorer.marked.contains(&n.path) {
                "● "
            } else {
                ""
            };
            let mut spans = vec![
                Span::raw(indent),
                Span::styled(format!("{mark}{glyph} {}", n.name), style),
            ];
            if !n.is_dir
                && let Some(change) = app.git_change_for(&n.path)
            {
                spans.push(Span::styled(
                    format!("  {}", change.letter()),
                    Style::default().fg(git_change_color(change)),
                ));
            }
            spans
        })
        .collect()
}

/// The dimmed "… N more not shown" text of a directory's row past its row
/// cap (`crates/vix-left-dock/spec`, "Large directories").
fn more_row(hidden: crate::left_dock::Hidden) -> Span<'static> {
    let text = if hidden.at_least {
        t!("ui.explorer_more_at_least", n = hidden.count)
    } else {
        t!("ui.explorer_more", n = hidden.count)
    };
    Span::styled(
        text.to_string(),
        Style::default().add_modifier(Modifier::DIM),
    )
}

/// Draw the file explorer in the left dock. The left dock keeps only its top
/// and right borders; the title shows the filter when one is active.
pub(super) fn draw_explorer(app: &mut App, frame: &mut Frame, area: Rect) {
    let focused = app.focus == Focus::Explorer;
    let block = Block::default()
        .style(theme::region_base(theme::Region::LeftDock))
        // The left dock keeps only its top and right borders.
        .borders(Borders::TOP | Borders::RIGHT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::LeftDock, focused))
        .title(if app.explorer.has_filter() {
            format!(
                " {} {}  {} ",
                icon::FOLDER,
                t!("ui.explorer"),
                t!("ui.explorer_filtered")
            )
        } else {
            format!(" {} {} ", icon::FOLDER, t!("ui.explorer"))
        });
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let total = app.explorer.nodes.len();
    let allow_bars = app.settings.viewport.show_scrollbar && inner.width > 1 && inner.height > 1;
    let vbar = allow_bars && total > usize::from(inner.height);
    let text_w = usize::from(if vbar {
        inner.width.minus(1)
    } else {
        inner.width
    });

    let top = app.explorer.top.min(total);
    // Build the full (unsliced) styled rows for the visible window.
    let win_h = usize::from(inner.height);
    let end = top.plus(win_h).min(total);
    let rows = explorer_rows(app, top, end);

    let content_w = rows.iter().map(|s| span_line_width(s)).max().unwrap_or(0);
    let hbar = allow_bars && content_w > text_w;
    let body_h = usize::from(if hbar {
        inner.height.minus(1)
    } else {
        inner.height
    });
    let hmax = content_w.minus(text_w);
    app.explorer_hmax = hmax;
    app.explorer_hscroll = app.explorer_hscroll.min(hmax);
    let off = app.explorer_hscroll;

    let visible = body_h.min(rows.len());
    let items: Vec<ListItem> = rows
        .get(..visible)
        .unwrap_or(&[])
        .iter()
        .map(|spans| ListItem::new(Line::from(hslice_spans(spans, off, text_w))))
        .collect();
    let list_area = Rect {
        width: u16::try_from(text_w).unwrap_or(u16::MAX),
        height: u16::try_from(body_h).unwrap_or(u16::MAX),
        ..inner
    };
    let list = List::new(items).highlight_style(theme::selected());
    let mut state = ListState::default();
    if app.explorer.selected >= top && app.explorer.selected < top.plus(visible) {
        state.select(Some(app.explorer.selected.minus(top)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if vbar {
        let sb = Rect {
            x: inner.x.plus(inner.width).minus(1),
            y: inner.y,
            width: 1,
            height: u16::try_from(body_h).unwrap_or(u16::MAX),
        };
        draw_scrollbar(frame, sb, app.explorer.selected, total.minus(1));
    }
    app.layout.explorer_hscrollbar = if hbar {
        let hb = Rect {
            x: inner.x,
            y: inner.y.plus(inner.height).minus(1),
            width: u16::try_from(text_w).unwrap_or(u16::MAX),
            height: 1,
        };
        draw_hscrollbar(frame, hb, off, hmax);
        hb
    } else {
        Rect::default()
    };
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use crate::settings::Settings;
    use crate::test_scratch::ScratchApp;

    /// The text of a drawn frame, one line per row.
    fn screen(app: &mut crate::app::App) -> String {
        let mut term = Terminal::new(TestBackend::new(100, 40)).unwrap();
        term.draw(|f| crate::ui::draw(app, f)).unwrap();
        let buf = term.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_crowded_workspace_shows_a_more_row_not_every_entry() {
        let mut app = ScratchApp::new(Settings::default());
        let ws = app.workspace().to_path_buf();
        for i in 0..3_000 {
            std::fs::write(ws.join(format!("f{i:04}.txt")), "").unwrap();
        }
        app.explorer.set_dir_caps(50, 10_000);
        assert_eq!(app.explorer.nodes.len(), 51);
        app.explorer.last();
        let text = screen(&mut app);
        let more = t!("ui.explorer_more", n = 2_950).to_string();
        // The dock is narrow: its row shows the message's start.
        let head: String = more.chars().take(14).collect();
        assert!(text.contains(&head), "{text}");
        // The selected more-row is no file: nothing opens from it.
        assert!(app.explorer.selected_node().is_none());

        // Cut at the scan cap, the count is a lower bound.
        app.explorer.set_dir_caps(50, 1_000);
        app.explorer.last();
        let text = screen(&mut app);
        let more = t!("ui.explorer_more_at_least", n = 950).to_string();
        // The dock is narrow: its row shows the message's start.
        let head: String = more.chars().take(14).collect();
        assert!(text.contains(&head), "{text}");
    }
}

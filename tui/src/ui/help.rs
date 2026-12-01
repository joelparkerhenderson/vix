//! The keyboard-shortcut browser (`F1`) and its editable sibling, the
//! keybinding editor (**Vix → Keybindings…**): both a filter/sort/scroll
//! table over every built-in binding, the editor additionally marking user
//! and script overrides and a rebind/reset target row.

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

use crate::geo::{Geo, chunk};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::{centered, trunc};
use crate::app::App;
use crate::theme::{self, icon};

/// One row of the shortcut table: the action name padded to `action_w`, then its keys.
fn shortcut_line(s: &crate::keyboard_shortcut_panel::Shortcut, action_w: usize) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!(" {:<action_w$}", trunc(&s.action, action_w))),
        Span::styled(format!("  {}", s.keys), theme::title(true)),
    ])
}

/// Draw the keyboard-shortcut help overlay.
pub(super) fn draw_help(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::keyboard_shortcut_panel::Column;
    let Some(h) = app.help.as_mut() else {
        return;
    };
    let rect = centered(area, 60, 70);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} ", t!("ui.keyboard_shortcuts")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    // The key hint wraps between its groups on a narrow screen.
    let (hint, hint_rows) = super::hint_paragraph(&t!("ui.help_hint"), inner.width);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(hint_rows),
        ])
        .split(inner);
    // Filter line: a search glyph then the live query and a caret.
    let search = Line::from(vec![
        Span::styled(format!("{} ", icon::SEARCH), theme::title(true)),
        Span::raw(h.query.clone()),
        Span::styled("\u{2588}", theme::dim()),
    ]);
    frame.render_widget(Paragraph::new(search), chunk(&chunks, 0));

    // Two columns: action name, then key combo. The keys column is as wide as
    // the widest combo; the action column takes the rest.
    let keys_w = h
        .rows
        .iter()
        .map(|s| s.keys.chars().count())
        .max()
        .unwrap_or(8)
        .clamp(8, 28);
    let action_w = usize::from(chunk(&chunks, 1).width)
        .minus(keys_w.plus(3))
        .max(8);

    // Header row with sort indicators; clicking a header sorts that column.
    let marker = |col: Column| match h.sort {
        Some((c, true)) if c == col => " ↑",
        Some((c, false)) if c == col => " ↓",
        _ => "",
    };
    let header = Line::from(vec![
        Span::styled(
            format!(
                " {:<action_w$}",
                format!("{}{}", t!("ui.help_col_action"), marker(Column::Action))
            ),
            theme::title(true),
        ),
        Span::styled(
            format!(
                "  {:<keys_w$}",
                format!("{}{}", t!("ui.help_col_keys"), marker(Column::Keys))
            ),
            theme::title(true),
        ),
    ]);
    frame.render_widget(Paragraph::new(header), chunk(&chunks, 1));
    let header_w = u16::try_from(action_w.plus(1)).unwrap_or(u16::MAX);
    app.layout.help_headers = [
        Rect {
            width: header_w.min(chunk(&chunks, 1).width),
            ..chunk(&chunks, 1)
        },
        Rect {
            x: chunk(&chunks, 1)
                .x
                .plus(header_w.min(chunk(&chunks, 1).width)),
            width: chunk(&chunks, 1).width.minus(header_w),
            ..chunk(&chunks, 1)
        },
    ];

    let view_h = usize::from(chunk(&chunks, 2).height);
    h.clamp_scroll(view_h);
    let filtered = h.matches();
    let lines: Vec<Line> = (filtered.iter().skip(h.scroll).take(view_h))
        .filter_map(|&idx| h.rows.get(idx))
        .map(|s| shortcut_line(s, action_w))
        .collect();
    let body = if lines.is_empty() {
        vec![Line::from(Span::styled(
            t!("ui.no_matches").to_string(),
            theme::dim(),
        ))]
    } else {
        lines
    };
    frame.render_widget(Paragraph::new(body), chunk(&chunks, 2));
    app.layout.help_body = chunk(&chunks, 2);

    frame.render_widget(hint, chunk(&chunks, 3));
}

/// Vix → Keybindings…: the editable sibling of [`draw_help`] — same
/// filter/sort/scroll table shape, plus a highlighted `Panel::selected`
/// row (rebind/reset target) and a `[user]`/`[script: name]` tag on any
/// row whose source isn't the built-in keymap.
#[allow(
    clippy::too_many_lines,
    reason = "one linear layout pass over the editor overlay; splitting it would only shuffle locals"
)]
/// Draw the keybinding editor overlay.
pub(super) fn draw_keybinding_editor(app: &mut App, frame: &mut Frame, area: Rect) {
    use vix_keybinding_editor_panel::Column;
    let Some(p) = app.keybinding_editor.as_mut() else {
        return;
    };
    let rect = centered(area, 60, 70);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} ", t!("ui.keybinding_editor_title")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    // The key hint wraps between its groups on a narrow screen.
    let (hint, hint_rows) = super::hint_paragraph(&t!("ui.keybinding_editor_hint"), inner.width);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(hint_rows),
        ])
        .split(inner);
    let search = Line::from(vec![
        Span::styled(format!("{} ", icon::SEARCH), theme::title(true)),
        Span::raw(p.query.clone()),
        Span::styled("\u{2588}", theme::dim()),
    ]);
    frame.render_widget(Paragraph::new(search), chunk(&chunks, 0));

    let keys_w = p
        .rows
        .iter()
        .map(|r| r.key_display.chars().count())
        .max()
        .unwrap_or(8)
        .clamp(8, 28);
    let action_w = usize::from(chunk(&chunks, 1).width)
        .minus(keys_w.plus(3))
        .max(8);

    let marker = |col: Column| match p.sort {
        Some((c, true)) if c == col => " ↑",
        Some((c, false)) if c == col => " ↓",
        _ => "",
    };
    let header = Line::from(vec![
        Span::styled(
            format!(
                " {:<action_w$}",
                format!("{}{}", t!("ui.help_col_action"), marker(Column::Action))
            ),
            theme::title(true),
        ),
        Span::styled(
            format!(
                "  {:<keys_w$}",
                format!("{}{}", t!("ui.help_col_keys"), marker(Column::Keys))
            ),
            theme::title(true),
        ),
    ]);
    frame.render_widget(Paragraph::new(header), chunk(&chunks, 1));
    let header_w = u16::try_from(action_w.plus(1)).unwrap_or(u16::MAX);
    app.layout.keybinding_editor_headers = [
        Rect {
            width: header_w.min(chunk(&chunks, 1).width),
            ..chunk(&chunks, 1)
        },
        Rect {
            x: chunk(&chunks, 1)
                .x
                .plus(header_w.min(chunk(&chunks, 1).width)),
            width: chunk(&chunks, 1).width.minus(header_w),
            ..chunk(&chunks, 1)
        },
    ];

    let view_h = usize::from(chunk(&chunks, 2).height);
    p.clamp_scroll(view_h);
    let filtered = p.matches();
    let lines: Vec<Line> = filtered
        .iter()
        .enumerate()
        .skip(p.scroll)
        .take(view_h)
        .filter_map(|(row_pos, &idx)| {
            let row = p.rows.get(idx)?;
            Some(keybinding_editor_row_line(
                row,
                row_pos == p.selected,
                action_w,
            ))
        })
        .collect();
    let body = if lines.is_empty() {
        vec![Line::from(Span::styled(
            t!("ui.no_matches").to_string(),
            theme::dim(),
        ))]
    } else {
        lines
    };
    frame.render_widget(Paragraph::new(body), chunk(&chunks, 2));
    app.layout.keybinding_editor_body = chunk(&chunks, 2);

    frame.render_widget(hint, chunk(&chunks, 3));
}

/// One row of [`draw_keybinding_editor`]'s table: the action title tagged
/// with its source (`[user]`/`[script: name]`, blank for a built-in), then
/// the key combo — reversed video when `selected`. Split out to keep
/// `draw_keybinding_editor` under clippy's line-count lint.
fn keybinding_editor_row_line(
    r: &vix_keybinding_editor_panel::Row,
    selected: bool,
    action_w: usize,
) -> Line<'static> {
    use vix_keybinding_editor_panel::Source;
    let tagged = match &r.source {
        Source::BuiltIn => r.action_title.clone(),
        Source::User => format!("{} {}", r.action_title, t!("ui.keybinding_source_user")),
        Source::Script(stem) => format!(
            "{} {}",
            r.action_title,
            t!("ui.keybinding_source_script", stem = stem)
        ),
    };
    let style = if selected {
        theme::selected()
    } else {
        theme::title(true)
    };
    Line::from(vec![
        Span::styled(format!(" {:<action_w$}", trunc(&tagged, action_w)), style),
        Span::styled(format!("  {}", r.key_display), style),
    ])
}

#[cfg(test)]
mod tests {
    use super::{draw_help, draw_keybinding_editor};
    use crate::app::cov4::{app_at, temp};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    #[test]
    fn l2_help_and_keybinding_editor_sort_markers_and_no_matches() {
        let dir = temp("l2-help");
        let mut app = app_at(&dir);
        let area = Rect::new(0, 0, 90, 24);
        let mut term = Terminal::new(TestBackend::new(90, 24)).unwrap();

        app.run_action("help.shortcuts");
        if let Some(h) = app.help.as_mut() {
            h.sort = Some((crate::keyboard_shortcut_panel::Column::Action, false));
            h.query = "zzz_no_such_shortcut_zzz".into();
        }
        term.draw(|f| draw_help(&mut app, f, area)).unwrap();
        let buf = term.backend().buffer();
        let text: String = (0..24)
            .flat_map(|y| (0..90).map(move |x| buf[(x, y)].symbol().to_string()))
            .collect();
        assert!(text.contains(&t!("ui.no_matches").to_string()));
        assert!(text.contains('↓'));

        app.run_action("vix.keybindings");
        if let Some(p) = app.keybinding_editor.as_mut() {
            p.sort = Some((vix_keybinding_editor_panel::Column::Action, true));
        }
        term.draw(|f| draw_keybinding_editor(&mut app, f, area))
            .unwrap();
        if let Some(p) = app.keybinding_editor.as_mut() {
            p.sort = Some((vix_keybinding_editor_panel::Column::Keys, false));
        }
        term.draw(|f| draw_keybinding_editor(&mut app, f, area))
            .unwrap();
    }
}

//! The top menu bar and its dropdowns: the bar itself, up to three nested
//! dropdown levels (menu → submenu → subsubmenu), and the help tooltip for
//! the currently-highlighted entry.
//!
//! `dock_toggle_cols`, `menu_dropdown_rect`, and `dropdown_scroll` stay in
//! the parent `ui` module — `App`'s mouse-click handling reaches them via
//! `crate::ui::dropdown_scroll`/`crate::ui::dock_toggle_cols`, a path this
//! module moving would have broken. `dropdown_width` is `pub(super)` for the
//! same reason: `ui::menu_dropdown_rect` (also staying) still calls it.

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
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use super::{draw_scrollbar, dropdown_scroll};
use crate::app::App;
use crate::theme::{self, icon};

/// Draw the top menu bar, highlighting the open menu and honouring a
/// mirrored layout.
pub(super) fn draw_menu_bar(app: &App, frame: &mut Frame, area: Rect) {
    let mirrored = super::layout_mirrored(app);
    frame.render_widget(
        Block::default().style(theme::region_base(theme::Region::MenuBar)),
        area,
    );
    let defs = app.menu.defs();
    for (i, m) in defs.iter().enumerate() {
        let open = app.menu.open == Some(i);
        let style = if open {
            theme::selected()
        } else {
            Style::default().fg(theme::region_fg(theme::Region::MenuBar))
        };
        let rect = Rect {
            x: super::menu_title_x_in(defs, area, i, mirrored),
            width: super::menu_title_width_in(defs, area, i),
            ..area
        }
        .intersection(area);
        // Narrow bars drop the trailing pad column (`menu_title_pad`).
        let label = if super::menu_title_pad(defs, area) >= 2 {
            format!(" {} ", m.title())
        } else {
            format!(" {}", m.title())
        };
        frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
    }

    // Right-aligned dock open/close toggles: bright when open, dim when closed.
    // Click handling lives in `App::menu_click` (see `dock_toggle_cols`).
    let dock_style = |open: bool| {
        if open {
            theme::title(true)
        } else {
            theme::dim()
        }
    };
    let folder = Span::styled(
        icon::FOLDER,
        dock_style(app.visible.contains(crate::app::Visible::EXPLORER)),
    );
    let bell = Span::styled(
        icon::BELL,
        dock_style(app.visible.contains(crate::app::Visible::MESSAGES)),
    );
    let docks = Line::from(if mirrored {
        vec![Span::raw(" "), bell, Span::raw(" "), folder]
    } else {
        vec![folder, Span::raw(" "), bell, Span::raw(" ")]
    });
    frame.render_widget(
        Paragraph::new(docks)
            .alignment(if mirrored {
                Alignment::Left
            } else {
                Alignment::Right
            })
            .style(theme::region_base(theme::Region::MenuBar)),
        area,
    );
}

/// Right-aligned indicator for a dropdown item: a `▸` arrow for a submenu parent,
/// otherwise its keyboard shortcut.
fn item_right(it: &crate::menu::Item) -> String {
    if it.has_submenu() {
        "\u{25b8}".to_string()
    } else {
        it.shortcut.to_string()
    }
}

/// The on/off mark drawn before a dropdown item's label (`[x] `, `( ) `, …),
/// or blank padding of the same width for an unmarked item in a dropdown
/// that has marked ones (`marked`), so labels stay aligned. Empty when the
/// dropdown has no marked items. `on` is whether the item's setting is on.
fn item_mark(it: &crate::menu::Item, marked: bool, on: bool) -> &'static str {
    use crate::menu::Mark;
    match it.mark() {
        Some(Mark::Check) if on => "[x] ",
        Some(Mark::Check) => "[ ] ",
        Some(Mark::Radio) if on => "(\u{2022}) ",
        Some(Mark::Radio) => "( ) ",
        _ if marked => "    ",
        _ => "",
    }
}

/// Whether any item of a dropdown draws an on/off mark.
fn has_marks(items: &[crate::menu::Item]) -> bool {
    items.iter().any(|it| it.mark().is_some())
}

/// Screen cells `s` takes as the terminal draws it (a wide CJK character is
/// two), so a translated dropdown is sized and padded as it is drawn.
fn cells(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

/// Width budget for a dropdown holding `items`: 2 borders + leading + trailing
/// space (= 4), plus a 1-column gap so the label and the right indicator never
/// touch. Minimum 14.
pub(super) fn dropdown_width(items: &[crate::menu::Item]) -> u16 {
    let marked = has_marks(items);
    let w = items
        .iter()
        .map(|it| {
            if it.is_separator() {
                return 0;
            }
            let right = cells(&item_right(it));
            let gap = usize::from(it.has_submenu() || !it.shortcut.is_empty());
            cells(item_mark(it, marked, false))
                .plus(cells(&it.label()))
                .plus(right)
                .plus(4)
                .plus(gap)
        })
        .max()
        .unwrap_or(12)
        .max(14);
    u16::try_from(w).unwrap_or(u16::MAX)
}

/// Render one dropdown (Clear + bordered list) at `area`, highlighting `selected`
/// and scrolling so it stays visible. A `●` scrollbar marks the right edge when
/// the items overflow. A check or radio item shows whether its setting is on
/// (`App::menu_item_checked`).
fn render_dropdown(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    items: &[crate::menu::Item],
    selected: Option<usize>,
) {
    let marked = has_marks(items);
    frame.render_widget(Clear, area);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let inner_h = usize::from(inner.height);
    let offset = dropdown_scroll(selected, inner_h, items.len());
    let end = offset.plus(inner_h).min(items.len());
    let text_w = usize::from(inner.width);
    let rows: Vec<Line> = items
        .get(offset..end)
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(vis, it)| {
            if it.is_separator() {
                return Line::from(Span::styled("─".repeat(text_w), theme::dim()));
            }
            let mark = item_mark(it, marked, app.menu_item_checked(it.action));
            let label = format!("{mark}{}", it.label());
            let right = item_right(it);
            let pad = text_w.minus(cells(&label).plus(cells(&right)).plus(2));
            let style = if selected == Some(offset.plus(vis)) {
                theme::selected()
            } else {
                theme::base()
            };
            Line::from(vec![
                Span::styled(format!(" {label}"), style),
                Span::styled(" ".repeat(pad), style),
                Span::styled(
                    format!("{right} "),
                    if selected == Some(offset.plus(vis)) {
                        style
                    } else {
                        theme::dim()
                    },
                ),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), inner);

    if items.len() > inner_h {
        // Draw the thumb over the right border column.
        let sb = Rect {
            x: area.x.plus(area.width).minus(1),
            y: inner.y,
            width: 1,
            height: inner.height,
        };
        draw_scrollbar(frame, sb, selected.unwrap_or(0), items.len().minus(1));
    }
}

/// Draw the open menu's dropdown and, to its right, the open submenu (which
/// may be open with nothing highlighted yet). Positions come from
/// `app.layout.menu_dropdown`.
pub(super) fn draw_menu_dropdown(app: &mut App, frame: &mut Frame) {
    let Some(i) = app.menu.open else { return };
    let area = app.layout.menu_dropdown;
    let Some(def) = app.menu.defs().get(i) else {
        return;
    };
    render_dropdown(frame, app, area, def.items, app.menu.item);

    // An open submenu is drawn to the right of its parent item. It may be open
    // with nothing highlighted yet (`app.menu.sub == None`).
    if app.menu.submenu_open()
        && let Some(subitems) = app.menu.submenu_items()
    {
        let fa = frame.area();
        let sub_w = dropdown_width(subitems);
        let sub_h = (u16::try_from(subitems.len()).unwrap_or(u16::MAX)).plus(2);
        let mirrored = super::layout_mirrored(app);
        let sub_x = if mirrored {
            area.x.minus(sub_w)
        } else {
            area.x.plus(area.width).min(fa.width.minus(sub_w))
        };
        let parent_row = u16::try_from(app.menu.item.unwrap_or(0)).unwrap_or(u16::MAX);
        let sub_y = area.y.plus(parent_row).min(fa.height.minus(sub_h));
        let sub_area = Rect {
            x: sub_x,
            y: sub_y,
            width: sub_w.min(fa.width),
            height: sub_h.min(fa.height.minus(sub_y)),
        };
        app.layout.submenu_dropdown = sub_area;
        render_dropdown(frame, app, sub_area, subitems, app.menu.sub);

        // A third-level submenu is drawn to the right of its parent row.
        if app.menu.subsubmenu_open()
            && let Some(ssitems) = app.menu.subsubmenu_items()
        {
            let ss_w = dropdown_width(ssitems);
            let ss_h = (u16::try_from(ssitems.len()).unwrap_or(u16::MAX)).plus(2);
            let ss_x = if mirrored {
                sub_area.x.minus(ss_w)
            } else {
                sub_area.x.plus(sub_area.width).min(fa.width.minus(ss_w))
            };
            let prow = u16::try_from(app.menu.sub.unwrap_or(0)).unwrap_or(u16::MAX);
            let ss_y = sub_area.y.plus(prow).min(fa.height.minus(ss_h));
            let ss_area = Rect {
                x: ss_x,
                y: ss_y,
                width: ss_w.min(fa.width),
                height: ss_h.min(fa.height.minus(ss_y)),
            };
            app.layout.subsubmenu_dropdown = ss_area;
            render_dropdown(frame, app, ss_area, ssitems, app.menu.subsub);
        }
    }
    draw_menu_tooltip(app, frame);
}

/// Absolute screen row of dropdown item `idx` in dropdown `rect`, accounting for
/// scroll given the current `selected` highlight and item count `len`.
fn menu_row_y(rect: Rect, idx: usize, selected: Option<usize>, len: usize) -> u16 {
    let inner_h = usize::from(rect.height.minus(2));
    let offset = dropdown_scroll(selected, inner_h, len);
    rect.y
        .plus(1)
        .plus(u16::try_from(idx.minus(offset)).unwrap_or(0))
}

/// The deepest currently-highlighted menu entry's help text, the dropdown it
/// lives in, and the screen row of that entry. When a menu is open but nothing is
/// highlighted yet, falls back to the top-level menu's own help at the dropdown's
/// top. `None` when there is no help to show.
fn menu_tooltip_target(app: &App) -> Option<(String, Rect, u16)> {
    let mi = app.menu.open?;
    if app.menu.subsubmenu_open()
        && let Some(items) = app.menu.subsubmenu_items()
        && let Some(idx) = app.menu.subsub
    {
        let rect = app.layout.subsubmenu_dropdown;
        return items
            .get(idx)
            .and_then(crate::menu::Item::help)
            .map(|h| (h, rect, menu_row_y(rect, idx, app.menu.subsub, items.len())));
    }
    if app.menu.submenu_open()
        && let Some(items) = app.menu.submenu_items()
        && let Some(idx) = app.menu.sub
    {
        let rect = app.layout.submenu_dropdown;
        return items
            .get(idx)
            .and_then(crate::menu::Item::help)
            .map(|h| (h, rect, menu_row_y(rect, idx, app.menu.sub, items.len())));
    }
    if let Some(idx) = app.menu.item {
        let items = app.menu.defs().get(mi)?.items;
        let rect = app.layout.menu_dropdown;
        return items
            .get(idx)
            .and_then(crate::menu::Item::help)
            .map(|h| (h, rect, menu_row_y(rect, idx, app.menu.item, items.len())));
    }
    let rect = app.layout.menu_dropdown;
    app.menu.defs().get(mi)?.help().map(|h| (h, rect, rect.y))
}

/// Draw a help tooltip for the deepest currently-highlighted menu entry, placed
/// beside its dropdown (to the right, or the left when there is no room) and
/// aligned with the highlighted row.
fn draw_menu_tooltip(app: &App, frame: &mut Frame) {
    if !app.settings.viewport.show_menu_tooltips {
        return;
    }
    let Some((text, anchor, row_y)) = menu_tooltip_target(app) else {
        return;
    };
    let fa = frame.area();
    if fa.width < 16 {
        return;
    }
    let width = u16::try_from(text.chars().count().plus(2))
        .unwrap_or(u16::MAX)
        .clamp(12, 44)
        .min(fa.width);
    let inner_w = usize::from(width.minus(2).max(1));
    let rows = text.chars().count().div_ceil(inner_w).max(1);
    let height = u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .plus(2)
        .min(fa.height);
    // Prefer the right of the dropdown; fall back to its left; else clamp.
    let x = if anchor.x.plus(anchor.width).plus(width) <= fa.width {
        anchor.x.plus(anchor.width)
    } else if anchor.x >= width {
        anchor.x.minus(width)
    } else {
        fa.width.minus(width)
    };
    let y = row_y.min(fa.height.minus(height));
    let rect = Rect {
        x,
        y,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true));
    let para = Paragraph::new(text).block(block).wrap(Wrap { trim: true });
    frame.render_widget(para, rect);
}

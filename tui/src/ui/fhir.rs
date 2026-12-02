//! Rendering for the FHIR Bundle viewer overlay (T684): one row per entry,
//! with the resource reference, its search mode or response status, and a
//! short label drawn from the resource. A person's name is shown as supplied,
//! or with each part labelled when only parts were given, beside the first
//! identifier; a detail area shows the highlighted record's identifiers with
//! their systems and its reference and source together (T815).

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
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::draw_scrollbar;
use crate::app::App;
use crate::fhir::{Entry, EntryContext, Identifier, PersonName};
use crate::theme::{self, icon};

/// Gap between fields: two spaces, so the right-to-left pass reorders each
/// field on its own (it ends a stretch at a double space).
const GAP: &str = "  ";

/// `s` cut to `cols` screen columns, with an ellipsis when cut.
fn fit(s: &str, cols: usize) -> String {
    if s.width() <= cols {
        return s.to_owned();
    }
    let room = cols.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0usize;
    for c in s.chars() {
        let w = c.width().unwrap_or(0);
        if used.plus(w) > room {
            break;
        }
        out.push(c);
        used = used.plus(w);
    }
    if cols > 0 {
        out.push('…');
    }
    out
}

/// `s` fitted to exactly `cols` screen columns (padded with spaces).
fn pad(s: &str, cols: usize) -> String {
    let mut out = fit(s, cols);
    let pad = cols.saturating_sub(out.width());
    out.extend(std::iter::repeat_n(' ', pad));
    out
}

/// A name for display: supplied text as written, else each part labelled,
/// since no order between family and given names holds everywhere.
pub(super) fn name_text(name: &PersonName) -> String {
    match name {
        PersonName::Text(text) => text.clone(),
        PersonName::Parts { family, given, .. } => {
            let given = given.join(" ");
            match (family, given.is_empty()) {
                (Some(family), false) => {
                    t!("ui.fhir_name_parts", family = family, given = given).to_string()
                }
                (Some(family), true) => t!("ui.fhir_name_family", family = family).to_string(),
                (None, false) => t!("ui.fhir_name_given", given = given).to_string(),
                (None, true) => String::new(),
            }
        }
        _ => String::new(),
    }
}

/// An identifier with its type label (`MRN A-100`), and with `system` its
/// namespace too, or a note that it has none.
pub(super) fn identifier_text(id: &Identifier, system: bool) -> String {
    let shown = match &id.label {
        Some(label) => t!("ui.fhir_identifier", label = label, value = id.value).to_string(),
        None => id.value.clone(),
    };
    if !system {
        return shown;
    }
    match &id.system {
        Some(sys) => t!("ui.fhir_identifier_system", id = shown, system = sys).to_string(),
        None => t!("ui.fhir_identifier_no_system", id = shown).to_string(),
    }
}

/// The row label: the person's name when there is one, else the summary.
fn label(e: &Entry, ctx: &EntryContext) -> String {
    match &ctx.name {
        Some(name) => name_text(name),
        None => e.summary.clone(),
    }
}

/// One list row fitted to `width` columns: reference, status or search mode
/// (when there is room), name or summary, first identifier.
fn row_text(e: &Entry, width: usize) -> String {
    let ctx = e.context();
    let ref_w = if width >= 60 {
        30
    } else {
        width.quot(3).max(8)
    };
    let mut text = format!(" {}{GAP}", pad(&e.reference(), ref_w));
    if width >= 70 {
        let tag = e.status.as_deref().or(e.search_mode.as_deref());
        text.push_str(&pad(tag.unwrap_or(""), 14));
        text.push_str(GAP);
    }
    let mut rest = label(e, &ctx);
    if let Some(id) = ctx.identifiers.first() {
        if !rest.is_empty() {
            rest.push_str(GAP);
        }
        rest.push_str(&identifier_text(id, false));
    }
    let room = width.saturating_sub(text.width());
    text.push_str(&fit(&rest, room));
    text
}

/// The detail lines for the highlighted entry: its full name or summary,
/// every identifier with label and system, then reference, status, `fullUrl`
/// and `meta.source` together.
fn detail_lines(e: &Entry) -> Vec<Line<'static>> {
    let ctx = e.context();
    let mut lines = Vec::new();
    let name = label(e, &ctx);
    if !name.is_empty() {
        lines.push(Line::from(name));
    }
    let ids = if ctx.identifiers.is_empty() {
        t!("ui.fhir_entry_no_identifiers").to_string()
    } else {
        let list: Vec<String> = ctx
            .identifiers
            .iter()
            .map(|id| identifier_text(id, true))
            .collect();
        t!("ui.fhir_entry_identifiers", list = list.join("; ")).to_string()
    };
    lines.push(Line::from(Span::styled(ids, theme::dim())));
    let mut whence = vec![e.reference()];
    if let Some(tag) = e.status.as_deref().or(e.search_mode.as_deref()) {
        whence.push(tag.to_owned());
    }
    if let Some(url) = e.full_url.as_deref().filter(|u| *u != e.reference()) {
        whence.push(url.to_owned());
    }
    if let Some(source) = &ctx.source {
        whence.push(t!("ui.fhir_entry_source", source = source).to_string());
    }
    lines.push(Line::from(Span::styled(whence.join(GAP), theme::dim())));
    lines
}

/// The centered overlay rectangle.
fn overlay_rect(area: Rect) -> Rect {
    let width = 90u16.min(area.width);
    let height = (area.height.minus(4)).max(6).min(area.height);
    Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(4)),
        width,
        height,
    }
}

/// The info line: Bundle type, entries on this page, and the server's total.
fn info_line(b: &crate::fhir::Bundle) -> String {
    match b.total {
        Some(total) => t!(
            "ui.fhir_bundle_info_total",
            kind = b.bundle_type,
            count = b.entries.len(),
            total = total
        )
        .to_string(),
        None => t!(
            "ui.fhir_bundle_info",
            kind = b.bundle_type,
            count = b.entries.len()
        )
        .to_string(),
    }
}

/// Draw the FHIR Bundle viewer overlay: one row per entry. No-op when none is open.
pub(super) fn draw_fhir_bundle(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(p) = app.fhir_bundle.as_mut() else {
        return;
    };
    let rect = overlay_rect(area);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::CODE, t!("ui.fhir_bundle")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    // The detail area takes up to half the space, so a short terminal keeps
    // rows to move through; a very short one shows rows only.
    let detail_h = if inner.height >= 8 {
        inner.height.quot(2).min(6)
    } else {
        0
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(detail_h),
            Constraint::Length(1),
        ])
        .split(inner);

    let view_h = usize::from(chunk(&chunks, 1).height);
    p.ensure_visible(view_h);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(info_line(&p.bundle), theme::dim()))),
        chunk(&chunks, 0),
    );

    let total = p.len();
    let show_bar = total > view_h && chunk(&chunks, 1).width > 1;
    let row_w = usize::from(chunk(&chunks, 1).width.minus(u16::from(show_bar)));
    let lines: Vec<Line> = if p.is_empty() {
        vec![Line::from(Span::styled(
            t!("ui.fhir_bundle_empty").to_string(),
            theme::dim(),
        ))]
    } else {
        p.bundle
            .entries
            .iter()
            .enumerate()
            .skip(p.scroll)
            .take(view_h)
            .map(|(row, e)| {
                let text = row_text(e, row_w);
                if row == p.selected {
                    Line::from(Span::styled(text, theme::selected()))
                } else {
                    Line::from(Span::raw(text))
                }
            })
            .collect()
    };
    let row_area = if show_bar {
        Rect {
            width: chunk(&chunks, 1).width.minus(1),
            ..chunk(&chunks, 1)
        }
    } else {
        chunk(&chunks, 1)
    };
    frame.render_widget(Paragraph::new(lines), row_area);
    if show_bar {
        let sb_area = Rect {
            x: chunk(&chunks, 1).x.plus(chunk(&chunks, 1).width).minus(1),
            ..chunk(&chunks, 1)
        };
        draw_scrollbar(frame, sb_area, p.selected, total.minus(1));
    }
    if detail_h > 0
        && let Some(e) = p.selected_entry()
    {
        frame.render_widget(
            Paragraph::new(detail_lines(e)).wrap(Wrap { trim: false }),
            chunk(&chunks, 2),
        );
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            // Paging (`n`) is remote: a build without `http` leaves it out (T811).
            if crate::capability::Capability::Http.enabled() {
                t!("ui.fhir_bundle_hint").to_string()
            } else {
                t!("ui.fhir_bundle_hint_local").to_string()
            },
            theme::dim(),
        ))),
        chunk(&chunks, 3),
    );
    app.layout.fhir_bundle = Rect {
        height: u16::try_from(view_h)
            .unwrap_or(u16::MAX)
            .min(chunk(&chunks, 1).height),
        width: row_area.width,
        ..chunk(&chunks, 1)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_and_pad_count_screen_columns() {
        assert_eq!(fit("山田太郎", 5), "山田…");
        assert_eq!(fit("abc", 3), "abc");
        assert_eq!(fit("abcd", 0), "");
        assert_eq!(pad("山", 4), "山  ");
        assert_eq!(pad("abcdef", 4).width(), 4);
    }

    #[test]
    fn rows_keep_their_columns_at_every_width() {
        let b = crate::fhir::parse_bundle_lazy(
            r#"{"resourceType":"Bundle","entry":[{"search":{"mode":"match"},"resource":{
              "resourceType":"Patient","id":"p","name":[{"family":"山田","given":["太郎"]}],
              "identifier":[{"value":"7"}]}}]}"#,
        )
        .unwrap();
        let e = &b.entries[0];
        for width in [20, 40, 59, 60, 70, 120] {
            let row = row_text(e, width);
            assert!(row.width() <= width, "{width}: {row}");
        }
        assert!(row_text(e, 120).contains("match"));
        assert!(!row_text(e, 60).contains("match"));
        assert!(row_text(e, 120).ends_with("  7"), "{}", row_text(e, 120));
        let lines = detail_lines(e);
        assert_eq!(lines.len(), 3);
    }
}

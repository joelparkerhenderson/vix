//! Small standalone tool panels: the pomodoro timer, the welcome screen, the
//! generic modal dialog (About/Website/Email), the color converter, the
//! regex tester, the calculator, and the unit converter.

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

use super::ClampFit;
use crate::geo::{Geo, chunk};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::draw_scrollbar;
use crate::app::App;
use crate::theme::{self, icon};

/// Draw the Pomodoro timer; the label and hint differ between work and break phases.
pub(super) fn draw_pomodoro(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::pomodoro_tool::Phase;
    let Some(timer) = app.pomodoro.as_ref() else {
        return;
    };
    let phase = timer.phase;

    let (title, hint) = if phase == Phase::Break {
        (t!("ui.pomodoro_break_label"), t!("ui.pomodoro_break_hint"))
    } else {
        (t!("menu.item.tools.pomodoro"), t!("ui.pomodoro_hint"))
    };
    let button = match phase {
        Phase::Idle => t!("ui.pomodoro_start"),
        Phase::Work => t!("ui.pomodoro_stop"),
        Phase::Break => t!("ui.pomodoro_cancel"),
    };
    let big = timer.label();
    let width = 36u16.min(area.width.minus(2)).max(24);
    let height = 7u16.min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // timer
            Constraint::Length(1), // button
            Constraint::Length(1), // spacer
            Constraint::Min(1),    // hint
        ])
        .split(inner);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(big, theme::selected())))
            .alignment(Alignment::Center),
        chunk(&rows, 0),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("[ {button} ]"),
            theme::selected(),
        )))
        .alignment(Alignment::Center),
        chunk(&rows, 1),
    );
    app.layout.pomodoro_button = chunk(&rows, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hint.to_string(), theme::dim())))
            .alignment(Alignment::Center),
        chunk(&rows, 3),
    );
}

/// Draw the welcome screen. No-op once it is dismissed.
pub(super) fn draw_welcome(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(w) = app.welcome.as_mut() else {
        return;
    };
    let width = 72u16.min(area.width.minus(2)).max(24);
    let height = area.height.minus(2).clamp(6, 24);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} {} ", icon::INFO, t!("ui.welcome")));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body = chunk(&chunks, 0);
    let view_h = usize::from(body.height);

    // Wrap the paragraphs to the text width (reserving the scrollbar column), so
    // the lines below are already soft-wrapped; then clamp the scroll to them.
    let text_width = usize::from(body.width.minus(1).max(1));
    w.wrap_to(text_width);
    w.clamp(view_h);
    let total = w.len();
    let scroll = w.scroll;
    let show_bar = total > view_h && body.width > 1;
    let text_area = if show_bar {
        Rect {
            width: body.width.minus(1),
            ..body
        }
    } else {
        body
    };
    let visible: Vec<Line> = w
        .lines()
        .get(scroll..scroll.plus(view_h).min(total))
        .unwrap_or(&[])
        .iter()
        .map(|l| Line::from(Span::raw(l.clone())))
        .collect();
    frame.render_widget(Paragraph::new(visible), text_area);
    if show_bar {
        let sb_area = Rect {
            x: body.x.plus(body.width).minus(1),
            ..body
        };
        draw_scrollbar(frame, sb_area, scroll, total.minus(view_h));
    }

    let hint = Line::from(Span::styled(
        t!("ui.welcome_hint").to_string(),
        theme::dim(),
    ));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 1));

    app.layout.welcome = body;
}

/// Draw the generic modal dialog (About, Website, Email): title, body and an
/// OK button, sized to its content.
pub(super) fn draw_dialog(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(d) = app.dialog.as_ref() else {
        return;
    };
    let content_w =
        u16::try_from(d.body.chars().count().max(d.title.chars().count())).unwrap_or(u16::MAX);
    let width = content_w.plus(6).clamp_fit(16, area.width);
    let height = 5u16.min(area.height); // border + body + blank + Ok + border
    let rect = Rect {
        x: area.x.plus((area.width.minus(width)).quot(2)),
        y: area.y.plus((area.height.minus(height)).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {} ", d.title));
    let inner = block.inner(rect);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);
    // Record the body rect so mouse selection can hit-test it.
    app.layout.dialog_body = chunk(&rows, 0);

    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);
    if let Some(ed) = d.editor.as_ref() {
        // A selectable/copyable text field (Website/Email).
        frame.render_widget(ed, chunk(&rows, 0));
    } else {
        frame.render_widget(
            Paragraph::new(d.body.as_str()).alignment(Alignment::Center),
            chunk(&rows, 0),
        );
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("[ {} ]", t!("ui.ok")),
            theme::selected(),
        )))
        .alignment(Alignment::Center),
        chunk(&rows, 2),
    );
}

/// Draw the colour converter tool with its editable fields.
pub(super) fn draw_color_converter(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::color_converter_tool::Field;
    let Some(conv) = app.color_converter.as_ref() else {
        return;
    };

    let title = t!("menu.item.tools.color_converter");
    let hint = t!("ui.color_converter_hint");
    let width = 44u16.min(area.width.minus(2)).max(24);
    // border + 3 field rows + blank + swatch + blank + hint + border.
    let height = 9u16.min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // HEX
            Constraint::Length(1), // RGB
            Constraint::Length(1), // HSL
            Constraint::Length(1), // blank
            Constraint::Length(1), // swatch
            Constraint::Min(1),    // hint
        ])
        .split(inner);

    for (slot, (i, field)) in app
        .layout
        .color_converter_rows
        .iter_mut()
        .zip(Field::ALL.iter().enumerate())
    {
        let focused = conv.focus == *field;
        let text = conv.fields.get(field.index()).map_or("", String::as_str);
        let style = if focused {
            theme::selected()
        } else {
            theme::base()
        };
        let caret = if focused { "_" } else { "" };
        let line = Line::from(vec![
            Span::styled(format!(" {:<4}", field.label()), theme::dim()),
            Span::styled(format!("{text}{caret}"), style),
        ]);
        let row = chunk(&rows, i);
        frame.render_widget(Paragraph::new(line), row);
        *slot = row;
    }

    // A swatch of the current color, when the focused field parses.
    if let Some(c) = conv.color() {
        let swatch = Block::default().style(Style::default().bg(Color::Rgb(c.r, c.g, c.b)));
        frame.render_widget(swatch, chunk(&rows, 4));
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hint.to_string(), theme::dim()))),
        chunk(&rows, 5),
    );
}

/// Draw the regex tester: pattern and sample fields plus the match outcome.
pub(super) fn draw_regex_tester(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::regex_tool::{Field, Outcome};
    let Some(t) = app.regex_tester.as_ref() else {
        return;
    };

    let title = t!("menu.item.tools.regex_tester");
    let hint = t!("ui.regex_tester_hint");
    let width = 60u16.min(area.width.minus(2)).max(28);
    let height = 12u16.min(area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // pattern
            Constraint::Length(1), // subject
            Constraint::Length(1), // blank
            Constraint::Min(1),    // results
            Constraint::Length(1), // hint
        ])
        .split(inner);

    let field = |label: &str, text: &str, focused: bool| {
        let style = if focused {
            theme::selected()
        } else {
            theme::base()
        };
        let caret = if focused { "_" } else { "" };
        Line::from(vec![
            Span::styled(format!(" {label:<8}"), theme::dim()),
            Span::styled(format!("{text}{caret}"), style),
        ])
    };
    frame.render_widget(
        Paragraph::new(field("pattern", &t.pattern, t.focus == Field::Pattern)),
        chunk(&rows, 0),
    );
    frame.render_widget(
        Paragraph::new(field("subject", &t.subject, t.focus == Field::Subject)),
        chunk(&rows, 1),
    );
    app.layout.regex_tester_rows = [chunk(&rows, 0), chunk(&rows, 1)];

    let result_lines: Vec<Line> = match t.result() {
        Outcome::Error(e) => vec![Line::from(Span::styled(format!(" {e}"), theme::dim()))],
        Outcome::Matches(m) if m.is_empty() => {
            vec![Line::from(Span::styled(
                t!("status.no_matches").to_string(),
                theme::dim(),
            ))]
        }
        Outcome::Matches(m) => {
            let mut lines = vec![Line::from(Span::styled(
                t!("status.matches_n", n = m.len()).to_string(),
                theme::dim(),
            ))];
            let view = usize::from(chunk(&rows, 3).height.minus(1));
            for s in m.iter().take(view) {
                lines.push(Line::from(format!("  {s}")));
            }
            lines
        }
    };
    frame.render_widget(Paragraph::new(result_lines), chunk(&rows, 3));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hint.to_string(), theme::dim()))),
        chunk(&rows, 4),
    );
}

/// Draw the calculator tool: expression input and result.
pub(super) fn draw_calculator(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::calculator_tool::{Focus, Outcome};
    let Some(calc) = app.calculator.as_ref() else {
        return;
    };

    let title = t!("menu.item.tools.calculator");
    let hint = t!("ui.calculator_hint");
    let width = 50u16.min(area.width.minus(2)).max(28);
    let height = 8u16.min(area.height); // border + input + blank + buttons + blank + result + hint + border
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // input
            Constraint::Length(1), // buttons
            Constraint::Length(1), // result
            Constraint::Min(1),    // hint
        ])
        .split(inner);

    let input_style = if calc.focus == Focus::Input {
        theme::selected()
    } else {
        theme::base()
    };
    let caret = if calc.focus == Focus::Input { "_" } else { "" };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {}{caret}", calc.input),
            input_style,
        ))),
        chunk(&rows, 0),
    );
    app.layout.calculator_rects[0] = chunk(&rows, 0);

    // Buttons: [ Run ] [ Insert ].
    let btn = |label: String, focused: bool| {
        let style = if focused {
            theme::selected()
        } else {
            theme::dim()
        };
        Span::styled(format!("[ {label} ] "), style)
    };
    let buttons = Line::from(vec![
        Span::raw(" "),
        btn(
            t!("ui.calculator_run").to_string(),
            calc.focus == Focus::Run,
        ),
        btn(
            t!("ui.calculator_insert").to_string(),
            calc.focus == Focus::Insert,
        ),
    ]);
    frame.render_widget(Paragraph::new(buttons), chunk(&rows, 1));
    // Button hit rects: the drawn " [ Run ] [ Insert ] " cells, so they can
    // follow the row when a mirrored layout right-aligns it.
    let run_w = u16::try_from((t!("ui.calculator_run").chars().count()).plus(5)).unwrap_or(0);
    let insert_w = u16::try_from((t!("ui.calculator_insert").chars().count()).plus(5)).unwrap_or(0);
    app.layout.calculator_rects[1] = Rect {
        x: (chunk(&rows, 1).x).plus(1),
        y: chunk(&rows, 1).y,
        width: run_w.min(chunk(&rows, 1).width.minus(1)),
        height: 1,
    };
    app.layout.calculator_rects[2] = Rect {
        x: (chunk(&rows, 1).x).plus(1).plus(run_w),
        y: chunk(&rows, 1).y,
        width: insert_w.min(chunk(&rows, 1).width.minus(run_w.plus(1))),
        height: 1,
    };

    // Result or error line.
    let result_line = match &calc.outcome {
        Some(Outcome::Ok(v)) => Line::from(Span::styled(format!(" = {v}"), theme::base())),
        Some(Outcome::Err(e)) => Line::from(Span::styled(format!(" {e}"), theme::dim())),
        None => Line::from(""),
    };
    frame.render_widget(Paragraph::new(result_line), chunk(&rows, 2));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hint.to_string(), theme::dim()))),
        chunk(&rows, 3),
    );
    mirror_calculator(app, frame, inner);
}

/// In a mirrored layout, right-align the calculator's rows and move its button
/// rectangles with them (T564).
fn mirror_calculator(app: &mut App, frame: &mut Frame, inner: Rect) {
    if !super::layout_mirrored(app) {
        return;
    }
    let reflection = super::bidi::reflect_rows(
        frame.buffer_mut(),
        inner.x,
        inner.right(),
        inner.y,
        inner.bottom(),
    );
    reflection.shift(&mut app.layout.calculator_rects[1]);
    reflection.shift(&mut app.layout.calculator_rects[2]);
}

/// Draw the unit converter with its from/to unit and value fields.
pub(super) fn draw_unit_converter(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::unit_converter_tool::{Focus, UNITS};
    let Some(conv) = app.unit_converter.as_ref() else {
        return;
    };

    let title = t!("menu.item.tools.convert.unit");
    let hint = t!("ui.unit_converter_hint");
    let width = 46u16.min(area.width.minus(2)).max(28);
    let height = 8u16.min(area.height); // border + value + from + to + blank + hint + border
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // value
            Constraint::Length(1), // from
            Constraint::Length(1), // to + output
            Constraint::Length(1), // blank
            Constraint::Min(1),    // hint
        ])
        .split(inner);

    let field_style = |focused: bool| {
        if focused {
            theme::selected()
        } else {
            theme::base()
        }
    };

    // Value field.
    let caret = if conv.focus == Focus::Value { "_" } else { "" };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {:<8}", t!("ui.unit_value")), theme::dim()),
            Span::styled(
                format!("{}{caret}", conv.value),
                field_style(conv.focus == Focus::Value),
            ),
        ])),
        chunk(&rows, 0),
    );
    // From selector.
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {:<8}", t!("ui.unit_from")), theme::dim()),
            Span::styled(
                format!("‹ {} ›", UNITS.get(conv.from).map_or("", |u| u.label)),
                field_style(conv.focus == Focus::From),
            ),
        ])),
        chunk(&rows, 1),
    );
    // To selector, with the live output to its right.
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {:<8}", t!("ui.unit_to")), theme::dim()),
            Span::styled(
                format!("‹ {} ›", UNITS.get(conv.to).map_or("", |u| u.label)),
                field_style(conv.focus == Focus::To),
            ),
            Span::styled(format!("   = {}", conv.output_text()), theme::base()),
        ])),
        chunk(&rows, 2),
    );
    app.layout.unit_converter_rows = [chunk(&rows, 0), chunk(&rows, 1), chunk(&rows, 2)];

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hint.to_string(), theme::dim()))),
        chunk(&rows, 4),
    );
}

#[cfg(test)]
#[path = "tool_panels_tests_r4.rs"]
mod tests_r4;

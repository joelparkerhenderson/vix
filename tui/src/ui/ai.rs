//! AI overlays: the reviewable AI-diff hunk viewer and the persistent AI chat
//! panel.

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

use crate::app::App;
use crate::theme::{self, icon};

#[allow(
    clippy::too_many_lines,
    reason = "a single linear frame-drawing routine for one overlay"
)]
/// Draw the reviewable AI-diff hunk viewer overlay. No-op when no review is pending.
pub(super) fn draw_ai_diff(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(review) = app.ai_diff_review() else {
        return;
    };
    render_ai_diff(review, frame, area);
}

#[allow(
    clippy::too_many_lines,
    reason = "a single linear frame-drawing routine for one overlay"
)]
fn render_ai_diff(review: &crate::ai_diff::Review, frame: &mut Frame, area: Rect) {
    use crate::ai_diff::Seg;
    let width = area.width.times(8).quot(10).clamp_fit(30, area.width);
    let height = area.height.times(8).quot(10).clamp_fit(8, area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let title = format!(
        " {} {} ({}/{}) ",
        icon::INFO,
        t!("ui.ai_diff"),
        review.accepted_count(),
        review.change_count()
    );
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(title);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body = chunk(&chunks, 0);
    let positions = review.change_positions();
    let selected_seg = positions.get(review.selected).copied();

    let mut lines: Vec<Line> = Vec::new();
    for (i, seg) in review.segs.iter().enumerate() {
        match seg {
            Seg::Equal(ls) => {
                for l in ls {
                    lines.push(Line::from(Span::styled(
                        format!("  {}", l.trim_end_matches('\n')),
                        theme::dim(),
                    )));
                }
            }
            Seg::Change { old, new, accepted } => {
                let here = Some(i) == selected_seg;
                let marker = if here { "▸" } else { " " };
                for l in old {
                    let style = Style::default().fg(Color::Red).add_modifier(Modifier::DIM);
                    lines.push(Line::from(Span::styled(
                        format!("{marker} - {}", l.trim_end_matches('\n')),
                        style,
                    )));
                }
                for l in new {
                    let mut style = Style::default().fg(Color::Green);
                    if !accepted {
                        style = style.add_modifier(Modifier::DIM | Modifier::CROSSED_OUT);
                    } else if here {
                        style = style.add_modifier(Modifier::BOLD);
                    }
                    lines.push(Line::from(Span::styled(
                        format!("{marker} + {}", l.trim_end_matches('\n')),
                        style,
                    )));
                }
            }
        }
    }
    // Scroll so the selected hunk stays visible: anchor the view near it.
    let view_h = usize::from(body.height);
    let anchor = selected_seg.map_or(0, |sid| {
        review
            .segs
            .get(..sid)
            .unwrap_or(&[])
            .iter()
            .map(seg_line_count)
            .sum::<usize>()
    });
    let start = anchor.minus(view_h.quot(3)).min(lines.len().minus(view_h));
    let window: Vec<Line> = lines.into_iter().skip(start).take(view_h).collect();
    frame.render_widget(Paragraph::new(window), body);

    let hint = Line::from(Span::styled(
        t!("ui.ai_diff_hint").to_string(),
        theme::dim(),
    ));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 1));
}

/// Number of rendered lines a diff segment occupies (old + new for a change).
fn seg_line_count(seg: &crate::ai_diff::Seg) -> usize {
    match seg {
        crate::ai_diff::Seg::Equal(ls) => ls.len(),
        crate::ai_diff::Seg::Change { old, new, .. } => old.len().plus(new.len()),
    }
}

/// Draw the AI chat panel overlay (conversation, input line). No-op when the
/// panel is closed.
pub(super) fn draw_ai_panel(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(panel) = app.ai_panel.as_mut() else {
        return;
    };
    let title = if panel.busy {
        t!("ui.ai_thinking")
    } else {
        t!("menu.ai")
    };
    app.layout.ai_panel = draw_conversation(
        panel,
        frame,
        area,
        &title,
        &t!("ui.ai_panel_hint"),
        true,
        None,
    );
}

/// Draw a native provider conversation using the same grid in every host.
#[cfg(feature = "ai-agents")]
pub(super) fn draw_native_conversation(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(native) = &mut app.native_panel else {
        return;
    };
    if !native.awaiting_approval()
        && let Some(list) = &mut native.queue_list
    {
        super::choice_list::draw_picker(list, frame, area);
        return;
    }
    let name = native.conversation.transcript.provider.name();
    let title = if native.panel.busy {
        t!(
            "ui.agent_title_busy",
            provider = name,
            state = t!("ui.ai_thinking")
        )
        .to_string()
    } else {
        name.to_owned()
    };
    let title = match native
        .conversation
        .worktree()
        .as_deref()
        .and_then(|p| p.file_name())
    {
        Some(branch) => format!("{title} · {}", branch.to_string_lossy()),
        None => title,
    };
    let hint = if native.handoff.is_some() {
        t!("ui.agent_handoff_preview", provider = name)
    } else if native.awaiting_approval() {
        t!("ui.agent_decision")
    } else if native.stop_armed {
        t!("status.agent_esc_again")
    } else if native.panel.busy {
        t!("ui.agent_running_hint")
    } else {
        t!("ui.agent_conversation_hint")
    };
    let show_input = native.handoff.is_none();
    let queue = native.conversation.follow_ups();
    let summary = queue
        .front()
        .filter(|_| show_input && !native.awaiting_approval())
        .map(|prompt| {
            let next: String = prompt
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(100)
                .collect();
            let next = vix_acp::display::sanitize(&next);
            if native.queue_paused {
                t!("ui.agent_queue_paused", count = queue.len(), next = next).to_string()
            } else {
                t!("ui.agent_queue_active", count = queue.len(), next = next).to_string()
            }
        });
    draw_conversation(
        native.displayed_panel(),
        frame,
        area,
        &title,
        &hint,
        show_input,
        summary.as_deref(),
    );
}

fn draw_conversation(
    panel: &mut crate::ai_panel::Panel,
    frame: &mut Frame,
    area: Rect,
    title: &str,
    hint: &str,
    show_input: bool,
    queue_summary: Option<&str>,
) -> Rect {
    use crate::ai_panel::Role;
    let width = area.width.times(7).quot(10).clamp_fit(30, area.width);
    let height = area.height.times(7).quot(10).clamp_fit(8, area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(2)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let title = format!(" {} {} ", icon::INFO, title);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(title);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(u16::from(queue_summary.is_some())),
            Constraint::Length(u16::from(show_input)),
            Constraint::Length(1),
        ])
        .split(inner);
    let body = chunk(&chunks, 0);
    let view_h = usize::from(body.height);
    let view_w = usize::from(body.width);
    let lines: Vec<Line> = {
        let visible = panel.visible(view_w, view_h);
        visible
            .into_iter()
            .map(|(role, text)| {
                let style = match role {
                    Role::User => theme::base().add_modifier(Modifier::BOLD),
                    Role::Assistant => theme::base(),
                    Role::Error => theme::dim().add_modifier(Modifier::ITALIC),
                };
                Line::from(Span::styled(text, style))
            })
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), body);

    if let Some(summary) = queue_summary {
        frame.render_widget(
            Paragraph::new(summary).style(theme::dim()),
            chunk(&chunks, 1),
        );
    }

    // Input line: a leading prompt glyph then the in-progress text plus a
    // caret. Pasted text may hold control or bidi characters: drawn sanitized.
    let input = vix_acp::display::sanitize(&panel.input.replace('\n', " ↵ "));
    let input_line = Line::from(vec![
        Span::styled("› ", theme::title(true).add_modifier(Modifier::BOLD)),
        Span::raw(input),
        Span::styled("▏", theme::dim()),
    ]);
    frame.render_widget(Paragraph::new(input_line), chunk(&chunks, 2));

    let hint = Line::from(Span::styled(hint, theme::dim()));
    frame.render_widget(Paragraph::new(hint), chunk(&chunks, 3));
    body
}

/// The docked agent plan pane (T635, `ai.agent_plan_dock`): the agent's plan,
/// then its tool calls with their status. Read-only; it follows the agent live.
pub(super) fn draw_agent_plan_dock(app: &mut App, frame: &mut Frame, area: Rect) {
    use ratatui::widgets::Wrap;
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, false))
        .title(format!(" {} ", t!("ui.acp_plan_dock_title")));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some([plan, tools]) = app.acp_plan_sections() else {
        let hint = Paragraph::new(t!("ui.acp_plan_dock_idle").to_string())
            .style(theme::dim())
            .wrap(Wrap { trim: true });
        frame.render_widget(hint, inner);
        return;
    };
    render_agent_plan_body(frame, inner, plan, tools, app.acp_terminal_lines());
}

/// Render the plan, tool-call, and live terminal sections inside `inner`.
fn render_agent_plan_body(
    frame: &mut Frame,
    inner: Rect,
    plan: Vec<String>,
    tools: Vec<String>,
    terminals: Vec<String>,
) {
    use ratatui::widgets::Wrap;
    let heading = |key: String| Line::styled(key, theme::dim().add_modifier(Modifier::BOLD));
    let mut lines = vec![heading(t!("ui.acp_plan_heading").to_string())];
    lines.extend(plan.into_iter().map(Line::from));
    lines.push(Line::default());
    lines.push(heading(t!("ui.acp_tools_heading").to_string()));
    lines.extend(tools.into_iter().map(Line::from));
    // Agent terminals last, so their live output stays in view. The text was
    // sanitized in `vix_acp::display`: it holds no control sequences.
    if !terminals.is_empty() {
        lines.push(Line::default());
        lines.push(heading(t!("ui.acp_terminals_heading").to_string()));
        lines.extend(terminals.into_iter().map(Line::from));
    }
    // Keep the newest lines in view when the content outgrows the pane.
    let overflow = lines.len().minus(usize::from(inner.height));
    let shown: Vec<Line> = lines.into_iter().skip(overflow).collect();
    frame.render_widget(Paragraph::new(shown).wrap(Wrap { trim: false }), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn l2_ai_diff_accepted_unselected_queue_summary_and_terminals() {
        // Two accepted change hunks so one is selected (`here`) and one is not (`!here && accepted`).
        let review = crate::ai_diff::Review::from_texts("a\nkeep\nb\n", "a1\nkeep\nb1\n")
            .unwrap()
            .unwrap();
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| {
            let area = Rect::new(0, 0, 80, 20);
            render_ai_diff(&review, f, area);
            let mut panel = crate::ai_panel::Panel::open();
            draw_conversation(&mut panel, f, area, "Agent", "hint", true, Some("1 queued"));
            render_agent_plan_body(
                f,
                area,
                vec!["[done] step 1".into()],
                vec!["[ok] read".into()],
                vec!["$ cargo test".into(), "ok".into()],
            );
        })
        .unwrap();
        let buf = term.backend().buffer();
        let all: String = (0..20)
            .flat_map(|y| (0..80).map(move |x| buf[(x, y)].symbol().to_string()))
            .collect();
        assert!(all.contains("$ cargo test"), "{all}");
    }
}

//! The IM dock panel and its dialogs (T752): the conversation list, the
//! messages of the selected conversation, the input line and a key hint.
//!
//! Each message is one logical line in reading order -- `time author: text`
//! -- so a screen reader reads it naturally; unread counts and mentions are
//! written as text (`3 unread`, `@`), never shown by colour alone. Remote text
//! was sanitized when it entered the inbox; nothing here turns it into an
//! escape sequence or a hyperlink.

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
use unicode_width::UnicodeWidthChar as _;
use vix_im::{ConversationId, ConversationKind, Message, MessageKind};

use crate::app::im::ImDialog;
use crate::app::{App, Focus};
use crate::theme;

use super::ClampFit as _;

/// `HH:MM` in the system time zone for a UTC millisecond time.
fn clock(time_utc: i64) -> String {
    jiff::Timestamp::from_millisecond(time_utc).map_or_default(|t| {
        t.to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%H:%M")
            .to_string()
    })
}

/// A message as display rows before wrapping: the logical line, then (for a
/// snippet) the code lines. The flag marks rows drawn dim.
fn message_rows(app: &App, id: &ConversationId, m: &Message) -> Vec<(String, bool)> {
    let time = clock(m.time_utc);
    let author = if app.im.unverified(id, &m.author) {
        format!("{} ({})", m.author, t!("ui.im_unverified"))
    } else {
        m.author.clone()
    };
    let mut rows = vec![match &m.kind {
        MessageKind::System => (format!("{time} -- {}", m.body), true),
        MessageKind::Action => (format!("{time} * {author} {}", m.body), false),
        _ => (format!("{time} {author}: {}", m.body), false),
    }];
    if let MessageKind::Snippet { code, .. } = &m.kind {
        rows.extend(code.lines().map(|l| (format!("    {l}"), true)));
    }
    rows
}

/// Break `text` into rows at most `width` columns wide, by display width.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut cur = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used.plus(w) > width && used > 0 {
            rows.push(std::mem::take(&mut cur));
            used = 0;
        }
        cur.push(c);
        used = used.plus(w);
    }
    rows.push(cur);
    rows
}

/// One conversation-list row: a marker for the selection, the title, and
/// its unread count and mention marker as text.
fn list_row(app: &App, index: usize) -> String {
    let Some(c) = app.im.inbox.conversations().get(index) else {
        return String::new();
    };
    let marker = if index == app.im.panel.selected_index() {
        "> "
    } else {
        "  "
    };
    let mut row = format!("{marker}{}", app.im.title(&c.id));
    if c.unread > 0 {
        row.push_str("  ");
        row.push_str(&t!("ui.im_unread", count = c.unread));
    }
    if c.mentioned {
        row.push_str(" @");
    }
    row
}

/// The IM dock: a bordered column beside the editor.
pub(super) fn draw_im_dock(app: &mut App, frame: &mut Frame, area: Rect) {
    app.im.ensure_notes_history();
    let focused = app.focus == Focus::Im;
    let block = Block::default()
        .style(theme::region_base(theme::Region::RightDock))
        .borders(Borders::TOP | Borders::LEFT)
        .border_type(BorderType::Rounded)
        .border_style(theme::region_title(theme::Region::RightDock, focused))
        .title(format!(" {} ", t!("menu.im")));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.im = area;
    if inner.height < 4 || inner.width < 4 {
        return;
    }
    let count = app.im.inbox.conversations().len();
    let list_h = u16::try_from(count)
        .unwrap_or(u16::MAX)
        .clamp_fit(1, inner.height.quot(4).max(1));
    // The session's participants and where they are (T759), above its
    // messages, only while the session conversation is selected.
    let roster = if app
        .im
        .panel
        .conversation(&app.im.inbox)
        .is_some_and(|c| c.kind == ConversationKind::Session)
    {
        app.cowork_roster()
    } else {
        Vec::new()
    };
    let roster_h = u16::try_from(roster.len())
        .unwrap_or(u16::MAX)
        .min(inner.height.quot(4));
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(list_h),
            Constraint::Length(roster_h),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);
    draw_list(app, frame, chunk(&chunks, 0));
    draw_roster(&roster, frame, chunk(&chunks, 1));
    draw_messages(app, frame, chunk(&chunks, 2));
    draw_input(app, frame, chunk(&chunks, 3), focused);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("ui.im_hint").to_string(),
            theme::dim(),
        ))),
        chunk(&chunks, 4),
    );
}

/// The session roster (T759), dim, one participant per row.
fn draw_roster(roster: &[String], frame: &mut Frame, area: Rect) {
    if area.height == 0 {
        return;
    }
    let lines: Vec<Line> = roster
        .iter()
        .take(usize::from(area.height))
        .map(|row| Line::from(Span::styled(row.clone(), theme::dim())))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

/// The conversation list, scrolled to keep the selection in view.
fn draw_list(app: &mut App, frame: &mut Frame, area: Rect) {
    let rows = usize::from(area.height);
    let selected = app.im.panel.selected_index();
    let top = selected.minus(rows.minus(1));
    app.im.list_top = top;
    app.layout.im_list = area;
    let lines: Vec<Line> = (top..app.im.inbox.conversations().len())
        .take(rows)
        .map(|i| {
            let line = Line::from(list_row(app, i));
            if i == selected {
                line.style(theme::selected())
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

/// The selected conversation's messages, newest at the bottom. With a
/// message highlighted the view keeps it on screen.
fn draw_messages(app: &mut App, frame: &mut Frame, area: Rect) {
    let height = usize::from(area.height);
    let width = usize::from(area.width);
    app.im.panel.ensure_visible(&app.im.inbox, height);
    let Some(conversation) = app.im.panel.conversation(&app.im.inbox) else {
        return;
    };
    if conversation.messages.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                t!("ui.im_empty").to_string(),
                theme::dim(),
            ))),
            area,
        );
        return;
    }
    let id = conversation.id.clone();
    let highlighted = app.im.panel.selected_message();
    let anchor = highlighted.unwrap_or(conversation.messages.len().minus(1));
    // Each message's wrapped rows, from the panel's scroll offset on; then
    // start later while the anchor's last row would fall off the bottom.
    let wrapped: Vec<Vec<(String, bool)>> = conversation
        .messages
        .iter()
        .map(|m| {
            message_rows(app, &id, m)
                .into_iter()
                .flat_map(|(text, dim)| wrap(&text, width).into_iter().map(move |r| (r, dim)))
                .collect()
        })
        .collect();
    let mut start = app.im.panel.scroll().min(anchor);
    while start < anchor
        && wrapped
            .get(start..=anchor)
            .unwrap_or(&[])
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            > height
    {
        start = start.plus(1);
    }
    let mut lines: Vec<Line> = Vec::new();
    for (i, rows) in wrapped.iter().enumerate().skip(start) {
        for (text, dim) in rows {
            let style = if Some(i) == highlighted {
                theme::selected()
            } else if *dim {
                theme::dim()
            } else {
                theme::base()
            };
            lines.push(Line::from(Span::styled(text.clone(), style)));
        }
        if lines.len() >= height {
            break;
        }
    }
    lines.truncate(height);
    frame.render_widget(Paragraph::new(lines), area);
}

/// The input line with a caret when the panel has the keyboard.
fn draw_input(app: &App, frame: &mut Frame, area: Rect, focused: bool) {
    let input = app.im.panel.input();
    let cursor = app.im.panel.cursor().min(input.len());
    let (before, after) = input.split_at(cursor);
    let mut spans = vec![
        Span::styled("› ", theme::title(focused)),
        Span::raw(before.to_string()),
    ];
    if focused {
        spans.push(Span::styled("▏", theme::dim()));
    }
    spans.push(Span::raw(after.to_string()));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The **Threads…** list (T753): one row per thread -- `◆` open or `◇`
/// resolved, written out as text too, `path:line`, the message count and the
/// first message -- with the highlighted thread's messages below it, then
/// the key hint.
fn thread_lines(app: &App, ids: &[String], selected: usize, area: Rect) -> Vec<Line<'static>> {
    let rows = app.im_thread_rows(ids);
    let width = usize::from(area.width.minus(4)).clamp(20, 100);
    let list_height = usize::from(area.height).quot(3).max(3);
    let top = selected.minus(list_height.minus(1));
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (i, (thread, outdated)) in rows.iter().enumerate().skip(top).take(list_height) {
        let glyph = if thread.resolved {
            "\u{25c7}"
        } else {
            "\u{25c6}"
        };
        let mut parts = vec![format!("{glyph} {}:{}", thread.path, thread.start_line)];
        if thread.resolved {
            parts.push(format!("({})", t!("ui.im_thread_resolved")));
        }
        if *outdated {
            parts.push(format!("({})", t!("ui.im_thread_outdated")));
        }
        parts.push(format!(
            " {}",
            t!("ui.im_thread_messages", count = thread.messages.len())
        ));
        if let Some(first) = thread.messages.first() {
            parts.push(format!(" {}: {}", first.author, first.body));
        }
        let row = parts.join(" ");
        let row: String = wrap(&row, width).into_iter().next().unwrap_or_default();
        let line = Line::from(row);
        lines.push(if i == selected {
            line.style(theme::selected())
        } else {
            line
        });
    }
    if let Some((thread, _)) = rows.get(selected) {
        lines.push(Line::from(""));
        let budget = usize::from(area.height).minus(lines.len().plus(4));
        let mut detail: Vec<Line<'static>> = Vec::new();
        for m in &thread.messages {
            let text = format!("{} {}: {}", clock(m.time_utc), m.author, m.body);
            detail.extend(wrap(&text, width).into_iter().map(Line::from));
        }
        // Keep the newest messages when they do not all fit.
        let skip = detail.len().minus(budget);
        lines.extend(detail.into_iter().skip(skip));
    }
    lines.push(Line::from(Span::styled(
        t!("ui.im_threads_hint").to_string(),
        theme::dim(),
    )));
    lines
}

/// An IM dialog over the editor: the account picker, a share or clear
/// confirmation that shows exactly what will happen, or the thread list.
pub(super) fn draw_im_dialog(app: &App, frame: &mut Frame, area: Rect) {
    let Some(dialog) = app.im_dialog.as_ref() else {
        return;
    };
    let (title, body): (String, Vec<Line>) = match dialog {
        ImDialog::Accounts { names, selected } => (
            t!("menu.item.im.connect").to_string(),
            names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let line = Line::from(format!(" {n} "));
                    if i == *selected {
                        line.style(theme::selected())
                    } else {
                        line
                    }
                })
                .collect(),
        ),
        ImDialog::Share { title, message, .. } => {
            let mut lines = vec![
                Line::from(t!("ui.im_send_to", target = title.as_str()).to_string()),
                Line::from(message.body.clone()),
            ];
            if let MessageKind::Snippet { code, .. } = &message.kind {
                lines.extend(
                    code.lines()
                        .map(|l| Line::from(Span::styled(format!("  {l}"), theme::dim()))),
                );
            }
            lines.push(Line::from(Span::styled(
                t!("ui.im_confirm_hint").to_string(),
                theme::dim(),
            )));
            (t!("menu.item.im.share_selection").to_string(), lines)
        }
        ImDialog::Threads { ids, selected } => (
            t!("menu.item.im.threads").to_string(),
            thread_lines(app, ids, *selected, area),
        ),
        ImDialog::Clear { title, .. } => (
            t!("menu.item.im.clear_history").to_string(),
            vec![
                Line::from(t!("ui.im_clear_question", name = title.as_str()).to_string()),
                Line::from(Span::styled(
                    t!("ui.im_confirm_hint").to_string(),
                    theme::dim(),
                )),
            ],
        ),
    };
    let widest = body.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(widest.plus(4))
        .unwrap_or(u16::MAX)
        .clamp_fit(30, area.width);
    let height = u16::try_from(body.len().plus(2))
        .unwrap_or(u16::MAX)
        .clamp_fit(3, area.height);
    let rect = Rect {
        x: area.x.plus(area.width.minus(width).quot(2)),
        y: area.y.plus(area.height.minus(height).quot(3)),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .style(theme::base())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::title(true))
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    frame.render_widget(Paragraph::new(body), inner);
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrap_breaks_by_display_width() {
        assert_eq!(wrap("abcdef", 4), vec!["abcd", "ef"]);
        // Wide characters take two columns each.
        assert_eq!(wrap("漢字漢字", 4), vec!["漢字", "漢字"]);
        assert_eq!(wrap("", 4), vec![""]);
    }

    #[test]
    fn draw_roster_renders_rows_and_skips_zero_height() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        let roster = vec!["alice".to_string(), "bob".to_string()];
        let mut term = Terminal::new(TestBackend::new(20, 4)).unwrap();
        term.draw(|frame| {
            super::draw_roster(&roster, frame, ratatui::layout::Rect::new(0, 0, 20, 0));
            super::draw_roster(&roster, frame, ratatui::layout::Rect::new(0, 0, 20, 2));
        })
        .unwrap();
        let buf = term.backend().buffer();
        let text: String = (0..20).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(text.contains("alice"), "{text:?}");
    }

    #[test]
    fn l2_im_dock_and_dialogs_cover_session_scroll_highlight_and_threads() {
        use super::{draw_im_dialog, draw_im_dock, draw_messages};
        use crate::app::cov4::{app_at, temp};
        use crate::app::im::ImDialog;
        use ratatui::{Terminal, backend::TestBackend, layout::Rect};
        use vix_im::{Conversation, ConversationId, ConversationKind, Message};

        let dir = temp("l2-im-cov");
        let mut app = app_at(&dir);
        app.settings_path = Some(dir.join("vix-test-config.toml"));
        let mut term = Terminal::new(TestBackend::new(60, 12)).unwrap();
        let screen = |term: &Terminal<TestBackend>| -> String {
            let buf = term.backend().buffer();
            (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        // Empty inbox hits draw_messages early return.
        app.im.inbox = vix_im::Inbox::new("me", vix_im::CaseMapping::Rfc1459);
        term.draw(|f| draw_messages(&mut app, f, Rect::new(0, 0, 40, 6)))
            .unwrap();
        assert_eq!(screen(&term).trim(), "", "nothing to draw");

        // Session conversation exercises cowork_roster branch + overflowing message scroll + selection.
        let sess = ConversationId::new("session/demo");
        app.im.inbox.add(Conversation::new(
            sess.clone(),
            ConversationKind::Session,
            "Session",
        ));
        for i in 0..12 {
            app.im
                .inbox
                .push(&sess, Message::text("bob", i, format!("line {i} hello")));
        }
        app.im.panel.select(&mut app.im.inbox, &sess);
        app.im.panel.up(&app.im.inbox);
        term.draw(|f| draw_im_dock(&mut app, f, Rect::new(0, 0, 50, 10)))
            .unwrap();
        // The dock scrolls to the newest lines, so the last message shows and
        // the first, scrolled off, does not.
        let dock = screen(&term);
        assert!(dock.contains("line 11 hello"), "{dock}");
        assert!(!dock.contains("line 0 hello"), "{dock}");

        // Share dialog with plain text (non-Snippet) covers false branch of Snippet check.
        app.im_dialog = Some(ImDialog::Share {
            to: sess,
            title: "Session".into(),
            message: Message::text("me", 0, "plain share"),
        });
        term.draw(|f| draw_im_dialog(&app, f, Rect::new(0, 0, 60, 12)))
            .unwrap();
        assert!(screen(&term).contains("plain share"), "{}", screen(&term));

        // Threads dialog: empty list, outdated thread, and thread with no messages.
        app.im_dialog = Some(ImDialog::Threads {
            ids: Vec::new(),
            selected: 0,
        });
        term.draw(|f| draw_im_dialog(&app, f, Rect::new(0, 0, 60, 12)))
            .unwrap();
        let empty = screen(&term);
        assert!(!empty.contains(".rs"), "{empty}");

        app.im.threads.threads.push(vix_im::Thread {
            id: "t-out".into(),
            path: "missing.rs".into(),
            anchor_text: "old".into(),
            context_before: Vec::new(),
            context_after: Vec::new(),
            start_line: 1,
            end_line: 1,
            resolved: false,
            messages: vec![Message::text("alice", 10, "stale")],
        });
        app.im.threads.outdated.insert("t-out".into());
        app.im.threads.threads.push(vix_im::Thread {
            id: "t-empty".into(),
            path: "empty.rs".into(),
            anchor_text: "x".into(),
            context_before: Vec::new(),
            context_after: Vec::new(),
            start_line: 2,
            end_line: 2,
            resolved: false,
            messages: Vec::new(),
        });
        app.im_dialog = Some(ImDialog::Threads {
            ids: vec!["t-out".into(), "t-empty".into()],
            selected: 0,
        });
        term.draw(|f| draw_im_dialog(&app, f, Rect::new(0, 0, 60, 12)))
            .unwrap();
        // Both threads are listed by file.
        let listed = screen(&term);
        assert!(
            listed.contains("missing.rs") && listed.contains("empty.rs"),
            "{listed}"
        );
    }
}

#[cfg(test)]
mod cov_r3;

//! The IM dock panel's state, over [`vix_im`]: which conversation is
//! selected, the message list's highlight and scroll, the input line, and
//! what Enter does. Drawing lives in the App shell (`tui/src/ui/`); this
//! crate never draws, sends or opens anything. [`Panel::key`] turns a key
//! into an [`Outcome`] for the App to carry out.
//!
//! # Design
//!
//! The panel owns *view* state only; the conversations themselves live in the
//! [`Inbox`], which every method that needs messages takes by reference. That
//! keeps one source of truth and means the panel can never show a stale
//! message list -- but it also means the stored `selected` / `message`
//! indices can fall out of range when the inbox shrinks, which is what
//! [`Panel::clamp`] repairs. Index arithmetic is saturating throughout.
//!
//! Spec: `crates/vix-im-panel/spec/index.md`.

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

use vix_im::{CodeRef, Command, CommandError, Conversation, ConversationId, Inbox, Input};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// The index of the last of `len` items; with none, 0 (the declared position
/// of an empty list).
fn last_index(len: usize) -> usize {
    sub_or(len, 1, 0)
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// Which part of the panel has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Focus {
    /// The input line at the bottom.
    #[default]
    Input,
    /// The message list, with one message highlighted.
    Messages,
}

/// What submitting the input line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Submit {
    /// Send this text to the selected conversation.
    Send(String),
    /// Run a slash command.
    Command(Command),
    /// The line is not a valid command; it stays in the input to be fixed.
    Error(CommandError),
    /// Nothing to send (an empty or blank line).
    Nothing,
}

/// What the App should do after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// Nothing beyond redrawing.
    None,
    /// The input line was submitted.
    Submit(Submit),
    /// Open this code reference (Enter on a message that has one). The App
    /// resolves it with [`vix_im::resolve_in_root`] before opening.
    Open(CodeRef),
    /// Another conversation was selected (and marked read).
    Selected(ConversationId),
    /// Give focus back to the editor (`Esc`).
    Close,
}

/// The panel's state.
///
/// # Examples
///
/// ```
/// use vix_im_panel::Panel;
///
/// let mut panel = Panel::new();
/// panel.insert_str("hello");
/// assert_eq!(panel.input(), "hello");
/// panel.left();
/// panel.backspace();
/// assert_eq!(panel.input(), "helo");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Panel {
    /// Index of the selected conversation in the inbox.
    selected: usize,
    /// Whether the input line or the message list has the keyboard.
    focus: Focus,
    /// Highlighted message index; meaningful only while `focus` is `Messages`.
    message: usize,
    /// First visible message row, written by `ensure_visible`.
    scroll: usize,
    /// The input line (never contains control characters or newlines).
    input: String,
    /// Cursor position as a byte offset; invariant: always on a char boundary.
    cursor: usize,
}

impl Panel {
    /// A panel on the first conversation, with an empty input line.
    #[must_use]
    pub fn new() -> Panel {
        Panel::default()
    }

    /// The selected conversation's position in the inbox.
    #[must_use]
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// The selected conversation, if the inbox has any.
    #[must_use]
    pub fn conversation<'a>(&self, inbox: &'a Inbox) -> Option<&'a Conversation> {
        inbox.conversations().get(self.selected)
    }

    /// The selected conversation's id.
    #[must_use]
    pub fn selected_id<'a>(&self, inbox: &'a Inbox) -> Option<&'a ConversationId> {
        self.conversation(inbox).map(|c| &c.id)
    }

    /// Select conversation `id`, mark it read and put focus on the input.
    /// `false` (and nothing changes) if there is no such conversation.
    pub fn select(&mut self, inbox: &mut Inbox, id: &ConversationId) -> bool {
        let Some(at) = inbox.index_of(id) else {
            return false;
        };
        self.select_index(inbox, at);
        true
    }

    /// Select the conversation at `at` (must be in range): mark it read, focus
    /// the input and put the highlight on its newest message. Shared by every
    /// way of changing conversation so they behave identically.
    fn select_index(&mut self, inbox: &mut Inbox, at: usize) {
        let Some(conversation) = inbox.conversations().get(at) else {
            return;
        };
        let id = conversation.id.clone();
        let newest = last_index(conversation.messages.len());
        self.selected = at;
        self.focus = Focus::Input;
        inbox.mark_read(&id);
        self.message = newest;
        self.scroll = 0;
    }

    /// Select the next conversation (`Tab`), wrapping; marks it read.
    pub fn next_conversation(&mut self, inbox: &mut Inbox) -> Option<ConversationId> {
        let len = inbox.conversations().len();
        if len == 0 {
            return None;
        }
        // `selected` may be stale after removals, so bring it in range first;
        // after the last conversation the selection wraps to the first.
        let current = self.selected.min(last_index(len));
        let next = current.checked_add(1).filter(|n| *n < len).unwrap_or(0);
        self.select_index(inbox, next);
        self.selected_id(inbox).cloned()
    }

    /// Select the previous conversation (`Shift+Tab`), wrapping; marks it
    /// read.
    pub fn prev_conversation(&mut self, inbox: &mut Inbox) -> Option<ConversationId> {
        let len = inbox.conversations().len();
        if len == 0 {
            return None;
        }
        // Before the first conversation the selection wraps to the last.
        let last = last_index(len);
        let current = self.selected.min(last);
        let previous = current.checked_sub(1).unwrap_or(last);
        self.select_index(inbox, previous);
        self.selected_id(inbox).cloned()
    }

    /// Keep the selection in range after conversations were removed.
    pub fn clamp(&mut self, inbox: &Inbox) {
        self.selected = self.selected.min(last_index(inbox.conversations().len()));
        let len = self.conversation(inbox).map_or(0, |c| c.messages.len());
        self.message = self.message.min(last_index(len));
        if len == 0 {
            self.focus = Focus::Input;
        }
    }

    /// Which part has the keyboard.
    #[must_use]
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// The highlighted message's index, when the message list has focus.
    #[must_use]
    pub fn selected_message(&self) -> Option<usize> {
        (self.focus == Focus::Messages).then_some(self.message)
    }

    /// The first message row shown, as last set by [`Panel::ensure_visible`].
    #[must_use]
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Scroll so the highlighted message shows in a list `height` rows
    /// tall. With the input focused, the newest messages show.
    pub fn ensure_visible(&mut self, inbox: &Inbox, height: usize) {
        let len = self.conversation(inbox).map_or(0, |c| c.messages.len());
        let target = match self.focus {
            Focus::Messages => self.message,
            Focus::Input => last_index(len),
        };
        self.scroll = vix_list_state::ensure_visible(target, self.scroll, height, len);
    }

    /// Up: from an empty input line, into the message list at the newest
    /// message; in the list, one message up. Up in a non-empty input does
    /// nothing.
    pub fn up(&mut self, inbox: &Inbox) {
        let len = self.conversation(inbox).map_or(0, |c| c.messages.len());
        match self.focus {
            Focus::Input if self.input.is_empty() && len > 0 => {
                self.focus = Focus::Messages;
                self.message = last_index(len);
            }
            Focus::Input => {}
            Focus::Messages => self.message = vix_list_state::up(self.message),
        }
    }

    /// Down: one message down; past the newest, back to the input line.
    pub fn down(&mut self, inbox: &Inbox) {
        let len = self.conversation(inbox).map_or(0, |c| c.messages.len());
        if self.focus == Focus::Messages {
            if self.message.checked_add(1).is_none_or(|next| next >= len) {
                self.focus = Focus::Input;
            } else {
                self.message = vix_list_state::down(self.message, len);
            }
        }
    }

    /// The code reference on the highlighted message, for Enter to open.
    #[must_use]
    pub fn selected_code_ref(&self, inbox: &Inbox) -> Option<CodeRef> {
        let index = self.selected_message()?;
        self.conversation(inbox)?.messages.get(index)?.code_ref()
    }

    /// The input line.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The cursor's byte offset in the input line (always a character
    /// boundary).
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Replace the input line, cursor at its end (to edit a recalled line).
    pub fn set_input(&mut self, text: &str) {
        self.input.clear();
        self.cursor = 0;
        self.insert_str(text);
    }

    /// Insert a character at the cursor. Control characters are ignored.
    pub fn insert_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.focus = Focus::Input;
        self.input.insert(self.cursor, c);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: the cursor is a byte offset in the input, and after the insert the input is at least cursor + len_utf8 long"
        )]
        {
            self.cursor += c.len_utf8();
        }
    }

    /// Insert pasted text at the cursor, sanitized to one line.
    pub fn insert_str(&mut self, text: &str) {
        let clean = vix_im::sanitize(text);
        self.focus = Focus::Input;
        // Sanitizing collapses to a single line, so the input never holds a
        // newline; `clean.len()` (bytes) keeps `cursor` on a boundary.
        self.input.insert_str(self.cursor, &clean);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: after the insert the input is at least cursor + clean.len() long"
        )]
        {
            self.cursor += clean.len();
        }
    }

    /// Delete the character before the cursor.
    pub fn backspace(&mut self) {
        if let Some(prev) = self.prev_boundary() {
            self.input.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
    }

    /// Delete the character under the cursor.
    pub fn delete(&mut self) {
        if let Some(next) = self.next_boundary() {
            self.input.replace_range(self.cursor..next, "");
        }
    }

    /// Move the cursor one character left.
    pub fn left(&mut self) {
        if let Some(prev) = self.prev_boundary() {
            self.cursor = prev;
        }
    }

    /// Move the cursor one character right.
    pub fn right(&mut self) {
        if let Some(next) = self.next_boundary() {
            self.cursor = next;
        }
    }

    /// Move the cursor to the start of the line.
    pub fn home(&mut self) {
        self.cursor = 0;
    }

    /// Move the cursor to the end of the line.
    pub fn end(&mut self) {
        self.cursor = self.input.len();
    }

    /// Empty the input line.
    pub fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
    }

    /// Byte offset of the character before the cursor, if any.
    fn prev_boundary(&self) -> Option<usize> {
        self.input
            .get(..self.cursor)?
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
    }

    /// Byte offset just past the character under the cursor, if any.
    fn next_boundary(&self) -> Option<usize> {
        let c = self.input.get(self.cursor..)?.chars().next()?;
        self.cursor.checked_add(c.len_utf8())
    }

    /// Submit the input line. Text and valid commands clear the line; an
    /// invalid command stays so it can be fixed; a blank line does nothing.
    pub fn submit(&mut self) -> Submit {
        if self.input.trim().is_empty() {
            return Submit::Nothing;
        }
        let result = match vix_im::parse_input(&self.input) {
            Ok(Input::Text(text)) => Submit::Send(text),
            Ok(Input::Command(command)) => Submit::Command(command),
            // `Input` is non-exhaustive; any future variant is treated as nothing to do.
            Ok(_) => Submit::Nothing,
            // Return before `clear_input` so the bad command stays editable.
            Err(error) => return Submit::Error(error),
        };
        self.clear_input();
        result
    }

    /// Handle a key press.
    ///
    /// `Enter` submits the input, or on a highlighted message with a code
    /// reference asks to open it; `Tab`/`Shift+Tab` cycle conversations;
    /// `Up`/`Down` move between the input and the message list; `Left`,
    /// `Right`, `Home`, `End`, `Backspace`, `Delete` and typed characters
    /// edit the input (typing in the list moves to the input first); `Esc`
    /// gives focus back to the editor.
    pub fn key(&mut self, key: KeyEvent, inbox: &mut Inbox) -> Outcome {
        // Kitty-protocol terminals report releases too; acting on them would
        // double every keystroke.
        if key.is_release() {
            return Outcome::None;
        }
        let selected = |id: Option<ConversationId>| id.map_or(Outcome::None, Outcome::Selected);
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            // Terminals deliver Shift+Tab either as `BackTab` or as `Tab` + SHIFT.
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                return selected(self.prev_conversation(inbox));
            }
            KeyCode::BackTab => return selected(self.prev_conversation(inbox)),
            KeyCode::Tab => return selected(self.next_conversation(inbox)),
            KeyCode::Up => self.up(inbox),
            KeyCode::Down => self.down(inbox),
            KeyCode::Enter => {
                return match self.focus {
                    Focus::Input => Outcome::Submit(self.submit()),
                    Focus::Messages => self
                        .selected_code_ref(inbox)
                        .map_or(Outcome::None, Outcome::Open),
                };
            }
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            // Ctrl/Alt chords are not text; leave them for the host's keymap.
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.insert_char(c);
            }
            _ => {}
        }
        Outcome::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vix_im::{CaseMapping, ConversationKind, Message, Presence};

    fn inbox() -> Inbox {
        let mut inbox = Inbox::new("ana", CaseMapping::Rfc1459);
        for (id, title) in [("a", "#vix"), ("b", "#rust"), ("c", "Notes")] {
            inbox.add(Conversation::new(
                ConversationId::new(id),
                ConversationKind::Room,
                title,
            ));
        }
        inbox
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn typed(panel: &mut Panel, inbox: &mut Inbox, text: &str) {
        for c in text.chars() {
            panel.key(press(KeyCode::Char(c)), inbox);
        }
    }

    #[test]
    fn input_editing() {
        let mut p = Panel::new();
        for c in "héllo".chars() {
            p.insert_char(c);
        }
        assert_eq!((p.input(), p.cursor()), ("héllo", 6));
        p.left();
        p.left();
        p.backspace();
        assert_eq!(p.input(), "hélo");
        p.home();
        p.delete();
        p.insert_char('J');
        assert_eq!(p.input(), "Jélo");
        p.end();
        p.right();
        p.delete();
        p.insert_str("\u{1b}[31m!\n?");
        assert_eq!((p.input(), p.cursor()), ("Jélo! ?", 8));
        p.insert_char('\u{7}');
        assert_eq!(p.input(), "Jélo! ?");
        p.home();
        p.left();
        p.backspace();
        assert_eq!(p.cursor(), 0);
    }

    #[test]
    fn submit_variants() {
        let mut p = Panel::new();
        assert_eq!(p.submit(), Submit::Nothing);
        p.set_input("   ");
        assert_eq!(p.submit(), Submit::Nothing);
        p.set_input("see a.rs:3");
        assert_eq!(p.submit(), Submit::Send("see a.rs:3".into()));
        assert_eq!(p.input(), "");
        p.set_input("//etc");
        assert_eq!(p.submit(), Submit::Send("/etc".into()));
        p.set_input("/status busy");
        assert_eq!(p.submit(), Submit::Command(Command::Status(Presence::Busy)));
        p.set_input("/bogus");
        assert_eq!(
            p.submit(),
            Submit::Error(CommandError::Unknown("bogus".into()))
        );
        assert_eq!(p.input(), "/bogus");
    }

    #[test]
    fn tab_cycles_and_marks_read() {
        let mut inbox = inbox();
        let b = ConversationId::new("b");
        inbox.push(&b, Message::text("bo", 1, "hi"));
        let mut p = Panel::new();
        assert_eq!(
            p.key(press(KeyCode::Tab), &mut inbox),
            Outcome::Selected(b.clone())
        );
        assert_eq!(inbox.total_unread(), 0);
        p.key(press(KeyCode::Tab), &mut inbox);
        assert_eq!(
            p.key(press(KeyCode::Tab), &mut inbox),
            Outcome::Selected(ConversationId::new("a"))
        );
        assert_eq!(
            p.key(press(KeyCode::BackTab), &mut inbox),
            Outcome::Selected(ConversationId::new("c"))
        );
        let shift_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT);
        assert_eq!(p.key(shift_tab, &mut inbox), Outcome::Selected(b));
        let mut empty = Inbox::new("ana", CaseMapping::Ascii);
        assert_eq!(p.key(press(KeyCode::Tab), &mut empty), Outcome::None);
    }

    #[test]
    fn up_enters_list_and_enter_opens_reference() {
        let mut inbox = inbox();
        let a = ConversationId::new("a");
        inbox.push(&a, Message::text("bo", 1, "look at src/app.rs:42:7"));
        inbox.push(&a, Message::text("bo", 2, "no reference here"));
        let mut p = Panel::new();
        p.select(&mut inbox, &a);
        // Up in a non-empty input does nothing.
        typed(&mut p, &mut inbox, "x");
        p.key(press(KeyCode::Up), &mut inbox);
        assert_eq!(p.focus(), Focus::Input);
        p.key(press(KeyCode::Backspace), &mut inbox);
        p.key(press(KeyCode::Up), &mut inbox);
        assert_eq!(p.selected_message(), Some(1));
        assert_eq!(p.key(press(KeyCode::Enter), &mut inbox), Outcome::None);
        p.key(press(KeyCode::Up), &mut inbox);
        let mut want = CodeRef::new("src/app.rs", 42);
        want.column = Some(7);
        assert_eq!(
            p.key(press(KeyCode::Enter), &mut inbox),
            Outcome::Open(want)
        );
        p.key(press(KeyCode::Down), &mut inbox);
        p.key(press(KeyCode::Down), &mut inbox);
        assert_eq!(p.focus(), Focus::Input);
        assert_eq!(p.selected_message(), None);
    }

    #[test]
    fn typing_in_list_goes_to_input_and_enter_submits() {
        let mut inbox = inbox();
        let a = ConversationId::new("a");
        inbox.push(&a, Message::text("bo", 1, "hi"));
        let mut p = Panel::new();
        p.select(&mut inbox, &a);
        p.key(press(KeyCode::Up), &mut inbox);
        typed(&mut p, &mut inbox, "/me waves");
        assert_eq!(p.focus(), Focus::Input);
        assert_eq!(
            p.key(press(KeyCode::Enter), &mut inbox),
            Outcome::Submit(Submit::Command(Command::Me("waves".into())))
        );
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        p.key(ctrl_c, &mut inbox);
        assert_eq!(p.input(), "");
        assert_eq!(p.key(press(KeyCode::Esc), &mut inbox), Outcome::Close);
    }

    #[test]
    fn scroll_and_clamp() {
        let mut inbox = inbox();
        let c = ConversationId::new("c");
        for t in 0..10 {
            inbox.push(&c, Message::text("bo", t, "x"));
        }
        let mut p = Panel::new();
        p.select(&mut inbox, &c);
        p.ensure_visible(&inbox, 4);
        assert_eq!(p.scroll(), 6);
        p.up(&inbox);
        for _ in 0..9 {
            p.up(&inbox);
        }
        p.ensure_visible(&inbox, 4);
        assert_eq!((p.selected_message(), p.scroll()), (Some(0), 0));
        inbox.remove(&c);
        p.clamp(&inbox);
        assert_eq!(p.selected_index(), 1);
        assert_eq!(p.focus(), Focus::Input);
        assert!(!p.select(&mut inbox, &c));
    }

    #[test]
    fn key_handles_editing_navigation_release_and_shift_tab() {
        let mut inbox = inbox();
        let mut p = Panel::new();
        // Release events are ignored.
        let mut rel = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        rel.kind = vix_input::KeyEventKind::Release;
        assert_eq!(p.key(rel, &mut inbox), Outcome::None);
        assert_eq!(p.input(), "");

        // Typing, cursor movement, Home/End, Backspace, Delete.
        for c in "abc".chars() {
            p.key(press(KeyCode::Char(c)), &mut inbox);
        }
        p.key(press(KeyCode::Left), &mut inbox);
        p.key(press(KeyCode::Right), &mut inbox);
        p.key(press(KeyCode::Home), &mut inbox);
        p.key(press(KeyCode::Delete), &mut inbox);
        p.key(press(KeyCode::End), &mut inbox);
        p.key(press(KeyCode::Backspace), &mut inbox);
        assert_eq!(p.input(), "b");

        // Shift+Tab and BackTab cycle conversations.
        let shift_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT);
        let _ = p.key(shift_tab, &mut inbox);
        let _ = p.key(press(KeyCode::BackTab), &mut inbox);
        let _ = p.key(press(KeyCode::Tab), &mut inbox);
    }
}

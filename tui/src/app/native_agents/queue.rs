//! Review and change waiting prompts while delivery is paused.
use super::{App, KeyCode, KeyEvent, NativePanel, sanitize};
use std::io;
use vix_choice_list::Panel;
use vix_input::KeyModifiers;

impl NativePanel {
    fn waiting_rows(&self) -> Vec<String> {
        self.conversation
            .follow_ups()
            .iter()
            .map(|prompt| {
                let preview: String = prompt.trim_start().chars().take(160).collect();
                sanitize(&preview)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    /// The lock on the conversation gives this list one writer. Opening it
    /// pauses dispatch, so two identical prompts can be selected by position.
    pub(super) fn queue_list_key(&mut self, key: KeyEvent, status: &mut String) -> bool {
        let Some(list) = &mut self.queue_list else {
            if key.code != KeyCode::Char('l') || !App::ctrl(&key) {
                return false;
            }
            if !self.conversation.follow_ups().is_empty() {
                self.pause_follow_ups();
                self.queue_list = Some(Panel::new(
                    t!("ui.agent_queue_list").to_string(),
                    t!("ui.agent_queue_keys").to_string(),
                    self.waiting_rows(),
                ));
            }
            return true;
        };
        let selected = list.selected;
        let result = match key.code {
            KeyCode::Esc => {
                self.queue_list = None;
                Ok(())
            }
            // Alt (Option) first: macOS takes Ctrl+Up/Down for Mission Control
            // and App Exposé, so in a terminal those never reach Vix.
            KeyCode::Up | KeyCode::Down
                if App::ctrl(&key) || key.modifiers.contains(KeyModifiers::ALT) =>
            {
                let to = if key.code == KeyCode::Up {
                    selected.saturating_sub(1)
                } else {
                    selected.saturating_add(1)
                };
                self.move_waiting(selected, to)
            }
            KeyCode::Up => {
                list.up();
                Ok(())
            }
            KeyCode::Down => {
                list.down();
                Ok(())
            }
            KeyCode::PageUp => {
                list.page_up(10);
                Ok(())
            }
            KeyCode::PageDown => {
                list.page_down(10);
                Ok(())
            }
            KeyCode::Enter if !self.panel.input.is_empty() => {
                *status = t!("ui.agent_recall_draft").to_string();
                Ok(())
            }
            KeyCode::Enter | KeyCode::Delete => {
                self.take_waiting(selected, key.code == KeyCode::Enter)
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            *status = t!("status.acp_failed", error = sanitize(&error.to_string())).to_string();
        }
        true
    }

    fn move_waiting(&mut self, from: usize, to: usize) -> io::Result<()> {
        if self.conversation.move_follow_up(from, to)?
            && let Some(list) = &mut self.queue_list
        {
            list.rows.swap(from, to);
            list.selected = to;
        }
        Ok(())
    }

    fn take_waiting(&mut self, selected: usize, recall: bool) -> io::Result<()> {
        if let Some(prompt) = self.conversation.withdraw_at(selected)? {
            if recall {
                self.panel.input = prompt;
            }
            self.pause_follow_ups();
            if recall || !self.queue_paused {
                self.queue_list = None;
            } else if let Some(list) = &mut self.queue_list {
                list.rows.remove(selected);
                list.selected = selected.min(list.len().saturating_sub(1));
            }
        }
        Ok(())
    }
}

//! Review a snapshot of another conversation before sending it to this one.
use super::{App, ChoiceList, ChoicePurpose, Entry, Message, Panel, Role, sanitize};
use std::fmt::Write;
use std::path::Path;
use vix_ai_agents::conversation::Handoff;

fn preview(source: Handoff, draft: &str) -> Panel {
    let user = t!("ui.cowork_roster_you");
    let provider = source.provider.name();
    let mut prompt = sanitize(draft);
    if !prompt.is_empty() {
        prompt.push_str("\n\n");
    }
    prompt.push_str(&t!("ui.agent_handoff_context", provider = provider));
    if source.omitted_earlier {
        prompt.push_str("\n…");
    }
    for message in source.messages {
        let (label, text) = match message {
            Message::User(text) => (user.as_ref(), text),
            Message::Reply(text) => (provider, text),
        };
        let _ = write!(prompt, "\n\n[{label}]\n{}", sanitize(&text));
    }
    // Omit bidi overrides from both the rendered text and the transmitted
    // text, so invisible direction changes cannot conceal part of the prompt.
    prompt.retain(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let mut panel = Panel::open();
    panel.push(Role::Assistant, prompt);
    panel.scroll = usize::MAX;
    panel
}

impl App {
    pub(super) fn pick_agent_handoff(&mut self) {
        if !self.native_allowed() {
            return;
        }
        let Some(receiver) = &self.native_panel else {
            return;
        };
        let sources = match self
            .agent_store()
            .and_then(|s| s.handoff_sources(&receiver.conversation))
        {
            Ok(entries) if entries.is_empty() => {
                self.status = t!("status.agent_no_handoff").to_string();
                return;
            }
            Ok(entries) => entries,
            Err(e) => {
                self.status = t!("status.acp_failed", error = sanitize(&e.to_string())).to_string();
                return;
            }
        };
        let rows = sources.iter().map(super::saved_row).collect();
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!(
                    "ui.agent_handoff_sources",
                    provider = receiver.conversation.transcript.provider.name()
                )
                .to_string(),
                t!("ui.remote_pick_hint").to_string(),
                rows,
            ),
            purpose: ChoicePurpose::AgentHandoff {
                root: self.root.clone(),
                sources,
            },
        });
        if let Some(receiver) = &mut self.native_panel {
            receiver.pause_follow_ups();
        }
    }

    pub(in crate::app) fn preview_agent_handoff(&mut self, root: &Path, entry: &Entry) {
        if root != self.root || !self.native_allowed() {
            return;
        }
        if !self
            .native_panel
            .as_ref()
            .is_some_and(|p| p.root == root && !p.panel.busy)
        {
            return;
        }
        let source = self.agent_store().and_then(|s| s.handoff(entry));
        match source {
            Ok(source) if source.messages.is_empty() => {
                self.status = t!("status.agent_no_handoff").to_string();
            }
            Ok(source) => {
                if let Some(receiver) = &mut self.native_panel {
                    receiver.handoff = Some(preview(source, &receiver.panel.input));
                }
            }
            Err(e) => {
                self.status = t!("status.acp_failed", error = sanitize(&e.to_string())).to_string();
            }
        }
    }
}

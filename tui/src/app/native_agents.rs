//! Native Codex and Claude conversations shared by the TUI and GUI front ends.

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

mod worktree;

mod handoff;
mod queue;

use super::ide_parity::{ChoiceList, ChoicePurpose};
use super::{App, KeyCode, KeyEvent};
use crate::ai_panel::{Panel, Role};
use crate::geo::Geo;
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vix_acp::{display::sanitize, process::AgentProcess};
use vix_ai_agents::Provider;
use vix_ai_agents::conversation::{Conversation, Entry, Message, Store};
use vix_ai_agents::protocol::{Approval, Event, Field, Turn};

/// How long a stopped provider gets to exit on its own before it is killed.
const STOP_GRACE: Duration = Duration::from_millis(500);
/// How long an exited provider's stderr reader gets to catch up.
const EXIT_GRACE: Duration = Duration::from_millis(200);
/// Saved messages shown when a conversation opens; older ones stay on disk.
const SHOWN_MESSAGES: usize = 200;
/// The stderr lines quoted when a provider fails or exits.
const STDERR_LINES: usize = 20;

#[derive(Clone, Debug)]
pub(crate) enum Choice {
    New(Provider),
    #[cfg(feature = "git")]
    NewWorktree(Provider),
    Resume(Entry),
}

fn saved_row(entry: &Entry) -> String {
    let title = match entry.worktree_branch() {
        None => sanitize(&entry.title),
        Some(branch) if entry.title.is_empty() => branch,
        Some(branch) => format!("{} · {branch}", sanitize(&entry.title)),
    };
    t!(
        "ui.agent_saved_row",
        provider = entry.provider.name(),
        title = title
    )
    .to_string()
}

#[derive(Clone, Copy)]
enum Submission {
    Composer,
    FollowUp,
}

struct Running {
    turn: Turn,
    process: AgentProcess,
    /// Requests waiting for a decision, oldest (the one shown) first.
    approvals: VecDeque<(Approval, Panel)>,
}

/// A provider process that was told to stop, killed at `deadline` if it has
/// not exited by then.
struct Stopping {
    process: AgentProcess,
    deadline: Instant,
}

impl Stopping {
    /// Whether the process exited or ran out of time (dropping it kills it).
    fn done(&mut self) -> bool {
        Instant::now() >= self.deadline || !matches!(self.process.try_wait(), Ok(None))
    }
}

pub(crate) struct NativePanel {
    pub(crate) panel: Panel,
    pub(crate) conversation: Conversation,
    root: PathBuf,
    pub(crate) queue_paused: bool,
    create_worktree: bool,
    pub(crate) handoff: Option<Panel>,
    pub(crate) queue_list: Option<vix_choice_list::Panel>,
    running: Option<Running>,
    stopping: Option<Stopping>,
    /// Esc was pressed once during a turn; a second Esc stops the provider.
    pub(crate) stop_armed: bool,
}

/// The instant `wait` from now (now itself if the clock cannot go that far).
fn after(wait: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(wait).unwrap_or(now)
}

/// The translated label of an approval line; a provider key is shown as is.
fn field_label(field: &Field) -> String {
    match field {
        Field::Tool => t!("ui.agent_field_tool").to_string(),
        Field::Command => t!("ui.agent_field_command").to_string(),
        Field::Directory => t!("ui.agent_field_directory").to_string(),
        Field::Reason => t!("ui.agent_field_reason").to_string(),
        Field::File => t!("ui.agent_field_file").to_string(),
        Field::Old => t!("ui.agent_field_old").to_string(),
        Field::New => t!("ui.agent_field_new").to_string(),
        Field::Content => t!("ui.agent_field_content").to_string(),
        Field::Change => t!("ui.agent_field_change").to_string(),
        Field::Other(key) => sanitize(key),
        _ => String::new(),
    }
}

/// The request as readable, sanitized lines: one turn per field, a
/// multi-line value under its label.
fn approval_panel(ask: &Approval) -> Panel {
    let mut panel = Panel::open();
    for (field, text) in ask.summary() {
        let label = field_label(&field);
        let text = sanitize(&text);
        if text.contains('\n') {
            panel.push(Role::Assistant, format!("{label}:\n{text}"));
        } else {
            panel.push(Role::Assistant, format!("{label}: {text}"));
        }
    }
    panel.scroll = usize::MAX;
    panel
}

/// Send `msg` to the provider. A broken pipe means it stopped reading,
/// usually because it is exiting: that is not the turn's outcome. What it
/// still writes (a failure, a reply) and then its exit, with its stderr, are,
/// so the turn carries on until its output ends ([`AgentProcess::is_closed`]).
/// Other write errors end the turn.
fn send_unless_gone(process: &mut AgentProcess, msg: &serde_json::Value) -> io::Result<()> {
    match process.send(msg) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    }
}

/// The last lines of the provider's stderr, sanitized, after `message`.
fn with_stderr(message: &str, process: &AgentProcess) -> String {
    let tail = sanitize(&process.stderr_tail());
    let lines: Vec<&str> = tail.trim_end().lines().collect();
    let skip = lines.len().minus(STDERR_LINES);
    let quoted = lines.get(skip..).unwrap_or_default().join("\n");
    if quoted.trim().is_empty() {
        message.to_owned()
    } else {
        format!("{message}\n{quoted}")
    }
}

impl NativePanel {
    pub(crate) fn awaiting_approval(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| !r.approvals.is_empty())
    }

    /// Whether ticking can advance a provider process or a waiting prompt.
    pub(crate) fn active(&self) -> bool {
        self.running.is_some() || self.stopping.is_some() || self.ready_follow_up()
    }

    fn ready_follow_up(&self) -> bool {
        !self.queue_paused
            && !self.conversation.follow_ups().is_empty()
            && self.running.is_none()
            && self.stopping.is_none()
            && self.handoff.is_none()
    }

    fn pause_follow_ups(&mut self) {
        self.queue_paused = !self.conversation.follow_ups().is_empty();
    }

    /// The oldest permission request stays visible until the user answers it.
    pub(crate) fn displayed_panel(&mut self) -> &mut Panel {
        if let Some((_, panel)) = self.running.as_mut().and_then(|r| r.approvals.front_mut()) {
            panel
        } else {
            self.handoff.as_mut().unwrap_or(&mut self.panel)
        }
    }

    /// `create_worktree`: a newly chosen worktree conversation. A saved one
    /// that never ran a turn (its first attempt failed before the provider
    /// started) may still create its checkout.
    fn open(conversation: Conversation, root: PathBuf, create_worktree: bool) -> Self {
        let mut panel = Panel::open();
        let messages = &conversation.transcript.messages;
        let create_worktree =
            create_worktree || (messages.is_empty() && conversation.transcript.session.is_none());
        let skip = messages.len().minus(SHOWN_MESSAGES);
        for message in messages.iter().skip(skip) {
            match message {
                Message::User(s) => panel.push(Role::User, sanitize(s)),
                Message::Reply(s) => panel.push(Role::Assistant, sanitize(s)),
            }
        }
        Self {
            panel,
            queue_paused: !conversation.follow_ups().is_empty(),
            conversation,
            root,
            create_worktree,
            handoff: None,
            queue_list: None,
            running: None,
            stopping: None,
            stop_armed: false,
        }
    }

    fn start(
        &mut self,
        spawn: impl FnOnce(&[String], &std::path::Path) -> io::Result<AgentProcess>,
    ) -> io::Result<()> {
        self.start_turn(Submission::Composer, spawn)
    }

    fn start_turn(
        &mut self,
        submission: Submission,
        spawn: impl FnOnce(&[String], &std::path::Path) -> io::Result<AgentProcess>,
    ) -> io::Result<()> {
        let prompt = match submission {
            Submission::Composer => self
                .handoff
                .as_ref()
                .and_then(Panel::last_assistant)
                .unwrap_or(&self.panel.input),
            Submission::FollowUp => self
                .conversation
                .follow_ups()
                .front()
                .ok_or(io::ErrorKind::NotFound)?,
        };
        if self.running.is_some() || prompt.trim().is_empty() {
            return Ok(());
        }
        let prompt = prompt.to_owned();
        // A stopped turn still winding down gives way to the new one.
        self.stopping = None;
        let cwd = if let Some(checkout) = self.conversation.worktree() {
            if self.create_worktree {
                // Persist ownership before Git can create files or a branch.
                self.conversation.save()?;
            }
            worktree::directory(&self.root, &checkout, &mut self.create_worktree)?
        } else {
            self.root.clone()
        };
        let transcript = &self.conversation.transcript;
        let provider = transcript.provider;
        let turn = Turn::new(
            provider,
            cwd.display().to_string(),
            transcript.session.clone(),
            prompt.clone(),
        );
        let mut process = spawn(&turn.argv(), &cwd).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    e.kind(),
                    t!("status.agent_not_installed", provider = provider.name()).to_string(),
                )
            } else {
                e
            }
        })?;
        process.send(&turn.initialize())?;
        match submission {
            Submission::FollowUp => self.conversation.record_next()?,
            Submission::Composer => {
                self.conversation
                    .transcript
                    .messages
                    .push(Message::User(prompt.clone()));
                if let Err(e) = self.conversation.save() {
                    self.conversation.transcript.messages.pop();
                    return Err(e);
                }
                self.handoff = None;
                self.panel.input.clear();
            }
        }
        self.panel.push(Role::User, sanitize(&prompt));
        self.panel.busy = true;
        self.running = Some(Running {
            turn,
            process,
            approvals: VecDeque::new(),
        });
        Ok(())
    }

    /// Let a finished turn's provider exit on its own (stdin closed), killing
    /// it if it has not within [`STOP_GRACE`].
    fn retire(&mut self, mut process: AgentProcess) {
        self.stop_armed = false;
        process.close_stdin();
        self.stopping = Some(Stopping {
            process,
            deadline: after(STOP_GRACE),
        });
    }

    /// Stop the running turn: ask the provider to interrupt it, close its
    /// stdin, and kill it if it has not exited within [`STOP_GRACE`]. Open
    /// requests are dropped unanswered; the draft is kept.
    fn stop(&mut self) {
        self.stop_armed = false;
        let Some(mut run) = self.running.take() else {
            return;
        };
        self.pause_follow_ups();
        if let Some(interrupt) = run.turn.interrupt() {
            // Best effort: a provider that stopped reading is killed anyway.
            let _ = run.process.send(&interrupt);
        }
        self.retire(run.process);
        self.panel.busy = false;
        self.panel
            .push(Role::Error, t!("status.agent_stopped").to_string());
    }

    fn poll(&mut self) -> io::Result<()> {
        if self.stopping.as_mut().is_some_and(Stopping::done) {
            self.stopping = None;
        }
        let Some(mut run) = self.running.take() else {
            return Ok(());
        };
        for msg in run.process.drain() {
            for event in run.turn.receive(&msg) {
                match event {
                    Event::Send(out) => send_unless_gone(&mut run.process, &out)?,
                    Event::Session(id) => {
                        self.conversation.transcript.session = Some(id);
                        self.conversation.save()?;
                    }
                    Event::Text(s) => {
                        let s = sanitize(&s);
                        self.panel.push(Role::Assistant, s.clone());
                        self.conversation
                            .transcript
                            .messages
                            .push(Message::Reply(s));
                        self.conversation.save()?;
                    }
                    Event::Tool(s) => self.panel.push(Role::Assistant, sanitize(&s)),
                    Event::Ask(ask) => {
                        let panel = approval_panel(&ask);
                        run.approvals.push_back((ask, panel));
                    }
                    Event::Cancelled(id) => run.approvals.retain(|(ask, _)| ask.id() != &id),
                    Event::Declined(q) => self.panel.push(
                        Role::Error,
                        t!("ui.agent_declined", request = sanitize(&q)).to_string(),
                    ),
                    Event::Done => {
                        self.panel.busy = false;
                        self.retire(run.process);
                        return Ok(());
                    }
                    Event::Interrupted => {
                        self.pause_follow_ups();
                        self.panel.busy = false;
                        self.panel
                            .push(Role::Error, t!("status.agent_interrupted").to_string());
                        self.retire(run.process);
                        return Ok(());
                    }
                    Event::Failed(s) => {
                        return Err(io::Error::other(with_stderr(&sanitize(&s), &run.process)));
                    }
                    _ => {}
                }
            }
        }
        if run.process.is_closed() {
            // Give the stderr reader a moment to collect the last words.
            let until = after(EXIT_GRACE);
            while matches!(run.process.try_wait(), Ok(None)) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                with_stderr(&t!("status.acp_exited"), &run.process),
            ));
        }
        self.running = Some(run);
        Ok(())
    }

    fn fail(&mut self, error: &io::Error) {
        self.pause_follow_ups();
        self.running = None;
        self.stop_armed = false;
        self.panel.busy = false;
        self.panel.push(
            Role::Error,
            t!("status.acp_failed", error = sanitize(&error.to_string())).to_string(),
        );
    }

    fn follow_up_key(&mut self, key: KeyEvent, status: &mut String) -> bool {
        match key.code {
            KeyCode::Enter if self.panel.busy || !self.conversation.follow_ups().is_empty() => {
                if !self.panel.input.trim().is_empty() {
                    match self.conversation.enqueue(&self.panel.input) {
                        Ok(()) => self.panel.input.clear(),
                        Err(e) => {
                            *status = t!("status.acp_failed", error = sanitize(&e.to_string()))
                                .to_string();
                        }
                    }
                }
                true
            }
            KeyCode::Char('p') if App::ctrl(&key) => {
                if !self.conversation.follow_ups().is_empty() {
                    self.queue_paused = !self.queue_paused;
                }
                true
            }
            KeyCode::Char('u') if App::ctrl(&key) => {
                if self.panel.input.is_empty() {
                    match self.conversation.withdraw_next() {
                        Ok(Some(prompt)) => {
                            self.panel.input = prompt;
                            self.queue_paused &= !self.conversation.follow_ups().is_empty();
                        }
                        Ok(None) => {}
                        Err(e) => {
                            *status = t!("status.acp_failed", error = sanitize(&e.to_string()))
                                .to_string();
                        }
                    }
                } else if !self.conversation.follow_ups().is_empty() {
                    *status = t!("ui.agent_recall_draft").to_string();
                }
                true
            }
            _ => false,
        }
    }

    fn answer(&mut self, allow: bool) -> io::Result<()> {
        if let Some(run) = &mut self.running
            && let Some((ask, _)) = run.approvals.pop_front()
        {
            send_unless_gone(&mut run.process, &ask.answer(allow))?;
        }
        Ok(())
    }
}

impl Drop for NativePanel {
    /// Closing the panel (or quitting) stops a running turn the same way Esc
    /// does, then waits at most [`STOP_GRACE`] for the provider to exit
    /// before killing it and its tool processes.
    fn drop(&mut self) {
        self.stop();
        if let Some(mut stopping) = self.stopping.take() {
            while !stopping.done() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

impl App {
    fn agent_store(&self) -> io::Result<Store> {
        let path = self
            .session_path
            .clone()
            .or_else(|| vix_fileops::user_dirs::config_file("vix", "session"))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(Store::for_workspace(&path, &self.session_key()))
    }

    fn native_allowed(&mut self) -> bool {
        if self.ai_refused() {
            return false;
        }
        if !crate::authority::current().is_local() || self.remote_session_key().is_some() {
            self.status = t!("status.agent_local_only").to_string();
            return false;
        }
        if !self.workspace_trusted() {
            self.status = t!("status.acp_untrusted").to_string();
            return false;
        }
        true
    }

    pub(super) fn agent_conversations(&mut self) {
        if !self.native_allowed() {
            if self.settings.ai_enabled()
                && crate::authority::current().is_local()
                && self.remote_session_key().is_none()
                && self.script_trust.is_none()
            {
                self.script_trust = Some(super::ScriptTrustPrompt {
                    count: self.project_script_count(),
                    settings: vix_settings::project_settings_path(&self.root).is_file(),
                    env: vix_project_env::needs_trust(&self.root, Self::user_env_file().as_deref()),
                    language_server: None,
                });
                self.script_trust_opened_at = Some(std::time::Instant::now());
            }
            return;
        }
        if self.native_panel.is_some() {
            return;
        }
        let entries = match self.agent_store().and_then(|s| s.entries()) {
            Ok(entries) => entries,
            Err(e) => {
                self.status = t!("status.acp_failed", error = sanitize(&e.to_string())).to_string();
                return;
            }
        };
        let mut choices = vec![Choice::New(Provider::Codex), Choice::New(Provider::Claude)];
        #[cfg(feature = "git")]
        if worktree::available(&self.root) {
            choices.extend([
                Choice::NewWorktree(Provider::Codex),
                Choice::NewWorktree(Provider::Claude),
            ]);
        }
        choices.extend(entries.into_iter().map(Choice::Resume));
        let rows = choices
            .iter()
            .map(|choice| match choice {
                Choice::New(p) => t!("ui.agent_new", provider = p.name()).to_string(),
                #[cfg(feature = "git")]
                Choice::NewWorktree(p) => {
                    t!("ui.agent_new_worktree", provider = p.name()).to_string()
                }
                Choice::Resume(e) => saved_row(e),
            })
            .collect();
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("menu.item.ai.agent_conversations").to_string(),
                t!("ui.remote_pick_hint").to_string(),
                rows,
            ),
            purpose: ChoicePurpose::AgentConversations {
                root: self.root.clone(),
                choices,
            },
        });
    }

    pub(super) fn select_agent_conversation(&mut self, root: &std::path::Path, choice: &Choice) {
        if self.root != root || !self.native_allowed() || self.native_panel.is_some() {
            return;
        }
        match self.agent_store().and_then(|s| match choice {
            Choice::New(p) => s.create(*p).map(|c| (c, false)),
            #[cfg(feature = "git")]
            Choice::NewWorktree(p) => s.create_worktree(*p).map(|c| (c, true)),
            Choice::Resume(entry) => s.resume(entry).map(|c| (c, false)),
        }) {
            Ok((c, create)) => {
                self.native_panel = Some(NativePanel::open(c, self.root.clone(), create));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                self.status = t!("status.agent_conversation_locked").to_string();
            }
            Err(e) => {
                self.status = t!("status.acp_failed", error = sanitize(&e.to_string())).to_string();
            }
        }
    }

    pub(super) fn poll_native_agents(&mut self) {
        self.poll_native_agents_with(AgentProcess::spawn_isolated);
    }

    fn poll_native_agents_with(
        &mut self,
        spawn: impl FnOnce(&[String], &std::path::Path) -> io::Result<AgentProcess>,
    ) {
        if self
            .native_panel
            .as_ref()
            .is_some_and(|p| p.root != self.root)
            || !self.settings.ai_enabled()
        {
            self.native_panel = None;
        }
        if let Some(native) = &mut self.native_panel
            && let Err(e) = native.poll()
        {
            native.fail(&e);
            return;
        }
        if self
            .native_panel
            .as_ref()
            .is_some_and(NativePanel::ready_follow_up)
        {
            if !self.native_allowed() {
                self.native_panel = None;
            } else if let Some(native) = &mut self.native_panel
                && let Err(e) = native.start_turn(Submission::FollowUp, spawn)
            {
                native.fail(&e);
            }
        }
    }

    /// Stop any native provider before Vix exits (see [`NativePanel`]'s drop).
    pub(super) fn close_native_agents(&mut self) {
        self.native_panel = None;
    }

    pub(super) fn native_agent_key(&mut self, key: KeyEvent) {
        if (key.code == KeyCode::Enter || (key.code == KeyCode::Char('y') && Self::ctrl(&key)))
            && !self.native_allowed()
        {
            self.native_panel = None;
            return;
        }
        let Some(native) = &mut self.native_panel else {
            return;
        };
        if native.root != self.root {
            self.native_panel = None;
            return;
        }
        if !native.awaiting_approval()
            && native.handoff.is_none()
            && native.queue_list_key(key, &mut self.status)
        {
            native.stop_armed = false;
            return;
        }
        if key.code == KeyCode::Char('r')
            && Self::ctrl(&key)
            && !native.panel.busy
            && native.handoff.is_none()
        {
            self.pick_agent_handoff();
            return;
        }
        let plain = !Self::ctrl(&key) && !Self::alt(&key);
        let armed = std::mem::take(&mut native.stop_armed);
        let result = match key.code {
            KeyCode::Up => {
                native.displayed_panel().scroll_up();
                Ok(())
            }
            KeyCode::Down => {
                native.displayed_panel().scroll_down();
                Ok(())
            }
            KeyCode::PageUp => {
                for _ in 0..10 {
                    native.displayed_panel().scroll_up();
                }
                Ok(())
            }
            KeyCode::PageDown => {
                for _ in 0..10 {
                    native.displayed_panel().scroll_down();
                }
                Ok(())
            }
            KeyCode::Char('y') if native.awaiting_approval() && Self::ctrl(&key) => {
                native.answer(true)
            }
            KeyCode::Char('n' | 'N') if native.awaiting_approval() && plain => native.answer(false),
            KeyCode::Esc if native.handoff.take().is_some() => Ok(()),
            KeyCode::Esc if native.awaiting_approval() => native.answer(false),
            KeyCode::Esc if native.running.is_some() && armed => {
                native.stop();
                Ok(())
            }
            KeyCode::Esc if native.running.is_some() => {
                native.stop_armed = true;
                self.status = t!("status.agent_esc_again").to_string();
                Ok(())
            }
            KeyCode::Esc => {
                self.native_panel = None;
                return;
            }
            _ if native.awaiting_approval() => Ok(()),
            KeyCode::Char('y') if native.handoff.is_some() && Self::ctrl(&key) => {
                native.start(AgentProcess::spawn_isolated)
            }
            _ if native.handoff.is_some() => Ok(()),
            _ if native.follow_up_key(key, &mut self.status) => Ok(()),
            KeyCode::Enter => native.start(AgentProcess::spawn_isolated),
            KeyCode::Char('v') if Self::ctrl(&key) => {
                if let Ok(text) = crate::clipboard::get() {
                    native.panel.input.push_str(&text.replace("\r\n", "\n"));
                }
                Ok(())
            }
            KeyCode::Backspace => {
                native.panel.input.pop();
                Ok(())
            }
            KeyCode::Char(c) if plain => {
                native.panel.input.push(c);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            native.handoff = None;
            native.fail(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, code, temp};
    use std::path::Path;
    use vix_input::KeyModifiers;

    /// Tick the app every 10 ms until `ready`, for up to 30 s: the gate
    /// runs many test binaries at once.
    fn wait(app: &mut App, what: &str, ready: impl Fn(&NativePanel) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.poll_native_agents_with(|_, _| panic!("unexpected follow-up"));
            let panel = app.native_panel.as_ref().unwrap();
            if ready(panel) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {:?}",
                panel.panel.turns
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn eventually(what: &str, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A trusted workspace with the chooser reachable.
    fn trusted(name: &str) -> (PathBuf, App) {
        let dir = temp(name);
        let mut app = app_at(&dir);
        trust(&mut app);
        (dir, app)
    }

    fn trust(app: &mut App) {
        app.run_action("ai.agent_conversations");
        assert!(app.choice_list.is_none());
        assert!(app.script_trust.is_some());
        app.script_trust_opened_at = None;
        app.on_key(code(KeyCode::Char('y')));
        assert!(app.workspace_trusted());
    }

    /// Open the chooser and pick row `row` (0 new Codex, 1 new Claude, 2.. saved).
    ///
    /// A provider or Git child that another test forks inherits the lock
    /// file of a conversation just dropped until it execs, so a reopened one
    /// can briefly read as locked under load: retry that for up to 30 s.
    fn choose(app: &mut App, row: usize) {
        let locked = t!("status.agent_conversation_locked").to_string();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.status.clear();
            app.run_action("ai.agent_conversations");
            for _ in 0..row {
                app.on_key(code(KeyCode::Down));
            }
            app.on_key(code(KeyCode::Enter));
            if app.native_panel.is_some() || app.status != locked || Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Send "one\ntwo" to the scripted provider in `mode`.
    fn send_to_fake(app: &mut App, mode: &str) {
        app.on_paste("one\ntwo");
        start_fake(app, mode);
    }

    fn start_fake(app: &mut App, mode: &str) {
        app.native_panel
            .as_mut()
            .unwrap()
            .start(|argv, cwd| fake_provider(mode, argv, cwd))
            .unwrap();
    }

    fn fake_provider(mode: &str, argv: &[String], cwd: &Path) -> io::Result<AgentProcess> {
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/vix-ai-agents/tests/provider.py");
        let mut command = vec![
            if cfg!(windows) { "python" } else { "python3" }.to_owned(),
            script.display().to_string(),
            argv[0].clone(),
            mode.to_owned(),
        ];
        command.extend_from_slice(&argv[1..]);
        AgentProcess::spawn_isolated(&command, cwd)
    }

    fn queue_prompt(app: &mut App, prompt: &str) {
        app.on_paste(prompt);
        app.on_key(code(KeyCode::Enter));
    }

    fn ctrl_key(app: &mut App, key: char) {
        app.on_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::CONTROL));
    }

    fn drain_follow_ups(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.native_panel.as_ref().unwrap().active() {
            app.poll_native_agents_with(|argv, cwd| fake_provider("followup", argv, cwd));
            assert!(Instant::now() < deadline, "timed out draining follow-ups");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            errors(app.native_panel.as_ref().unwrap()),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn follow_ups_resume_each_provider_in_order_and_preserve_the_draft() {
        for (row, name) in [(0, "codex"), (1, "claude")] {
            let (dir, mut app) = trusted(&format!("followups-{name}"));
            choose(&mut app, row);
            send_to_fake(&mut app, "new");
            queue_prompt(&mut app, "first");
            queue_prompt(&mut app, "second\n第二");
            ctrl_key(&mut app, 'p');
            assert!(screen(&mut app).contains("Paused 2"));
            app.on_paste("my draft");
            ctrl_key(&mut app, 'u');
            wait(&mut app, "the approval", NativePanel::awaiting_approval);
            app.on_key(code(KeyCode::Enter));
            if row == 0 {
                app.on_key(code(KeyCode::Esc));
            } else {
                ctrl_key(&mut app, 'y');
            }
            wait(&mut app, "the first process to retire", |p| !p.active());
            assert!(!dir.join("follow-ups.jsonl").exists());
            ctrl_key(&mut app, 'p');
            drain_follow_ups(&mut app);
            let log = std::fs::read_to_string(dir.join("follow-ups.jsonl")).unwrap();
            let prompts: Vec<String> = log
                .lines()
                .map(|s| serde_json::from_str(s).unwrap())
                .collect();
            assert_eq!(prompts, ["first", "second\n第二"]);
            let native = app.native_panel.as_ref().unwrap();
            assert!(native.conversation.follow_ups().is_empty());
            assert_eq!(native.panel.input, "my draft");
            assert_eq!(native.conversation.transcript.messages.len(), 6);
            drop(app);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_failed_follow_up_stays_in_history_and_pauses_the_next_one() {
        let (dir, mut app) = trusted("followup-error");
        choose(&mut app, 0);
        send_to_fake(&mut app, "new");
        queue_prompt(&mut app, "attempt once");
        queue_prompt(&mut app, "still waiting");
        wait(&mut app, "approval", NativePanel::awaiting_approval);
        app.on_key(code(KeyCode::Esc));
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.native_panel.as_ref().unwrap().active() {
            app.poll_native_agents_with(|argv, cwd| fake_provider("followup_failed", argv, cwd));
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let native = app.native_panel.as_ref().unwrap();
        assert!(native.queue_paused);
        assert_eq!(native.conversation.follow_ups().len(), 1);
        assert_eq!(native.conversation.follow_ups()[0], "still waiting");
        assert!(
            matches!(native.conversation.transcript.messages.last(), Some(Message::User(s)) if s == "attempt once")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("follow-ups.jsonl"))
                .unwrap()
                .lines()
                .count(),
            1
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reopening_pauses_and_a_failed_launch_preserves_the_queue_head() {
        let (dir, mut app) = trusted("followups-reopen");
        choose(&mut app, 0);
        send_to_fake(&mut app, "stop");
        queue_prompt(&mut app, "review this");
        drop(app);
        let mut app = app_at(&dir);
        choose(&mut app, 2);
        let unexpected = |_: &[String], _: &Path| panic!("unexpected delivery");
        app.poll_native_agents_with(unexpected);
        assert!(screen(&mut app).contains("Paused 1"));
        queue_prompt(&mut app, "keep this");
        ctrl_key(&mut app, 'p');
        app.poll_native_agents_with(|_, _| Err(io::ErrorKind::NotFound.into()));
        app.poll_native_agents_with(unexpected);
        assert!(screen(&mut app).contains("Paused 2"));
        ctrl_key(&mut app, 'u');
        let native = app.native_panel.as_ref().unwrap();
        assert_eq!(native.panel.input, "review this");
        assert_eq!(
            native.conversation.follow_ups().front().unwrap(),
            "keep this"
        );
        assert_eq!(native.conversation.transcript.messages.len(), 1);
        ctrl_key(&mut app, 'p');
        let mut session = app.load_session();
        session.set_scripts_trusted(&app.session_key(), Some(false));
        app.store_session_or_warn(&session);
        app.poll_native_agents_with(unexpected);
        assert!(app.native_panel.is_none());
        assert_eq!(app.status, t!("status.acp_untrusted"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_picker_recalls_the_selected_prompt_verbatim() {
        let (dir, mut app) = trusted("queue-recall-selected");
        choose(&mut app, 1);
        let c = &mut app.native_panel.as_mut().unwrap().conversation;
        c.enqueue("first").unwrap();
        let full = format!("  keep whitespace\n{}  ", "界".repeat(200));
        c.enqueue(&full).unwrap();
        ctrl_key(&mut app, 'l');
        app.on_key(code(KeyCode::Down));
        app.on_paste("ignore paste\n");
        app.on_key(code(KeyCode::Enter));
        let native = app.native_panel.as_ref().unwrap();
        assert_eq!(native.panel.input, full);
        assert!(native.queue_list.is_none());
        assert!(native.queue_paused);
        assert_eq!(native.conversation.follow_ups().len(), 1);
        assert_eq!(native.conversation.follow_ups()[0], "first");
        ctrl_key(&mut app, 'l');
        app.on_key(code(KeyCode::Delete));
        let native = app.native_panel.as_ref().unwrap();
        assert!(native.queue_list.is_none());
        assert!(!native.queue_paused);
        assert_eq!(native.panel.input, full);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_picker_reorders_and_removes_while_approvals_keep_priority() {
        let (dir, mut app) = trusted("queue-picker");
        choose(&mut app, 0);
        send_to_fake(&mut app, "new");
        for prompt in ["first", "second", "third\nline"] {
            queue_prompt(&mut app, prompt);
        }
        ctrl_key(&mut app, 'l');
        app.on_paste("never typed");
        app.on_key(code(KeyCode::Down));
        app.on_key(code(KeyCode::Down));
        app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::CONTROL));
        app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
        wait(
            &mut app,
            "approval during queue review",
            NativePanel::awaiting_approval,
        );
        let approval = screen(&mut app);
        assert!(approval.contains("Ctrl+Y") && !approval.contains("Waiting prompts"));
        app.on_key(code(KeyCode::Delete));
        app.on_key(code(KeyCode::Esc));
        wait(&mut app, "paused after approval", |p| !p.active());
        let shown = screen(&mut app);
        assert!(shown.contains("Waiting prompts") && shown.contains("third line"));
        app.on_key(code(KeyCode::Down));
        app.on_key(code(KeyCode::Delete));
        app.on_key(code(KeyCode::Esc));
        app.on_paste("draft");
        ctrl_key(&mut app, 'l');
        app.on_key(code(KeyCode::Enter));
        assert!(app.native_panel.as_ref().unwrap().queue_list.is_some());
        app.on_key(code(KeyCode::Esc));
        ctrl_key(&mut app, 'p');
        drain_follow_ups(&mut app);
        let log = std::fs::read_to_string(dir.join("follow-ups.jsonl")).unwrap();
        let received: Vec<String> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(received, ["third\nline", "second"]);
        assert_eq!(app.native_panel.as_ref().unwrap().panel.input, "draft");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_handoff_picker_holds_the_queue_and_recall_needs_an_empty_draft() {
        let (dir, mut app) = trusted("followups-handoff");
        choose(&mut app, 1);
        send_to_fake(&mut app, "stop");
        drop(app);
        let mut app = app_at(&dir);
        choose(&mut app, 0);
        send_to_fake(&mut app, "stop");
        queue_prompt(&mut app, "waiting");
        drop(app);
        let mut app = app_at(&dir);
        // The Codex conversation, most recently updated, holds the queue.
        choose(&mut app, 2);
        let unexpected = |_: &[String], _: &Path| panic!("unexpected delivery");
        ctrl_key(&mut app, 'p');
        assert!(!app.native_panel.as_ref().unwrap().queue_paused);
        ctrl_key(&mut app, 'r');
        assert!(app.choice_list.is_some());
        assert!(app.native_panel.as_ref().unwrap().queue_paused);
        app.poll_native_agents_with(unexpected);
        app.on_key(code(KeyCode::Enter));
        assert!(app.native_panel.as_ref().unwrap().handoff.is_some());
        // Ctrl+P cannot resume delivery behind an open preview.
        ctrl_key(&mut app, 'p');
        app.poll_native_agents_with(unexpected);
        app.on_key(code(KeyCode::Esc));
        let native = app.native_panel.as_ref().unwrap();
        assert!(native.handoff.is_none() && native.queue_paused);
        app.poll_native_agents_with(unexpected);
        app.on_paste("my draft");
        ctrl_key(&mut app, 'u');
        assert_eq!(app.status, t!("ui.agent_recall_draft"));
        let native = app.native_panel.as_ref().unwrap();
        assert_eq!(native.panel.input, "my draft");
        assert_eq!(native.conversation.follow_ups().len(), 1);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn screen(app: &mut App) -> String {
        let mut screen =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 32)).unwrap();
        screen.draw(|f| crate::ui::draw(app, f)).unwrap();
        let buffer = screen.backend().buffer();
        buffer
            .content()
            .chunks(usize::from(buffer.area.width))
            .map(|row| {
                row.iter()
                    .map(ratatui::buffer::Cell::symbol)
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    }

    fn errors(native: &NativePanel) -> Vec<&str> {
        native
            .panel
            .turns
            .iter()
            .filter(|t| t.role == Role::Error)
            .map(|t| t.text.as_str())
            .collect()
    }

    fn exercise(provider: Provider) {
        let (dir, mut app) = trusted(provider.executable());
        for mode in ["new", "resume"] {
            // The saved conversation is the first row after the two new ones.
            let row = if mode == "resume" {
                2
            } else {
                usize::from(provider == Provider::Claude)
            };
            choose(&mut app, row);
            let native = app.native_panel.as_mut().unwrap();
            assert_eq!(native.conversation.transcript.provider, provider);
            if mode == "resume" {
                assert!(native.panel.last_assistant().is_some());
            }
            send_to_fake(&mut app, mode);
            wait(&mut app, "the approval", NativePanel::awaiting_approval);
            let shown = screen(&mut app);
            assert!(
                shown.contains(provider.name()) && shown.contains("Ctrl+Y"),
                "{shown}"
            );
            if provider == Provider::Claude {
                assert!(
                    shown.contains("Tool: Edit") && shown.contains("x: 1"),
                    "{shown}"
                );
                app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
            } else {
                assert!(shown.contains("Command: test command"), "{shown}");
                app.on_key(code(KeyCode::Esc));
            }
            wait(&mut app, "the reply", |p| !p.panel.busy);
            assert_eq!(
                app.native_panel.as_ref().unwrap().panel.last_assistant(),
                Some(format!("{} reply", provider.executable()).as_str())
            );
            app.on_key(code(KeyCode::Esc));
            assert!(app.native_panel.is_none());
            app = app_at(&dir);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_codex_conversation_and_resume() {
        exercise(Provider::Codex);
    }

    #[test]
    fn native_claude_conversation_and_resume() {
        exercise(Provider::Claude);
    }

    #[cfg(feature = "git")]
    #[test]
    fn isolated_providers_resume_in_distinct_checkouts_of_the_open_subfolder() {
        use crate::app::git::tests::{git, repo};
        use std::fs;
        let repo = repo("agents", &[("sub/worktree-test.txt", "base\n")]);
        let sub = repo.join("sub");
        fs::write(sub.join("worktree-test.txt"), "my draft").unwrap();
        fs::write(sub.join("untracked"), "private draft").unwrap();
        let config = temp("agent-config");
        let app_for_sub = || app_at(&sub).with_session_path(config.join("session.toml"));
        let mut app = app_for_sub();
        trust(&mut app);
        let mut checkouts = Vec::new();
        for (row, provider) in [(2, Provider::Codex), (3, Provider::Claude)] {
            choose(&mut app, row);
            let checkout = app
                .native_panel
                .as_ref()
                .unwrap()
                .conversation
                .worktree()
                .unwrap();
            assert!(
                !checkout.exists(),
                "opening the panel is side-effect free for Git"
            );
            for mode in ["new", "resume"] {
                if mode == "resume" {
                    app = app_for_sub();
                    choose(&mut app, 4); // most recently used conversation
                }
                assert_eq!(
                    app.native_panel.as_ref().unwrap().conversation.worktree(),
                    Some(checkout.clone())
                );
                send_to_fake(&mut app, mode);
                wait(
                    &mut app,
                    "worktree approval",
                    NativePanel::awaiting_approval,
                );
                if provider == Provider::Codex {
                    app.on_key(code(KeyCode::Esc));
                } else {
                    app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
                }
                wait(&mut app, "worktree reply", |p| !p.panel.busy);
                assert_eq!(
                    errors(app.native_panel.as_ref().unwrap()),
                    Vec::<&str>::new()
                );
                app.on_key(code(KeyCode::Esc));
            }
            let name = provider.executable();
            assert_eq!(
                fs::read_to_string(checkout.join("sub/worktree-test.txt")).unwrap(),
                format!("base\n{name}\n{name}\n")
            );
            assert!(!checkout.join("sub/untracked").exists());
            assert_eq!(
                git(&checkout, &["branch", "--show-current"]),
                checkout.file_name().unwrap().to_str().unwrap()
            );
            checkouts.push(checkout);
        }
        assert_ne!(checkouts[0], checkouts[1]);
        assert_eq!(
            fs::read_to_string(sub.join("worktree-test.txt")).unwrap(),
            "my draft"
        );
        assert_eq!(git(&repo, &["branch", "--show-current"]), "main");

        // Changing the branch after opening a saved conversation blocks a
        // turn, as does moving the checkout away between consecutive attempts.
        choose(&mut app, 4);
        check_worktree_handoff(&mut app, &checkouts[0], &checkouts[1]);
        assert!(!sub.join("received-prompt").exists());
        let panel = app.native_panel.as_mut().unwrap();
        panel.panel.input = "keep this draft".into();
        git(&checkouts[1], &["switch", "-c", "other"]);
        assert!(
            panel
                .start(|_, _| panic!("provider started on another branch"))
                .is_err()
        );
        fs::rename(&checkouts[1], config.join("moved")).unwrap();
        assert!(
            panel
                .start(|_, _| panic!("provider started without its worktree"))
                .is_err()
        );
        assert_eq!(panel.panel.input, "keep this draft");
        assert!(!checkouts[1].exists());
        drop(app);
        fs::remove_dir_all(config).unwrap();
        fs::remove_dir_all(repo).unwrap();
    }

    #[cfg(feature = "git")]
    fn check_worktree_handoff(app: &mut App, source: &Path, receiver: &Path) {
        app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        let rows = &app.choice_list.as_ref().unwrap().panel.rows;
        assert_eq!(rows.len(), 1);
        assert!(rows[0].contains(source.file_name().unwrap().to_str().unwrap()));
        app.on_key(code(KeyCode::Enter));
        start_fake(app, "handoff");
        queue_prompt(app, "verify in this checkout");
        drain_follow_ups(app);
        assert!(receiver.join("sub/follow-ups.jsonl").is_file());
        assert!(!source.join("sub/follow-ups.jsonl").exists());
        let prompt = std::fs::read_to_string(receiver.join("sub/received-prompt")).unwrap();
        assert!(prompt.contains("codex reply"));
        assert!(!source.join("sub/received-prompt").exists());
    }

    /// The worktree rows of the chooser.
    #[cfg(feature = "git")]
    fn worktree_rows(app: &mut App) -> usize {
        app.run_action("ai.agent_conversations");
        let Some(ChoiceList {
            purpose: ChoicePurpose::AgentConversations { choices, .. },
            ..
        }) = app.choice_list.take()
        else {
            panic!("no chooser");
        };
        choices
            .iter()
            .filter(|c| matches!(c, Choice::NewWorktree(_)))
            .count()
    }

    #[cfg(feature = "git")]
    #[test]
    fn worktree_rows_need_a_committed_folder_and_a_failed_first_turn_can_retry() {
        use crate::app::git::tests::{git, repo};
        let unborn = temp("agents-unborn");
        git(&unborn, &["init", "-q"]);
        let config = temp("agent-retry-config");
        let mut app = app_at(&unborn).with_session_path(config.join("session.toml"));
        trust(&mut app);
        assert_eq!(worktree_rows(&mut app), 0);
        drop(app);

        let repo = repo("agents-retry", &[("worktree-test.txt", "base\n")]);
        let open = || app_at(&repo).with_session_path(config.join("session.toml"));
        let mut app = open();
        trust(&mut app);
        assert_eq!(worktree_rows(&mut app), 2);
        choose(&mut app, 2);
        let checkout = app
            .native_panel
            .as_ref()
            .unwrap()
            .conversation
            .worktree()
            .unwrap();
        let branch = checkout.file_name().unwrap().to_str().unwrap().to_owned();
        // Git refuses the first attempt: nothing is created, but the
        // conversation is saved. Reopened, it may still create its checkout.
        git(&repo, &["branch", &branch]);
        app.on_paste("hello");
        let refused = app.native_panel.as_mut().unwrap().start(|_, _| {
            panic!("provider started without its worktree");
        });
        assert!(refused.is_err());
        assert!(!checkout.exists());
        git(&repo, &["branch", "-D", &branch]);
        drop(app);
        // Rows: 2 new, 2 new worktree, then the saved conversation that never
        // ran a turn, titled by its branch. This time Git succeeds but the
        // provider is missing.
        let mut app = open();
        app.run_action("ai.agent_conversations");
        let rows = &app.choice_list.take().unwrap().panel.rows;
        assert_eq!(rows[4], format!("Codex · {branch}"));
        choose(&mut app, 4);
        app.on_paste("hello");
        let native = app.native_panel.as_mut().unwrap();
        assert_eq!(native.conversation.worktree(), Some(checkout.clone()));
        let missing = native.start(|_, _| Err(io::Error::from(io::ErrorKind::NotFound)));
        assert!(missing.is_err());
        assert!(checkout.is_dir(), "Git ran before the provider");
        drop(app);
        // Reopened again, it reuses that checkout.
        let mut app = open();
        choose(&mut app, 4);
        assert_eq!(
            app.native_panel.as_ref().unwrap().conversation.worktree(),
            Some(checkout.clone())
        );
        send_to_fake(&mut app, "new");
        wait(&mut app, "retry approval", NativePanel::awaiting_approval);
        app.on_key(code(KeyCode::Esc));
        wait(&mut app, "retry reply", |p| !p.panel.busy);
        assert_eq!(
            errors(app.native_panel.as_ref().unwrap()),
            Vec::<&str>::new()
        );
        assert_eq!(
            std::fs::read_to_string(checkout.join("worktree-test.txt")).unwrap(),
            "base\ncodex\n"
        );
        drop(app);
        for dir in [config, repo, unborn] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(not(feature = "git"))]
    #[test]
    fn a_build_without_git_can_read_an_isolated_chat_but_cannot_start_its_provider() {
        let (dir, mut app) = trusted("without-git");
        let mut chat = app
            .agent_store()
            .unwrap()
            .create_worktree(Provider::Claude)
            .unwrap();
        chat.transcript
            .messages
            .push(Message::Reply("saved reply".into()));
        chat.save().unwrap();
        drop(chat);
        choose(&mut app, 2);
        let panel = app.native_panel.as_mut().unwrap();
        assert_eq!(panel.panel.last_assistant(), Some("saved reply"));
        panel.panel.input = "draft".into();
        assert!(panel.start(|_, _| panic!("started without Git")).is_err());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reviewed_handoff_reaches_only_the_receiver_in_both_directions() {
        for (sender, receiver) in [
            (Provider::Codex, Provider::Claude),
            (Provider::Claude, Provider::Codex),
        ] {
            let (dir, mut app) = trusted(&format!("handoff-{}", receiver.executable()));
            let store = app.agent_store().unwrap();
            let mut source = store.create(sender).unwrap();
            source.transcript.session = Some("source-token".into());
            source.transcript.messages = vec![
                Message::User("make a plan".into()),
                Message::Reply("plan: \u{1b}[31mfix it\u{202e}".into()),
            ];
            source.save().unwrap();
            let mut target = store.create(receiver).unwrap();
            target.transcript.session = Some(format!("{}-id", receiver.executable()));
            target
                .transcript
                .messages
                .push(Message::User("target".into()));
            target.save().unwrap();
            drop(target);
            let saved_row = store
                .entries()
                .unwrap()
                .iter()
                .position(|entry| entry.provider == receiver)
                .unwrap();
            choose(&mut app, 2 + saved_row);
            assert_eq!(
                app.native_panel
                    .as_ref()
                    .unwrap()
                    .conversation
                    .transcript
                    .provider,
                receiver
            );
            app.on_paste("implement this");
            let import = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
            for cancel in [true, false] {
                app.on_key(import);
                let rows = &app.choice_list.as_ref().unwrap().panel.rows;
                assert_eq!(rows.len(), 1);
                assert!(rows[0].contains("make a plan"));
                app.on_paste("\n\n");
                assert!(app.choice_list.is_some(), "paste cannot confirm a handoff");
                app.on_key(code(KeyCode::Enter));
                let shown = screen(&mut app);
                assert!(
                    shown.contains("plan: fix it") && shown.contains("implement this"),
                    "{shown}"
                );
                app.on_paste("unreviewed");
                app.on_key(code(KeyCode::Enter)); // key repeat from the picker cannot send
                assert!(app.native_panel.as_ref().unwrap().handoff.is_some());
                if cancel {
                    app.on_key(code(KeyCode::Esc));
                    let panel = app.native_panel.as_ref().unwrap();
                    assert!(panel.handoff.is_none() && panel.running.is_none());
                    assert_eq!(panel.panel.input, "implement this");
                    assert_eq!(panel.conversation.transcript.messages.len(), 1);
                }
            }
            let expected = app
                .native_panel
                .as_ref()
                .unwrap()
                .handoff
                .as_ref()
                .unwrap()
                .last_assistant()
                .unwrap()
                .to_owned();
            assert!(!expected.contains("source-token") && !expected.contains("unreviewed"));
            assert!(!expected.contains('\u{202e}') && !expected.contains('\u{1b}'));
            start_fake(&mut app, "handoff");
            wait(&mut app, "handoff reply", |p| !p.panel.busy);
            let panel = app.native_panel.as_ref().unwrap();
            assert!(panel.handoff.is_none());
            assert_eq!(errors(panel), Vec::<&str>::new());
            assert_eq!(
                std::fs::read_to_string(dir.join("received-prompt")).unwrap(),
                expected
            );
            assert_eq!(source.transcript.messages.len(), 2);
            drop(source);
            drop(app);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn concurrent_approvals_are_queued_and_a_cancelled_one_is_dropped() {
        let (dir, mut app) = trusted("queue");
        choose(&mut app, 1);
        send_to_fake(&mut app, "queue");
        // Three requests and a cancel arrive together: the cancelled one goes.
        wait(&mut app, "the queue", |p| {
            p.running.as_ref().is_some_and(|r| r.approvals.len() == 2)
        });
        let shown = screen(&mut app);
        let lines: Vec<&str> = shown.lines().map(str::trim).collect();
        assert!(
            shown.contains("Command:") && lines.iter().any(|l| l.contains("echo two")),
            "{shown}"
        );
        assert!(
            !shown.contains("rm -rf"),
            "only the oldest is shown: {shown}"
        );
        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        let shown = screen(&mut app);
        assert!(shown.contains("rm -rf /tmp/x"), "{shown}");
        // Shift+N declines as well as n.
        app.on_key(KeyEvent::new(KeyCode::Char('N'), KeyModifiers::SHIFT));
        wait(&mut app, "the reply", |p| !p.panel.busy);
        let native = app.native_panel.as_ref().unwrap();
        assert!(errors(native).is_empty(), "{:?}", native.panel.turns);
        assert_eq!(native.panel.last_assistant(), Some("claude reply"));
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn codex_file_changes_are_shown_with_their_approval() {
        let (dir, mut app) = trusted("filechange");
        choose(&mut app, 0);
        send_to_fake(&mut app, "filechange");
        wait(&mut app, "the approval", NativePanel::awaiting_approval);
        let shown = screen(&mut app);
        assert!(
            shown.contains("Change:") && shown.contains("src/b.rs") && shown.contains("+new"),
            "{shown}"
        );
        assert!(shown.contains("Reason: apply the patch"), "{shown}");
        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        wait(&mut app, "the reply", |p| !p.panel.busy);
        let native = app.native_panel.as_ref().unwrap();
        assert!(
            native
                .panel
                .turns
                .iter()
                .any(|t| t.text == "src/a.rs\n+hello"),
            "the started item is a tool line: {:?}",
            native.panel.turns
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Run `mode` for `row`'s provider and return the panel's error lines.
    fn failure(name: &str, row: usize, mode: &str) -> Vec<String> {
        let (dir, mut app) = trusted(name);
        choose(&mut app, row);
        send_to_fake(&mut app, mode);
        queue_prompt(&mut app, "after failure");
        wait(&mut app, "the end of the turn", |p| !p.panel.busy);
        assert!(app.native_panel.as_ref().unwrap().queue_paused);
        let native = app.native_panel.as_ref().unwrap();
        let out = errors(native).into_iter().map(str::to_owned).collect();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
        out
    }

    #[test]
    fn failed_interrupted_and_refused_turns_say_why() {
        let failed = failure("failed", 0, "failed");
        assert!(failed[0].contains("quota exceeded"), "{failed:?}");
        let interrupted = failure("interrupted", 0, "interrupted");
        assert_eq!(interrupted, [t!("status.agent_interrupted").to_string()]);
        let refused = failure("is-error", 1, "is_error");
        assert!(
            refused[0].contains("Credit balance is too low"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_provider_exiting_mid_turn_reports_its_stderr_tail() {
        for row in [0, 1] {
            let errors = failure("exit", row, "exit");
            assert!(
                errors[0].contains(t!("status.acp_exited").as_ref())
                    && errors[0].contains("fatal: boom"),
                "{errors:?}"
            );
            assert!(errors[0].lines().count() <= STDERR_LINES + 1, "{errors:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_provider_that_stopped_reading_reports_its_exit_not_a_broken_pipe() {
        // Codex closes its input, then (once Vix's writes to it have failed)
        // answers `initialize` and exits with a reason on stderr. Answering
        // that answer meets a broken pipe; the turn must still end with the
        // provider's exit and its stderr, not with "Broken pipe".
        let (dir, mut app) = trusted("stopped-reading");
        choose(&mut app, 0);
        app.on_paste("hello");
        let go = dir.join("go");
        let script = format!(
            "exec 0<&-; while [ ! -e '{}' ]; do sleep 0.01; done; \
             echo '{{\"id\":1,\"result\":{{}}}}'; echo 'fatal: boom' >&2; exit 3",
            go.display()
        );
        let argv = ["sh".to_owned(), "-c".to_owned(), script];
        let native = app.native_panel.as_mut().unwrap();
        native
            .start(|_, cwd| AgentProcess::spawn_isolated(&argv, cwd))
            .unwrap();
        // Wait until the writer thread has met the closed pipe.
        let run = native.running.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while run.process.send(&serde_json::json!({})).is_ok() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a failed write"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::write(&go, b"").unwrap();
        wait(&mut app, "the end of the turn", |p| !p.panel.busy);
        let native = app.native_panel.as_ref().unwrap();
        let errors = errors(native);
        assert!(
            errors[0].contains(t!("status.acp_exited").as_ref())
                && errors[0].contains("fatal: boom"),
            "{errors:?}"
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn non_json_and_oversized_lines_are_skipped() {
        for (row, name) in [(0, "codex"), (1, "claude")] {
            let (dir, mut app) = trusted(&format!("garbage-{name}"));
            choose(&mut app, row);
            send_to_fake(&mut app, "garbage");
            wait(&mut app, "the reply", |p| !p.panel.busy);
            let native = app.native_panel.as_ref().unwrap();
            assert!(errors(native).is_empty(), "{:?}", native.panel.turns);
            assert_eq!(
                native.panel.last_assistant(),
                Some(format!("{name} reply").as_str())
            );
            drop(app);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_missing_provider_is_named() {
        let (dir, mut app) = trusted("missing");
        choose(&mut app, 0);
        app.on_paste("hello");
        let native = app.native_panel.as_mut().unwrap();
        let e = native
            .start(|_, cwd| AgentProcess::spawn_isolated(&["vix-no-such-provider".to_owned()], cwd))
            .unwrap_err();
        assert_eq!(
            e.to_string(),
            t!("status.agent_not_installed", provider = "Codex")
        );
        assert_eq!(native.panel.input, "hello", "the draft is kept");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn esc_twice_interrupts_the_turn_and_keeps_the_draft() {
        for (row, name) in [(0, "codex"), (1, "claude")] {
            let (dir, mut app) = trusted(&format!("stop-{name}"));
            choose(&mut app, row);
            send_to_fake(&mut app, "stop");
            wait(&mut app, "the turn to start", |p| {
                p.panel.turns.iter().any(|t| t.text == "working")
            });
            queue_prompt(&mut app, "after stop");
            for c in "draft".chars() {
                app.on_key(code(KeyCode::Char(c)));
            }
            app.on_key(code(KeyCode::Esc));
            assert_eq!(app.status, t!("status.agent_esc_again"));
            assert!(screen(&mut app).contains(t!("status.agent_esc_again").as_ref()));
            let native = app.native_panel.as_ref().unwrap();
            assert!(native.panel.busy && native.running.is_some());
            app.on_key(code(KeyCode::Esc));
            let native = app.native_panel.as_ref().unwrap();
            assert!(!native.panel.busy && native.running.is_none());
            assert_eq!(native.panel.input, "draft");
            assert!(native.queue_paused);
            assert_eq!(errors(native), [t!("status.agent_stopped").as_ref()]);
            // The provider saw the interrupt, then end of input, and exits.
            eventually("the interrupt", || dir.join("fake-interrupted").exists());
            eventually("end of input", || dir.join("fake-eof").exists());
            wait(&mut app, "the provider to exit", |p| !p.active());
            app.on_key(code(KeyCode::Esc));
            assert!(app.native_panel.is_none());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn closing_during_a_turn_interrupts_it() {
        let (dir, mut app) = trusted("close-stop");
        choose(&mut app, 1);
        send_to_fake(&mut app, "stop");
        wait(&mut app, "the turn to start", |p| {
            p.panel.turns.iter().any(|t| t.text == "working")
        });
        app.on_exit();
        assert!(app.native_panel.is_none());
        eventually("the interrupt", || dir.join("fake-interrupted").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_locked_conversation_is_refused_and_a_corrupt_one_skipped() {
        let (dir, mut app) = trusted("locked");
        let store = app.agent_store().unwrap();
        let mut held = store.create(Provider::Codex).unwrap();
        held.transcript
            .messages
            .push(Message::User("held elsewhere".into()));
        held.save().unwrap();
        std::fs::write(
            store
                .dir()
                .join("00000000-0000-4000-8000-000000000000.json"),
            b"{corrupt",
        )
        .unwrap();
        app.run_action("ai.agent_conversations");
        let rows = &app.choice_list.as_ref().unwrap().panel.rows;
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(rows[2], "Codex · held elsewhere");
        app.on_key(code(KeyCode::Down));
        app.on_key(code(KeyCode::Down));
        app.on_key(code(KeyCode::Enter));
        assert!(app.native_panel.is_none());
        assert_eq!(app.status, t!("status.agent_conversation_locked"));
        drop(held);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_prompt_and_draft_are_sanitized_on_screen() {
        let (dir, mut app) = trusted("sanitize");
        choose(&mut app, 0);
        app.on_paste("safe\u{1b}[31mred\u{202e}txt");
        let shown = screen(&mut app);
        assert!(
            shown.contains("safered") && !shown.contains('\u{202e}'),
            "{shown}"
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

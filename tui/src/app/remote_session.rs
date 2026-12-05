//! Remote workspaces in the App (T713, T714): **File → Open Remote…**, the
//! status-bar host, the connection-lost state and reconnect, the save-conflict
//! prompt, and the trust prompt that keeps a remote workspace's own code from
//! running until the user says so.
//!
//! The authorities themselves (`vix_authority::ssh::SshAuthority`, T712;
//! `vix_authority::container::ContainerAuthority`, T718) live in
//! `vix-authority`; this file is only the user surface around them, for every
//! remote name (`ssh://`, `docker://`, `podman://`, `nerdctl://`, `k8s://`,
//! `wsl://`). See
//! `spec/remote-editing` and `crates/vix-authority/spec/ssh`.
//!
//! **Connecting from the dialog never prompts.** The TUI owns the terminal,
//! so the dialog connects on a background thread with `ssh`'s `BatchMode`:
//! a host whose key isn't in `known_hosts` yet, or a key that needs a
//! passphrase not loaded into the agent, fails with a message saying how to
//! fix it (`ssh host` once in a terminal, `ssh-add`, or start Vix with `vix
//! ssh://…`, which connects before the UI and can prompt). Vix never accepts a
//! host key itself and never handles a password.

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
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use vix_authority::container::ExecKind;
use vix_authority::remote::RemoteTarget;
use vix_authority::{Authority, ConnectionLost, LostHop};
use vix_input::{KeyCode, KeyEvent};

use super::ide_parity::{ChoiceList, ChoicePurpose};
use super::{App, Confirm, ConfirmKind, Focus, Prompt, PromptKind};

/// Actions that run code the workspace itself defines (its tasks, run
/// configurations, test commands, debugger and language servers). They wait
/// for the user to trust a remote workspace (T714).
const UNTRUSTED_BLOCKED: &[&str] = &[
    "project.compile",
    "project.configure",
    "project.install",
    "project.package",
    "project.run",
    "project.test",
    "project.test_at_point",
    "project.repeat_last_task",
    "project.run_config",
    "project.run_task",
    "project.subproject.compile",
    "project.subproject.configure",
    "project.subproject.install",
    "project.subproject.package",
    "project.subproject.run",
    "project.subproject.test",
    "project.cmake.configure",
    "project.cmake.build",
    "project.cmake.clean",
    "project.cmake.install",
    "project.cmake.test",
    "project.cmake.select_test",
    "project.cmake.test_at_point",
    "project.cmake.run",
    "project.cmake.debug",
    "run.start",
    "run.attach",
    "run.debug_target",
    "run.start_or_continue",
    "project.import_vscode",
    "lsp.code_lens_run",
    "lsp.restart",
    "script.run",
];

/// The remote workspace that is open: where it is, whether the connection
/// is up, and whether the user trusts it.
#[derive(Debug, Clone)]
pub(crate) struct RemoteSession {
    /// The host (user, port) or container — its path is not kept up to
    /// date; the workspace root is `App::root`.
    target: RemoteTarget,
    /// `user@host:port` (or `docker:name`, …) for the status bar.
    label: String,
    /// An operation failed with `NotConnected`; saves wait for a reconnect.
    lost: bool,
    /// Which hop that failure named, when it named one (T798): a dropped
    /// SSH connection or a stopped container on the host.
    lost_hop: Option<LostHop>,
    /// The persisted trust decision: `None` not yet asked.
    trusted: Option<bool>,
    /// When the trust prompt opened (typed-ahead keys are ignored, T655).
    trust_prompt_at: Option<Instant>,
}

impl RemoteSession {
    /// A fresh, connected, not-yet-asked session for `target`.
    fn new(target: RemoteTarget) -> Self {
        let label = target.label();
        Self {
            target,
            label,
            lost: false,
            lost_hop: None,
            trusted: None,
            trust_prompt_at: None,
        }
    }

    /// The canonical name (`ssh://…`, `docker://…`, …) of `root` there: the
    /// session key, so state is per host (container) and path.
    fn name_of(&self, root: &Path) -> String {
        let mut t = self.target.clone();
        t.set_path(root.to_string_lossy().into_owned());
        t.to_url()
    }
}

/// What a background connect produced.
pub(super) struct Connected {
    /// The connected authority, ready to install.
    pub(super) authority: Arc<dyn Authority>,
    /// The host or container, with its path the workspace root.
    pub(super) target: RemoteTarget,
    /// A file to open, when the name was a file (its directory is the root).
    pub(super) file: Option<PathBuf>,
    /// What to say about the remote agent (T717), if anything.
    pub(super) agent_note: Option<String>,
    /// The user already agreed to run this workspace's code (a dev
    /// container they chose to build, T718), so it is trusted at once.
    pub(super) trusted: bool,
}

/// A connect running on a background thread.
struct Pending {
    rx: Receiver<Result<Connected, String>>,
    /// The host being connected to, for the status bar.
    label: String,
    /// Re-establishing the open workspace's connection, not opening a new one.
    reconnect: bool,
}

/// The App's remote state (one field, so `App` itself barely changes).
#[derive(Default)]
pub(crate) struct RemoteState {
    /// The open remote workspace, if any.
    pub(crate) session: Option<RemoteSession>,
    pending: Option<Pending>,
    /// How the dialog runs `ssh` (tests point `program` at a fake). `None`
    /// is the defaults, with the remote agent as the `remote_agent` setting
    /// says (T717).
    #[cfg(feature = "tasks")]
    pub(crate) ssh_options: Option<vix_authority::ssh::SshOptions>,
    /// How a container name runs its engine (tests point `program` at a
    /// fake engine, T718). `None` is the defaults, as for `ssh_options`.
    #[cfg(feature = "tasks")]
    pub(crate) exec_options: Option<vix_authority::container::ExecOptions>,
    /// The picker programs (T718c; tests point them at fakes, or at nothing).
    /// `None` looks `kubectl` and `wsl.exe` up on `PATH`.
    #[cfg(feature = "tasks")]
    pub(crate) picker_programs: Option<super::remote_pick::PickerPrograms>,
    /// The `devcontainer` CLI to run (tests point it at a fake). `None`
    /// looks it up on `PATH` (T718).
    #[cfg(feature = "oc")]
    pub(crate) devcontainer_cli: Option<PathBuf>,
    /// When the "build the dev container?" question opened (typed-ahead
    /// keys are ignored, T655).
    #[cfg(feature = "oc")]
    pub(crate) devcontainer_prompt_at: Option<Instant>,
}

impl App {
    // ----- public surface ------------------------------------------------

    /// Run the Open Remote dialog's `ssh` as `options` says (an explicit
    /// `ssh` path for tests, or connection sharing off). Builder form, like
    /// `App::with_session_path`.
    #[cfg(feature = "tasks")]
    #[must_use]
    pub fn with_ssh_options(mut self, options: vix_authority::ssh::SshOptions) -> Self {
        self.remote.ssh_options = Some(options);
        self
    }

    /// Run container names' engine as `options` says (an explicit fake
    /// engine path for tests). Builder form, like [`App::with_ssh_options`].
    #[cfg(feature = "tasks")]
    #[must_use]
    pub fn with_exec_options(mut self, options: vix_authority::container::ExecOptions) -> Self {
        self.remote.exec_options = Some(options);
        self
    }

    /// Run `kubectl` and `wsl.exe` for the Open Remote pickers as these
    /// paths say (fakes, in tests); `None` leaves that picker out.
    #[cfg(feature = "tasks")]
    #[must_use]
    pub fn with_remote_pickers(mut self, kubectl: Option<PathBuf>, wsl: Option<PathBuf>) -> Self {
        self.remote.picker_programs = Some(super::remote_pick::PickerPrograms { kubectl, wsl });
        self
    }

    /// Run `program` as the `devcontainer` CLI (a fake, in tests).
    #[cfg(feature = "oc")]
    #[must_use]
    pub fn with_devcontainer_cli(mut self, program: impl Into<PathBuf>) -> Self {
        self.remote.devcontainer_cli = Some(program.into());
        self
    }

    /// The options the next connect runs `ssh` and the container engines
    /// with: the remote agent as the `remote_agent` setting says, unless a
    /// test set its own.
    #[cfg(feature = "tasks")]
    pub(super) fn connect_options(&self) -> vix_authority::remote::ConnectOptions {
        let agent = vix_authority::ssh::AgentMode::from_setting(&self.settings.remote_agent);
        let ssh = self
            .remote
            .ssh_options
            .clone()
            .unwrap_or_else(|| vix_authority::ssh::SshOptions::default().with_agent(agent));
        let exec =
            self.remote.exec_options.clone().unwrap_or_else(|| {
                vix_authority::container::ExecOptions::default().with_agent(agent)
            });
        vix_authority::remote::ConnectOptions::default()
            .with_ssh(ssh)
            .with_exec(exec)
    }

    /// Mark this App as working on `target`'s host, whose authority the
    /// caller already installed and whose `path` is the workspace root
    /// (`vix ssh://…` does this right after `App::new`). Turns on the
    /// save-conflict check, shows the host in the status bar, records the
    /// name in the recent remotes, and asks whether to trust the workspace
    /// unless that was already decided (T714). Until it is trusted, its
    /// tasks, run configurations, debugger, language servers and
    /// project-local tools don't run.
    pub fn adopt_remote(&mut self, target: impl Into<RemoteTarget>) {
        let mut session = RemoteSession::new(target.into());
        let key = session.name_of(&self.root);
        let mut store = self.load_session();
        session.trusted = store.workspace(&key).and_then(|w| w.remote_trusted);
        store.push_recent_remote(&key);
        self.store_session_quietly(&store);
        self.remote.session = Some(session);
        self.editor
            .flags
            .insert(crate::editor::Flags::CHECK_CONFLICTS);
        self.rebuild_lsp();
        match self.remote.session.as_ref().and_then(|s| s.trusted) {
            None => self.open_remote_trust_prompt(),
            Some(false) => {
                self.status = t!("status.remote_restricted").to_string();
            }
            Some(true) => {}
        }
    }

    /// The remote host (`user@host:port`) while a remote workspace is open.
    #[must_use]
    pub fn remote_host(&self) -> Option<&str> {
        self.remote.session.as_ref().map(|s| s.label.as_str())
    }

    /// Whether the remote connection was lost (saves wait for a reconnect).
    #[must_use]
    pub fn remote_connection_lost(&self) -> bool {
        self.remote.session.as_ref().is_some_and(|s| s.lost)
    }

    /// The SSH host of the open workspace when it is a plain `ssh://` one
    /// whose connection is up: where **Reopen in Dev Container** builds
    /// (T798).
    #[cfg(feature = "oc")]
    pub(super) fn remote_ssh_host(&self) -> Option<vix_authority::ssh::SshTarget> {
        match self.remote.session.as_ref() {
            Some(s) if !s.lost => match &s.target {
                RemoteTarget::Ssh(t) => Some(t.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether a remote connect or reconnect is running in the background.
    #[must_use]
    pub fn remote_busy(&self) -> bool {
        self.remote.pending.is_some()
    }

    /// Whether the open workspace is a remote one the user has not trusted
    /// (never asked, or declined). Always `false` for a local workspace.
    #[must_use]
    pub fn remote_untrusted(&self) -> bool {
        self.remote
            .session
            .as_ref()
            .is_some_and(|s| s.trusted != Some(true))
    }

    /// Connect to the remote name `name` (`ssh://…`, `/ssh:…`, `docker://…`,
    /// `podman://…`, `nerdctl://…`, `k8s://…` or `wsl://…`) in the background and, once
    /// connected, make it the workspace (a directory) or open it in its
    /// directory (a file). The same as accepting
    /// **File → Open Remote…**. Refused while buffers have unsaved edits,
    /// since the switch closes them.
    pub fn open_remote(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if self.remote.pending.is_some() {
            self.status = t!("status.remote_busy").to_string();
            return;
        }
        if self.editor.tabs.iter().any(|t| t.dirty) {
            self.status = t!("status.remote_unsaved_first").to_string();
            return;
        }
        let target = match RemoteTarget::parse(name) {
            Ok(t) => t,
            Err(e) => {
                self.messages
                    .error(t!("msg.remote_bad_name", name = name, error = e).to_string());
                return;
            }
        };
        self.start_connect(target, false, false);
    }

    /// Drain a finished background connect: install the authority and open
    /// the workspace, or report why it failed. Called every tick.
    pub fn poll_remote(&mut self) {
        let Some(pending) = self.remote.pending.as_ref() else {
            return;
        };
        let result = match pending.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t!(
                "msg.remote_connect_failed",
                host = pending.label.clone(),
                error = "?"
            )
            .to_string()),
        };
        let reconnect = pending.reconnect;
        let label = pending.label.clone();
        self.remote.pending = None;
        self.request_frame();
        match result {
            Ok(connected) if reconnect => self.finish_reconnect(connected),
            // Text typed while connecting is asked about, not discarded.
            Ok(connected) => {
                self.ask_unsaved_before(super::AfterUnsaved::EnterRemote(Box::new(connected)));
            }
            Err(message) => {
                self.messages.error(message);
                self.status = t!("status.remote_connect_failed", host = label).to_string();
            }
        }
    }

    // ----- actions ---------------------------------------------------------

    /// Dispatch the remote-workspace actions. Returns `true` if handled.
    pub(super) fn run_remote_action(&mut self, action: &str) -> bool {
        match action {
            "file.open_remote" => self.open_remote_dialog(),
            "file.reconnect_remote" => self.reconnect_remote(),
            "file.trust_remote" => {
                if self.remote.session.is_some() {
                    self.open_remote_trust_prompt();
                } else {
                    self.status = t!("status.remote_none").to_string();
                }
            }
            _ => return false,
        }
        true
    }

    /// Whether `action` must wait because the remote workspace is untrusted;
    /// says so on the status line when it does.
    pub(super) fn remote_trust_blocks(&mut self, action: &str) -> bool {
        if !self.remote_untrusted() || !UNTRUSTED_BLOCKED.contains(&action) {
            return false;
        }
        self.status = t!("status.remote_untrusted_blocked").to_string();
        true
    }

    /// **File → Open Remote…**: pick a recent remote, or type a name.
    fn open_remote_dialog(&mut self) {
        let recent = self.load_session().recent_remotes;
        // The pickers (T718c): Kubernetes when `kubectl` is found, WSL when
        // `wsl.exe` is; none in a build without process spawning.
        #[cfg(feature = "tasks")]
        let pickers: Vec<ExecKind> = self
            .remote_picker_programs()
            .into_iter()
            .map(|(kind, _)| kind)
            .collect();
        #[cfg(not(feature = "tasks"))]
        let pickers: Vec<ExecKind> = Vec::new();
        if recent.is_empty() && pickers.is_empty() {
            self.open_remote_prompt();
            return;
        }
        let mut rows = vec![t!("ui.remote_new_connection").to_string()];
        rows.extend(pickers.iter().map(|kind| picker_row(*kind)));
        rows.extend(recent.iter().cloned());
        // The newest recent name when there is one, as before the pickers.
        let selected = if recent.is_empty() {
            0
        } else {
            pickers.len().plus(1)
        };
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(
                t!("ui.remote_open_title").to_string(),
                t!("ui.remote_open_hint").to_string(),
                rows,
            )
            .with_selected(selected),
            purpose: ChoicePurpose::RecentRemote {
                pickers,
                names: recent,
            },
        });
    }

    /// The Open Remote name prompt.
    pub(super) fn open_remote_prompt(&mut self) {
        self.prompt = Some(Prompt::new(
            PromptKind::OpenRemote,
            t!("prompt.open_remote").to_string(),
        ));
    }

    /// **File → Reconnect Remote**: re-establish the open remote workspace's
    /// connection. Buffers stay as they are; saves resume once it is back,
    /// still checked against the version each buffer last saw.
    fn reconnect_remote(&mut self) {
        let Some(session) = self.remote.session.as_ref() else {
            self.status = t!("status.remote_none").to_string();
            return;
        };
        if self.remote.pending.is_some() {
            self.status = t!("status.remote_busy").to_string();
            return;
        }
        // A container on an SSH host (T798) that stopped is started again
        // on reconnect, but only in a trusted workspace (starting runs the
        // image's entrypoint); a dropped SSH connection alone never restarts
        // it, since the connect checks the host first.
        let start_container = matches!(session.target, RemoteTarget::SshContainer(_))
            && session.trusted == Some(true);
        let mut target = session.target.clone();
        target.set_path(self.root.to_string_lossy().into_owned());
        self.start_connect(target, true, start_container);
    }

    // ----- connecting ----------------------------------------------------

    /// Connect to `target` on a background thread; [`App::poll_remote`]
    /// picks up the result.
    fn start_connect(&mut self, target: RemoteTarget, reconnect: bool, start_container: bool) {
        let label = target.label();
        #[cfg(feature = "tasks")]
        let options = self.connect_options().with_start_container(start_container);
        #[cfg(not(feature = "tasks"))]
        let _ = start_container;
        self.start_remote_job(label, reconnect, move || {
            #[cfg(feature = "tasks")]
            let result = connect_worker(target, &options, false);
            #[cfg(not(feature = "tasks"))]
            let result = connect_worker(&target);
            result
        });
    }

    /// Run `job` (a connect, or a dev container build and then a connect) on
    /// a background thread, showing `label` as connecting meanwhile;
    /// [`App::poll_remote`] picks up the result.
    pub(super) fn start_remote_job(
        &mut self,
        label: String,
        reconnect: bool,
        job: impl FnOnce() -> Result<Connected, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("vix-remote-connect".into())
            .spawn(move || {
                let _ = tx.send(job());
            });
        if let Err(e) = spawned {
            self.messages
                .error(t!("msg.remote_connect_failed", host = label, error = e).to_string());
            return;
        }
        self.status = t!("status.remote_connecting", host = label).to_string();
        self.remote.pending = Some(Pending {
            rx,
            label,
            reconnect,
        });
    }

    /// Make a freshly connected remote the workspace.
    pub(super) fn enter_remote(&mut self, connected: Connected) {
        // The current workspace's session is saved under its own key before
        // the authority (which the key is computed through) changes.
        if let Err(e) = self.save_session() {
            self.messages
                .warn(t!("msg.session_save_failed", error = e).to_string());
        }
        vix_authority::install(connected.authority);
        let root = PathBuf::from(connected.target.path());
        // Set before re-rooting, so the session key and the language-server
        // switch already see the remote workspace.
        self.remote.session = Some(RemoteSession::new(connected.target.clone()));
        self.reroot_workspace(&root, &[]);
        self.adopt_remote(connected.target);
        if connected.trusted && self.remote_untrusted() {
            if self.confirm.as_ref().map(|c| c.kind) == Some(ConfirmKind::TrustRemote) {
                self.confirm = None;
            }
            self.set_remote_trust(true);
        }
        if let Some(note) = connected.agent_note {
            self.messages.info(note);
        }
        if let Some(file) = connected.file {
            self.open_path(&file, false);
        }
        self.focus = Focus::Editor;
        if self.remote.session.as_ref().and_then(|s| s.trusted) != Some(false) {
            self.status = t!(
                "status.remote_opened",
                host = self.remote_host().unwrap_or_default().to_string()
            )
            .to_string();
        }
    }

    /// The connection is back: install the new authority and resume saves.
    fn finish_reconnect(&mut self, connected: Connected) {
        vix_authority::install(connected.authority);
        if let Some(s) = self.remote.session.as_mut() {
            s.lost = false;
            s.lost_hop = None;
        }
        let host = self.remote_host().unwrap_or_default().to_string();
        self.messages
            .info(t!("msg.remote_reconnected", host = host).to_string());
        if let Some(note) = connected.agent_note {
            self.messages.info(note);
        }
        self.status = t!("status.remote_reconnected", host = host).to_string();
    }

    // ----- connection lost -------------------------------------------------

    /// Note an error from a workspace operation: `NotConnected` under a remote
    /// authority marks the connection lost (once) and says how to get it
    /// back. Returns whether it did.
    pub(super) fn note_remote_error(&mut self, e: &io::Error) -> bool {
        if e.kind() != io::ErrorKind::NotConnected {
            return false;
        }
        let Some(session) = self.remote.session.as_mut() else {
            return false;
        };
        if !session.lost {
            session.lost = true;
            let hop = ConnectionLost::hop_of(e);
            session.lost_hop = hop;
            let host = session.label.clone();
            // A container on an SSH host says which hop went (T798).
            let message = match (&session.target, hop) {
                (RemoteTarget::SshContainer(t), Some(LostHop::Container)) => t!(
                    "msg.remote_container_stopped",
                    host = t.host_label(),
                    container = t.container.label()
                ),
                (RemoteTarget::SshContainer(t), _) => t!(
                    "msg.remote_host_lost",
                    host = t.host_label(),
                    container = t.container.label()
                ),
                _ => t!("msg.remote_connection_lost", host = &host),
            };
            self.messages.warn(message.to_string());
            self.status = t!("status.remote_connection_lost", host = host).to_string();
        }
        true
    }

    /// Whether a save must wait for a reconnect; says so when it must.
    pub(super) fn remote_save_blocked(&mut self) -> bool {
        if !self.remote_connection_lost() {
            return false;
        }
        self.status = t!("status.remote_save_blocked").to_string();
        true
    }

    /// The status-bar segment: the remote host, with "connecting",
    /// "connection lost" or "restricted" when that applies. Empty locally.
    pub(crate) fn remote_segment(&self) -> String {
        if let Some(p) = &self.remote.pending {
            return format!(
                "{}   ",
                t!("ui.remote_segment_connecting", host = p.label.clone())
            );
        }
        let Some(s) = &self.remote.session else {
            return String::new();
        };
        if s.lost {
            let text = t!("ui.remote_segment_lost", host = s.label.clone());
            return format!("{text}   ");
        }
        let text = if s.trusted == Some(true) {
            t!("ui.remote_segment", host = s.label.clone())
        } else {
            t!("ui.remote_segment_restricted", host = s.label.clone())
        };
        // T801: which way file operations reach the host, read live so an
        // agent that stopped shows at once.
        let mode = match vix_authority::current().access_mode() {
            vix_authority::AccessMode::Agent => t!("ui.remote_mode_agent").to_string(),
            vix_authority::AccessMode::Scripts => t!("ui.remote_mode_shell").to_string(),
            _ => String::new(),
        };
        format!("{text}{mode}   ")
    }

    /// The session key of a remote workspace (its `ssh://` name), or `None`
    /// for a local one.
    /// `path`'s `ssh://` (or container) name in the open remote workspace,
    /// so a remote file's state is never confused with a local file of the
    /// same path (T629 keys hot-exit backups by it).
    pub(super) fn remote_identity(&self, path: &Path) -> Option<String> {
        self.remote.session.as_ref().map(|s| s.name_of(path))
    }

    /// The identity of the open remote workspace (its root as the session names it), or `None`
    /// for a local workspace. Trust decisions are stored under it.
    pub(super) fn remote_session_key(&self) -> Option<String> {
        self.remote.session.as_ref().map(|s| s.name_of(&self.root))
    }

    // ----- trust (T714) ----------------------------------------------------

    /// Ask whether to trust the open remote workspace.
    fn open_remote_trust_prompt(&mut self) {
        let Some(s) = self.remote.session.as_mut() else {
            return;
        };
        let key = s.name_of(&self.root);
        s.trust_prompt_at = Some(Instant::now());
        self.confirm = Some(Confirm {
            message: t!("confirm.remote_trust", name = key).to_string(),
            paths: Vec::new(),
            kind: ConfirmKind::TrustRemote,
        });
    }

    /// Record the trust answer, persisted per host and path.
    fn set_remote_trust(&mut self, trusted: bool) {
        let Some(s) = self.remote.session.as_mut() else {
            return;
        };
        let key = s.name_of(&self.root);
        s.trusted = Some(trusted);
        let mut store = self.load_session();
        store.set_remote_trusted(&key, Some(trusted));
        self.store_session_quietly(&store);
        self.rebuild_lsp();
        self.status = if trusted {
            t!("status.remote_trusted").to_string()
        } else {
            t!("status.remote_restricted").to_string()
        };
    }

    /// Whether language servers may start: the setting, and not in an
    /// untrusted remote workspace.
    pub(super) fn lsp_allowed(&self) -> bool {
        self.settings.subsystems.lsp_enabled && !self.remote_untrusted()
    }

    /// Replace the language-server manager to match [`App::lsp_allowed`].
    fn rebuild_lsp(&mut self) {
        self.lsp.shutdown();
        self.lsp_synced.clear();
        self.lsp = crate::lsp::Lsp::new(
            self.lsp_allowed(),
            self.settings.lsp_servers.clone(),
            &self.workspace_folders,
        );
        // The new manager has no built-ins; re-decide (none while remote).
        self.add_builtin_lsp_servers();
    }

    /// Persist `session`, reporting a failure as a warning.
    fn store_session_quietly(&mut self, session: &crate::session::Session) {
        if let Err(e) = self.store_session(session) {
            self.messages
                .warn(t!("msg.session_save_failed", error = e).to_string());
        }
    }

    // ----- prompts -----------------------------------------------------------

    /// Keys for the remote confirmations (trust, save conflict). Returns
    /// whether the open confirmation was one of them.
    pub(super) fn remote_confirm_key(&mut self, key: KeyEvent) -> bool {
        let Some(kind) = self.confirm.as_ref().map(|c| c.kind) else {
            return false;
        };
        match kind {
            ConfirmKind::TrustRemote => {
                let opened = self.remote.session.as_ref().and_then(|s| s.trust_prompt_at);
                if opened.is_some_and(|t| t.elapsed() < super::SCRIPT_TRUST_KEY_GUARD) {
                    return true;
                }
                match key.code {
                    KeyCode::Char('y' | 'Y') => {
                        self.confirm = None;
                        self.set_remote_trust(true);
                    }
                    KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                        self.confirm = None;
                        self.set_remote_trust(false);
                    }
                    _ => {}
                }
                true
            }
            ConfirmKind::SaveConflict => {
                self.save_conflict_key(key);
                true
            }
            ConfirmKind::DevcontainerUp => {
                self.devcontainer_confirm_key(key);
                true
            }
            _ => false,
        }
    }

    /// Ask what to do about a save that found the file changed on disk.
    pub(super) fn open_save_conflict(&mut self, path: PathBuf) {
        self.confirm = Some(Confirm {
            message: t!("confirm.save_conflict", path = path.display()).to_string(),
            paths: vec![path],
            kind: ConfirmKind::SaveConflict,
        });
    }

    /// `o` overwrites, `c` compares the buffer with the file on disk, `n`
    /// or Esc keeps both as they are.
    fn save_conflict_key(&mut self, key: KeyEvent) {
        let Some(path) = self.confirm.as_ref().and_then(|c| c.paths.first().cloned()) else {
            self.confirm = None;
            return;
        };
        match key.code {
            KeyCode::Char('o' | 'O') => {
                self.confirm = None;
                if let Some(i) = self
                    .editor
                    .tabs
                    .iter()
                    .position(|t| t.path.as_deref() == Some(path.as_path()))
                {
                    self.editor.active = i;
                    self.write_active_to_disk_with(true);
                }
            }
            KeyCode::Char('c' | 'C') => {
                self.confirm = None;
                self.compare_with_disk(&path);
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.status = t!("status.save_conflict_kept").to_string();
            }
            _ => {}
        }
    }

    /// Show the file on disk against the buffer, so the user can merge by
    /// hand and save again.
    fn compare_with_disk(&mut self, path: &Path) {
        let disk = match crate::authority::current().read_to_string_guarded(path) {
            Ok(text) => text,
            Err(e) => {
                self.note_remote_error(&e);
                self.messages
                    .error(t!("msg.open_failed", error = e).to_string());
                return;
            }
        };
        let Some(buffer) = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(path))
            .map(crate::editor::Tab::text)
        else {
            return;
        };
        let lines = crate::diff_view::build(&disk, &buffer);
        if lines.is_empty() {
            self.status = t!("status.diff_identical").to_string();
            return;
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.diff_view = Some(super::DiffViewState {
            title: t!("ui.save_conflict_compare", name = name).to_string(),
            lines,
            scroll: 0,
        });
    }

    /// A row of the recent-remotes chooser: row 0 types a new name.
    pub(super) fn choose_recent_remote(
        &mut self,
        pickers: &[ExecKind],
        names: &[String],
        row: usize,
    ) {
        let Some(after_new) = row.checked_sub(1) else {
            self.open_remote_prompt();
            return;
        };
        if let Some(&kind) = pickers.get(after_new) {
            #[cfg(feature = "tasks")]
            self.run_remote_picker(kind);
            #[cfg(not(feature = "tasks"))]
            let _ = kind;
            return;
        }
        match names.get(after_new.minus(pickers.len())) {
            Some(name) => self.open_remote(&name.clone()),
            None => self.open_remote_prompt(),
        }
    }
}

/// The Open Remote dialog's row for a picker.
fn picker_row(kind: ExecKind) -> String {
    match kind {
        ExecKind::Kubernetes => t!("ui.remote_pick_kubernetes").to_string(),
        _ => t!("ui.remote_pick_wsl").to_string(),
    }
}

/// Format a connect or canonicalize failure from [`connect_worker`] using the
/// SSH or container error message template.
#[cfg(feature = "tasks")]
fn format_remote_connect_error(is_ssh: bool, host: &str, error: &io::Error) -> String {
    if is_ssh {
        t!(
            "msg.remote_connect_failed_batch",
            host = host,
            error = error
        )
        .to_string()
    } else {
        t!("msg.remote_container_failed", name = host, error = error).to_string()
    }
}

/// Split a canonicalized remote path into `(workspace_root, optional_file)`.
#[cfg(feature = "tasks")]
fn split_remote_target_path(path: PathBuf, is_dir: bool) -> (PathBuf, Option<PathBuf>) {
    if is_dir {
        (path, None)
    } else {
        let root = path
            .parent()
            .map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
        (root, Some(path))
    }
}

/// Connect to `target` without prompting (`ssh`'s `BatchMode`; a container
/// engine never prompts), resolve its path, and split it into a workspace
/// root and an optional file to open.
#[cfg(feature = "tasks")]
pub(super) fn connect_worker(
    target: RemoteTarget,
    options: &vix_authority::remote::ConnectOptions,
    trusted: bool,
) -> Result<Connected, String> {
    let host = target.host();
    // An `ssh://` name, or a container on an SSH host whose SSH hop failed
    // (T798), gets the SSH advice; a container's own failure the
    // container's.
    let ssh_host = match &target {
        RemoteTarget::Ssh(t) => Some(t.host.clone()),
        RemoteTarget::SshContainer(t) => Some(t.host.host.clone()),
        _ => None,
    };
    let plain_ssh = matches!(target, RemoteTarget::Ssh(_));
    let failed = |e: io::Error| {
        let host_hop = plain_ssh || ConnectionLost::hop_of(&e) == Some(LostHop::Host);
        match &ssh_host {
            Some(ssh) if host_hop => format_remote_connect_error(true, ssh, &e),
            _ => format_remote_connect_error(false, &host, &e),
        }
    };
    let remote_path = PathBuf::from(target.path());
    let connection = target.connect(options, false).map_err(failed)?;
    let auth = connection.authority;
    let path = auth.canonicalize(&remote_path).map_err(failed)?;
    let is_dir = auth.is_dir(&path);
    let (root, file) = split_remote_target_path(path, is_dir);
    let agent_note = crate::remote::agent_note(&target.label(), &connection.agent);
    let mut target = target;
    target.set_path(root.to_string_lossy().into_owned());
    Ok(Connected {
        authority: auth,
        target,
        file,
        agent_note,
        trusted,
    })
}

/// Without `tasks` Vix starts no process, so it can't run `ssh` or an engine.
#[cfg(not(feature = "tasks"))]
fn connect_worker(_target: &RemoteTarget) -> Result<Connected, String> {
    Err(t!("msg.capability_missing", name = "tasks").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use vix_authority::ssh::SshTarget;

    fn app(tag: &str) -> (App, PathBuf) {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-remote-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        let app =
            App::new(dir.clone(), Settings::default()).with_session_path(dir.join("session.toml"));
        (app, dir)
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::from(KeyCode::Char(c))
    }

    /// `dir` as the path part of an `ssh://` name: as it is on Unix; on
    /// Windows `\\?\C:\x` becomes `/C:/x`, since a backslash or `?` cannot
    /// sit in the URL (T772).
    fn url_path(dir: &Path) -> String {
        let text = dir.to_string_lossy();
        if cfg!(windows) {
            let plain = vix_lsp_core::uri::strip_verbatim(&text).replace('\\', "/");
            format!("/{plain}")
        } else {
            text.into_owned()
        }
    }

    /// Adopting a remote shows the host, keys the session by its `ssh://`
    /// name, turns on the conflict check, and asks about trust; until
    /// trusted, workspace-defined actions are refused and language servers
    /// stay off.
    #[test]
    fn an_adopted_remote_is_untrusted_until_the_user_trusts_it() {
        let (mut app, dir) = app("trust");
        let target = SshTarget::parse(&format!("ssh://me@box:2222{}", url_path(&dir))).unwrap();
        app.adopt_remote(target);
        assert_eq!(app.remote_host(), Some("me@box:2222"));
        assert!(app.session_key().starts_with("ssh://me@box:2222/"));
        assert!(
            app.editor
                .flags
                .contains(crate::editor::Flags::CHECK_CONFLICTS)
        );
        assert!(app.remote_untrusted());
        assert!(!app.lsp_allowed());
        assert_eq!(
            app.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::TrustRemote)
        );
        assert!(app.remote_trust_blocks("project.test"));
        assert!(app.remote_trust_blocks("run.start"));
        assert!(!app.remote_trust_blocks("file.save"));
        assert!(!app.remote_trust_blocks("project.run_config_edit"));

        // A key typed ahead of the prompt is ignored (T655).
        app.remote_confirm_key(key('y'));
        assert!(app.remote_untrusted());
        app.remote
            .session
            .as_mut()
            .expect("session")
            .trust_prompt_at = None;
        assert!(app.remote_confirm_key(key('y')));
        assert!(!app.remote_untrusted());
        assert!(app.confirm.is_none());
        assert!(!app.remote_trust_blocks("project.test"));

        // The decision is persisted per host and path: a new App on the same
        // name doesn't ask again, and one on another port does.
        let session = dir.join("session.toml");
        let mut again = App::new(dir.clone(), Settings::default()).with_session_path(&session);
        again.adopt_remote(
            SshTarget::parse(&format!("ssh://me@box:2222{}", url_path(&dir))).unwrap(),
        );
        assert!(!again.remote_untrusted());
        assert!(again.confirm.is_none());
        let mut other = App::new(dir.clone(), Settings::default()).with_session_path(&session);
        other.adopt_remote(
            SshTarget::parse(&format!("ssh://me@box:2200{}", url_path(&dir))).unwrap(),
        );
        assert!(other.remote_untrusted());
        let recent = other.load_session().recent_remotes.first().cloned();
        #[cfg(windows)]
        {
            // The name is built from the App's root, which here is the local
            // (verbatim) temp dir standing in for a remote POSIX path (T772).
            assert!(
                recent
                    .as_deref()
                    .is_some_and(|r| r.starts_with("ssh://me@box:2200/")),
                "{recent:?}"
            );
        }
        #[cfg(not(windows))]
        assert_eq!(
            recent.as_deref(),
            Some(format!("ssh://me@box:2200{}", url_path(&dir)).as_str())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `NotConnected` marks the connection lost once, blocks saves (the
    /// buffer stays dirty), and shows in the status segment; other errors
    /// and local workspaces are unaffected.
    #[test]
    fn a_lost_connection_keeps_buffers_and_blocks_saves() {
        let (mut app, dir) = app("lost");
        let lost = io::Error::new(io::ErrorKind::NotConnected, "gone");
        assert!(!app.note_remote_error(&lost), "local: nothing to lose");
        app.adopt_remote(SshTarget::parse(&format!("ssh://box{}", url_path(&dir))).unwrap());
        app.confirm = None;
        assert!(!app.note_remote_error(&io::Error::from(io::ErrorKind::NotFound)));
        assert!(app.note_remote_error(&lost));
        assert!(app.remote_connection_lost());
        assert!(app.remote_segment().contains("box"));
        let file = dir.join("a.txt");
        std::fs::write(&file, "x\n").unwrap();
        app.open_path(&file, false);
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        assert!(app.editor.insert_str("edit ", area));
        app.run_action("file.save");
        assert!(app.editor.active_tab().unwrap().dirty, "kept, not saved");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A save that finds the file changed on disk asks; Esc keeps both,
    /// `c` compares, `o` overwrites.
    #[test]
    fn a_save_conflict_asks_before_overwriting() {
        let (mut app, dir) = app("conflict");
        app.editor
            .flags
            .insert(crate::editor::Flags::CHECK_CONFLICTS);
        let file = dir.join("a.txt");
        std::fs::write(&file, "one\n").unwrap();
        app.open_path(&file, false);
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        assert!(app.editor.insert_str("mine ", area));
        std::fs::write(&file, "theirs, longer\n").unwrap();
        app.run_action("file.save");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::SaveConflict)
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs, longer\n");
        app.confirm_key(KeyEvent::from(KeyCode::Esc));
        assert!(app.confirm.is_none());
        assert!(app.editor.active_tab().unwrap().dirty);

        app.run_action("file.save");
        app.confirm_key(key('c'));
        assert!(app.diff_view.is_some(), "compare opens the diff");
        app.diff_view = None;

        app.run_action("file.save");
        app.confirm_key(key('o'));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine one\n");
        assert!(!app.editor.active_tab().unwrap().dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn adopted(tag: &str) -> (App, PathBuf) {
        let (mut app, dir) = app(tag);
        app.adopt_remote(SshTarget::parse(&format!("ssh://me@box{}", url_path(&dir))).unwrap());
        app.confirm = None;
        (app, dir)
    }

    fn last_message(app: &App) -> String {
        app.messages.items.last().map_or_default(|m| m.text.clone())
    }

    #[test]
    fn open_remote_ignores_blank_names_and_refuses_while_busy_or_unsaved() {
        let (mut app, dir) = app("openguards");
        app.open_remote("   ");
        assert!(!app.remote_busy());
        assert!(app.status.is_empty() || !app.status.contains("busy"));

        // Unsaved edits come first: the switch would close their buffers.
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        assert!(app.editor.insert_str("dirty", area));
        assert!(app.editor.tabs.iter().any(|t| t.dirty));
        app.open_remote("ssh://box/srv");
        assert_eq!(app.status, t!("status.remote_unsaved_first").to_string());
        assert!(!app.remote_busy());
        app.editor.active_tab_mut().unwrap().dirty = false;

        // A name that does not parse is reported, nothing is started.
        app.open_remote("not a remote");
        assert!(!app.remote_busy());
        assert!(last_message(&app).contains("not a remote"));

        // While a connect is running a second one is refused.
        let (tx, rx) = mpsc::channel();
        app.remote.pending = Some(Pending {
            rx,
            label: "box".to_string(),
            reconnect: false,
        });
        assert!(app.remote_busy());
        app.open_remote("ssh://other/srv");
        assert_eq!(app.status, t!("status.remote_busy").to_string());
        drop(tx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_background_connect_reports_the_error_and_clears_the_busy_state() {
        let (mut app, dir) = app("failedconnect");
        app.start_remote_job("box".to_string(), false, || {
            Err("no route to host".to_string())
        });
        assert_eq!(
            app.status,
            t!("status.remote_connecting", host = "box").to_string()
        );
        assert!(
            app.remote_segment().contains("box"),
            "the status bar shows it connecting"
        );
        while app.remote_busy() {
            app.poll_remote();
            std::thread::yield_now();
        }
        assert_eq!(last_message(&app), "no route to host");
        assert_eq!(
            app.status,
            t!("status.remote_connect_failed", host = "box").to_string()
        );
        assert_eq!(app.remote_segment(), "");
        app.poll_remote();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_connect_thread_that_vanished_is_reported_as_a_failure() {
        let (mut app, dir) = app("vanished");
        let (tx, rx) = mpsc::channel::<Result<Connected, String>>();
        drop(tx);
        app.remote.pending = Some(Pending {
            rx,
            label: "ghost".to_string(),
            reconnect: false,
        });
        app.poll_remote();
        assert!(!app.remote_busy());
        assert_eq!(
            app.status,
            t!("status.remote_connect_failed", host = "ghost").to_string()
        );
        assert!(last_message(&app).contains("ghost"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconnect_and_trust_actions_need_an_open_remote() {
        let (mut app, dir) = app("noremote");
        app.run_action("file.reconnect_remote");
        assert_eq!(app.status, t!("status.remote_none").to_string());
        app.status.clear();
        app.run_action("file.trust_remote");
        assert_eq!(app.status, t!("status.remote_none").to_string());
        assert!(app.confirm.is_none());
        assert!(!app.run_remote_action("file.something_else"));

        let (mut app, dir2) = adopted("withremote");
        app.run_action("file.trust_remote");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::TrustRemote)
        );
        app.confirm = None;
        // A reconnect cannot start while another connect is running.
        let (tx, rx) = mpsc::channel();
        app.remote.pending = Some(Pending {
            rx,
            label: "box".to_string(),
            reconnect: true,
        });
        app.run_action("file.reconnect_remote");
        assert_eq!(app.status, t!("status.remote_busy").to_string());
        drop(tx);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn declining_trust_restricts_the_workspace_and_the_status_segment_says_so() {
        let (mut app, dir) = app("decline");
        app.adopt_remote(SshTarget::parse(&format!("ssh://me@box{}", url_path(&dir))).unwrap());
        assert!(app.remote_segment().contains("me@box"));
        app.remote.session.as_mut().unwrap().trust_prompt_at = None;
        // Other keys leave the question open.
        assert!(app.remote_confirm_key(key('x')));
        assert!(app.confirm.is_some());
        assert!(app.remote_confirm_key(key('n')));
        assert!(app.confirm.is_none());
        assert!(app.remote_untrusted());
        assert_eq!(app.status, t!("status.remote_restricted").to_string());
        let restricted = app.remote_segment();
        assert!(restricted.contains("me@box"));
        // The same label reads differently once trusted.
        app.set_remote_trust(true);
        assert_eq!(app.status, t!("status.remote_trusted").to_string());
        assert_ne!(app.remote_segment(), restricted);
        // A confirmation of another kind is not the remote's to handle.
        app.confirm = Some(Confirm {
            message: String::new(),
            paths: Vec::new(),
            kind: ConfirmKind::Delete,
        });
        assert!(!app.remote_confirm_key(key('y')));
        app.confirm = None;
        assert!(!app.remote_confirm_key(key('y')));
        // Esc declines too.
        app.open_remote_trust_prompt();
        app.remote.session.as_mut().unwrap().trust_prompt_at = None;
        assert!(app.remote_confirm_key(KeyEvent::from(KeyCode::Esc)));
        assert!(app.remote_untrusted());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lost_connection_shows_in_the_status_segment_and_warns_once() {
        let (mut app, dir) = adopted("lostseg");
        let lost = io::Error::new(io::ErrorKind::NotConnected, "gone");
        assert!(app.note_remote_error(&lost));
        let before = app.messages.items.len();
        assert!(
            app.note_remote_error(&lost),
            "still reports it, without a second warning"
        );
        assert_eq!(app.messages.items.len(), before);
        assert!(app.remote_save_blocked());
        assert_eq!(app.status, t!("status.remote_save_blocked").to_string());
        assert!(app.remote_segment().contains("box"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_save_conflict_prompt_keeps_both_on_n_and_ignores_other_keys() {
        let (mut app, dir) = app("conflictkeys");
        let file = dir.join("a.txt");
        std::fs::write(&file, "one\n").unwrap();
        app.open_path(&file, false);
        app.open_save_conflict(file.clone());
        assert!(app.remote_confirm_key(key('z')));
        assert!(
            app.confirm.is_some(),
            "an unrelated key leaves the question open"
        );
        assert!(app.remote_confirm_key(key('n')));
        assert!(app.confirm.is_none());
        assert_eq!(app.status, t!("status.save_conflict_kept").to_string());

        // A prompt with no file to act on simply closes.
        app.confirm = Some(Confirm {
            message: String::new(),
            paths: Vec::new(),
            kind: ConfirmKind::SaveConflict,
        });
        assert!(app.remote_confirm_key(key('o')));
        assert!(app.confirm.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn comparing_with_disk_reports_identical_text_and_unreadable_files() {
        let (mut app, dir) = app("comparedisk");
        let file = dir.join("a.txt");
        std::fs::write(&file, "same\n").unwrap();
        app.open_path(&file, false);
        app.compare_with_disk(&file);
        assert_eq!(app.status, t!("status.diff_identical").to_string());
        assert!(app.diff_view.is_none());
        // A path with no open buffer does nothing.
        app.compare_with_disk(&dir.join("other.txt"));
        assert!(last_message(&app).len() > 1);
        // A deleted file cannot be read.
        app.messages.items.clear();
        std::fs::remove_file(&file).unwrap();
        app.compare_with_disk(&file);
        assert!(!app.messages.items.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "tasks")]
    #[test]
    fn the_open_remote_dialog_lists_recent_names_and_selects_the_newest() {
        let (app0, dir) = app("opendialog");
        let mut app = app0.with_remote_pickers(None, None);
        // With no history and no pickers it asks for a name straight away.
        app.run_action("file.open_remote");
        assert!(matches!(
            app.prompt.as_ref().unwrap().kind,
            PromptKind::OpenRemote
        ));
        app.prompt = None;

        let mut store = app.load_session();
        store.push_recent_remote("ssh://old@box/srv");
        store.push_recent_remote("ssh://new@box/srv");
        app.store_session(&store).unwrap();
        app.run_action("file.open_remote");
        let list = app.choice_list.as_ref().unwrap();
        assert_eq!(list.panel.rows.len(), 3);
        assert_eq!(
            list.panel.rows[0],
            t!("ui.remote_new_connection").to_string()
        );
        assert_eq!(list.panel.rows[1], "ssh://new@box/srv");
        assert_eq!(
            list.panel.selected, 1,
            "the newest recent name is highlighted"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn choosing_a_recent_remote_row_opens_the_prompt_or_the_named_remote() {
        let (mut app, dir) = app("chooserow");
        let names = vec!["bogus name".to_string()];
        app.choose_recent_remote(&[], &names, 0);
        assert!(matches!(
            app.prompt.as_ref().unwrap().kind,
            PromptKind::OpenRemote
        ));
        app.prompt = None;
        // Row 1 is the first recent name; it does not parse, so it is reported.
        app.choose_recent_remote(&[], &names, 1);
        assert!(last_message(&app).contains("bogus name"));
        app.messages.items.clear();
        // A row past the names falls back to the prompt.
        app.choose_recent_remote(&[], &names, 5);
        assert!(app.prompt.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "tasks")]
    #[test]
    fn remote_error_messages_and_target_path_splitting_cover_both_kinds() {
        let err = io::Error::other("refused");
        let ssh_msg = format_remote_connect_error(true, "box.example", &err);
        assert!(ssh_msg.contains("box.example"));
        let ctr_msg = format_remote_connect_error(false, "devbox", &err);
        assert!(ctr_msg.contains("devbox"));

        assert_eq!(
            split_remote_target_path(PathBuf::from("/srv/app"), true),
            (PathBuf::from("/srv/app"), None)
        );
        assert_eq!(
            split_remote_target_path(PathBuf::from("/srv/app/main.rs"), false),
            (
                PathBuf::from("/srv/app"),
                Some(PathBuf::from("/srv/app/main.rs"))
            )
        );
        assert_eq!(
            split_remote_target_path(PathBuf::from("/"), false),
            (PathBuf::from("/"), Some(PathBuf::from("/")))
        );
    }

    #[test]
    fn k4_remote_session_edge_branches() {
        let (mut app, dir) = app("k4-remote");
        // open_remote_trust_prompt and set_remote_trust when session is None
        app.open_remote_trust_prompt();
        app.set_remote_trust(true);

        // store_session_quietly error path when session_path points at a directory
        let sess_dir = dir.join("sess_is_dir");
        std::fs::create_dir_all(&sess_dir).expect("mkdir");
        app.session_path = Some(sess_dir);
        let before = app.messages.items.len();
        app.store_session_quietly(&crate::session::Session::default());
        assert!(
            app.messages.items.len() > before,
            "the write failure is reported"
        );
        assert!(dir.join("sess_is_dir").is_dir());

        // adopt_remote when persisted trust is Some(false) -> restricted status
        let session_file = dir.join("restricted_session.toml");
        let mut restricted =
            App::new(dir.clone(), Settings::default()).with_session_path(&session_file);
        let target = SshTarget::parse(&format!("ssh://me@box:2299{}", url_path(&dir))).unwrap();
        restricted.adopt_remote(target.clone());
        restricted.set_remote_trust(false);
        let mut reopened =
            App::new(dir.clone(), Settings::default()).with_session_path(&session_file);
        reopened.adopt_remote(target.clone());
        assert_eq!(reopened.status, t!("status.remote_restricted").to_string());

        // enter_remote with connected.file, agent_note, and blocked session_path (warns on save_session)
        let f = dir.join("opened.txt");
        std::fs::write(&f, "hello\n").expect("write");
        app.enter_remote(Connected {
            authority: Arc::new(vix_authority::LocalAuthority),
            target: RemoteTarget::Ssh(target.clone()),
            file: Some(f.clone()),
            agent_note: Some("agent note".into()),
            trusted: true,
        });
        assert_eq!(app.active_path().as_deref(), Some(f.as_path()));

        // finish_reconnect with session None and with agent_note
        app.remote.session = None;
        app.finish_reconnect(Connected {
            authority: Arc::new(vix_authority::LocalAuthority),
            target: RemoteTarget::Ssh(target),
            file: None,
            agent_note: Some("reconnected note".into()),
            trusted: false,
        });

        // compare_with_disk when file is not open in tabs
        app.editor.tabs.clear();
        app.compare_with_disk(&f);
        assert!(app.diff_view.is_none());

        // SaveConflict 'o' key when path is no longer open in any tab
        app.confirm = Some(Confirm {
            message: "conflict".into(),
            paths: vec![f.clone()],
            kind: ConfirmKind::SaveConflict,
        });
        assert!(app.remote_confirm_key(key('o')));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

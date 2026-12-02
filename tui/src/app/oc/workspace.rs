//! Container workspaces from the **OC** menu (T718): **Open Workspace in
//! Container…** (`w` on a running container in the list) and **Reopen in Dev
//! Container**.
//!
//! Both end in the same place as **File → Open Remote…**: a
//! `ContainerAuthority` installed in the authority slot by
//! `App::poll_remote`, with the status-bar name, connection-lost state,
//! reconnect and trust of any remote workspace
//! (`tui/src/app/remote_session.rs`). See `spec/remote-editing`.
//!
//! The dev container is built and started by the `devcontainer` CLI (`up
//! --workspace-folder <root>`); Vix only reads its result line and two
//! fields of `devcontainer.json` as fallbacks. Building runs the project's
//! Dockerfile, features and lifecycle commands, so it is asked for first
//! (the T714 trust gate for a workspace that is still local), and the
//! container workspace that results counts as trusted.
//!
//! In an `ssh://` workspace (T798) the same command runs **on the host**,
//! through the SSH authority, because the workspace is bind-mounted from the
//! host's disk and the engine is the host's; the CLI and the engine are
//! looked up there first, and the result opens as an `ssh+docker://`
//! workspace whose transport chains both hops.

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

use std::path::PathBuf;
use std::time::Instant;

use vix_authority::container::{ContainerTarget, ExecKind, SshContainerTarget};
use vix_authority::remote::RemoteTarget;
use vix_authority::ssh::SshTarget;
use vix_authority::{Authority, ProcessSpec};
use vix_input::{KeyCode, KeyEvent};

use crate::oci::devcontainer;
use crate::oci::{Engine, OciError};

use super::super::remote_session::connect_worker;
use super::super::{App, Confirm, ConfirmKind, Prompt, PromptKind};

/// The exec kind an OCI engine's containers are opened with, if any.
fn exec_kind(engine: Engine) -> Option<ExecKind> {
    match engine {
        Engine::Docker => Some(ExecKind::Docker),
        Engine::Podman => Some(ExecKind::Podman),
        _ => None,
    }
}

impl App {
    /// **OC → Open Workspace in Container…**: the container list, where `w`
    /// on a running container opens a workspace in it.
    pub(in crate::app) fn oc_open_workspace(&mut self) {
        self.open_oc(crate::oci::argv::Kind::Container, None);
        if self.oc.is_some() {
            self.status = t!("status.oc_pick_workspace").to_string();
        }
    }

    /// `w` on a running container: the Open Remote prompt, filled in with
    /// the container's name and `/`, for the user to finish the path.
    pub(in crate::app) fn oc_workspace_prompt(&mut self, name: &str) {
        let Some(engine) = self.oc.as_ref().map(|p| p.engine) else {
            return;
        };
        let Some(kind) = exec_kind(engine) else {
            self.status = t!("status.oc_workspace_engine", name = engine.binary()).to_string();
            return;
        };
        let target = match ContainerTarget::new(kind, name).and_then(|t| t.with_path("/")) {
            Ok(t) => t,
            Err(e) => {
                self.status = t!("msg.oc_invalid", error = e).to_string();
                return;
            }
        };
        self.oc = None;
        self.prompt = Some(
            Prompt::new(PromptKind::OpenRemote, t!("prompt.open_remote").to_string())
                .with_input(target.to_url()),
        );
    }

    /// **OC → Reopen in Dev Container**: check for a configuration and the
    /// CLI, then ask before building.
    pub(in crate::app) fn oc_devcontainer_reopen(&mut self) {
        // Locally, or on the host of an SSH workspace (T798); never from a
        // container, nor while the connection is lost.
        let host = self.remote_ssh_host();
        if self.remote.session.is_some() && host.is_none() {
            self.status = t!("status.devcontainer_remote").to_string();
            return;
        }
        if self.remote_busy() {
            self.status = t!("status.remote_busy").to_string();
            return;
        }
        let auth = crate::authority::current();
        let Some(file) = devcontainer::CONFIG_FILES
            .iter()
            .find(|f| auth.is_file(&self.root.join(f)))
        else {
            self.status = t!("status.devcontainer_none").to_string();
            return;
        };
        if let Some(host) = &host {
            let name = vix_authority::remote::RemoteTarget::Ssh(host.clone()).label();
            if !vix_authority::can_run(&*auth, &self.host_devcontainer_cli()) {
                self.messages
                    .error(t!("msg.devcontainer_cli_missing_host", host = name).to_string());
                return;
            }
            if self.host_engine(&*auth).is_none() {
                self.messages
                    .error(t!("msg.devcontainer_engine_missing_host", host = name).to_string());
                return;
            }
        } else if self.devcontainer_cli().is_none() {
            self.messages
                .error(t!("msg.devcontainer_cli_missing").to_string());
            return;
        }
        if self.editor.tabs.iter().any(|t| t.dirty) {
            self.status = t!("status.remote_unsaved_first").to_string();
            return;
        }
        self.remote.devcontainer_prompt_at = Some(Instant::now());
        self.confirm = Some(Confirm {
            message: t!("confirm.devcontainer_up", file = *file).to_string(),
            paths: vec![self.root.join(file)],
            kind: ConfirmKind::DevcontainerUp,
        });
    }

    /// The `devcontainer` CLI: the one a test set, else `PATH`'s.
    fn devcontainer_cli(&self) -> Option<PathBuf> {
        self.remote
            .devcontainer_cli
            .clone()
            .or_else(|| crate::fileops::which_on_path("devcontainer"))
    }

    /// The `devcontainer` CLI on an SSH host (T798): the one a test set (a
    /// path there), else the name, looked up on the host's `PATH`.
    fn host_devcontainer_cli(&self) -> String {
        self.remote
            .devcontainer_cli
            .as_ref()
            .map_or_else(|| "devcontainer".to_string(), |p| p.display().to_string())
    }

    /// The engine on an SSH host (T798), and its program there: the
    /// `oc_engine` setting when it names Docker or Podman, else `docker`
    /// when the host has it, else `podman`. `None`: the host has neither.
    /// A test's engine override is the program on the host.
    fn host_engine(&self, auth: &dyn Authority) -> Option<(ExecKind, String)> {
        let program = |kind: ExecKind| {
            self.remote
                .exec_options
                .as_ref()
                .and_then(|o| o.program.as_ref())
                .map_or_else(|| kind.program().to_string(), |p| p.display().to_string())
        };
        let kinds: &[ExecKind] = match Engine::from_name(&self.settings.oc_engine) {
            Some(Engine::Docker) => &[ExecKind::Docker],
            Some(Engine::Podman) => &[ExecKind::Podman],
            _ => &[ExecKind::Docker, ExecKind::Podman],
        };
        kinds.iter().find_map(|&kind| {
            let p = program(kind);
            vix_authority::can_run(auth, &p).then_some((kind, p))
        })
    }

    /// `y` builds and opens the dev container; `n` or Esc doesn't. Keys
    /// within [`super::super::SCRIPT_TRUST_KEY_GUARD`] of the question are
    /// ignored (T655), since `y` runs the project's own code.
    pub(in crate::app) fn devcontainer_confirm_key(&mut self, key: KeyEvent) {
        let opened = self.remote.devcontainer_prompt_at;
        if opened.is_some_and(|t| t.elapsed() < super::super::SCRIPT_TRUST_KEY_GUARD) {
            return;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                let config = self.confirm.take().and_then(|c| c.paths.into_iter().next());
                self.remote.devcontainer_prompt_at = None;
                if let Some(config) = config {
                    self.devcontainer_up(&config);
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.remote.devcontainer_prompt_at = None;
                self.status = t!("status.devcontainer_cancelled").to_string();
            }
            _ => {}
        }
    }

    /// Run `devcontainer up` and connect to the container it reports, in
    /// the background.
    fn devcontainer_up(&mut self, config_path: &std::path::Path) {
        if let Some(host) = self.remote_ssh_host() {
            self.devcontainer_up_on_host(config_path, host);
            return;
        }
        let Some(cli) = self.devcontainer_cli() else {
            self.messages
                .error(t!("msg.devcontainer_cli_missing").to_string());
            return;
        };
        let engine = Engine::from_name(&self.settings.oc_engine).or_else(|| {
            crate::oci::detect("", crate::fileops::which_on_path)
                .ok()
                .map(|d| d.engine)
        });
        let kind = if engine == Some(Engine::Podman) {
            ExecKind::Podman
        } else {
            ExecKind::Docker
        };
        let docker_path = (kind == ExecKind::Podman).then(|| {
            crate::fileops::which_on_path("podman")
                .map_or_else(|| "podman".to_string(), |p| p.display().to_string())
        });
        let config = crate::authority::current()
            .read_to_string(config_path)
            .ok()
            .and_then(|text| devcontainer::parse_config(&text).ok())
            .unwrap_or_default();
        let root = self.root.display().to_string();
        let basename = self
            .root
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let options = self.connect_options();
        let label = config
            .name
            .clone()
            .unwrap_or_else(|| t!("ui.devcontainer").to_string());
        self.start_remote_job(label, false, move || {
            let args = devcontainer::up_argv(&root, docker_path.as_deref())
                .map_err(|e| t!("msg.devcontainer_failed", error = e).to_string())?;
            let out = crate::oci::run(&cli, &args, None).map_err(|e| up_error(&e))?;
            let up = devcontainer::parse_up(&out)
                .map_err(|e| t!("msg.devcontainer_failed", error = e).to_string())?;
            let folder = devcontainer::workspace_folder(&up, &config, &basename);
            let user = up.remote_user.clone().or(config.remote_user);
            let bad = |e: vix_authority::ssh::TargetError| {
                t!("msg.devcontainer_failed", error = e).to_string()
            };
            let mut target = ContainerTarget::new(kind, &up.container_id).map_err(bad)?;
            if let Some(user) = user {
                target = target.with_user(&user).map_err(bad)?;
            }
            let target = target.with_path(&folder).map_err(bad)?;
            connect_worker(RemoteTarget::Container(target), &options, true)
        });
        self.status = t!("status.devcontainer_building").to_string();
    }
}

impl App {
    /// Run `devcontainer up` on the SSH host `host` (T798), in the remote
    /// workspace root, and connect to the host's container it reports
    /// through both hops, in the background.
    fn devcontainer_up_on_host(&mut self, config_path: &std::path::Path, host: SshTarget) {
        let auth = crate::authority::current();
        let Some((kind, engine)) = self.host_engine(&*auth) else {
            let name = vix_authority::remote::RemoteTarget::Ssh(host).label();
            self.messages
                .error(t!("msg.devcontainer_engine_missing_host", host = name).to_string());
            return;
        };
        let cli = self.host_devcontainer_cli();
        let docker_path = (kind == ExecKind::Podman).then_some(engine);
        let config = auth
            .read_to_string(config_path)
            .ok()
            .and_then(|text| devcontainer::parse_config(&text).ok())
            .unwrap_or_default();
        let root = self.root.clone();
        let basename = root
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let options = self.connect_options();
        let label = config
            .name
            .clone()
            .unwrap_or_else(|| t!("ui.devcontainer").to_string());
        self.start_remote_job(label, false, move || {
            let failed = |e: &dyn std::fmt::Display| {
                t!("msg.devcontainer_failed", error = e.to_string()).to_string()
            };
            let args = devcontainer::up_argv(&root.to_string_lossy(), docker_path.as_deref())
                .map_err(|e| failed(&e))?;
            let spec = ProcessSpec::new(&cli).args(&args).current_dir(&root);
            let out = auth
                .command(&spec)
                .and_then(|mut cmd| cmd.output())
                .map_err(|e| failed(&e))?;
            if !out.status.success() {
                return Err(failed(&last_line(&String::from_utf8_lossy(&out.stderr))));
            }
            let up = devcontainer::parse_up(&String::from_utf8_lossy(&out.stdout))
                .map_err(|e| failed(&e))?;
            let folder = devcontainer::workspace_folder(&up, &config, &basename);
            let user = up.remote_user.clone().or(config.remote_user);
            let bad = |e: vix_authority::ssh::TargetError| failed(&e);
            let mut container = ContainerTarget::new(kind, &up.container_id).map_err(bad)?;
            if let Some(user) = user {
                container = container.with_user(&user).map_err(bad)?;
            }
            let container = container.with_path(&folder).map_err(bad)?;
            let target = SshContainerTarget::new(host, container).map_err(bad)?;
            connect_worker(RemoteTarget::SshContainer(target), &options, true)
        });
        self.status = t!("status.devcontainer_building").to_string();
    }
}

/// The last non-empty line of `text`, at most 300 characters (the
/// `devcontainer` CLI logs to stderr and ends with the reason).
fn last_line(text: &str) -> String {
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default();
    last.chars().take(300).collect()
}

/// A failed `devcontainer up`, in one line: its last line of output.
fn up_error(e: &OciError) -> String {
    match e {
        OciError::NotInstalled => t!("msg.devcontainer_cli_missing").to_string(),
        OciError::Failed { stderr, .. } => {
            t!("msg.devcontainer_failed", error = last_line(stderr)).to_string()
        }
        other => t!("msg.devcontainer_failed", error = other).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oci_panel::{Panel, Request};
    use crate::settings::Settings;
    use std::path::Path;
    use std::time::Duration;

    fn app(engine: Engine) -> crate::test_scratch::ScratchApp {
        let mut app = crate::test_scratch::ScratchApp::new(Settings::default());
        app.oc = Some(Panel::new(engine, crate::oci::argv::Kind::Container, false));
        app
    }

    /// `w` on a running container fills in the Open Remote prompt with its
    /// name, for the user to finish the path.
    #[test]
    fn w_prefills_the_open_remote_prompt() {
        let mut a = app(Engine::Podman);
        a.oc_request(Request::OpenWorkspace("web".into()));
        assert!(a.oc.is_none());
        let prompt = a.prompt.as_ref().unwrap();
        assert!(prompt.kind == PromptKind::OpenRemote);
        assert_eq!(prompt.input, "podman://web/");
        // nerdctl has no exec authority; a bad name never gets as far.
        let mut a = app(Engine::Nerdctl);
        a.oc_request(Request::OpenWorkspace("web".into()));
        assert!(a.prompt.is_none());
        let mut a = app(Engine::Docker);
        a.oc_request(Request::OpenWorkspace("-it".into()));
        assert!(a.prompt.is_none());
    }

    use crate::app::cov4::{app_at, temp};
    use vix_input::KeyModifiers;

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    /// A project directory with a `.devcontainer/devcontainer.json`.
    fn project(tag: &str) -> PathBuf {
        let dir = temp(tag);
        std::fs::create_dir_all(dir.join(".devcontainer")).unwrap();
        std::fs::write(
            dir.join(".devcontainer/devcontainer.json"),
            "{ // JSONC\n \"name\": \"Demo\" }\n",
        )
        .unwrap();
        dir
    }

    /// Reopen in Dev Container refuses without a configuration, with unsaved
    /// buffers, over another remote, or while connecting; otherwise it asks
    /// first.
    #[test]
    fn reopen_in_dev_container_checks_before_asking() {
        let mut a = app_at(&temp("r3-dc-none")).with_devcontainer_cli("/nonexistent/devcontainer");
        a.oc_devcontainer_reopen();
        assert_eq!(a.status, t!("status.devcontainer_none").to_string());
        assert!(a.confirm.is_none());

        let dir = project("r3-dc-ask");
        let mut a = app_at(&dir).with_devcontainer_cli("/nonexistent/devcontainer");
        a.editor.active_tab_mut().unwrap().dirty = true;
        a.oc_devcontainer_reopen();
        assert_eq!(a.status, t!("status.remote_unsaved_first").to_string());
        assert!(a.confirm.is_none());
        a.editor.active_tab_mut().unwrap().dirty = false;
        a.oc_devcontainer_reopen();
        let confirm = a.confirm.as_ref().expect("asks before building");
        assert_eq!(confirm.kind, ConfirmKind::DevcontainerUp);
        assert_eq!(
            confirm.paths,
            vec![dir.join(".devcontainer/devcontainer.json")]
        );
        assert!(a.remote.devcontainer_prompt_at.is_some());

        // A connect already running: say so instead of asking again.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        a.confirm = None;
        a.start_remote_job("job".into(), false, move || {
            let _ = rx.recv();
            Err("done".into())
        });
        assert!(a.remote_busy());
        a.oc_devcontainer_reopen();
        assert_eq!(a.status, t!("status.remote_busy").to_string());
        assert!(a.confirm.is_none());
        drop(tx);
        while a.remote_busy() {
            a.poll_remote();
            std::thread::yield_now();
        }
        assert_eq!(
            a.messages.items.last().map(|m| m.text.as_str()),
            Some("done")
        );

        // An SSH workspace (T798) builds on the host: here the local
        // authority stands in for it, and the CLI is not there.
        let target =
            vix_authority::ssh::SshTarget::parse(&format!("ssh://me@box{}", dir.display()))
                .unwrap();
        let mut b = app_at(&dir).with_devcontainer_cli("/nonexistent/devcontainer");
        b.adopt_remote(target);
        b.confirm = None;
        b.oc_devcontainer_reopen();
        assert!(b.confirm.is_none());
        assert_eq!(
            b.messages.items.last().map(|m| m.text.clone()),
            Some(t!("msg.devcontainer_cli_missing_host", host = "me@box").to_string())
        );
        // The CLI there, but no engine (the override names a missing one).
        let mut b = app_at(&dir)
            .with_devcontainer_cli("/bin/sh")
            .with_exec_options(
                vix_authority::container::ExecOptions::default()
                    .with_program("/nonexistent/engine"),
            );
        b.adopt_remote(
            vix_authority::ssh::SshTarget::parse(&format!("ssh://me@box{}", dir.display()))
                .unwrap(),
        );
        b.confirm = None;
        b.oc_devcontainer_reopen();
        assert!(b.confirm.is_none());
        assert_eq!(
            b.messages.items.last().map(|m| m.text.clone()),
            Some(t!("msg.devcontainer_engine_missing_host", host = "me@box").to_string())
        );
        // Both there: it asks.
        let mut b = app_at(&dir)
            .with_devcontainer_cli("/bin/sh")
            .with_exec_options(
                vix_authority::container::ExecOptions::default().with_program("/bin/sh"),
            );
        b.adopt_remote(
            vix_authority::ssh::SshTarget::parse(&format!("ssh://me@box{}", dir.display()))
                .unwrap(),
        );
        b.confirm = None;
        b.oc_devcontainer_reopen();
        assert_eq!(
            b.confirm.as_ref().map(|c| c.kind),
            Some(ConfirmKind::DevcontainerUp)
        );
        // A lost connection, or a workspace that is a container already:
        // nothing to build from.
        b.confirm = None;
        b.note_remote_error(&std::io::Error::new(
            std::io::ErrorKind::NotConnected,
            "gone",
        ));
        b.oc_devcontainer_reopen();
        assert_eq!(b.status, t!("status.devcontainer_remote").to_string());
        assert!(b.confirm.is_none());
        let mut c = app_at(&dir).with_devcontainer_cli("/bin/sh");
        c.adopt_remote(vix_authority::container::ContainerTarget::parse("docker://web/x").unwrap());
        c.confirm = None;
        c.oc_devcontainer_reopen();
        assert_eq!(c.status, t!("status.devcontainer_remote").to_string());
        assert!(c.confirm.is_none());
    }

    /// Keys typed ahead of the question are ignored; `n` and Esc cancel; other
    /// keys leave it open.
    #[test]
    fn the_dev_container_question_ignores_early_keys_and_cancels() {
        let dir = project("r3-dc-key");
        let mut a = app_at(&dir).with_devcontainer_cli("/nonexistent/devcontainer");
        a.oc_devcontainer_reopen();
        // Typed within the guard window: nothing happens.
        a.devcontainer_confirm_key(key('n'));
        assert!(a.confirm.is_some());
        let past = Instant::now()
            .checked_sub(super::super::super::SCRIPT_TRUST_KEY_GUARD * 4)
            .unwrap();
        a.remote.devcontainer_prompt_at = Some(past);
        a.devcontainer_confirm_key(key('x'));
        assert!(a.confirm.is_some());
        a.devcontainer_confirm_key(key('n'));
        assert!(a.confirm.is_none());
        assert!(a.remote.devcontainer_prompt_at.is_none());
        assert_eq!(a.status, t!("status.devcontainer_cancelled").to_string());
        a.oc_devcontainer_reopen();
        a.remote.devcontainer_prompt_at = Some(past);
        a.devcontainer_confirm_key(KeyEvent::from(KeyCode::Esc));
        assert!(a.confirm.is_none());
    }

    /// Answering yes starts the build; when the CLI cannot be run, prints
    /// something unreadable, or fails, the reason is reported.
    #[cfg(unix)]
    #[test]
    fn building_the_dev_container_reports_every_kind_of_failure() {
        let failing = ["/usr/bin/false", "/bin/false"]
            .into_iter()
            .find(|p| Path::new(p).exists())
            .expect("a `false` program");
        for cli in ["/nonexistent/devcontainer", "/bin/echo", failing] {
            let dir = project("r3-dc-up");
            let mut a = app_at(&dir).with_devcontainer_cli(cli);
            a.oc_devcontainer_reopen();
            a.remote.devcontainer_prompt_at = Instant::now().checked_sub(Duration::from_secs(5));
            a.devcontainer_confirm_key(key('y'));
            assert!(a.confirm.is_none());
            assert!(a.remote_busy(), "{cli}: the build runs in the background");
            assert_eq!(
                a.status,
                t!("status.devcontainer_building").to_string(),
                "{cli}"
            );
            while a.remote_busy() {
                a.poll_remote();
                std::thread::yield_now();
            }
            let last = a.messages.items.last().expect("an error is reported");
            assert!(
                last.text
                    .starts_with(t!("msg.devcontainer_failed", error = "").trim_end())
                    || last.text == t!("msg.devcontainer_cli_missing"),
                "{cli}: {}",
                last.text
            );
            assert!(a.remote.session.is_none());
        }
    }

    /// A failed `devcontainer up` is one line: the last non-empty line of its
    /// stderr, cut to 300 characters; a missing CLI has its own message.
    #[test]
    fn up_errors_are_one_line() {
        assert_eq!(
            up_error(&OciError::NotInstalled),
            t!("msg.devcontainer_cli_missing").to_string()
        );
        let failed = OciError::Failed {
            code: Some(1),
            stderr: "starting\nbuilding\nERROR: no space left\n\n".into(),
        };
        assert_eq!(
            up_error(&failed),
            t!("msg.devcontainer_failed", error = "ERROR: no space left").to_string()
        );
        let long = OciError::Failed {
            code: None,
            stderr: "x".repeat(500),
        };
        assert_eq!(
            up_error(&long),
            t!("msg.devcontainer_failed", error = "x".repeat(300)).to_string()
        );
        let other = up_error(&OciError::Parse("junk".into()));
        assert!(other.contains("junk"));
    }

    /// Engines without an exec authority have no workspace entry; `exec_kind`
    /// maps the ones that do.
    #[test]
    fn exec_kind_maps_docker_and_podman_only() {
        assert_eq!(exec_kind(Engine::Docker), Some(ExecKind::Docker));
        assert_eq!(exec_kind(Engine::Podman), Some(ExecKind::Podman));
        assert!(exec_kind(Engine::Nerdctl).is_none());
        // The OC workspace prompt needs an open panel.
        let mut a = app_at(&temp("r3-dc-nopanel"));
        a.oc = None;
        a.oc_workspace_prompt("web");
        assert!(a.prompt.is_none());
        let mut a = app(Engine::Nerdctl);
        a.oc_workspace_prompt("web");
        assert_eq!(
            a.status,
            t!(
                "status.oc_workspace_engine",
                name = Engine::Nerdctl.binary()
            )
            .to_string()
        );
        let mut a = app(Engine::Docker);
        a.oc_workspace_prompt("-it");
        let bad = ContainerTarget::new(ExecKind::Docker, "-it")
            .and_then(|t| t.with_path("/"))
            .unwrap_err();
        assert_eq!(a.status, t!("msg.oc_invalid", error = bad).to_string());
        assert!(a.prompt.is_none());
    }
}

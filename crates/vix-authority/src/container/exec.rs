//! [`ExecTransport`] and [`ContainerAuthority`] (T718): the shell authority's
//! scripts run through `docker exec`, `podman exec`, `nerdctl exec` (T718c),
//! `kubectl exec` or `wsl.exe --exec` instead of `ssh`.
//!
//! There is no container-specific file logic here: [`ExecTransport`] only
//! builds the engine command line and classifies engine failures, and
//! everything else (scripts, quoting, error codes, the agent) is
//! [`crate::ssh::ShellAuthority`], shared with SSH. Target parsing lives in
//! [`super::target`]. Owning spec: `crates/vix-authority/spec/container/index.md`.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::target::{ContainerTarget, ExecKind};
use crate::ssh::quote::sh_argv;
use crate::ssh::{AgentMode, ShellAuthority, Transport};

/// How a [`ContainerAuthority`] runs its engine. The container, user and
/// path come from the [`ContainerTarget`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExecOptions {
    /// The program to run (`docker`, `podman`, `nerdctl`, `kubectl`, `wsl.exe`): `None`
    /// is the kind's own name, looked up on `PATH`; tests give an explicit
    /// path to a fake engine.
    pub program: Option<PathBuf>,
    /// Whether connecting starts the remote agent inside (T717); the App
    /// sets it from the `remote_agent` setting.
    pub agent: AgentMode,
    /// The binary [`AgentMode::Upload`] uploads; `None` is this process's own
    /// executable, when it is `vix`.
    pub agent_binary: Option<PathBuf>,
    /// The local agent store for static Linux builds (T801); `None` is
    /// `<data dir>/vix/agents/<version>`.
    pub static_agents: Option<PathBuf>,
}

impl ExecOptions {
    /// These options running `program` as the engine.
    #[must_use]
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = Some(program.into());
        self
    }

    /// These options with the remote agent `mode`.
    #[must_use]
    pub fn with_agent(mut self, mode: AgentMode) -> Self {
        self.agent = mode;
        self
    }

    /// These options uploading `binary` as the agent.
    #[must_use]
    pub fn with_agent_binary(mut self, binary: impl Into<PathBuf>) -> Self {
        self.agent_binary = Some(binary.into());
        self
    }

    /// These options taking static Linux agents from `store` (T801).
    #[must_use]
    pub fn with_static_agents(mut self, store: impl Into<PathBuf>) -> Self {
        self.static_agents = Some(store.into());
        self
    }
}

/// The `exec` transport: one running container (pod container, WSL
/// distribution), entered with its engine's `exec` for each script.
#[derive(Debug)]
pub struct ExecTransport {
    /// Which container, engine kind, user and path.
    target: ContainerTarget,
    /// Engine program override and agent settings.
    options: ExecOptions,
}

impl ExecTransport {
    /// The transport into `target`, run as `options` says.
    pub(crate) fn over(target: ContainerTarget, options: ExecOptions) -> Self {
        Self { target, options }
    }

    /// The engine command up to (not including) what runs inside: `docker
    /// exec -i [-t] [-u USER] [-e NAME]… CONTAINER` (the same for `podman`
    /// and `nerdctl`), `kubectl exec -i [-t] -n
    /// NS -c CTR POD --`, `wsl.exe -d DISTRO [-u USER] --exec`. Every value
    /// in it was checked when the target was parsed (nothing option-shaped);
    /// no environment *value* is ever on it.
    #[must_use]
    pub fn prefix(&self, tty: bool, env_names: &[&str]) -> Command {
        let t = &self.target;
        let program = self
            .options
            .program
            .clone()
            .unwrap_or_else(|| PathBuf::from(t.kind.program()));
        let mut cmd = Command::new(program);
        match t.kind {
            ExecKind::Docker | ExecKind::Podman | ExecKind::Nerdctl => {
                cmd.args(["exec", "-i"]);
                if tty {
                    cmd.arg("-t");
                }
                if let Some(user) = &t.user {
                    cmd.arg("-u").arg(user);
                }
                for name in env_names {
                    cmd.arg("-e").arg(name);
                }
                cmd.arg(&t.name);
            }
            ExecKind::Kubernetes => {
                cmd.args(["exec", "-i"]);
                if tty {
                    cmd.arg("-t");
                }
                if let Some(ns) = &t.namespace {
                    cmd.arg("-n").arg(ns);
                }
                if let Some(ctr) = &t.container {
                    cmd.arg("-c").arg(ctr);
                }
                cmd.arg(&t.name).arg("--");
            }
            ExecKind::Wsl => {
                cmd.arg("-d").arg(&t.name);
                if let Some(user) = &t.user {
                    cmd.arg("-u").arg(user);
                }
                cmd.arg("--exec");
            }
        }
        cmd
    }

    /// The container this transport enters.
    #[must_use]
    pub fn target(&self) -> &ContainerTarget {
        &self.target
    }
}

/// Engine messages that mean the container (or the engine, the cluster,
/// the distribution) is gone rather than that a script failed.
///
/// Matched as substrings of the engine's stderr by [`Transport::lost`]. The
/// strings are the engines' own (untranslated) English messages, so this list
/// is best-effort: an unrecognized message surfaces as an ordinary script
/// failure rather than a lost connection.
const LOST: &[&str] = &[
    // Docker
    "Error response from daemon",
    "Cannot connect to the Docker daemon",
    "No such container",
    "is not running",
    // Podman
    "no container with name or ID",
    "can only create exec sessions on running containers",
    "unable to connect to Podman",
    "Cannot connect to Podman",
    // nerdctl (T718c; captured from nerdctl 2.3 on containerd 2.3, every one
    // with status 1 on a logrus `level=fatal` line): a missing container
    // (or one in another namespace), one created but never started, a
    // stopped one, and no containerd socket.
    "msg=\"no such container ",
    "msg=\"no running task found",
    "msg=\"cannot exec in a stopped state",
    "msg=\"cannot access containerd socket",
    "msg=\"rootless containerd not running",
    // kubectl (messages captured from `kubectl exec` against a local kind
    // cluster, T718a; all exit with status 1): a missing pod or namespace
    // is `Error from server (NotFound): ...`, a missing container is
    // `error: container X is not valid for pod P ...`, a refused API
    // connection is `The connection to the server H:P was refused ...`, and
    // an unresolvable or silent one is `Unable to connect to the server: ...`.
    "Error from server",
    "unable to upgrade connection",
    "Unable to connect to the server",
    "The connection to the server",
    "is not valid for pod",
    "error: context \"",
    // WSL
    "There is no distribution with the supplied name",
    "WSL_E_DISTRO_NOT_FOUND",
];

impl Transport for ExecTransport {
    fn name(&self) -> &'static str {
        self.target.kind.name()
    }

    fn label(&self) -> String {
        self.target.label()
    }

    fn shell(&self, script: &[u8], tty: bool, env_names: &[&str]) -> Command {
        let mut cmd = self.prefix(tty, env_names);
        cmd.args(sh_argv(script));
        cmd
    }

    /// The engine's own failure: Docker's and Podman's 125, WSL's -1, or
    /// (for an exit status the scripts don't use) one of the engines'
    /// "no such container" / "can't connect" messages.
    fn lost(&self, status: i32, stderr: &str) -> bool {
        if (100..=112).contains(&status) {
            return false;
        }
        let engine_status = match self.target.kind {
            ExecKind::Docker | ExecKind::Podman => status == 125,
            ExecKind::Wsl => status == -1,
            ExecKind::Nerdctl | ExecKind::Kubernetes => false,
        };
        engine_status || LOST.iter().any(|m| stderr.contains(m))
    }

    /// An engine's failure is always the container's hop (T798).
    fn lost_hop(&self, _status: i32, _stderr: &str) -> crate::LostHop {
        crate::LostHop::Container
    }

    /// Docker, Podman and nerdctl take `-e NAME` and read the value from
    /// their own environment (nerdctl verified in T718c: a set name passes
    /// its value, an unset one is left unset); `kubectl exec` has no environment option, and `wsl.exe`
    /// passes only `WSLENV`-listed variables, so for those the script
    /// exports them (on argv, as over `ssh`).
    fn passes_env_by_name(&self) -> bool {
        matches!(
            self.target.kind,
            ExecKind::Docker | ExecKind::Podman | ExecKind::Nerdctl
        )
    }

    /// `nerdctl exec` never exits with the command's own status: a command
    /// that fails makes it exit 1 with a last stderr line `… level=fatal
    /// msg="exec failed with exit code N"` (`FATA[…] exec failed with exit
    /// code N` on a terminal). That line gives the script's status back,
    /// and is dropped from its stderr. Every other engine passes the status
    /// through.
    fn script_status<'a>(&self, status: i32, stderr: &'a str) -> (i32, &'a str) {
        if self.target.kind == ExecKind::Nerdctl
            && status == 1
            && let Some(found) = nerdctl_exit(stderr)
        {
            return found;
        }
        (status, stderr)
    }

    /// `$SHELL` is often unset in a container: then `bash` if there is one,
    /// else `/bin/sh`.
    fn login_shell(&self) -> &'static str {
        "s=${SHELL:-}\n\
         [ -n \"$s\" ] || s=$(command -v bash 2>/dev/null) || s=/bin/sh\n\
         exec \"$s\" -l\n"
    }

    fn agent_mode(&self) -> AgentMode {
        self.options.agent
    }

    fn agent_binary(&self) -> Option<&Path> {
        self.options.agent_binary.as_deref()
    }

    fn static_agents(&self) -> Option<&Path> {
        self.options.static_agents.as_deref()
    }
}

/// The command's own status from `nerdctl exec`'s last stderr line, and the
/// stderr before that line: `None` when the last line is not nerdctl's
/// `exec failed with exit code N` (a failure of nerdctl itself).
fn nerdctl_exit(stderr: &str) -> Option<(i32, &str)> {
    const MARK: &str = "exec failed with exit code ";
    let trimmed = stderr.trim_end();
    let (before, last) = trimmed.rsplit_once('\n').unwrap_or(("", trimmed));
    if !(last.contains("level=fatal") || last.starts_with("FATA")) {
        return None;
    }
    let (_, rest) = last.split_once(MARK)?;
    let status = rest
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((status, before.trim_end()))
}

/// A running container (a pod's container, a WSL distribution) as Vix's
/// workspace (T718): a [`ShellAuthority`] whose transport is
/// [`ExecTransport`], so it runs exactly the SSH authority's scripts (and,
/// when there is one, the remote agent) inside the container.
pub type ContainerAuthority = ShellAuthority<ExecTransport>;

impl ShellAuthority<ExecTransport> {
    /// An authority for `target`'s container, run as `options` says.
    /// Nothing runs until the first operation (or
    /// [`ContainerAuthority::connect`]).
    #[must_use]
    pub fn new(target: ContainerTarget, options: ExecOptions) -> Self {
        Self::over(ExecTransport { target, options })
    }

    /// The container this authority works in.
    #[must_use]
    pub fn target(&self) -> &ContainerTarget {
        &self.transport().target
    }

    /// Check that the container is running and has a usable `sh` and
    /// `stat`, and start the agent when the options ask for it. Never
    /// prompts.
    ///
    /// # Errors
    /// The engine failed (`NotConnected`: no such container, not running,
    /// no engine), or the container has no usable `sh`/`stat`.
    pub fn connect(&self) -> io::Result<()> {
        self.probe()
    }

    /// Stop the agent, if one runs; nothing else is held open.
    pub fn disconnect(&self) {
        self.stop_agent();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests fail loudly on a broken fixture")]
mod tests {
    //! `lost` against the engines' real output. The kubectl texts were
    //! captured from `kubectl exec` against a local `kind` cluster (T718a).

    use super::*;

    fn k8s() -> ExecTransport {
        ExecTransport {
            target: ContainerTarget::kubernetes("default", "vixpod", "vixpod").unwrap(),
            options: ExecOptions::default(),
        }
    }

    #[test]
    fn kubectl_failures_are_a_lost_connection() {
        let t = k8s();
        for text in [
            // missing pod
            "Error from server (NotFound): pods \"nopod\" not found",
            // missing namespace
            "Error from server (NotFound): namespaces \"nons\" not found",
            // missing container
            "error: container nocontainer is not valid for pod vixpod out of: vixpod",
            // API server stopped (the node's container stopped)
            "The connection to the server 127.0.0.1:62793 was refused - did you specify the right host or port?",
            // no kubeconfig at all
            "The connection to the server localhost:8080 was refused - did you specify the right host or port?",
            // unresolvable and blackholed API servers
            "Unable to connect to the server: dial tcp: lookup nosuch.invalid: no such host",
            "Unable to connect to the server: net/http: request canceled while waiting for connection (Client.Timeout exceeded while awaiting headers)",
            // a context that is not in the kubeconfig
            "error: context \"nosuchctx\" does not exist",
        ] {
            assert!(t.lost(1, text), "{text}");
        }
    }

    #[test]
    fn a_script_that_exits_nonzero_under_kubectl_is_not_lost() {
        let t = k8s();
        // `exit 7` and the Vix script codes: kubectl reports the status
        // itself, with this line on stderr.
        assert!(!t.lost(7, "command terminated with exit code 7"));
        assert!(!t.lost(1, "command terminated with exit code 1"));
        assert!(!t.lost(105, "command terminated with exit code 105"));
        assert!(!t.lost(1, "grep: nothing"));
        // The pod deleted or the node stopped mid-exec ends the session with
        // the container process's signal status (137, 143) and only that
        // line: indistinguishable from a killed script, so the next
        // operation (NotFound / connection refused) is what reports it lost.
        assert!(!t.lost(137, "command terminated with exit code 137"));
        assert!(!t.lost(143, "command terminated with exit code 143"));
    }
    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_engine_command_line_for_each_kind() {
        let docker = ExecTransport {
            target: ContainerTarget::new(ExecKind::Docker, "web")
                .unwrap()
                .with_user("me")
                .unwrap(),
            options: ExecOptions::default(),
        };
        let cmd = docker.prefix(true, &["A", "B"]);
        assert_eq!(cmd.get_program(), "docker");
        assert_eq!(
            args(&cmd),
            ["exec", "-i", "-t", "-u", "me", "-e", "A", "-e", "B", "web"]
        );
        assert_eq!(
            args(&docker.prefix(false, &[])),
            ["exec", "-i", "-u", "me", "web"]
        );
        assert_eq!(docker.target().name, "web");

        let kube = k8s();
        let cmd = kube.prefix(true, &[]);
        assert_eq!(cmd.get_program(), "kubectl");
        assert_eq!(
            args(&cmd),
            [
                "exec", "-i", "-t", "-n", "default", "-c", "vixpod", "vixpod", "--"
            ]
        );
        assert_eq!(
            args(&kube.prefix(false, &[])),
            [
                "exec", "-i", "-n", "default", "-c", "vixpod", "vixpod", "--"
            ]
        );

        let wsl = ExecTransport {
            target: ContainerTarget::new(ExecKind::Wsl, "Ubuntu")
                .unwrap()
                .with_user("me")
                .unwrap(),
            options: ExecOptions::default(),
        };
        assert_eq!(wsl.prefix(false, &[]).get_program(), "wsl.exe");
        assert_eq!(
            args(&wsl.prefix(false, &[])),
            ["-d", "Ubuntu", "-u", "me", "--exec"]
        );
        let plain = ExecTransport {
            target: ContainerTarget::new(ExecKind::Podman, "api").unwrap(),
            options: ExecOptions::default(),
        };
        assert_eq!(args(&plain.prefix(false, &[])), ["exec", "-i", "api"]);
        let mut bare_target = ContainerTarget::kubernetes("default", "pod-1", "app").unwrap();
        bare_target.namespace = None;
        bare_target.container = None;
        let bare_k8s = ExecTransport {
            target: bare_target,
            options: ExecOptions::default(),
        };
        assert_eq!(
            args(&bare_k8s.prefix(false, &[])),
            ["exec", "-i", "pod-1", "--"]
        );
    }

    #[test]
    fn engine_failures_by_kind_and_script_statuses_are_never_lost() {
        let docker = ExecTransport {
            target: ContainerTarget::new(ExecKind::Docker, "web").unwrap(),
            options: ExecOptions::default(),
        };
        assert!(docker.lost(125, ""));
        assert!(
            !docker.lost(105, "Error response from daemon"),
            "a script status"
        );
        assert!(docker.lost(1, "Error response from daemon: No such container: web"));
        assert!(!docker.lost(1, "something else"));
        let wsl = ExecTransport {
            target: ContainerTarget::new(ExecKind::Wsl, "Ubuntu").unwrap(),
            options: ExecOptions::default(),
        };
        assert!(wsl.lost(-1, ""));
        assert!(!wsl.lost(125, ""));
        assert!(!k8s().lost(125, ""));
    }

    fn nerdctl() -> ExecTransport {
        ExecTransport {
            target: ContainerTarget::new(ExecKind::Nerdctl, "web")
                .unwrap()
                .with_user("me")
                .unwrap(),
            options: ExecOptions::default(),
        }
    }

    #[test]
    fn nerdctl_execs_like_docker_and_passes_env_by_name() {
        let t = nerdctl();
        let cmd = t.prefix(true, &["A"]);
        assert_eq!(cmd.get_program(), "nerdctl");
        assert_eq!(
            args(&cmd),
            ["exec", "-i", "-t", "-u", "me", "-e", "A", "web"]
        );
        assert!(t.passes_env_by_name());
        assert_eq!(t.name(), "nerdctl");
        assert_eq!(t.label(), "nerdctl:me@web");
    }

    /// Texts captured from `nerdctl exec` (nerdctl 2.3.1, containerd 2.3.1,
    /// T718c): every failure exits 1, the script's own included.
    #[test]
    fn nerdctl_gives_the_script_status_back_from_its_last_line() {
        let t = nerdctl();
        let fatal = |n: i32| {
            format!(
                "time=\"2026-12-02T07:37:42Z\" level=fatal msg=\"exec failed with exit code {n}\""
            )
        };
        // `exit 105`: the status is the script's, and the line is dropped.
        let only = fatal(105);
        assert_eq!(t.script_status(1, &only), (105, ""));
        let with = format!("e1\ne2\n{}\n", fatal(103));
        assert_eq!(t.script_status(1, &with), (103, "e1\ne2"));
        // On a terminal logrus prints `FATA[0000] …`.
        assert_eq!(
            t.script_status(1, "FATA[0000] exec failed with exit code 7"),
            (7, "")
        );
        // A killed script (137) is its status, not a lost container.
        assert_eq!(t.script_status(1, &fatal(137)).0, 137);
        assert!(!t.lost(137, ""));
        // nerdctl's own failures keep status 1 and their text.
        let gone = "time=\"x\" level=fatal msg=\"no such container web\"";
        assert_eq!(t.script_status(1, gone), (1, gone));
        // Only the last line counts, and only nerdctl's own format; another
        // status, and every other engine, pass through.
        let echoed = format!("{}\nmore", fatal(9));
        assert_eq!(t.script_status(1, &echoed), (1, echoed.as_str()));
        assert_eq!(
            t.script_status(1, "exec failed with exit code 9"),
            (1, "exec failed with exit code 9")
        );
        assert_eq!(t.script_status(2, &only), (2, only.as_str()));
        assert_eq!(
            t.script_status(1, "level=fatal msg=\"exec failed with exit code x\""),
            (1, "level=fatal msg=\"exec failed with exit code x\"")
        );
        let docker = ExecTransport {
            target: ContainerTarget::new(ExecKind::Docker, "web").unwrap(),
            options: ExecOptions::default(),
        };
        assert_eq!(docker.script_status(1, &only), (1, only.as_str()));
    }

    #[test]
    fn nerdctl_failures_are_a_lost_connection() {
        let t = nerdctl();
        for text in [
            "time=\"2026-12-02T07:37:42Z\" level=fatal msg=\"no such container nosuch\"",
            "time=\"2026-12-02T07:37:42Z\" level=fatal msg=\"no running task found: task 292da53f not found\"",
            "time=\"2026-12-02T07:39:21Z\" level=fatal msg=\"cannot exec in a stopped state\"",
            "time=\"2026-12-02T07:39:09Z\" level=fatal msg=\"cannot access containerd socket \\\"/run/containerd/containerd.sock\\\": no such file or directory\"",
            "time=\"2026-12-02T07:39:11Z\" level=fatal msg=\"rootless containerd not running? (hint: ...)\"",
        ] {
            assert!(t.lost(1, text), "{text}");
        }
        // A bad user or a missing program is the command's failure.
        assert!(!t.lost(1, "time=\"x\" level=fatal msg=\"no users found\""));
        assert!(!t.lost(125, ""), "nerdctl has no engine status");
    }

    #[test]
    fn a_container_authority_knows_its_target_and_disconnects_quietly() {
        let target = ContainerTarget::new(ExecKind::Docker, "web").unwrap();
        let auth = ContainerAuthority::new(target.clone(), ExecOptions::default());
        assert_eq!(auth.target(), &target);
        auth.disconnect();
        assert!(!auth.agent_running());
    }
}

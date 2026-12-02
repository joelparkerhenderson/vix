//! [`SshExecTransport`] and [`SshContainerAuthority`] (T798): a Docker or
//! Podman container on a machine reached over SSH. Each script runs as
//! `ssh … HOST 'exec ENGINE exec -i [-u U] CTR /bin/sh -c <DECODER> vix
//! <digits>'`, so the engine and the bind-mounted workspace are the host's.
//!
//! No file logic here either: the transport chains [`SshTransport`]'s
//! command line and [`ExecTransport`]'s engine prefix and says which hop a
//! failure belongs to; everything else is [`crate::ssh::ShellAuthority`].
//! Owning spec: `crates/vix-authority/spec/container/index.md`.

use std::io;
use std::path::Path;
use std::process::Command;

use super::exec::{ExecOptions, ExecTransport};
use super::hosted::SshContainerTarget;
use crate::LostHop;
use crate::ssh::quote::{DECODER, os_bytes, sh_argv, sh_quote};
use crate::ssh::{AgentMode, ShellAuthority, SshOptions, SshTransport, Transport};

/// `ssh`'s own failure status.
const SSH_FAILED: i32 = 255;

/// The two-hop transport: `ssh` to the host, then the host's engine's
/// `exec` into the container.
#[derive(Debug)]
pub struct SshExecTransport {
    /// The SSH hop.
    ssh: SshTransport,
    /// The engine hop, run on the host.
    exec: ExecTransport,
    /// Both names.
    target: SshContainerTarget,
}

/// Whether `word` can sit inside single quotes for every login shell the
/// envelope is written for (`sh`, `bash`, `fish`, `csh`): no quote,
/// backslash, history `!` or control character.
fn quotable_everywhere(word: &[u8]) -> bool {
    !word
        .iter()
        .any(|&b| matches!(b, b'\'' | b'\\' | b'!') || b.is_ascii_control())
}

impl SshExecTransport {
    /// The command line the host's login shell runs: `exec ENGINE exec -i
    /// [-t] [-u USER] CONTAINER /bin/sh -c '<DECODER>' vix <digits>`.
    #[must_use]
    pub fn remote_command(&self, script: &[u8], tty: bool) -> String {
        let prefix = self.exec.prefix(tty, &[]);
        let program = os_bytes(prefix.get_program());
        let program = if quotable_everywhere(&program) {
            program
        } else {
            self.target.container.kind.program().as_bytes().to_vec()
        };
        let mut line = b"exec ".to_vec();
        line.extend(sh_quote(&program));
        for arg in prefix.get_args() {
            line.push(b' ');
            line.extend(sh_quote(&os_bytes(arg)));
        }
        let [sh, c, _decoder, zero, digits] = sh_argv(script);
        line.extend(format!(" {sh} {c} '{DECODER}' {zero} {digits}").into_bytes());
        String::from_utf8_lossy(&line).into_owned()
    }

    /// Both names.
    #[must_use]
    pub fn target(&self) -> &SshContainerTarget {
        &self.target
    }
}

impl Transport for SshExecTransport {
    fn name(&self) -> &'static str {
        self.exec.name()
    }

    fn label(&self) -> String {
        self.target.label()
    }

    fn shell(&self, script: &[u8], tty: bool, _env_names: &[&str]) -> Command {
        self.ssh
            .remote_command(&self.remote_command(script, tty), tty)
    }

    /// `ssh`'s 255, or the engine's own failure on the host.
    fn lost(&self, status: i32, stderr: &str) -> bool {
        status == SSH_FAILED || self.exec.lost(status, stderr)
    }

    /// 255 is `ssh` (the host); any other loss is the engine's (the
    /// container).
    fn lost_hop(&self, status: i32, _stderr: &str) -> LostHop {
        if status == SSH_FAILED {
            LostHop::Host
        } else {
            LostHop::Container
        }
    }

    fn login_shell(&self) -> &'static str {
        self.exec.login_shell()
    }

    fn agent_mode(&self) -> AgentMode {
        self.exec.agent_mode()
    }

    fn agent_binary(&self) -> Option<&Path> {
        self.exec.agent_binary()
    }

    fn static_agents(&self) -> Option<&Path> {
        self.exec.static_agents()
    }
}

/// A Docker or Podman container on an SSH host as Vix's workspace (T798): a
/// [`ShellAuthority`] over [`SshExecTransport`], running the same scripts
/// (and, when there is one, the remote agent) inside the host's container.
pub type SshContainerAuthority = ShellAuthority<SshExecTransport>;

impl ShellAuthority<SshExecTransport> {
    /// An authority for `target`: `ssh` as `ssh` says, the engine (its
    /// program on the host) and the agent as `exec` says. Nothing runs
    /// until the first operation (or [`SshContainerAuthority::connect`]).
    ///
    /// # Errors
    /// The private control-socket directory could not be made safe.
    pub fn with_hops(
        target: SshContainerTarget,
        ssh: SshOptions,
        exec: ExecOptions,
    ) -> io::Result<Self> {
        let ssh = SshTransport::build(target.host.clone(), ssh)?;
        let exec = ExecTransport::over(target.container.clone(), exec);
        Ok(Self::over(SshExecTransport { ssh, exec, target }))
    }

    /// The host and container this authority works in.
    #[must_use]
    pub fn target(&self) -> &SshContainerTarget {
        &self.transport().target
    }

    /// Check the SSH hop alone (`ssh … exit 0`); with `interactive`, `ssh`
    /// may prompt on the terminal.
    ///
    /// # Errors
    /// `NotConnected` with [`LostHop::Host`].
    pub fn connect_host(&self, interactive: bool) -> io::Result<()> {
        self.transport().ssh.check(interactive)
    }

    /// Start the (stopped) container on the host: `ENGINE start CONTAINER`
    /// over the SSH hop. It is the same container, so nothing is rebuilt.
    ///
    /// # Errors
    /// `NotConnected` with the hop that failed, or the engine's message.
    pub fn start_container(&self) -> io::Result<()> {
        let t = self.transport();
        let kind = t.target.container.kind;
        let program = t.exec.prefix(false, &[]);
        let program = os_bytes(program.get_program());
        let program = if quotable_everywhere(&program) {
            program
        } else {
            kind.program().as_bytes().to_vec()
        };
        let mut line = b"exec ".to_vec();
        line.extend(sh_quote(&program));
        line.extend(b" start ");
        line.extend(sh_quote(t.target.container.name.as_bytes()));
        let line = String::from_utf8_lossy(&line).into_owned();
        let out = t
            .ssh
            .remote_command(&line, false)
            .stdin(std::process::Stdio::null())
            .output()?;
        crate::ssh::finish(t, &out).map(|_| ())
    }

    /// Check the SSH hop, then the container through both hops (and start
    /// the agent when the options ask for it). A failure says which hop
    /// ([`crate::ConnectionLost::hop_of`]): while the host is unreachable
    /// nothing runs in the container.
    ///
    /// # Errors
    /// Either hop failed, or the container has no usable `sh`/`stat`.
    pub fn connect(&self, interactive: bool) -> io::Result<()> {
        self.connect_host(interactive)?;
        self.probe()
    }

    /// [`SshContainerAuthority::connect`], starting the container on the
    /// host when the probe finds it stopped or gone (a container-hop loss),
    /// then probing again. A host loss starts nothing.
    ///
    /// # Errors
    /// As [`SshContainerAuthority::connect`], or the start failed.
    pub fn connect_starting(&self, interactive: bool) -> io::Result<()> {
        self.connect_host(interactive)?;
        match self.probe() {
            Err(e) if crate::ConnectionLost::hop_of(&e) == Some(LostHop::Container) => {
                self.start_container()?;
                self.probe()
            }
            other => other,
        }
    }

    /// Stop the agent and close the shared `ssh` connection.
    pub fn disconnect(&self) {
        self.stop_agent();
        self.transport().ssh.close();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests fail loudly on a broken fixture")]
mod tests {
    use super::*;
    use crate::Authority as _;

    fn auth(name: &str, exec: ExecOptions) -> SshContainerAuthority {
        SshContainerAuthority::with_hops(
            SshContainerTarget::parse(name).unwrap(),
            SshOptions::default().with_multiplex(false),
            exec,
        )
        .unwrap()
    }

    #[test]
    fn the_remote_command_chains_the_engine_and_the_decoder() {
        let a = auth("ssh+docker://me@box/dev@abc/w", ExecOptions::default());
        let line = a.transport().remote_command(b"echo hi\n", false);
        assert!(
            line.starts_with("exec 'docker' 'exec' '-i' '-u' 'dev' 'abc' /bin/sh -c '"),
            "{line}"
        );
        assert!(line.ends_with(" vix 145143150157040150151012"), "{line}");
        let tty = a.transport().remote_command(b"", true);
        assert!(tty.contains("'-i' '-t'"), "{tty}");
        // An engine path no login shell could take quoted falls back to the
        // kind's name.
        let odd = auth(
            "ssh+podman://box/api/w",
            ExecOptions::default().with_program("/opt/it's/podman"),
        );
        assert!(
            odd.transport()
                .remote_command(b"", false)
                .starts_with("exec 'podman' 'exec' '-i' 'api' "),
        );
        assert_eq!(a.name(), "docker");
        assert_eq!(a.transport().label(), "me@box → docker:dev@abc");
        assert_eq!(a.target().container.name, "abc");
        assert!(!a.transport().passes_env_by_name());
        assert!(a.transport().login_shell().contains("bash"));
        assert_eq!(a.transport().agent_mode(), AgentMode::Off);
        assert!(a.transport().agent_binary().is_none());
        assert!(a.transport().static_agents().is_none());
        a.disconnect();
    }

    #[test]
    fn each_hop_is_told_apart() {
        let t = auth("ssh+docker://box/web/w", ExecOptions::default());
        let t = t.transport();
        assert!(t.lost(255, "ssh: connect to host box port 22: Connection refused"));
        assert_eq!(t.lost_hop(255, ""), LostHop::Host);
        assert!(t.lost(1, "Error response from daemon: No such container: web"));
        assert_eq!(
            t.lost_hop(1, "Error response from daemon"),
            LostHop::Container
        );
        assert!(t.lost(125, ""));
        assert_eq!(t.lost_hop(125, ""), LostHop::Container);
        assert!(
            !t.lost(105, "Error response from daemon"),
            "a script status"
        );
        assert!(!t.lost(1, "grep: nothing"));
    }
}

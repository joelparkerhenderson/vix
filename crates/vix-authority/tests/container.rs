//! The container authorities (T718) against a fake engine: a shell script,
//! named by explicit path (never `PATH` or environment edits in this
//! process), that logs its arguments, skips the engine's own options up to
//! the `/bin/sh` that runs inside, and runs that locally, in a scratch
//! directory standing in for the container. Nothing here starts a real
//! engine; `a_real_docker_container_conforms` does only when
//! `VIX_TEST_DOCKER` is set (`a_real_kubernetes_container_conforms`: `VIX_TEST_K8S`;
//! `a_real_nerdctl_container_conforms`: `VIX_TEST_NERDCTL`).
#![cfg(all(unix, feature = "ssh"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

#[path = "support/script.rs"]
mod script;

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use vix_authority::container::{
    ContainerAuthority, ContainerTarget, ExecKind, ExecOptions, SshContainerAuthority,
    SshContainerTarget,
};
use vix_authority::remote::{ConnectOptions, RemoteTarget};
use vix_authority::ssh::SshOptions;
use vix_authority::ssh::quote::sh_quote;
use vix_authority::ssh::{AgentMode, AgentStatus};
use vix_authority::{Arg, Authority, ProcessSpec, conformance};
use vix_authority::{ConnectionLost, LostHop};

static SEQ: AtomicUsize = AtomicUsize::new(0);

/// Writing a fake engine and executing it races with another test's fork:
/// a child forked while the script is still open for writing keeps that
/// handle, and the exec then fails with ETXTBSY ("Text file busy"). Every
/// test takes this lock, so writes and spawns never overlap (as in
/// `vix-oci`'s fake-engine tests).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SPAWN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SPAWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vix-container-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    dir
}

fn q(path: &Path) -> String {
    String::from_utf8(sh_quote(path.to_str().unwrap().as_bytes())).unwrap()
}

/// A fake engine in `dir`: the "container" has its own home and cache
/// under `dir` and a `PATH` without `vix`; a container named `gone` is
/// answered the way Docker answers for a missing one.
fn fake_engine(dir: &Path) -> PathBuf {
    let script = format!(
        "#!/bin/sh\n\
         export HOME={home} XDG_CACHE_HOME={cache} PATH=/usr/bin:/bin:/usr/sbin:/sbin\n\
         printf '%s\\n' \"$@\" >> {log}\n\
         printf 'run\\n' >> {runs}\n\
         for a; do\n\
           [ \"$a\" = /bin/sh ] && break\n\
           if [ \"$a\" = gone ]; then\n\
             echo 'Error response from daemon: No such container: gone' >&2; exit 1\n\
           fi\n\
         done\n\
         while [ $# -gt 0 ] && [ \"$1\" != /bin/sh ]; do shift; done\n\
         exec \"$@\"\n",
        home = q(&dir.join("home")),
        cache = q(&dir.join("cache")),
        log = q(&dir.join("argv.log")),
        runs = q(&dir.join("runs.log")),
    );
    let path = dir.join("fake-engine");
    script::write(&path, &script).unwrap();
    path
}

/// A fake `nerdctl` in `dir`, answering the way the real one does (T718c):
/// the command is run, not exec'd, and any failure, the command's own or
/// nerdctl's (a container named `gone`), exits 1 with a logrus
/// `level=fatal` last line naming it.
fn fake_nerdctl(dir: &Path) -> PathBuf {
    let script = format!(
        "#!/bin/sh\n\
         export HOME={home} XDG_CACHE_HOME={cache} PATH=/usr/bin:/bin:/usr/sbin:/sbin\n\
         printf '%s\\n' \"$@\" >> {log}\n\
         fatal() {{ printf 'time=\"2026-12-02T07:37:42Z\" level=fatal msg=\"%s\"\\n' \"$1\" >&2; exit 1; }}\n\
         for a; do\n\
           [ \"$a\" = /bin/sh ] && break\n\
           [ \"$a\" = gone ] && fatal 'no such container gone'\n\
         done\n\
         while [ $# -gt 0 ] && [ \"$1\" != /bin/sh ]; do shift; done\n\
         \"$@\"\n\
         st=$?\n\
         [ $st -eq 0 ] || fatal \"exec failed with exit code $st\"\n",
        home = q(&dir.join("home")),
        cache = q(&dir.join("cache")),
        log = q(&dir.join("argv.log")),
    );
    let path = dir.join("fake-nerdctl");
    script::write(&path, &script).unwrap();
    path
}

fn nerdctl_authority(dir: &Path, name: &str) -> ContainerAuthority {
    let target = ContainerTarget::parse(name).unwrap();
    ContainerAuthority::new(
        target,
        ExecOptions::default().with_program(fake_nerdctl(dir)),
    )
}

/// nerdctl reports every failure as status 1 (T718c); the conformance
/// suite's error kinds (not found, exists, conflict, …) come back from its
/// last stderr line, environment values travel by name, and a missing
/// container is a lost connection.
#[test]
fn nerdctl_conforms_against_a_fake_engine() {
    let _serial = serial();
    let dir = scratch("nerdctl");
    let auth = nerdctl_authority(&dir, "nerdctl://web/srv");
    auth.connect().unwrap();
    assert_eq!(auth.name(), "nerdctl");
    let failures = conformance::run(&auth, &dir.join("work"));
    assert_eq!(failures, Vec::<String>::new());
    let err = auth.read(&dir.join("no such file")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    let spec = ProcessSpec::new("sh")
        .arg("-c")
        .arg("printf %s \"$TOKEN\"")
        .env("TOKEN", "s3cr3t value");
    let mut cmd = auth.command(&spec).unwrap();
    let args = args_of(&cmd);
    assert!(args.windows(2).any(|w| w == ["-e", "TOKEN"]), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("s3cr3t")), "{args:?}");
    assert_eq!(cmd.output().unwrap().stdout, b"s3cr3t value");
    let gone = nerdctl_authority(&dir, "nerdctl://gone/x");
    let err = gone.connect().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotConnected, "{err}");
    assert!(err.to_string().contains("nerdctl:gone"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn authority(dir: &Path, name: &str, options: ExecOptions) -> ContainerAuthority {
    let target = ContainerTarget::parse(name).unwrap();
    ContainerAuthority::new(target, options.with_program(fake_engine(dir)))
}

fn args_of(cmd: &std::process::Command) -> Vec<String> {
    cmd.get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs.log")).map_or(0, |s| s.lines().count())
}

#[test]
fn every_kind_conforms_against_a_fake_engine() {
    let _serial = serial();
    for (name, kind) in [
        ("docker://web/srv", "docker"),
        ("podman://me@web/srv", "podman"),
        ("k8s://dev/web/app/srv", "kubernetes"),
        ("wsl://Ubuntu/srv", "wsl"),
    ] {
        let dir = scratch("conform");
        let auth = authority(&dir, name, ExecOptions::default());
        auth.connect().unwrap();
        assert_eq!(auth.name(), kind);
        assert!(!auth.is_local());
        assert!(auth.shell_is_posix());
        let failures = conformance::run(&auth, &dir.join("work"));
        assert_eq!(failures, Vec::<String>::new(), "{name}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn each_engine_gets_its_own_exec_command_line() {
    let _serial = serial();
    let dir = scratch("argv");
    let prefix = |name: &str, tty: bool, env: &[&str]| {
        let auth = ContainerAuthority::new(
            ContainerTarget::parse(name).unwrap(),
            ExecOptions::default(),
        );
        let cmd = auth.transport().prefix(tty, env);
        (
            cmd.get_program().to_string_lossy().into_owned(),
            args_of(&cmd),
        )
    };
    assert_eq!(
        prefix("docker://me@web/x", false, &["FOO"]),
        (
            "docker".into(),
            vec!["exec", "-i", "-u", "me", "-e", "FOO", "web"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(
        prefix("podman://web/x", true, &[]).1,
        ["exec", "-i", "-t", "web"]
    );
    assert_eq!(
        prefix("k8s://dev/web/app/x", false, &[]),
        (
            "kubectl".into(),
            ["exec", "-i", "-n", "dev", "-c", "app", "web", "--"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(
        prefix("wsl://me@Ubuntu/x", false, &[]),
        (
            "wsl.exe".into(),
            ["-d", "Ubuntu", "-u", "me", "--exec"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        )
    );
    // The script itself travels encoded behind `/bin/sh -c <decoder>`.
    let auth = authority(&dir, "docker://web/x", ExecOptions::default());
    let args = args_of(&auth.script_command(b"echo 'secret path'\n"));
    let sh = args.iter().position(|a| a == "/bin/sh").unwrap();
    assert_eq!(args[sh + 1], "-c");
    assert_eq!(args[sh + 3], "vix");
    assert!(args.iter().all(|a| !a.contains("secret")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn docker_passes_environment_values_by_name_never_on_argv() {
    let _serial = serial();
    let dir = scratch("env");
    let auth = authority(&dir, "docker://web/x", ExecOptions::default());
    let cwd = dir.join("a 'proj'");
    std::fs::create_dir_all(&cwd).unwrap();
    let spec = ProcessSpec::new("sh")
        .arg("-c")
        .arg("printf '%s|%s|%s' \"$(pwd -P)\" \"$TOKEN\" \"${BAR-unset}\"")
        .current_dir(&cwd)
        .env("TOKEN", "first")
        .env("TOKEN", "s3cr3t value")
        .env("BAR", "x")
        .env_remove("BAR");
    let mut cmd = auth.command(&spec).unwrap();
    let args = args_of(&cmd);
    assert!(args.windows(2).any(|w| w == ["-e", "TOKEN"]), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("s3cr3t")), "{args:?}");
    assert!(!args.iter().any(|a| a == "BAR"), "a removal is not passed");
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let want = format!(
        "{}|s3cr3t value|unset",
        std::fs::canonicalize(&cwd).unwrap().display()
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), want);
    // kubectl has no `-e`: the script exports it instead.
    let k8s = authority(&dir, "k8s://dev/web/app/x", ExecOptions::default());
    let out = k8s
        .command(
            &ProcessSpec::new("sh")
                .arg("-c")
                .arg("printf %s \"$A\"")
                .env("A", "1 2"),
        )
        .unwrap()
        .output()
        .unwrap();
    assert_eq!(out.stdout, b"1 2");
    assert!(auth.command(&ProcessSpec::new("-oops")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_terminal_is_a_login_shell_in_the_workspace() {
    let _serial = serial();
    let dir = scratch("terminal");
    let auth = authority(&dir, "docker://web/x", ExecOptions::default());
    let cwd = dir.join("proj");
    std::fs::create_dir_all(&cwd).unwrap();
    let spec = auth.terminal("/local/zsh", Some(&cwd)).unwrap();
    assert_eq!(spec.cwd(), None);
    let args: Vec<String> = spec
        .get_args()
        .iter()
        .map(|a| match a {
            Arg::Plain(a) | Arg::Raw(a) => a.to_string_lossy().into_owned(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(&args[..3], ["exec", "-i", "-t"], "{args:?}");
    let mut cmd = spec.to_local_command();
    cmd.env("SHELL", "/bin/sh")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"pwd -P\nexit\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        std::fs::canonicalize(&cwd).unwrap().display().to_string()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_container_is_a_lost_connection() {
    let _serial = serial();
    let dir = scratch("gone");
    let auth = authority(&dir, "docker://gone/x", ExecOptions::default());
    let err = auth.connect().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotConnected, "{err}");
    assert!(err.to_string().contains("docker:gone"), "{err}");
    // A script's own failure is not.
    let ok = authority(&dir, "docker://web/x", ExecOptions::default());
    let err = ok.read(&dir.join("no such file")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_vix_inside_the_shell_scripts_stay() {
    let _serial = serial();
    let dir = scratch("agent-none");
    let auth = authority(
        &dir,
        "docker://web/x",
        ExecOptions::default().with_agent(AgentMode::Installed),
    );
    auth.connect().unwrap();
    assert_eq!(auth.agent_status(), AgentStatus::NotInstalled);
    assert!(!auth.agent_running());
    assert!(!dir.join("cache/vix").exists(), "Installed never uploads");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_upload_into_the_container_is_checksum_verified() {
    let _serial = serial();
    let dir = scratch("upload");
    // A stand-in `vix`: right version, but no agent.
    let fake = dir.join("fake-vix");
    script::write(
        &fake,
        format!(
            "#!/bin/sh\ncase $1 in --version) printf '{{\"name\":\"vix\",\"version\":\"%s\",\"capabilities\":[]}}\\n' '{}' ;; *) exit 3 ;; esac\n",
            vix_authority::agent::VERSION
        ),
    )
    .unwrap();
    let auth = authority(
        &dir,
        "podman://web/x",
        ExecOptions::default()
            .with_agent(AgentMode::Upload)
            .with_agent_binary(&fake),
    );
    auth.connect().unwrap();
    // Uploaded through `exec -i`'s stdin, verified, but not an agent.
    assert!(
        matches!(auth.agent_status(), AgentStatus::Unavailable(_)),
        "{:?}",
        auth.agent_status()
    );
    let landed = dir
        .join("cache/vix/agent")
        .join(vix_authority::agent::VERSION)
        .join("vix");
    assert_eq!(
        std::fs::read(&landed).unwrap(),
        std::fs::read(&fake).unwrap()
    );
    assert_eq!(
        std::fs::metadata(&landed).unwrap().permissions().mode() & 0o777,
        0o700
    );
    // A wrong checksum installs nothing new.
    let err = auth.upload_agent(b"other", &"0".repeat(64)).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_targets_connect_to_the_right_authority() {
    let _serial = serial();
    let dir = scratch("connect");
    let target = RemoteTarget::parse("docker://web/srv").unwrap();
    let options =
        ConnectOptions::default().with_exec(ExecOptions::default().with_program(fake_engine(&dir)));
    let before = runs(&dir);
    let c = target.connect(&options, false).unwrap();
    assert_eq!(c.authority.name(), "docker");
    assert_eq!(c.agent, AgentStatus::Off);
    assert!(runs(&dir) > before, "the connect probed the container");
    assert!(c.authority.is_dir(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fake `ssh` in `dir` (T798): logs its arguments to `dir/ssh.log`, fails
/// as `ssh` does (255) while `dir/down` exists, and otherwise runs the
/// remote command with `/bin/sh -c`, as `sshd` runs it through the login
/// shell. The "host" is this machine; the fake engine behind it is named by
/// path in the remote command.
fn fake_ssh(dir: &Path) -> PathBuf {
    let script = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"$@\" >> {log}\n\
         if [ -e {down} ]; then echo 'ssh: connect to host box port 22: Connection refused' >&2; exit 255; fi\n\
         while [ $# -gt 0 ]; do\n\
           case $1 in --) shift; break ;; -o|-p|-l) shift 2 ;; *) shift ;; esac\n\
         done\n\
         shift\n\
         exec /bin/sh -c \"$*\"\n",
        log = q(&dir.join("ssh.log")),
        down = q(&dir.join("down")),
    );
    let path = dir.join("fake-ssh");
    script::write(&path, &script).unwrap();
    path
}

/// A fake engine on the "host" (T798): as [`fake_engine`], plus `start NAME`
/// (logged to `dir/starts.log`, clears `dir/stopped`), and while
/// `dir/stopped` exists every `exec` fails the way Docker's does for a
/// stopped container.
fn fake_host_engine(dir: &Path) -> PathBuf {
    let script = format!(
        "#!/bin/sh\n\
         export HOME={home} XDG_CACHE_HOME={cache} PATH=/usr/bin:/bin:/usr/sbin:/sbin\n\
         printf '%s\\n' \"$@\" >> {log}\n\
         printf 'run\\n' >> {runs}\n\
         if [ \"$1\" = start ]; then rm -f {stopped}; printf '%s\\n' \"$2\" >> {starts}; echo \"$2\"; exit 0; fi\n\
         if [ -e {stopped} ]; then echo 'Error response from daemon: container web is not running' >&2; exit 1; fi\n\
         while [ $# -gt 0 ] && [ \"$1\" != /bin/sh ]; do shift; done\n\
         exec \"$@\"\n",
        home = q(&dir.join("home")),
        cache = q(&dir.join("cache")),
        log = q(&dir.join("argv.log")),
        runs = q(&dir.join("runs.log")),
        stopped = q(&dir.join("stopped")),
        starts = q(&dir.join("starts.log")),
    );
    let path = dir.join("fake-host-engine");
    script::write(&path, &script).unwrap();
    path
}

fn hosted_options(dir: &Path) -> (SshOptions, ExecOptions) {
    (
        SshOptions::default()
            .with_program(fake_ssh(dir))
            .with_multiplex(false),
        ExecOptions::default().with_program(fake_host_engine(dir)),
    )
}

fn hosted(dir: &Path, name: &str) -> SshContainerAuthority {
    let (ssh, exec) = hosted_options(dir);
    SshContainerAuthority::with_hops(SshContainerTarget::parse(name).unwrap(), ssh, exec).unwrap()
}

fn log_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// T798: the fake engine behind the fake `ssh`, so the whole two-hop path
/// runs here with no network.
#[test]
fn a_container_on_an_ssh_host_conforms() {
    let _serial = serial();
    let dir = scratch("hosted");
    let auth = hosted(&dir, "ssh+docker://me@box:2222/dev@web/srv");
    auth.connect(false).unwrap();
    assert_eq!(auth.name(), "docker");
    assert!(!auth.is_local());
    assert!(auth.shell_is_posix());
    let failures = conformance::run(&auth, &dir.join("work"));
    assert_eq!(failures, Vec::<String>::new());
    // Hop one: ssh to the host, with its login and port; hop two: the
    // engine's exec on the host, as the container user.
    let ssh = log_lines(&dir.join("ssh.log"));
    assert!(ssh.windows(2).any(|w| w == ["-p", "2222"]), "{ssh:?}");
    assert!(ssh.windows(2).any(|w| w == ["-l", "me"]), "{ssh:?}");
    assert!(ssh.windows(2).any(|w| w == ["--", "box"]), "{ssh:?}");
    let engine = log_lines(&dir.join("argv.log"));
    assert_eq!(
        &engine[..5],
        ["exec", "-i", "-u", "dev", "web"],
        "{engine:?}"
    );
    assert_eq!(auth.target().host.host, "box");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn environment_and_terminal_cross_both_hops() {
    let _serial = serial();
    let dir = scratch("hosted-env");
    let auth = hosted(&dir, "ssh+podman://box/web/srv");
    let cwd = dir.join("a 'proj'");
    std::fs::create_dir_all(&cwd).unwrap();
    let out = auth
        .command(
            &ProcessSpec::new("sh")
                .arg("-c")
                .arg("printf '%s|%s' \"$(pwd -P)\" \"$TOKEN\"")
                .current_dir(&cwd)
                .env("TOKEN", "a b"),
        )
        .unwrap()
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{}|a b", std::fs::canonicalize(&cwd).unwrap().display())
    );
    // The terminal asks both hops for a terminal.
    let spec = auth.terminal("/local/zsh", Some(&cwd)).unwrap();
    let args: Vec<String> = spec
        .get_args()
        .iter()
        .map(|a| match a {
            Arg::Plain(a) | Arg::Raw(a) => a.to_string_lossy().into_owned(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(args[0], "-t", "{args:?}");
    let remote = args.last().unwrap();
    assert!(remote.contains("'exec' '-i' '-t' 'web'"), "{remote}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A dropped SSH connection and a stopped container are different losses,
/// reconnected separately: the host is checked alone first, and only a
/// container loss (with `start_container`) starts the container again.
#[test]
fn a_lost_host_and_a_stopped_container_are_told_apart() {
    let _serial = serial();
    let dir = scratch("hosted-hops");
    let auth = hosted(&dir, "ssh+docker://box/web/srv");
    auth.connect(false).unwrap();

    // The host is unreachable: a Host loss, and nothing reaches the engine.
    std::fs::write(dir.join("down"), "").unwrap();
    let before = runs(&dir);
    let err = auth.connect(false).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotConnected, "{err}");
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Host));
    let err = auth.connect_starting(false).unwrap_err();
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Host));
    let err = auth.read(&dir.join("x")).unwrap_err();
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Host));
    assert_eq!(runs(&dir), before, "the container was never tried");
    assert_eq!(log_lines(&dir.join("starts.log")), Vec::<String>::new());
    std::fs::remove_file(dir.join("down")).unwrap();

    // The container stopped: a Container loss; a plain connect leaves it
    // stopped, `connect_starting` starts it (once) and connects.
    std::fs::write(dir.join("stopped"), "").unwrap();
    let err = auth.read(&dir.join("x")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotConnected, "{err}");
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Container));
    assert!(err.to_string().contains("box → docker:web"), "{err}");
    let err = auth.connect(false).unwrap_err();
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Container));
    assert!(dir.join("stopped").exists());
    auth.connect_starting(false).unwrap();
    assert_eq!(log_lines(&dir.join("starts.log")), ["web"]);
    assert!(auth.is_dir(&dir));
    // Running already: nothing is started.
    auth.connect_starting(false).unwrap();
    assert_eq!(log_lines(&dir.join("starts.log")).len(), 1);
    // A script's own failure is no loss at all.
    let err = auth.read(&dir.join("no such file")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert_eq!(ConnectionLost::hop_of(&err), None);
    auth.disconnect();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_ssh_container_name_connects_through_remote_target() {
    let _serial = serial();
    let dir = scratch("hosted-connect");
    let (ssh, exec) = hosted_options(&dir);
    let target = RemoteTarget::parse("ssh+docker://box/dev@web/srv").unwrap();
    let options = ConnectOptions::default().with_ssh(ssh).with_exec(exec);
    std::fs::write(dir.join("stopped"), "").unwrap();
    let err = target.connect(&options, false).unwrap_err();
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Container));
    let c = target
        .connect(&options.with_start_container(true), false)
        .unwrap();
    assert_eq!(c.authority.name(), "docker");
    assert_eq!(c.agent, AgentStatus::Off);
    assert_eq!(log_lines(&dir.join("starts.log")), ["web"]);
    assert!(c.authority.is_dir(&dir));
    // The plain SSH and container authorities name their own hop.
    let plain = authority(&dir, "docker://gone/x", ExecOptions::default());
    let err = plain.connect().unwrap_err();
    assert_eq!(ConnectionLost::hop_of(&err), Some(LostHop::Container));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn kinds_name_their_programs() {
    let _serial = serial();
    assert_eq!(ExecKind::Docker.program(), "docker");
    assert_eq!(ExecKind::Kubernetes.scheme(), "k8s");
}

/// Opt-in only: `VIX_TEST_DOCKER=<running container>` runs the suite in
/// that container; `VIX_TEST_DOCKER=1` starts a throwaway `alpine` one
/// (`docker run -d --rm alpine sleep 600`) and removes it afterwards.
/// Nothing runs without it.
#[test]
fn a_real_docker_container_conforms() {
    let _serial = serial();
    let Some(value) = std::env::var_os("VIX_TEST_DOCKER") else {
        return;
    };
    let value = value.to_string_lossy().into_owned();
    let (name, started) = if value == "1" {
        let out = std::process::Command::new("docker")
            .args(["run", "-d", "--rm", "alpine", "sleep", "600"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        (
            String::from_utf8(out.stdout).unwrap().trim().to_string(),
            true,
        )
    } else {
        (value, false)
    };
    let target = ContainerTarget::new(ExecKind::Docker, &name).unwrap();
    let auth = ContainerAuthority::new(target, ExecOptions::default());
    auth.connect().unwrap();
    let failures = conformance::run(
        &auth,
        Path::new(&format!("/tmp/vix-t718-{}", std::process::id())),
    );
    assert!(vix_authority::can_run(&auth, "sh"));
    // T801: with `VIX_TEST_STATIC_AGENTS` naming a local agent store that
    // holds the static musl build of this version for the container's
    // architecture (`<store>/<target>/vix`), the agent is uploaded into the
    // container and the suite passes through it too.
    let agent_failures = std::env::var_os("VIX_TEST_STATIC_AGENTS").map(|store| {
        let target = ContainerTarget::new(ExecKind::Docker, &name).unwrap();
        let options = ExecOptions::default()
            .with_agent(AgentMode::Upload)
            .with_static_agents(store);
        let auth = ContainerAuthority::new(target, options);
        auth.connect().unwrap();
        let status = auth.agent_status();
        let running = matches!(status, AgentStatus::Running { uploaded: true, .. });
        let failures = conformance::run(
            &auth,
            Path::new(&format!("/tmp/vix-t801-{}", std::process::id())),
        );
        (status, running, auth.access_mode(), failures)
    });
    if started {
        let _ = std::process::Command::new("docker")
            .args(["rm", "-f", &name])
            .output();
    }
    assert_eq!(failures, Vec::<String>::new());
    if let Some((status, running, mode, failures)) = agent_failures {
        assert!(running, "{status:?}");
        assert_eq!(mode, vix_authority::AccessMode::Agent);
        assert_eq!(failures, Vec::<String>::new());
    }
}

/// Opt-in only (T718a): `VIX_TEST_K8S=namespace/pod/container` runs the suite
/// through `kubectl exec` in that running container of an existing cluster
/// (the current `kubectl` context; `KUBECONFIG` as usual), e.g. a `kind`
/// cluster with `kubectl run vixpod --image=alpine:3 -- sleep 3600`
/// (`VIX_TEST_K8S=default/vixpod/vixpod`). The test starts and removes
/// nothing. Nothing runs without it.
#[test]
fn a_real_kubernetes_container_conforms() {
    let _serial = serial();
    let Some(value) = std::env::var_os("VIX_TEST_K8S") else {
        return;
    };
    let value = value.to_string_lossy().into_owned();
    let parts: Vec<&str> = value.split('/').collect();
    assert_eq!(parts.len(), 3, "VIX_TEST_K8S is namespace/pod/container");
    let target = ContainerTarget::kubernetes(parts[0], parts[1], parts[2]).unwrap();
    let auth = ContainerAuthority::new(target, ExecOptions::default());
    auth.connect().unwrap();
    assert_eq!(auth.name(), "kubernetes");
    let failures = conformance::run(
        &auth,
        Path::new(&format!("/tmp/vix-t718a-{}", std::process::id())),
    );
    assert!(vix_authority::can_run(&auth, "sh"));
    assert_eq!(failures, Vec::<String>::new());
}

/// Opt-in only (T718c): `VIX_TEST_NERDCTL=<running container>` runs the
/// suite through `nerdctl exec` in that container, with the program
/// `VIX_TEST_NERDCTL_PROGRAM` names (default `nerdctl` on `PATH`; on macOS
/// a wrapper that runs `limactl shell <vm> sudo nerdctl "$@"` in a
/// containerd VM such as `colima start --runtime containerd`). The test
/// starts and removes nothing. Nothing runs without it.
#[test]
fn a_real_nerdctl_container_conforms() {
    let _serial = serial();
    let Some(value) = std::env::var_os("VIX_TEST_NERDCTL") else {
        return;
    };
    let name = value.to_string_lossy().into_owned();
    let program = std::env::var_os("VIX_TEST_NERDCTL_PROGRAM").unwrap_or_else(|| "nerdctl".into());
    let target = ContainerTarget::new(ExecKind::Nerdctl, &name).unwrap();
    let auth = ContainerAuthority::new(target, ExecOptions::default().with_program(program));
    auth.connect().unwrap();
    assert_eq!(auth.name(), "nerdctl");
    let failures = conformance::run(
        &auth,
        Path::new(&format!("/tmp/vix-t718c-{}", std::process::id())),
    );
    assert!(vix_authority::can_run(&auth, "sh"));
    let out = auth
        .command(
            &ProcessSpec::new("sh")
                .arg("-c")
                .arg("printf '%s|%s' \"$A\" \"${B-unset}\"")
                .env("A", "1 '2' $3")
                .env("B", "x")
                .env_remove("B"),
        )
        .unwrap()
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1 '2' $3|unset");
    assert_eq!(failures, Vec::<String>::new());
}

/// Opt-in only (T798): `VIX_TEST_SSH_DOCKER` names an SSH host (`user@host`
/// or `ssh://host:port`) that `ssh` reaches without a prompt and whose
/// `docker` works for that user. A throwaway `alpine` container is started
/// there (`docker run -d --rm alpine sleep 600`, over `ssh`), the suite runs
/// in it through both hops, and it is removed afterwards. Nothing runs
/// without it.
#[test]
fn an_ssh_hosted_docker_container_conforms() {
    let _serial = serial();
    let Some(value) = std::env::var_os("VIX_TEST_SSH_DOCKER") else {
        return;
    };
    let value = value.to_string_lossy().into_owned();
    let login = value
        .strip_prefix("ssh://")
        .unwrap_or(&value)
        .trim_end_matches('/');
    let host = vix_authority::ssh::SshTarget::parse(&format!("ssh://{login}")).unwrap();
    let ssh_cmd = |args: &[&str]| {
        let mut cmd = std::process::Command::new("ssh");
        cmd.arg("-o").arg("BatchMode=yes");
        if let Some(port) = host.port {
            cmd.arg("-p").arg(port.to_string());
        }
        if let Some(user) = &host.user {
            cmd.arg("-l").arg(user);
        }
        cmd.arg("--").arg(&host.host).args(args);
        cmd.output().unwrap()
    };
    let out = ssh_cmd(&["docker", "run", "-d", "--rm", "alpine", "sleep", "600"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let id = String::from_utf8(out.stdout).unwrap().trim().to_string();
    let target = SshContainerTarget::new(
        host.clone(),
        ContainerTarget::new(ExecKind::Docker, &id).unwrap(),
    )
    .unwrap();
    let auth =
        SshContainerAuthority::with_hops(target, SshOptions::default(), ExecOptions::default())
            .unwrap();
    let connected = auth.connect(false);
    let failures = connected.as_ref().map(|()| {
        conformance::run(
            &auth,
            Path::new(&format!("/tmp/vix-t798-{}", std::process::id())),
        )
    });
    auth.disconnect();
    let _ = ssh_cmd(&["docker", "rm", "-f", &id]);
    assert_eq!(failures.unwrap(), Vec::<String>::new());
}

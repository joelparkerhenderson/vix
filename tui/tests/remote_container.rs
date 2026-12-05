//! T718: container workspaces end to end against a fake engine (a shell
//! script named by explicit path that skips the engine's own options and
//! runs the `/bin/sh` meant for the container locally) and a fake
//! `devcontainer` CLI. **File → Open Remote…** with a `docker://` (and a
//! `nerdctl://`, T718c) name, and
//! **OC → Reopen in Dev Container**: confirm, `devcontainer up`, connect,
//! trusted. No real engine is started.
//!
//! The authority slot is process-wide, so this is a module of the
//! `authority` test binary (`tests/authority.rs`) and its one `#[test]` holds
//! that binary's slot lock.
#![cfg(all(unix, feature = "oc"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use crate::script;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vix::app::App;
use vix::settings::Settings;
use vix_authority::container::ExecOptions;
use vix_authority::ssh::SshOptions;
use vix_input::{KeyCode, KeyEvent};

fn script(path: &Path, body: &str) -> PathBuf {
    script::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    path.to_path_buf()
}

/// A fake engine: log the arguments to `dir/engine-argv`, then run what
/// follows `/bin/sh` here.
fn fake_engine(dir: &Path) -> PathBuf {
    script(
        &dir.join("fake-engine"),
        &format!(
            "for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{argv}'; done\n\
             while [ $# -gt 0 ] && [ \"$1\" != /bin/sh ]; do shift; done\n\
             exec \"$@\"\n",
            argv = dir.join("engine-argv").display(),
        ),
    )
}

/// A fake `devcontainer`: log its arguments, chatter on stderr, and report
/// container `abc123` with the workspace at `folder` (no user: the
/// configuration's `remoteUser` is the fallback).
fn fake_devcontainer(dir: &Path, folder: &Path) -> PathBuf {
    script(
        &dir.join("fake-devcontainer"),
        &format!(
            "for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{argv}'; done\n\
             echo '[1 ms] Start: Run: docker build' >&2\n\
             printf '%s\\n' '{{\"outcome\":\"success\",\"containerId\":\"abc123\",\"remoteWorkspaceFolder\":\"{folder}\"}}'\n",
            argv = dir.join("dc-argv").display(),
            folder = folder.display(),
        ),
    )
}

/// Tick until no remote connect is running (at most twenty seconds).
fn settle(app: &mut App) {
    let start = Instant::now();
    while app.remote_busy() && start.elapsed() < Duration::from_secs(20) {
        app.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.remote_busy(), "the connect finished");
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn containers_open_from_the_dialog_and_from_a_dev_container() {
    let _slot = crate::slot();
    let scratch =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-remote-ctr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let proj = scratch.join("proj");
    let inside = scratch.join("inside");
    std::fs::create_dir_all(proj.join(".devcontainer")).unwrap();
    std::fs::create_dir_all(&inside).unwrap();
    let scratch = dunce::canonicalize(&scratch).unwrap();
    let proj = dunce::canonicalize(&proj).unwrap();
    let inside = dunce::canonicalize(&inside).unwrap();
    std::fs::write(inside.join("a.txt"), "inside\n").unwrap();
    std::fs::write(
        proj.join(".devcontainer/devcontainer.json"),
        "{\n  // JSONC\n  \"name\": \"Demo\",\n  \"remoteUser\": \"dev\",\n}\n",
    )
    .unwrap();
    let engine = fake_engine(&scratch);
    let exec = ExecOptions::default().with_program(&engine);

    // File → Open Remote… with a container name.
    let mut app = App::new(proj.clone(), Settings::default())
        .with_session_path(scratch.join("session.toml"))
        .with_exec_options(exec.clone());
    app.open_remote(&format!("docker://web{}", inside.display()));
    assert!(app.remote_busy());
    settle(&mut app);
    assert_eq!(app.remote_host(), Some("docker:web"));
    assert_eq!(app.root, inside);
    assert_eq!(vix_authority::current().name(), "docker");
    assert!(
        app.remote_untrusted(),
        "a container workspace starts untrusted"
    );
    let argv = lines(&scratch.join("engine-argv"));
    assert_eq!(&argv[..3], ["exec", "-i", "web"], "{argv:?}");
    // A bad name never reaches the engine.
    app.open_remote("docker://-it/x");
    assert!(!app.remote_busy());

    // The same with a nerdctl name (T718c).
    let mut app = App::new(proj.clone(), Settings::default())
        .with_session_path(scratch.join("session-nerdctl.toml"))
        .with_exec_options(exec.clone());
    std::fs::remove_file(scratch.join("engine-argv")).unwrap();
    app.open_remote(&format!("nerdctl://web{}", inside.display()));
    settle(&mut app);
    assert_eq!(app.remote_host(), Some("nerdctl:web"));
    assert_eq!(app.root, inside);
    assert_eq!(vix_authority::current().name(), "nerdctl");
    let argv = lines(&scratch.join("engine-argv"));
    assert_eq!(&argv[..3], ["exec", "-i", "web"], "{argv:?}");

    // OC → Reopen in Dev Container: asks, builds, connects, trusted.
    let mut settings = Settings::default();
    settings.oc_engine = "docker".into();
    let mut app = App::new(proj.clone(), settings)
        .with_session_path(scratch.join("session2.toml"))
        .with_exec_options(exec)
        .with_devcontainer_cli(fake_devcontainer(&scratch, &inside));
    app.run_action("oc.devcontainer_reopen");
    assert!(!app.remote_busy(), "it asks before building");
    assert!(!scratch.join("dc-argv").exists(), "nothing ran yet");
    std::thread::sleep(Duration::from_millis(300));
    app.on_key(KeyEvent::from(KeyCode::Char('y')));
    assert!(app.remote_busy());
    settle(&mut app);
    assert_eq!(
        lines(&scratch.join("dc-argv")),
        ["up", "--workspace-folder", &proj.display().to_string()]
    );
    assert_eq!(app.remote_host(), Some("docker:dev@abc123"));
    assert_eq!(app.root, inside);
    assert!(!app.remote_untrusted(), "the user chose to run its code");
    let argv = lines(&scratch.join("engine-argv"));
    assert!(
        argv.windows(3).any(|w| w == ["-u", "dev", "abc123"]),
        "{argv:?}"
    );
    // Already in a container: no second one, even when answered.
    app.run_action("oc.devcontainer_reopen");
    std::thread::sleep(Duration::from_millis(300));
    app.on_key(KeyEvent::from(KeyCode::Char('y')));
    assert!(!app.remote_busy());
    assert_eq!(lines(&scratch.join("dc-argv")).len(), 3, "ran once");

    // No configuration: nothing to reopen.
    let bare = scratch.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    vix_authority::install(std::sync::Arc::new(vix_authority::LocalAuthority));
    let mut app = App::new(bare, Settings::default())
        .with_session_path(scratch.join("session3.toml"))
        .with_devcontainer_cli(scratch.join("fake-devcontainer"));
    app.run_action("oc.devcontainer_reopen");
    std::thread::sleep(Duration::from_millis(300));
    app.on_key(KeyEvent::from(KeyCode::Char('y')));
    assert!(!app.remote_busy());
    assert_eq!(lines(&scratch.join("dc-argv")).len(), 3, "never ran");
    let _ = std::fs::remove_dir_all(&scratch);
}

/// A fake `ssh` (T798): log its arguments to `dir/ssh-argv`, fail as `ssh`
/// does (255) while `dir/down` exists, else run the remote command with
/// `/bin/sh -c` here, as `sshd` does through the login shell. The "host" is
/// this machine.
fn fake_ssh(dir: &Path) -> PathBuf {
    script(
        &dir.join("fake-ssh"),
        &format!(
            "for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{argv}'; done\n\
             if [ -e '{down}' ]; then echo 'ssh: connect to host box port 22: Connection refused' >&2; exit 255; fi\n\
             while [ $# -gt 0 ]; do\n\
               case $1 in --) shift; break ;; -o|-p|-l) shift 2 ;; *) shift ;; esac\n\
             done\n\
             shift\n\
             exec /bin/sh -c \"$*\"\n",
            argv = dir.join("ssh-argv").display(),
            down = dir.join("down").display(),
        ),
    )
}

/// A fake engine on the host (T798): `start NAME` logs to `dir/starts` and
/// clears `dir/stopped`; while `dir/stopped` exists, `exec` fails as
/// Docker's does for a stopped container; otherwise as [`fake_engine`].
fn fake_host_engine(dir: &Path) -> PathBuf {
    script(
        &dir.join("fake-host-engine"),
        &format!(
            "for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{argv}'; done\n\
             if [ \"$1\" = start ]; then rm -f '{stopped}'; printf '%s\\n' \"$2\" >> '{starts}'; exit 0; fi\n\
             if [ -e '{stopped}' ]; then echo 'Error response from daemon: container abc123 is not running' >&2; exit 1; fi\n\
             while [ $# -gt 0 ] && [ \"$1\" != /bin/sh ]; do shift; done\n\
             exec \"$@\"\n",
            argv = dir.join("host-engine-argv").display(),
            stopped = dir.join("stopped").display(),
            starts = dir.join("starts").display(),
        ),
    )
}

fn messages(app: &App) -> Vec<String> {
    app.messages.items.iter().map(|m| m.text.clone()).collect()
}

fn answer(app: &mut App, c: char) {
    std::thread::sleep(Duration::from_millis(300));
    app.on_key(KeyEvent::from(KeyCode::Char(c)));
}

/// T798: an `ssh://` workspace reopened in its dev container on the host.
/// The CLI and the engine are looked up on the host, the question is asked,
/// `devcontainer up` runs there, and the workspace becomes the host's
/// container through both hops, trusted. Then a stopped container and a
/// dropped SSH connection are told apart and reconnected separately.
#[test]
fn an_ssh_workspace_reopens_in_its_hosts_dev_container() {
    let _slot = crate::slot();
    let scratch = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-remote-sshctr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let proj = scratch.join("proj");
    let inside = scratch.join("inside");
    std::fs::create_dir_all(proj.join(".devcontainer")).unwrap();
    std::fs::create_dir_all(&inside).unwrap();
    let scratch = dunce::canonicalize(&scratch).unwrap();
    let proj = dunce::canonicalize(&proj).unwrap();
    let inside = dunce::canonicalize(&inside).unwrap();
    std::fs::write(inside.join("a.txt"), "inside\n").unwrap();
    std::fs::write(
        proj.join(".devcontainer/devcontainer.json"),
        "{ \"name\": \"Demo\", \"remoteUser\": \"dev\" }\n",
    )
    .unwrap();
    let ssh = SshOptions::default()
        .with_program(fake_ssh(&scratch))
        .with_multiplex(false);
    let engine = fake_host_engine(&scratch);
    let cli = fake_devcontainer(&scratch, &inside);
    let mut settings = Settings::default();
    settings.oc_engine = "docker".into();
    let open = |cli: &Path, engine: &Path, session: &str| {
        let mut app = App::new(proj.clone(), settings.clone())
            .with_session_path(scratch.join(session))
            .with_ssh_options(ssh.clone())
            .with_exec_options(ExecOptions::default().with_program(engine))
            .with_devcontainer_cli(cli);
        app.open_remote(&format!("ssh://me@box{}", proj.display()));
        settle(&mut app);
        assert_eq!(app.remote_host(), Some("me@box"));
        answer(&mut app, 'n'); // restricted: the dev container asks anyway
        app
    };

    // The CLI or the engine missing on the host: said, nothing runs.
    let mut app = open(&scratch.join("no-devcontainer"), &engine, "s1.toml");
    app.run_action("oc.devcontainer_reopen");
    answer(&mut app, 'y');
    assert!(!app.remote_busy(), "nothing to answer");
    assert!(
        messages(&app)
            .iter()
            .any(|m| m.contains("me@box") && m.contains("npm install -g @devcontainers/cli")),
        "{:?}",
        messages(&app)
    );
    let mut app = open(&cli, &scratch.join("no-engine"), "s2.toml");
    app.run_action("oc.devcontainer_reopen");
    answer(&mut app, 'y');
    assert!(!app.remote_busy(), "nothing to answer");
    assert!(
        messages(&app)
            .iter()
            .any(|m| m.contains("me@box") && m.contains("podman")),
        "{:?}",
        messages(&app)
    );
    assert!(!scratch.join("dc-argv").exists(), "nothing ran yet");

    // Both there: ask, build on the host, open the host's container.
    let mut app = open(&cli, &engine, "s3.toml");
    app.run_action("oc.devcontainer_reopen");
    assert!(!app.remote_busy(), "it asks before building");
    answer(&mut app, 'y');
    assert!(app.remote_busy());
    settle(&mut app);
    assert_eq!(
        lines(&scratch.join("dc-argv")),
        ["up", "--workspace-folder", &proj.display().to_string()],
        "{:?}",
        messages(&app)
    );
    assert_eq!(app.remote_host(), Some("me@box → docker:dev@abc123"));
    assert_eq!(app.root, inside);
    assert!(!app.remote_untrusted(), "the user chose to run its code");
    assert_eq!(vix_authority::current().name(), "docker");
    let recent = std::fs::read_to_string(scratch.join("s3.toml")).unwrap();
    assert!(
        recent.contains(&format!(
            "ssh+docker://me@box/dev@abc123{}",
            inside.display()
        )),
        "trust and session are keyed by host, container and path: {recent}"
    );
    let argv = lines(&scratch.join("host-engine-argv"));
    assert!(
        argv.windows(5)
            .any(|w| w == ["exec", "-i", "-u", "dev", "abc123"]),
        "{argv:?}"
    );
    assert!(lines(&scratch.join("ssh-argv")).iter().any(|a| a == "box"));
    app.open_initial(&inside.join("a.txt"));
    lose_and_reconnect_each_hop(&mut app, &scratch, &inside);

    // Inside the container already: no second one.
    app.run_action("oc.devcontainer_reopen");
    answer(&mut app, 'y');
    assert!(!app.remote_busy());
    assert_eq!(lines(&scratch.join("dc-argv")).len(), 3, "ran once");
    vix_authority::install(std::sync::Arc::new(vix_authority::LocalAuthority));
    let _ = std::fs::remove_dir_all(&scratch);
}

/// T798: the container stops, then the SSH connection drops; each is its
/// own loss and is reconnected its own way (see the caller).
fn lose_and_reconnect_each_hop(app: &mut App, scratch: &Path, inside: &Path) {
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);

    // The container stops: a container loss, saves wait, and a reconnect
    // starts it (the workspace is trusted) over the same SSH hop.
    std::fs::write(scratch.join("stopped"), "").unwrap();
    assert!(app.editor.insert_str("one ", area));
    app.run_action("file.save");
    assert!(app.remote_connection_lost());
    assert!(app.editor.active_tab().unwrap().dirty);
    assert!(
        messages(app)
            .iter()
            .any(|m| m.contains("docker:dev@abc123") && m.contains("stopped or is gone")),
        "{:?}",
        messages(app)
    );
    app.run_action("file.reconnect_remote");
    settle(app);
    assert!(!app.remote_connection_lost(), "{:?}", messages(app));
    assert_eq!(lines(&scratch.join("starts")), ["abc123"]);
    app.run_action("file.save");
    assert!(!app.editor.active_tab().unwrap().dirty);
    assert_eq!(
        std::fs::read_to_string(inside.join("a.txt")).unwrap(),
        "one inside\n"
    );

    // The SSH connection drops: a host loss; reconnecting while the host is
    // down fails and never reaches the engine; once it is back, the
    // container (still running) is not started again.
    std::fs::write(scratch.join("down"), "").unwrap();
    assert!(app.editor.insert_str("two ", area));
    app.run_action("file.save");
    assert!(app.remote_connection_lost());
    assert!(
        messages(app)
            .iter()
            .any(|m| m.contains("Lost the SSH connection to me@box")),
        "{:?}",
        messages(app)
    );
    let before = lines(&scratch.join("host-engine-argv")).len();
    app.run_action("file.reconnect_remote");
    settle(app);
    assert!(app.remote_connection_lost());
    assert_eq!(lines(&scratch.join("host-engine-argv")).len(), before);
    std::fs::remove_file(scratch.join("down")).unwrap();
    app.run_action("file.reconnect_remote");
    settle(app);
    assert!(!app.remote_connection_lost(), "{:?}", messages(app));
    assert_eq!(lines(&scratch.join("starts")).len(), 1, "not restarted");
    app.run_action("file.save");
    assert_eq!(
        std::fs::read_to_string(inside.join("a.txt")).unwrap(),
        "one two inside\n"
    );
}

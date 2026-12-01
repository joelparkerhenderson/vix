//! The SSH authority (T712) against a fake `ssh`: a shell script, named by
//! explicit path, that runs the remote command locally through a login
//! shell's `-c`, the way `sshd` does. Nothing here contacts a real host;
//! `a_real_host_conforms` does only when `VIX_TEST_SSH_HOST` names one.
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
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use proptest::prelude::*;
use vix_authority::ssh::quote::{envelope, quote_path, sh_quote};
use vix_authority::ssh::{AgentMode, AgentStatus, SshAuthority, SshOptions, SshTarget};
use vix_authority::{Authority, ProcessSpec, WriteConflict, conformance};

static SEQ: AtomicUsize = AtomicUsize::new(0);

/// A fresh, private scratch directory for one test.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vix-ssh-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    cleanup(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A short control directory for `dir` (a socket path must fit in 104
/// bytes, and macOS's per-user temp directory is long). The `ctl-` prefix keeps
/// it distinct from `dir` itself: where `TMPDIR` is `/tmp` (Linux CI) both
/// would be the same path, and the 0755 scratch directory would fail the
/// control directory's privacy check.
fn control_dir(dir: &Path) -> PathBuf {
    Path::new("/tmp").join(format!(
        "ctl-{}",
        dir.file_name().unwrap().to_string_lossy()
    ))
}

/// Remove a test's scratch and control directories.
fn cleanup(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(control_dir(dir));
}

/// Write a fake `ssh` into `dir` that logs its arguments to `dir/argv.log`
/// and runs the remote command with `login_shell -c`.
fn fake_ssh(dir: &Path, login_shell: &str) -> PathBuf {
    fake_ssh_with(dir, login_shell, "")
}

/// [`fake_ssh`] that runs `prelude` (shell text, e.g. `export HOME=…`)
/// before the remote command: the "remote" environment, set in the child
/// script rather than in this process.
fn fake_ssh_with(dir: &Path, login_shell: &str, prelude: &str) -> PathBuf {
    let log = dir.join("argv.log");
    let script = format!(
        "#!/bin/sh\n{prelude}\n\
         printf '%s\\n' \"$@\" >> {log}\n\
         while [ $# -gt 0 ]; do\n\
           case $1 in\n\
             --) shift; break ;;\n\
             -o|-p|-l) shift 2 ;;\n\
             -O) printf 'control %s\\n' \"$2\" >> {log}; exit 0 ;;\n\
             *) shift ;;\n\
           esac\n\
         done\n\
         shift\n\
         exec {login_shell} -c \"$*\"\n",
        log = String::from_utf8(sh_quote(log.to_str().unwrap().as_bytes())).unwrap(),
    );
    let path = dir.join("fake-ssh");
    script::write(&path, &script).unwrap();
    path
}

fn authority(dir: &Path, login_shell: &str) -> SshAuthority {
    let target = SshTarget::parse("ssh://me@example.invalid:2222/srv").unwrap();
    let control = control_dir(dir);
    let options = SshOptions::default()
        .with_program(fake_ssh(dir, login_shell))
        .with_control_dir(&control);
    SshAuthority::with_options(target, options).unwrap()
}

fn shell(name: &str) -> Option<String> {
    ["/bin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
        .map(|p| p.display().to_string())
}

#[test]
fn the_ssh_authority_conforms_against_a_fake_ssh() {
    let dir = scratch("conform");
    let auth = authority(&dir, "/bin/sh");
    let failures = conformance::run(&auth, &dir.join("work"));
    assert_eq!(failures, Vec::<String>::new());
    assert_eq!(auth.name(), "ssh");
    cleanup(&dir);
}

#[test]
fn the_command_line_carries_options_but_no_secrets() {
    let dir = scratch("argv");
    let auth = authority(&dir, "/bin/sh");
    let cmd = auth.base_command();
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(auth.multiplexed());
    let ctl = control_dir(&dir);
    assert_eq!(
        args,
        [
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=15",
            "-o",
            "ControlMaster=auto",
            "-o",
            &format!("ControlPath={}/%C", ctl.display()),
            "-o",
            "ControlPersist=600",
            "-p",
            "2222",
            "-l",
            "me",
            "--",
            "example.invalid",
        ]
    );
    // The control directory was created private.
    let mode = std::fs::metadata(&ctl).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // The remote command is one word of digits after the fixed decoder.
    let full = auth.script_command(b"echo secret-ish");
    let last = full
        .get_args()
        .last()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(last.starts_with("exec /bin/sh -c '"), "{last}");
    assert!(!last.contains("secret-ish"));
    cleanup(&dir);
}

#[test]
fn a_shared_control_directory_is_refused() {
    let dir = scratch("ctl-open");
    let ctl = dir.join("ctl");
    std::fs::create_dir(&ctl).unwrap();
    std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let options = SshOptions::default()
        .with_program("/nonexistent/ssh")
        .with_control_dir(&ctl);
    let err = SshAuthority::with_options(SshTarget::new("h").unwrap(), options).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    // A symlink standing in for the directory is refused too.
    let link = dir.join("link");
    std::os::unix::fs::symlink(&ctl, &link).unwrap();
    std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o700)).unwrap();
    let options = SshOptions::default().with_control_dir(&link);
    assert!(SshAuthority::with_options(SshTarget::new("h").unwrap(), options).is_err());
    cleanup(&dir);
}

#[test]
fn a_process_spec_becomes_a_quoted_remote_script() {
    let dir = scratch("spec");
    let auth = authority(&dir, "/bin/sh");
    let cwd = dir.join("a dir with 'quotes' and $x");
    std::fs::create_dir_all(&cwd).unwrap();
    let spec = ProcessSpec::new("sh")
        .arg("-c")
        .arg("printf '%s|%s|%s|%s' \"$(pwd)\" \"$FOO\" \"${BAR-unset}\" \"$1\"")
        .arg("x")
        .arg("it's \"$HOME\" `id`; rm -rf /")
        .current_dir(&cwd)
        .env("FOO", "a 'b' $c\nd")
        .env_remove("BAR");
    let mut cmd = auth.command(&spec).unwrap();
    // Set on the local ssh process; the remote script must unset it.
    cmd.env("BAR", "local");
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let want = format!(
        "{}|a 'b' $c\nd|unset|it's \"$HOME\" `id`; rm -rf /",
        std::fs::canonicalize(&cwd).unwrap().display()
    );
    let got = String::from_utf8(out.stdout).unwrap();
    // `pwd` may report the logical path (macOS's /var vs /private/var).
    assert!(
        got == want || got.ends_with(want.split_once('|').unwrap().1),
        "{got:?}"
    );
    // Option-shaped programs and bad variable names are refused.
    assert!(auth.command(&ProcessSpec::new("-oops")).is_err());
    assert!(
        auth.command(&ProcessSpec::new("true").env("A B", "1"))
            .is_err()
    );
    cleanup(&dir);
}

/// T716: the integrated terminal's process is `ssh -t` over the shared
/// connection, and its script starts the remote login shell in the
/// workspace directory (or the home directory without one).
#[test]
fn the_terminal_is_a_login_shell_over_ssh_t_in_the_workspace() {
    let dir = scratch("terminal");
    let auth = authority(&dir, "/bin/sh");
    assert!(auth.shell_is_posix());
    let cwd = dir.join("a 'proj'");
    std::fs::create_dir_all(&cwd).unwrap();
    let spec = auth.terminal("/ignored/local/shell", Some(&cwd)).unwrap();
    assert_eq!(spec.cwd(), None, "no local working directory is chosen");
    let args: Vec<String> = spec
        .get_args()
        .iter()
        .map(|a| match a {
            vix_authority::Arg::Plain(a) | vix_authority::Arg::Raw(a) => {
                a.to_string_lossy().into_owned()
            }
            _ => String::new(),
        })
        .collect();
    assert_eq!(args[0], "-t", "a remote pseudo-terminal: {args:?}");
    assert!(args.iter().any(|a| a.starts_with("ControlPath=")));
    assert!(args.iter().any(|a| a == "BatchMode=yes"));
    let host = args.iter().position(|a| a == "--").unwrap() + 1;
    assert_eq!(args[host], "example.invalid");
    assert_eq!(args.len(), host + 2, "one remote command word");
    assert!(!args[host + 1].contains("proj"), "the script is encoded");

    let got = run_terminal(&spec);
    let want = std::fs::canonicalize(&cwd).unwrap();
    assert_eq!(got.trim_end(), want.display().to_string());
    // No directory: the remote home.
    let home = run_terminal(&auth.terminal("sh", None).unwrap());
    assert!(!home.trim_end().ends_with("'proj'"), "{home}");
    cleanup(&dir);
}

/// Run a terminal spec without a PTY (`$SHELL -l` then reads commands from
/// stdin) and return what `pwd -P` printed.
fn run_terminal(spec: &ProcessSpec) -> String {
    use std::io::Write as _;
    let mut cmd = spec.to_local_command();
    cmd.env("SHELL", "/bin/sh")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"pwd -P\nexit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_copy_replaces_a_destination_symlink_instead_of_writing_through_it() {
    // T832: `cp` writes through a destination symlink, so a pasted file
    // named like a tree's `notes.txt -> <outside>` overwrote the target.
    let dir = scratch("copy-dst-link");
    let auth = authority(&dir, "/bin/sh");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, "precious").unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::os::unix::fs::symlink(&victim, work.join("notes.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, work.join("sub")).unwrap();
    let src = dir.join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("notes.txt"), "pasted").unwrap();
    std::fs::write(src.join("sub/inner.txt"), "pasted").unwrap();
    auth.copy_recursive(&src.join("notes.txt"), &work.join("notes.txt"))
        .unwrap();
    auth.copy_recursive(&src.join("sub"), &work.join("sub"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious");
    assert!(!outside.join("inner.txt").exists());
    assert!(
        std::fs::symlink_metadata(work.join("notes.txt"))
            .unwrap()
            .is_file()
    );
    assert!(
        std::fs::symlink_metadata(work.join("sub"))
            .unwrap()
            .is_dir()
    );
    assert_eq!(
        std::fs::read_to_string(work.join("sub/inner.txt")).unwrap(),
        "pasted"
    );
    cleanup(&dir);
}

#[test]
fn a_copy_into_an_existing_tree_replaces_the_links_inside_it() {
    // T857: `cp -R src/. dst` follows a symlink it meets inside an
    // existing destination tree, so a tree that ships `notes.txt -> victim`
    // and `sub -> outside` had them written through by a pasted copy.
    let dir = scratch("copy-inner-link");
    let auth = authority(&dir, "/bin/sh");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, "precious").unwrap();
    let tree = dir.join("work/tree");
    std::fs::create_dir_all(tree.join("deep")).unwrap();
    std::os::unix::fs::symlink(&victim, tree.join("notes.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, tree.join("sub")).unwrap();
    std::os::unix::fs::symlink(&victim, tree.join("deep/odd name\n.txt")).unwrap();
    // A link the source tree has no entry for is left alone.
    std::os::unix::fs::symlink(&victim, tree.join("keep")).unwrap();
    let src = dir.join("src/tree");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::create_dir_all(src.join("deep")).unwrap();
    std::fs::write(src.join("notes.txt"), "pasted").unwrap();
    std::fs::write(src.join("sub/inner.txt"), "pasted").unwrap();
    std::fs::write(src.join("deep/odd name\n.txt"), "pasted").unwrap();
    auth.copy_recursive(&src, &tree).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious");
    assert!(!outside.join("inner.txt").exists(), "copied into the link");
    for name in ["notes.txt", "deep/odd name\n.txt"] {
        let meta = std::fs::symlink_metadata(tree.join(name)).unwrap();
        assert!(meta.is_file(), "{name} is now a regular file");
        assert_eq!(std::fs::read_to_string(tree.join(name)).unwrap(), "pasted");
    }
    assert!(
        std::fs::symlink_metadata(tree.join("sub"))
            .unwrap()
            .is_dir()
    );
    assert_eq!(
        std::fs::read_to_string(tree.join("sub/inner.txt")).unwrap(),
        "pasted"
    );
    assert!(
        std::fs::symlink_metadata(tree.join("keep"))
            .unwrap()
            .is_symlink()
    );
    cleanup(&dir);
}

/// This user's id, from the owner of a file it creates.
fn my_uid(dir: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    let probe = dir.join("uid-probe");
    std::fs::write(&probe, "").unwrap();
    let uid = std::fs::metadata(&probe).unwrap().uid();
    std::fs::remove_file(&probe).unwrap();
    uid
}

#[test]
fn a_save_does_not_follow_another_users_link_in_a_sticky_shared_directory() {
    use std::os::unix::fs::MetadataExt as _;
    // T857: the local writer refuses (T832); the shell save resolved the
    // link with `readlink` and replaced its target. Needs a shared sticky
    // `/tmp` this user does not own (so not root).
    let Ok(tmp) = std::fs::canonicalize("/tmp") else {
        return;
    };
    let dir = scratch("sticky-save");
    let me = my_uid(&dir);
    let shared =
        std::fs::metadata(&tmp).is_ok_and(|m| m.mode() & 0o1002 == 0o1002 && m.uid() != me);
    if !shared {
        cleanup(&dir);
        return;
    }
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, "precious").unwrap();
    let tag = dir.file_name().unwrap().to_string_lossy().into_owned();
    let link = tmp.join(format!("{tag}-file"));
    let link_dir = tmp.join(format!("{tag}-dir"));
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&link_dir);
    std::os::unix::fs::symlink(&victim, &link).unwrap();
    std::os::unix::fs::symlink(&dir, &link_dir).unwrap();
    // To the user who made it the link may be followed.
    let auth = authority(&dir, "/bin/sh");
    auth.write_atomic(&link, b"mine").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "mine");
    // To any other remote user (a fake `id` on the remote PATH) it is a
    // foreign link in a shared sticky directory: refused, for the link and
    // for a path below a link to a directory.
    let other_dir = scratch("sticky-save-other");
    let bin = other_dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script::write(
        &bin.join("id"),
        format!(
            "#!/bin/sh
echo {}
",
            me.checked_add(1).unwrap()
        ),
    )
    .unwrap();
    let quoted = String::from_utf8(sh_quote(bin.to_str().unwrap().as_bytes())).unwrap();
    let target = SshTarget::parse("ssh://me@example.invalid:2222/srv").unwrap();
    let options = SshOptions::default()
        .with_program(fake_ssh_with(
            &other_dir,
            "/bin/sh",
            &format!("PATH={quoted}:$PATH; export PATH"),
        ))
        .with_control_dir(control_dir(&other_dir));
    let other = SshAuthority::with_options(target, options).unwrap();
    for path in [link.clone(), link_dir.join("victim.txt")] {
        let err = other.write_atomic(&path, b"theirs").unwrap_err();
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::PermissionDenied,
            "{}: {err}",
            path.display()
        );
    }
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "mine");
    // A link in a private directory is still followed.
    let private = dir.join("link.txt");
    std::os::unix::fs::symlink(&victim, &private).unwrap();
    other.write_atomic(&private, b"ok").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "ok");
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&link_dir);
    cleanup(&other_dir);
    cleanup(&dir);
}

#[test]
fn saves_write_through_links_keep_the_mode_and_report_conflicts() {
    let dir = scratch("save");
    let auth = authority(&dir, "/bin/sh");
    let real = dir.join("real.txt");
    std::fs::write(&real, "one\n").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
    let link = dir.join("link.txt");
    std::os::unix::fs::symlink("real.txt", &link).unwrap();
    let seen = auth.metadata(&link).unwrap();
    auth.write_atomic_if_unchanged(&link, b"two\n", Some(&seen))
        .unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "two\n");
    assert_eq!(
        std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o640
    );
    // Someone else changes the file: the stale save is refused.
    std::fs::write(&real, "theirs, longer\n").unwrap();
    let err = auth
        .write_atomic_if_unchanged(&link, b"mine\n", Some(&seen))
        .unwrap_err();
    assert!(WriteConflict::is(&err), "{err}");
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "theirs, longer\n");
    // No temp files are left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".vix-save"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    cleanup(&dir);
}

#[test]
fn errors_keep_their_kinds() {
    use std::io::ErrorKind as K;
    let dir = scratch("errors");
    let auth = authority(&dir, "/bin/sh");
    let missing = dir.join("missing");
    assert_eq!(auth.read(&missing).unwrap_err().kind(), K::NotFound);
    assert_eq!(auth.metadata(&missing).unwrap_err().kind(), K::NotFound);
    assert_eq!(auth.read(&dir).unwrap_err().kind(), K::IsADirectory);
    assert_eq!(auth.read_dir(&missing).unwrap_err().kind(), K::NotFound);
    std::fs::write(dir.join("f"), "x").unwrap();
    assert_eq!(
        auth.read_dir(&dir.join("f")).unwrap_err().kind(),
        K::NotADirectory
    );
    assert_eq!(auth.remove_file(&dir).unwrap_err().kind(), K::IsADirectory);
    std::fs::create_dir_all(dir.join("full/x")).unwrap();
    std::fs::create_dir_all(dir.join("other")).unwrap();
    assert_eq!(
        auth.rename(&dir.join("other"), &dir.join("full"))
            .unwrap_err()
            .kind(),
        K::DirectoryNotEmpty
    );
    let guarded = auth.read_text_guarded(&dir, 10).unwrap_err();
    assert_eq!(
        vix_authority::TextReadError::from_io(&guarded),
        Some(vix_authority::TextReadError::NotRegular)
    );
    std::fs::write(dir.join("big"), "0123456789ab").unwrap();
    let big = auth.read_text_guarded(&dir.join("big"), 10).unwrap_err();
    assert_eq!(
        vix_authority::TextReadError::from_io(&big),
        Some(vix_authority::TextReadError::TooLarge)
    );
    std::fs::write(dir.join("bin"), b"a\0b").unwrap();
    let bin = auth.read_text_guarded(&dir.join("bin"), 10).unwrap_err();
    assert_eq!(
        vix_authority::TextReadError::from_io(&bin),
        Some(vix_authority::TextReadError::Binary)
    );
    assert_eq!(auth.which("-x"), None);
    assert_eq!(auth.which("a/b"), None);
    cleanup(&dir);
}

#[test]
fn odd_names_survive_listing_and_walking() {
    let dir = scratch("names");
    let auth = authority(&dir, "/bin/sh");
    let odd = [
        "sp ace",
        "new\nline",
        "it's",
        "$HOME",
        "-dash",
        "*",
        ".hidden",
        "é",
    ];
    for name in odd {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let mut listed: Vec<String> = auth
        .read_dir(&dir)
        .unwrap()
        .iter()
        .map(|e| e.name().to_string_lossy().into_owned())
        .filter(|n| odd.contains(&n.as_str()))
        .collect();
    listed.sort();
    let mut want: Vec<String> = odd.iter().map(ToString::to_string).collect();
    want.sort();
    assert_eq!(listed, want);
    for name in odd {
        assert_eq!(auth.read_to_string(&dir.join(name)).unwrap(), name);
    }
    let walked = auth.walk_files(&dir, &vix_authority::WalkOptions::file_index(100));
    assert!(walked.contains(&dir.join("new\nline")));
    assert!(
        !walked.contains(&dir.join(".hidden")),
        "hidden files are skipped"
    );
    cleanup(&dir);
}

#[test]
fn every_login_shell_runs_the_same_script() {
    let tricky = "a 'b' \"c\" $d `e` \\f !g\nh #i %j";
    for name in ["sh", "dash", "bash", "zsh", "fish", "tcsh", "csh"] {
        let Some(login) = shell(name) else { continue };
        let dir = scratch(name);
        let auth = authority(&dir, &login);
        let file = dir.join(tricky);
        auth.write_atomic(&file, tricky.as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), tricky, "{name}");
        assert_eq!(auth.read_to_string(&file).unwrap(), tricky, "{name}");
        cleanup(&dir);
    }
}

#[test]
fn the_decoder_runs_in_every_posix_sh() {
    // The envelope always `exec`s `/bin/sh`, which is dash on Debian and
    // Ubuntu, bash elsewhere, and ksh/mksh on some BSDs: try each one here.
    use std::os::unix::ffi::OsStrExt as _;
    let script = b"printf '%s|' \"$0\" 'it'\\''s' \"$(printf 'a\\tb')\"";
    let digits = envelope(script).rsplit(' ').next().unwrap().to_string();
    for name in ["sh", "dash", "bash", "ksh", "mksh"] {
        let Some(sh) = shell(name) else { continue };
        let out = Command::new(&sh)
            .arg("-c")
            .arg(std::ffi::OsStr::from_bytes(
                vix_authority::ssh::quote::DECODER.as_bytes(),
            ))
            .arg("vix")
            .arg(&digits)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "vix|it's|a\tb|",
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// How many `ssh` runs the fake has logged (each starts with `-T`).
fn ssh_runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("argv.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| *l == "-T")
        .count()
}

#[test]
fn a_batch_stat_is_one_round_trip_without_the_agent() {
    let dir = scratch("batch");
    let auth = authority(&dir, "/bin/sh");
    auth.connect(false).unwrap();
    let files: Vec<PathBuf> = (0..30).map(|i| dir.join(format!("f {i}'s"))).collect();
    for f in files.iter().step_by(3) {
        std::fs::write(f, "abc").unwrap();
    }
    let refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let before = ssh_runs(&dir);
    let stats = auth.metadata_batch(&refs);
    assert_eq!(ssh_runs(&dir) - before, 1, "one ssh run for 30 stats");
    for (i, s) in stats.iter().enumerate() {
        if i % 3 == 0 {
            assert_eq!(s.as_ref().unwrap().len, 3);
        } else {
            assert_eq!(s.as_ref().unwrap_err().kind(), std::io::ErrorKind::NotFound);
        }
    }
    assert!(!auth.agent_running());
    assert_eq!(auth.agent_status(), AgentStatus::Off);
    cleanup(&dir);
}

/// A stand-in for a `vix` binary: answers `--version --json` with
/// `version` and nothing else (it is not an agent).
fn fake_vix(dir: &Path, version: &str) -> (PathBuf, Vec<u8>) {
    let body = format!(
        "#!/bin/sh\ncase $1 in --version) printf '{{\"name\":\"vix\",\"version\":\"%s\",\"capabilities\":[]}}\\n' '{version}' ;; *) exit 3 ;; esac\n"
    )
    .into_bytes();
    let path = dir.join(format!("fake-vix-{version}"));
    script::write(&path, &body).unwrap();
    (path, body)
}

/// An authority whose "remote" has its own home and cache under `dir`
/// and a `PATH` without any `vix`.
fn isolated_authority(dir: &Path, options: SshOptions) -> SshAuthority {
    let prelude = format!(
        "export HOME={home} XDG_CACHE_HOME={cache} PATH=/usr/bin:/bin:/usr/sbin:/sbin",
        home = String::from_utf8(sh_quote(dir.join("home").to_str().unwrap().as_bytes())).unwrap(),
        cache =
            String::from_utf8(sh_quote(dir.join("cache").to_str().unwrap().as_bytes())).unwrap(),
    );
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let target = SshTarget::parse("ssh://me@example.invalid/srv").unwrap();
    let options = options
        .with_program(fake_ssh_with(dir, "/bin/sh", &prelude))
        .with_control_dir(control_dir(dir));
    SshAuthority::with_options(target, options).unwrap()
}

fn sha256_of(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Everything left in the agent cache directory.
fn cache_contents(dir: &Path) -> Vec<String> {
    let agent = dir
        .join("cache/vix/agent")
        .join(vix_authority::agent::VERSION);
    std::fs::read_dir(agent).map_or_default(|rd| {
        rd.flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    })
}

#[test]
fn an_upload_with_the_wrong_checksum_installs_nothing() {
    let dir = scratch("upload-bad");
    let auth = isolated_authority(&dir, SshOptions::default());
    let (_, body) = fake_vix(&dir, vix_authority::agent::VERSION);
    let wrong = sha256_of(b"something else");
    let err = auth.upload_agent(&body, &wrong).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{err}");
    assert!(
        cache_contents(&dir).is_empty(),
        "{:?}",
        cache_contents(&dir)
    );
    // Not a hash at all: refused before anything is sent.
    let before = ssh_runs(&dir);
    assert_eq!(
        auth.upload_agent(&body, "nope").unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert_eq!(ssh_runs(&dir), before);
    cleanup(&dir);
}

#[test]
fn an_upload_of_another_version_installs_nothing() {
    let dir = scratch("upload-other");
    let auth = isolated_authority(&dir, SshOptions::default());
    let (_, body) = fake_vix(&dir, "0.0.0-other");
    let err = auth.upload_agent(&body, &sha256_of(&body)).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Unsupported, "{err}");
    assert_eq!(cache_contents(&dir), Vec::<String>::new());
    cleanup(&dir);
}

#[test]
fn a_verified_upload_lands_in_a_private_cache() {
    let dir = scratch("upload-ok");
    let auth = isolated_authority(&dir, SshOptions::default());
    let (_, body) = fake_vix(&dir, vix_authority::agent::VERSION);
    let path = auth.upload_agent(&body, &sha256_of(&body)).unwrap();
    let want = dir
        .join("cache/vix/agent")
        .join(vix_authority::agent::VERSION)
        .join("vix");
    assert_eq!(path, want);
    assert_eq!(std::fs::read(&want).unwrap(), body);
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&want), 0o700);
    assert_eq!(mode(want.parent().unwrap()), 0o700);
    assert_eq!(cache_contents(&dir), ["vix"], "no temp file left");
    cleanup(&dir);
}

#[test]
fn without_a_vix_there_the_shell_scripts_stay() {
    let dir = scratch("agent-none");
    let auth = isolated_authority(&dir, SshOptions::default().with_agent(AgentMode::Installed));
    auth.connect(false).unwrap();
    assert_eq!(auth.agent_status(), AgentStatus::NotInstalled);
    assert!(!auth.agent_running());
    // Everything still works.
    let failures = conformance::run(&auth, &dir.join("work"));
    assert_eq!(failures, Vec::<String>::new());
    assert_eq!(
        cache_contents(&dir),
        Vec::<String>::new(),
        "Installed never uploads"
    );
    cleanup(&dir);
}

#[test]
fn an_uploaded_binary_that_is_no_agent_falls_back() {
    let dir = scratch("agent-fake");
    let (fake, _) = fake_vix(&dir, vix_authority::agent::VERSION);
    let options = SshOptions::default()
        .with_agent(AgentMode::Upload)
        .with_agent_binary(&fake);
    let auth = isolated_authority(&dir, options);
    auth.connect(false).unwrap();
    // Uploaded and verified, but it doesn't speak the protocol.
    assert!(
        matches!(auth.agent_status(), AgentStatus::Unavailable(_)),
        "{:?}",
        auth.agent_status()
    );
    assert!(!auth.agent_running());
    assert_eq!(cache_contents(&dir), ["vix"]);
    assert!(auth.is_dir(&dir));
    // A second connect finds the cached copy (and again can't use it).
    let again = isolated_authority(&dir, SshOptions::default().with_agent(AgentMode::Installed));
    assert_eq!(again.start_agent(), auth.agent_status());
    cleanup(&dir);
}

#[test]
fn a_real_host_conforms() {
    // Opt-in only (T719 adds a CI job with a local sshd): never contact a
    // real host unless asked to.
    let Some(host) = std::env::var_os("VIX_TEST_SSH_HOST") else {
        return;
    };
    let host = host.to_string_lossy().into_owned();
    let target = if SshTarget::is_remote(&host) {
        SshTarget::parse(&host).unwrap()
    } else {
        SshTarget::parse(&format!("ssh://{host}")).unwrap()
    };
    let auth = SshAuthority::new(target).unwrap();
    auth.connect(false).unwrap();
    let scratch = PathBuf::from(format!("/tmp/vix-authority-ssh-{}", std::process::id()));
    let failures = conformance::run(&auth, &scratch);
    // T716: the remote program lookup and the terminal's script.
    assert!(vix_authority::can_run(&auth, "sh"));
    assert!(!vix_authority::can_run(&auth, "vix-t716-no-such-program"));
    let shown = run_terminal(&auth.terminal("sh", Some(Path::new("/tmp"))).unwrap());
    assert!(shown.lines().any(|l| l.ends_with("/tmp")), "{shown:?}");
    auth.disconnect();
    assert_eq!(failures, Vec::<String>::new());
}

/// Opt-in only (T801): `VIX_TEST_SSH_ALPINE_HOST` names an Alpine (musl,
/// `BusyBox`, login shell `ash`) host, and `VIX_TEST_STATIC_AGENTS` a local
/// agent store holding this version's static musl build for it
/// (`<store>/<target>/vix`). The shell scripts pass the conformance suite
/// there, then the agent is uploaded from the store, verified, started, and
/// passes the suite too. `scripts/test-ssh-alpine` (and the GitHub-only
/// `alpine-sshd` job of `.github/workflows/ssh.yml`) sets both up.
#[test]
fn a_real_musl_host_takes_the_agent() {
    let (Some(host), Some(store)) = (
        std::env::var_os("VIX_TEST_SSH_ALPINE_HOST"),
        std::env::var_os("VIX_TEST_STATIC_AGENTS"),
    ) else {
        return;
    };
    let target = SshTarget::parse(&format!("ssh://{}", host.to_string_lossy())).unwrap();
    let scratch = PathBuf::from(format!("/tmp/vix-t801-ssh-{}", std::process::id()));

    let shell = SshAuthority::new(target.clone()).unwrap();
    shell.connect(false).unwrap();
    assert_eq!(shell.access_mode(), vix_authority::AccessMode::Scripts);
    let failures = conformance::run(&shell, &scratch.join("shell"));
    shell.disconnect();
    assert_eq!(
        failures,
        Vec::<String>::new(),
        "the shell scripts on BusyBox"
    );

    let options = SshOptions::default()
        .with_agent(AgentMode::Upload)
        .with_static_agents(PathBuf::from(store));
    let auth = SshAuthority::with_options(target, options).unwrap();
    auth.connect(false).unwrap();
    assert!(
        matches!(
            auth.agent_status(),
            AgentStatus::Running { uploaded: true, .. }
        ),
        "{:?}",
        auth.agent_status()
    );
    assert_eq!(auth.access_mode(), vix_authority::AccessMode::Agent);
    let failures = conformance::run(&auth, &scratch.join("agent"));
    auth.disconnect();
    assert_eq!(failures, Vec::<String>::new(), "the agent on musl");
}

/// Run `script` through `/bin/sh -c`, returning its stdout.
fn sh(script: &[u8]) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(std::ffi::OsStr::from_bytes(script))
        .output()
        .unwrap();
    out.stdout
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any word without a NUL comes back exactly once it's quoted.
    #[test]
    fn quoted_words_round_trip(word in proptest::collection::vec(1u8..=255, 0..64)) {
        let mut script = b"printf %s ".to_vec();
        script.extend(sh_quote(&word));
        prop_assert_eq!(sh(&script), word);
    }

    /// The same holds for paths, and for anything sent in the envelope.
    #[test]
    fn enveloped_scripts_round_trip(word in proptest::collection::vec(1u8..=255, 1..48)) {
        use std::os::unix::ffi::OsStrExt as _;
        let path = Path::new(std::ffi::OsStr::from_bytes(&word));
        let mut inner = b"printf %s ".to_vec();
        if word.starts_with(b"~") {
            // `~` expands remotely; compare only the literal case here.
            inner.extend(sh_quote(&word));
        } else {
            inner.extend(quote_path(path));
        }
        let out = sh(envelope(&inner).as_bytes());
        prop_assert_eq!(out, word);
    }
}

//! `vix ssh://user@host/path` (T712) and `vix docker://container/path` (and
//! `podman://`, `nerdctl://`, `k8s://`, `wsl://`; T718): open a remote workspace from the
//! command line, before the UI starts.
//!
//! This is the path that can prompt: `ssh` asks for a password, passphrase
//! or host-key confirmation on the plain terminal before the UI starts.
//! **File → Open Remote…** (T713, `tui/src/app/remote_session.rs`) connects
//! without prompting instead, and `App::adopt_remote` gives both the same
//! status-bar host, connection-lost state and trust prompt.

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

use crate::authority::remote::RemoteTarget;

/// When `files` is exactly one remote name (`ssh://…`, `/ssh:…`,
/// `docker://…`, `podman://…`, `nerdctl://…`, `k8s://…`, `wsl://…`), connect to it, install
/// its authority ([`crate::authority::ssh::SshAuthority`] or
/// [`crate::authority::container::ContainerAuthority`]) in the authority slot, and return the target whose `path` is the workspace root
/// to open (pass it to `App::adopt_remote` once the App exists). A remote
/// directory becomes the root and `files` is emptied; a remote file's
/// directory becomes the root and `files` holds the file's remote path.
///
/// The first connection is made here, on the plain terminal, so `ssh` can
/// ask for a password, passphrase or host-key confirmation the usual way;
/// every later command reuses it without prompting.
///
/// `remote_agent` is the setting of that name (T717): whether to use, or
/// upload, the remote agent. The second value returned is what to tell the
/// user about it (for the Messages drawer), if anything.
///
/// `Ok(None)` when `files` names no remote path.
///
/// # Errors
/// A translated message: the name doesn't parse, the connection or login
/// failed, or the remote path doesn't exist.
pub fn connect_cli(
    files: &mut Vec<PathBuf>,
    remote_agent: &str,
) -> Result<Option<(RemoteTarget, Option<String>)>, String> {
    connect_cli_with(files, remote_agent, connect)
}

/// Core of [`connect_cli`] parameterized by the connection function so unit
/// tests can verify target rewriting and file splitting without spawning `ssh`.
fn connect_cli_with(
    files: &mut Vec<PathBuf>,
    remote_agent: &str,
    do_connect: impl FnOnce(&RemoteTarget, &str) -> Result<Connected, String>,
) -> Result<Option<(RemoteTarget, Option<String>)>, String> {
    let [only] = files.as_slice() else {
        return Ok(None);
    };
    let name = only.to_string_lossy().into_owned();
    if !RemoteTarget::is_remote(&name) {
        return Ok(None);
    }
    let target = RemoteTarget::parse(&name)
        .map_err(|e| t!("msg.remote_bad_name", name = name, error = e).to_string())?;
    let mut target = target;
    let (root, file, note) = do_connect(&target, remote_agent)?;
    *files = file.into_iter().collect();
    target.set_path(root.to_string_lossy().into_owned());
    Ok(Some((target, note)))
}

/// What to tell the user about the remote agent after a connect (T717):
/// that it is in use (and was uploaded), or why it is not. Nothing when it
/// was off, or when there simply is no `vix` there and uploading is off
/// (the usual case, not worth a message on every connect).
#[cfg(feature = "tasks")]
#[must_use]
pub fn agent_note(host: &str, status: &crate::authority::ssh::AgentStatus) -> Option<String> {
    use crate::authority::ssh::AgentStatus;
    match status {
        AgentStatus::Running { path, uploaded } => Some(
            if *uploaded {
                t!(
                    "msg.remote_agent_uploaded",
                    host = host,
                    path = path.display()
                )
            } else {
                t!(
                    "msg.remote_agent_running",
                    host = host,
                    path = path.display()
                )
            }
            .to_string(),
        ),
        AgentStatus::Unavailable(why) => {
            Some(t!("msg.remote_agent_unavailable", host = host, error = why).to_string())
        }
        _ => None,
    }
}

/// A connect's workspace root, the file to open, and the agent note.
type Connected = (PathBuf, Option<PathBuf>, Option<String>);

/// Open the remote connection for `target` and resolve it to a local view: the
/// workspace root to use, the file to open (if the target named one) and an
/// optional note about the remote agent. `remote_agent` is the user's
/// `remote_agent` setting, interpreted by `AgentMode::from_setting`. The
/// error string is already translated and ready to show.
#[cfg(feature = "tasks")]
fn resolve_connected(
    target: &RemoteTarget,
    remote_agent: &str,
    open: impl FnOnce(
        &RemoteTarget,
        &crate::authority::remote::ConnectOptions,
    ) -> std::io::Result<(
        std::sync::Arc<dyn crate::authority::Authority>,
        crate::authority::ssh::AgentStatus,
    )>,
) -> Result<(std::sync::Arc<dyn crate::authority::Authority>, Connected), String> {
    use crate::authority::remote::ConnectOptions;
    use crate::authority::ssh::AgentMode;
    let host = target.host();
    let failed =
        |e: std::io::Error| t!("msg.remote_connect_failed", host = host, error = e).to_string();
    let remote_path = PathBuf::from(target.path());
    let options = ConnectOptions::default().with_agent(AgentMode::from_setting(remote_agent));
    // T1002: the program that reaches the target, named when it is missing.
    let program = target.local_program();
    let (auth, agent) = open(target, &options).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound && vix_fileops::which_on_path(program).is_none()
        {
            t!("msg.remote_program_missing", host = host, program = program).to_string()
        } else {
            failed(e)
        }
    })?;
    let path = auth.canonicalize(&remote_path).map_err(failed)?;
    let (root, file) = if auth.is_dir(&path) {
        (path, None)
    } else {
        let root = path
            .parent()
            .map_or_else(|| PathBuf::from("/"), std::path::Path::to_path_buf);
        (root, Some(path))
    };
    let note = agent_note(&target.label(), &agent);
    Ok((auth, (root, file, note)))
}

#[cfg(feature = "tasks")]
fn connect(target: &RemoteTarget, remote_agent: &str) -> Result<Connected, String> {
    let (auth, connected) = resolve_connected(target, remote_agent, |t, opts| {
        let c = t.connect(opts, true)?;
        Ok((c.authority, c.agent))
    })?;
    crate::authority::install(auth);
    Ok(connected)
}

/// Without `tasks` Vix starts no process, so it can't run `ssh`.
#[cfg(not(feature = "tasks"))]
fn connect(_target: &RemoteTarget, _remote_agent: &str) -> Result<Connected, String> {
    Err(t!("msg.capability_missing", name = "tasks").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a single remote-looking name triggers a connection; everything
    /// else (plain paths, several files, none) is left for normal opening.
    #[test]
    fn local_names_are_left_alone() {
        let mut files = vec![PathBuf::from("src/main.rs")];
        assert_eq!(connect_cli(&mut files, "off"), Ok(None));
        let mut two = vec![PathBuf::from("ssh://h/a"), PathBuf::from("b")];
        assert_eq!(
            connect_cli(&mut two, "off"),
            Ok(None),
            "only a lone remote name"
        );
        let mut none = Vec::new();
        assert_eq!(connect_cli(&mut none, "off"), Ok(None));
    }

    /// A host that looks like an `ssh` option (leading `-`) is rejected by
    /// name validation, so no process is spawned (option-injection guard).
    #[test]
    fn a_bad_remote_name_is_an_error_before_any_connection() {
        let mut files = vec![PathBuf::from("ssh://-oProxyCommand=x/y")];
        assert!(connect_cli(&mut files, "off").is_err());
        assert_eq!(files.len(), 1, "the arguments are untouched");
        let mut files = vec![PathBuf::from("docker://-it/x")];
        assert!(connect_cli(&mut files, "off").is_err());
    }
    /// A bare name that parses as remote but is malformed reports the
    /// translated bad-name message naming the argument.
    #[test]
    fn the_bad_name_message_names_the_argument() {
        let mut files = vec![PathBuf::from("ssh://-oProxyCommand=x/y")];
        let err = connect_cli(&mut files, "off").unwrap_err();
        assert!(err.contains("-oProxyCommand=x"), "{err}");
    }

    /// What the user is told about the remote agent after a connect.
    #[cfg(feature = "tasks")]
    #[test]
    fn the_agent_note_reports_use_upload_and_failure_only() {
        use crate::authority::ssh::AgentStatus;
        let path = PathBuf::from("/home/u/.cache/vix/agent");
        let ran = agent_note(
            "h",
            &AgentStatus::Running {
                path: path.clone(),
                uploaded: false,
            },
        );
        assert_eq!(
            ran,
            Some(
                t!(
                    "msg.remote_agent_running",
                    host = "h",
                    path = path.display()
                )
                .to_string()
            )
        );
        let up = agent_note(
            "h",
            &AgentStatus::Running {
                path: path.clone(),
                uploaded: true,
            },
        );
        assert_eq!(
            up,
            Some(
                t!(
                    "msg.remote_agent_uploaded",
                    host = "h",
                    path = path.display()
                )
                .to_string()
            )
        );
        assert_ne!(ran, up);
        assert_eq!(
            agent_note("h", &AgentStatus::Unavailable("no exec".into())),
            Some(
                t!(
                    "msg.remote_agent_unavailable",
                    host = "h",
                    error = "no exec"
                )
                .to_string()
            )
        );
        assert_eq!(agent_note("h", &AgentStatus::Off), None);
        assert_eq!(agent_note("h", &AgentStatus::NotInstalled), None);
    }

    #[cfg(feature = "tasks")]
    #[cfg_attr(not(unix), ignore = "an ssh target cannot spell a Windows path")]
    #[test]
    fn connect_cli_with_and_resolve_connected_cover_dir_file_and_error() {
        use crate::authority::ssh::AgentStatus;
        use std::sync::Arc;

        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-remote-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, "hi").unwrap();

        let dir_target = RemoteTarget::parse(&format!("ssh://box{}", dir.display())).unwrap();
        let (_, (root, f, note)) = resolve_connected(&dir_target, "off", |_, _| {
            Ok((
                Arc::new(crate::authority::LocalAuthority) as Arc<dyn crate::authority::Authority>,
                AgentStatus::Off,
            ))
        })
        .unwrap();
        assert_eq!(root, dunce::canonicalize(&dir).unwrap());
        assert_eq!(f, None);
        assert_eq!(note, None);

        let file_target = RemoteTarget::parse(&format!("ssh://box{}", file.display())).unwrap();
        let (_, (root, f, _)) = resolve_connected(&file_target, "on", |_, _| {
            Ok((
                Arc::new(crate::authority::LocalAuthority) as Arc<dyn crate::authority::Authority>,
                AgentStatus::Off,
            ))
        })
        .unwrap();
        let canon_file = dunce::canonicalize(&file).unwrap();
        assert_eq!(root, canon_file.parent().unwrap());
        assert_eq!(f, Some(canon_file));

        let err = resolve_connected(&dir_target, "off", |_, _| {
            Err(std::io::Error::other("ssh down"))
        })
        .unwrap_err();
        assert!(err.contains("box"), "{err}");

        // T1002: a NotFound from connecting names the program when it is not
        // on PATH, and stays the plain failure when it is (the remote side
        // then lacked something).
        let missing = RemoteTarget::parse("nerdctl://vix-t1002-ctr/srv").unwrap();
        let err = resolve_connected(&missing, "off", |_, _| {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        })
        .unwrap_err();
        if vix_fileops::which_on_path("nerdctl").is_none() {
            assert_eq!(
                err,
                t!(
                    "msg.remote_program_missing",
                    host = missing.host(),
                    program = "nerdctl"
                )
                .to_string()
            );
        }
        let present = RemoteTarget::parse(&format!("ssh://box{}", dir.display())).unwrap();
        if vix_fileops::which_on_path("ssh").is_some() {
            let err = resolve_connected(&present, "off", |_, _| {
                Err(std::io::Error::from(std::io::ErrorKind::NotFound))
            })
            .unwrap_err();
            assert!(!err.contains(" PATH"), "ssh is installed: {err}");
        }

        let mut files = vec![PathBuf::from("ssh://box/srv/app.rs")];
        let (rewritten, note) = connect_cli_with(&mut files, "off", |_, _| {
            Ok((
                PathBuf::from("/srv"),
                Some(PathBuf::from("/srv/app.rs")),
                Some("agent ok".into()),
            ))
        })
        .unwrap()
        .unwrap();
        assert_eq!(rewritten.path(), "/srv");
        assert_eq!(files, vec![PathBuf::from("/srv/app.rs")]);
        assert_eq!(note.as_deref(), Some("agent ok"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

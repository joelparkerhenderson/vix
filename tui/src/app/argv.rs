//! Running a menu command's program directly, without a shell (T569), and
//! naming it when it is not installed (T1002; rule 3 of
//! `spec/external-programs`).

use std::path::Path;

use super::{detach_from_tty, no_tty_prompts};

/// The error [`spawn_argv`] returns, inside an `io::Error` of kind
/// `NotFound`, when a local program could not be found at all (T1002): it
/// was not on `PATH` and starting it failed with `NotFound`. A missing
/// working directory also fails with `NotFound`, but then the program was
/// found, so it is not this error.
#[derive(Debug)]
pub(super) struct ProgramNotFound;

impl std::fmt::Display for ProgramNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("program not found")
    }
}

impl std::error::Error for ProgramNotFound {}

/// What to tell the user when `program` is not installed (T1002, rule 3 of
/// `spec/external-programs`): its name and, for the programs Vix's menus
/// run, where to get it.
pub(super) fn missing_program_message(program: &str) -> String {
    let name = std::path::Path::new(program)
        .file_stem()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(program);
    match name {
        "git" => t!("msg.git_not_installed").to_string(),
        "jj" => t!("msg.jj_not_installed").to_string(),
        "docker" | "podman" | "nerdctl" => t!("msg.oc_not_installed").to_string(),
        _ => t!("msg.program_not_installed", program = name).to_string(),
    }
}

/// Start `program` with `args` directly (no shell) in `dir`, its stdout and
/// stderr both feeding the returned pipe. The program is resolved against
/// `PATH` only. Used by [`App::run_argv_in`]. A local program that is not
/// found at all fails with [`ProgramNotFound`] inside the `io::Error`.
pub(super) fn spawn_argv(
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
    dir: &Path,
) -> std::io::Result<(std::process::Child, std::io::PipeReader)> {
    let (reader, writer) = std::io::pipe()?;
    let auth = crate::authority::current();
    let found = auth.which(program);
    // Only a local run can tell a missing program from a missing `ssh` or
    // engine in front of it.
    let unresolved_locally = found.is_none() && auth.is_local();
    let resolved = found.map_or_else(
        || std::ffi::OsString::from(program),
        std::path::PathBuf::into_os_string,
    );
    let mut spec = crate::authority::ProcessSpec::new(resolved)
        .args(args)
        .current_dir(dir);
    for (name, value) in env {
        spec = spec.env(name, value);
    }
    let mut command = auth.command(&no_tty_prompts(spec))?;
    detach_from_tty(&mut command);
    command
        .stdin(std::process::Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(e) if unresolved_locally && e.kind() == std::io::ErrorKind::NotFound => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                ProgramNotFound,
            ));
        }
        Err(e) => return Err(e),
    };
    // `command` still owns the write ends; drop it so the reader sees EOF when
    // the child exits.
    drop(command);
    Ok((child, reader))
}

#[cfg(test)]
mod tests {
    use super::missing_program_message;
    use crate::app::App;
    use crate::settings::Settings;

    /// T1002: a program that is not installed is named with how to get it;
    /// one that is installed but cannot start (here, a missing working
    /// directory) is still reported as a failed command.
    #[test]
    fn run_argv_names_a_missing_program_but_not_a_missing_directory() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_argv("vix-no-such-program-t1002", &["status"]);
        assert!(app.running_command.is_none(), "nothing was started");
        let want = t!(
            "msg.program_not_installed",
            program = "vix-no-such-program-t1002"
        )
        .to_string();
        let texts: Vec<&str> = app.messages.items.iter().map(|m| m.text.as_str()).collect();
        assert!(texts.contains(&want.as_str()), "{texts:?}");
        assert!(
            app.bottom_dock
                .lines
                .iter()
                .any(|l| l.contains("vix-no-such-program-t1002 ")),
            "the dock says it too: {:?}",
            app.bottom_dock.lines
        );

        let exe = std::env::current_exe().unwrap();
        let program = exe.to_str().unwrap();
        let gone = scratch.to_path_buf().join("no-such-directory");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_argv_in(&gone, program, &["--help"]);
        let texts: Vec<&str> = app.messages.items.iter().map(|m| m.text.as_str()).collect();
        assert!(
            !texts.iter().any(|t| t.contains("not installed")),
            "a found program in a missing directory is not called missing: {texts:?}"
        );
        assert!(!texts.is_empty(), "the failure is still reported");
    }

    /// T1002: the programs Vix's menus run have their own install hints.
    #[test]
    fn a_missing_menu_program_gets_its_install_hint() {
        assert_eq!(
            missing_program_message("git"),
            t!("msg.git_not_installed").to_string()
        );
        assert_eq!(
            missing_program_message("/usr/local/bin/git"),
            t!("msg.git_not_installed").to_string()
        );
        assert_eq!(
            missing_program_message("jj"),
            t!("msg.jj_not_installed").to_string()
        );
        for engine in ["docker", "podman", "nerdctl"] {
            assert_eq!(
                missing_program_message(engine),
                t!("msg.oc_not_installed").to_string()
            );
        }
        assert_eq!(
            missing_program_message("kubectl"),
            t!("msg.program_not_installed", program = "kubectl").to_string()
        );
        assert!(missing_program_message("kubectl").contains("kubectl"));
    }
}

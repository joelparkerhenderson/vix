//! Runs a rendered run-configuration plan under the real shell: a failed
//! step in a stage must stop its dependents, fail the whole plan and be named
//! on stderr (T817). POSIX runs a stage's steps together under `sh`; Windows
//! runs them in order under `cmd.exe`. Lives here, not in `src/`, because it
//! starts a child process.

use vix_tasks::run_config::{Shell, parse, plan};

/// The rendered plan for config `c`, which depends on a compound `g` of two
/// steps `a` (running `first`) and `b` (running `last`).
fn line(first: &str, last: &str, shell: Shell) -> String {
    let toml = format!(
        "[[config]]\nname=\"a\"\ncommand=\"{first}\"\n[[config]]\nname=\"b\"\ncommand=\"{last}\"\n\
         [[config]]\nname=\"g\"\ncompound=[\"a\",\"b\"]\n\
         [[config]]\nname=\"c\"\ncommand=\"echo DEP\"\nbefore=[\"g\"]\n"
    );
    let configs = parse(&toml).unwrap_or_else(|e| panic!("parse: {e}"));
    let p = plan(&configs, &[], "c").unwrap_or_else(|e| panic!("plan: {e}"));
    p.shell_command(shell)
}

/// `(success, stdout, stderr)` of a finished child.
fn outcome(out: &std::process::Output) -> (bool, String, String) {
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[cfg(unix)]
mod posix {
    use super::{Shell, line, outcome};

    fn run(first: &str, last: &str) -> (bool, String, String) {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(line(first, last, Shell::Posix))
            .output()
            .unwrap_or_else(|e| panic!("sh: {e}"));
        outcome(&out)
    }

    #[test]
    fn all_children_succeeding_runs_the_dependent() {
        let (ok, out, err) = run("true", "true");
        assert!(ok && out.contains("DEP"), "{out}{err}");
        assert!(!err.contains("failed"), "{err}");
    }

    #[test]
    fn a_failed_first_child_blocks_the_dependent_and_is_named() {
        let (ok, out, err) = run("exit 7", "true");
        assert!(!ok && !out.contains("DEP"));
        assert!(err.contains("vix: a failed (7): exit 7"), "{err}");
        assert!(!err.contains("vix: b failed"), "{err}");
    }

    #[test]
    fn a_failed_last_child_blocks_the_dependent_and_is_named() {
        let (ok, out, err) = run("true", "exit 7");
        assert!(!ok && !out.contains("DEP"));
        assert!(err.contains("vix: b failed (7): exit 7"), "{err}");
        assert!(!err.contains("vix: a failed"), "{err}");
    }

    #[test]
    fn a_step_cwd_does_not_change_where_the_dependent_runs() {
        let toml = "[[config]]\nname=\"a\"\ncommand=\"true\"\ncwd=\"/\"\n\
                    [[config]]\nname=\"c\"\ncommand=\"pwd\"\nbefore=[\"a\"]\n";
        let configs = vix_tasks::run_config::parse(toml).unwrap_or_else(|e| panic!("parse: {e}"));
        let p =
            vix_tasks::run_config::plan(&configs, &[], "c").unwrap_or_else(|e| panic!("plan: {e}"));
        let here = std::env::current_dir().unwrap_or_else(|e| panic!("cwd: {e}"));
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(p.shell_command(Shell::Posix))
            .current_dir(&here)
            .output()
            .unwrap_or_else(|e| panic!("sh: {e}"));
        let (ok, out, err) = outcome(&out);
        assert!(ok, "{err}");
        let printed = std::path::PathBuf::from(out.trim());
        let same = |p: &std::path::Path| p.canonicalize().ok();
        assert_eq!(same(&printed), same(&here), "{out}");
    }
}

/// The Windows renderer runs a stage's steps in order; a failure ends the
/// line before the dependent stage.
#[cfg(windows)]
mod cmd {
    use super::{Shell, line, outcome};
    use std::os::windows::process::CommandExt as _;

    fn run(first: &str, last: &str) -> (bool, String, String) {
        // `raw_arg`: cmd.exe reads its command line itself, not by the
        // MSVC argv rules `arg` quotes for.
        let out = std::process::Command::new("cmd")
            .raw_arg("/d /s /c \"")
            .raw_arg(line(first, last, Shell::Cmd))
            .raw_arg("\"")
            .output()
            .unwrap_or_else(|e| panic!("cmd: {e}"));
        outcome(&out)
    }

    #[test]
    fn all_children_succeeding_runs_the_dependent() {
        let (ok, out, err) = run("cmd /c exit 0", "cmd /c exit 0");
        assert!(ok && out.contains("DEP"), "{out}{err}");
        assert!(!err.contains("failed"), "{err}");
    }

    #[test]
    fn a_failed_first_child_stops_the_stage_and_the_dependent() {
        let (ok, out, err) = run("cmd /c exit 7", "echo SECOND");
        assert!(
            !ok && !out.contains("DEP") && !out.contains("SECOND"),
            "{out}"
        );
        assert!(err.contains("vix: a failed"), "{err}");
    }

    #[test]
    fn a_failed_last_child_blocks_the_dependent_and_is_named() {
        let (ok, out, err) = run("echo FIRST", "cmd /c exit 7");
        assert!(
            !ok && out.contains("FIRST") && !out.contains("DEP"),
            "{out}"
        );
        assert!(err.contains("vix: b failed"), "{err}");
    }
}

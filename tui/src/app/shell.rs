//! The platform shell Vix runs a task or command line in, and what its exit
//! code says about a program that is not installed (T1002; rule 3 of
//! `spec/external-programs`).

/// The message for a command that ended with `code`, when the code means a
/// program it runs could not be found: 127 from a POSIX shell, 9009 from
/// `cmd.exe` (T1002). The shell's own "not found" line is already in the
/// bottom dock; this says what it means and names the command.
pub(super) fn missing_program_hint(code: i32, label: &str) -> Option<String> {
    matches!(code, 127 | 9009)
        .then(|| t!("msg.command_not_found_exit", command = label, code = code).to_string())
}

/// Build a `Command` that runs `script` as one shell command line where
/// `auth` runs it: `sh -c script` on a POSIX side, `cmd /C script` on
/// Windows (T547). The side is the authority's, not this machine's (T716):
/// a Windows client's SSH workspace runs `sh` on its POSIX remote.
/// Mirrors `toggle_terminal`'s own interactive-shell choice, but for the
/// "run one command line, capture its output" shape `run_command_in`/
/// `spawn_ai_cli` both need instead of an interactive PTY session.
///
/// On Windows this is `.raw_arg(script)`, deliberately not the ordinary
/// `.arg(script)` used on every other platform: `script` already carries
/// its own `cmd.exe`-flavored quoting (`cmd_double_quote`'s `"…"` around a
/// redirected file path, `run_command_in`'s `( … )` grouping), and `.arg`'s
/// automatic Windows argument escaping — designed for a called program
/// that parses its own argv the standard (MSVC CRT / `CommandLineToArgvW`)
/// way — re-escapes embedded `"` characters as `\"` in the literal command
/// line text on the way in. `cmd.exe`'s own `/C` handling does not use
/// that parsing at all (it strips a pair of outer quotes only when there
/// is no *other* quote character anywhere inside them), so the `\"` that
/// `.arg` had just introduced left `cmd.exe` seeing extra literal quotes
/// it didn't expect and never successfully running the command. Found via
/// a real Windows CI run: three tests whose `script` contains an embedded
/// `"…"` (everything through `spawn_ai_cli`, which always quotes its
/// stdin-redirect target) still hung even once T547's earlier
/// stdin-inheritance fix landed, while every test whose `script` has no
/// embedded quotes had already been passing. `raw_arg` appends `script`
/// to the command line completely unescaped — safe here because it is
/// already exactly the text `cmd.exe` itself should parse, not user input
/// reaching this function unquoted.
#[cfg(feature = "tasks")]
pub(super) fn shell_command_for(posix: bool, script: &str) -> crate::authority::ProcessSpec {
    if posix {
        crate::authority::ProcessSpec::new("sh")
            .arg("-c")
            .arg(script)
    } else {
        crate::authority::ProcessSpec::new("cmd")
            .arg("/C")
            .raw_arg(script)
    }
}

#[cfg(feature = "tasks")]
pub(super) fn shell_command(
    auth: &dyn crate::authority::Authority,
    script: &str,
) -> crate::authority::ProcessSpec {
    shell_command_for(auth.shell_is_posix(), script)
}

#[cfg(test)]
mod tests {
    use super::missing_program_hint;

    #[test]
    fn only_the_shells_not_found_codes_get_the_hint() {
        for code in [127, 9009] {
            let hint = missing_program_hint(code, "frobnicate --all").unwrap();
            assert!(hint.contains("frobnicate --all"), "{hint}");
            assert!(hint.contains(&code.to_string()), "{hint}");
        }
        for code in [0, 1, 2, 126, 128, -1] {
            assert_eq!(missing_program_hint(code, "x"), None, "{code}");
        }
    }

    /// T1002: a task whose program is not installed ends with the hint, not
    /// the bare exit code.
    #[cfg(all(unix, feature = "tasks"))]
    #[test]
    fn a_task_whose_program_is_missing_says_so() {
        use crate::app::App;
        use crate::settings::Settings;
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        let root = scratch.to_path_buf();
        app.run_command_in(&root, "vix-no-such-program-t1002b --flag");
        for _ in 0..400 {
            app.poll_command();
            if app.running_command.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.running_command.is_none(), "the command finished");
        let want = missing_program_hint(127, "vix-no-such-program-t1002b --flag").unwrap();
        let texts: Vec<&str> = app.messages.items.iter().map(|m| m.text.as_str()).collect();
        assert!(texts.contains(&want.as_str()), "{texts:?}");
    }
}

//! The platform shell Vix runs a task or command line in, and what its exit
//! code says about a program that is not installed (T1002; rule 3 of
//! `spec/external-programs`).

/// The longest line of a command's output the bottom dock keeps (T1004,
/// rule 5 of `spec/external-programs`); the rest of that line is read and
/// dropped.
pub(super) const MAX_DOCK_LINE: usize = 64 << 10;

/// Hand each line of `reader` to `send`, without its line break, until the
/// output ends, a read fails or `send` returns `false`; `false` is returned
/// only in that last case. A line is decoded lossily, so output in another
/// encoding shows with U+FFFD in place of a bad byte instead of stopping the
/// stream (and leaving the command blocked on a full pipe). A line longer
/// than `max` bytes is cut there and ends in "…"; the rest of it is read and
/// dropped.
pub(super) fn for_each_line(
    reader: impl std::io::Read,
    max: usize,
    mut send: impl FnMut(String) -> bool,
) -> bool {
    for_each_raw_line(reader, max, |line, cut| {
        let mut text = String::from_utf8_lossy(&line).into_owned();
        if cut {
            text.push('…');
        }
        send(text)
    })
}

/// [`for_each_line`] as bytes: each line, without its break, and whether it
/// was cut at `max`.
pub(super) fn for_each_raw_line(
    reader: impl std::io::Read,
    max: usize,
    mut send: impl FnMut(Vec<u8>, bool) -> bool,
) -> bool {
    use std::io::BufRead as _;
    let mut reader = std::io::BufReader::new(reader);
    let limit = u64::try_from(max).unwrap_or(u64::MAX);
    loop {
        let mut line = Vec::new();
        match std::io::Read::take(&mut reader, limit).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return true,
            Ok(_) => {}
        }
        let mut cut = line.last() != Some(&b'\n') && line.len() >= max;
        if cut
            && reader
                .fill_buf()
                .is_ok_and(|buf| buf.first() == Some(&b'\n'))
        {
            // Exactly `max` bytes, then the break: nothing was cut.
            reader.consume(1);
            cut = false;
        }
        if cut && !skip_rest_of_line(&mut reader) {
            return true;
        }
        while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
            line.pop();
        }
        if !send(line, cut) {
            return false;
        }
    }
}

/// Read and drop the rest of the current line; `false` when the read fails.
fn skip_rest_of_line(reader: &mut impl std::io::BufRead) -> bool {
    loop {
        let (used, done) = match reader.fill_buf() {
            Ok([]) => return true,
            Ok(buf) => match buf.iter().position(|b| *b == b'\n') {
                Some(at) => (at.checked_add(1).unwrap_or(at), true),
                None => (buf.len(), false),
            },
            Err(_) => return false,
        };
        reader.consume(used);
        if done {
            return true;
        }
    }
}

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
    use super::{for_each_line, missing_program_hint};

    fn lines(input: &[u8], max: usize) -> Vec<String> {
        let mut out = Vec::new();
        assert!(for_each_line(input, max, |l| {
            out.push(l);
            true
        }));
        out
    }

    /// T1004: line breaks are dropped, a bad byte becomes U+FFFD and the
    /// stream goes on, a long line is cut with "…" and its rest skipped.
    #[test]
    fn output_lines_are_lossy_and_capped() {
        assert_eq!(lines(b"a\nb\r\nlast", 64), ["a", "b", "last"]);
        assert_eq!(lines(b"x\xffy\nz\n", 64), ["x\u{fffd}y", "z"]);
        let long = format!("{}\nnext\n", "0123456789".repeat(10));
        assert_eq!(lines(long.as_bytes(), 10), ["0123456789…", "next"]);
        assert_eq!(
            lines(b"0123456789\nx\n", 10),
            ["0123456789", "x"],
            "exactly the cap is not cut"
        );
        assert_eq!(
            lines(b"01234567890\nx\n", 10),
            ["0123456789…", "x"],
            "one byte more is"
        );
        assert_eq!(lines(b"", 10), Vec::<String>::new());
        let mut seen = 0;
        assert!(!for_each_line(&b"1\n2\n3\n"[..], 64, |_| {
            seen += 1;
            seen < 2
        }));
        assert_eq!(seen, 2, "stops when send says so");
    }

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

    /// T1004: output that is not UTF-8 no longer stops the dock reading,
    /// so a command that prints more after it still finishes.
    #[cfg(all(unix, feature = "tasks"))]
    #[test]
    fn a_command_with_non_utf8_output_still_finishes() {
        use crate::app::App;
        use crate::settings::Settings;
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        let root = scratch.to_path_buf();
        // One 200 KB line after the bad one: more than a pipe holds, so the old
        // reader, which stopped at the bad byte, left this command blocked.
        app.run_command_in(
            &root,
            "printf 'a\\377b\\n'; head -c 200000 /dev/zero | tr '\\0' x",
        );
        for _ in 0..400 {
            app.poll_command();
            if app.running_command.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.running_command.is_none(), "the command finished");
        assert!(
            app.bottom_dock.lines.iter().any(|l| l == "a\u{fffd}b"),
            "the bad byte is shown as U+FFFD: {:?}",
            app.bottom_dock
                .lines
                .iter()
                .map(|l| l.chars().take(20).collect::<String>())
                .collect::<Vec<_>>()
        );
        assert!(
            app.bottom_dock
                .lines
                .iter()
                .any(|l| l.ends_with('…') && l.len() <= super::MAX_DOCK_LINE + 3),
            "the long line is cut"
        );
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

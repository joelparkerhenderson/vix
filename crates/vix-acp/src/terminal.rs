//! A command an ACP agent asked to run (the `terminal/*` methods).
//!
//! This is the second place the crate starts a process (the first is
//! [`crate::process`]). The caller must have established that the workspace is
//! trusted **and** that the user approved this exact command line: nothing in
//! this module asks. There is no shell (`argv` only), no stdin, and the output
//! of stdout and stderr is merged into one buffer capped at a byte limit, so a
//! chatty command cannot grow memory without bound.
//!
//! Dropping a [`Terminal`] kills and reaps the command.
//!
//! Owning spec: `crates/vix-acp/spec/index.md`.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::client::TerminalExit;

/// The most output bytes a terminal keeps when the agent names no limit (1 MiB).
pub const DEFAULT_OUTPUT_LIMIT: usize = 1024 * 1024;

/// The most output bytes a terminal keeps whatever the agent asks for (8 MiB).
pub const MAX_OUTPUT_LIMIT: usize = 8 * 1024 * 1024;

/// How long after the command exits its exit is held back while its output
/// pipes are still open. Normally both close the moment it exits and the exit
/// is reported as soon as the reader threads have read the last bytes, however
/// late a loaded machine runs them; only a command that leaves a background
/// process holding its stdout or stderr waits this long.
pub const DRAIN_GRACE: Duration = Duration::from_secs(5);

/// The output captured so far.
#[derive(Default)]
struct Captured {
    /// The newest bytes, at most `limit` of them.
    bytes: Vec<u8>,
    /// Whether older bytes were dropped to stay under `limit`.
    truncated: bool,
    /// How many chunks have arrived, so a viewer can skip unchanged output.
    chunks: u64,
    /// How many of the output pipes are still being read (2 while the command
    /// runs, 0 once both have reached their end).
    open: u8,
}

/// A running (or finished) agent command.
pub struct Terminal {
    /// The command, kept to poll, kill and reap it.
    child: Child,
    /// Shared with the two reader threads.
    captured: Arc<Mutex<Captured>>,
    /// The exit status and when it was first seen, before the output is
    /// known to be complete.
    ended: Option<(TerminalExit, Instant)>,
    /// Set once the command has exited and its output has been read to the
    /// end (or [`DRAIN_GRACE`] passed): what `try_exit` reports.
    exit: Option<TerminalExit>,
}

/// Append `chunk` to `cap`, dropping the oldest bytes beyond `limit`.
fn push_capped(cap: &Mutex<Captured>, chunk: &[u8], limit: usize) {
    let Ok(mut c) = cap.lock() else {
        return;
    };
    c.bytes.extend_from_slice(chunk);
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "RCA-EXC-2: one step per chunk read from a process in one session, so a u64 cannot overflow"
    )]
    {
        c.chunks += 1;
    }
    if let Some(excess) = c.bytes.len().checked_sub(limit).filter(|e| *e > 0) {
        c.bytes.drain(..excess);
        c.truncated = true;
    }
}

/// Read `src` to its end into `cap` on a detached thread, then count the
/// pipe as closed.
fn pump(mut src: impl Read + Send + 'static, cap: Arc<Mutex<Captured>>, limit: usize) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match src.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    #[expect(
                        clippy::indexing_slicing,
                        reason = "RCA-EXC-2: read returns at most the buffer length, so n is at most buf.len()"
                    )]
                    let received = &buf[..n];
                    push_capped(&cap, received, limit);
                }
            }
        }
        if let Ok(mut c) = cap.lock() {
            c.open = c.open.saturating_sub(1);
        }
    });
}

/// Environment variable prefixes that inject code into a program as it starts
/// (the dynamic loader's `LD_*` and `DYLD_*` hooks, and Bash's exported
/// `BASH_FUNC_*` functions); an ACP agent may never set them.
const DENIED_ENV_PREFIXES: &[&str] = &["LD_", "DYLD_", "BASH_FUNC_"];

/// Exact environment variable names (matched ASCII case-insensitively) that
/// make a shell or language runtime load and run extra code at startup, before
/// the approved command itself; an ACP agent may never set them. Ordinary
/// variables (`PATH`, `EDITOR`, proxies, …) are allowed: the approval prompt
/// shows every override, so the user decides on those.
const DENIED_ENV_NAMES: &[&str] = &[
    "BASH_ENV",
    "ENV",
    "ZDOTDIR",
    "SHELLOPTS",
    "BASHOPTS",
    "PYTHONSTARTUP",
    "NODE_OPTIONS",
    "PERL5OPT",
    "RUBYOPT",
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "JDK_JAVA_OPTIONS",
];

/// Whether an ACP agent is allowed to set the environment variable `name` on
/// a `terminal/create` command. Rejects empty or malformed names (containing
/// `=` or NUL) and loader/startup injection hooks: `LD_*`, `DYLD_*`,
/// `BASH_FUNC_*`, and the shell and runtime startup variables in
/// `DENIED_ENV_NAMES` (`BASH_ENV`, `NODE_OPTIONS`, …). Everything else,
/// `PATH` included, is left to the user's approval.
#[must_use]
pub fn is_safe_env_name(name: &str) -> bool {
    if name.is_empty() || name.contains('=') || name.contains('\0') {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    if DENIED_ENV_PREFIXES.iter().any(|p| upper.starts_with(p)) {
        return false;
    }
    !DENIED_ENV_NAMES.contains(&upper.as_str())
}

impl Terminal {
    /// Start `argv` (program then arguments, no shell) in `cwd` with the extra
    /// environment `env`. `output_limit` bytes of output are kept (clamped to
    /// [`MAX_OUTPUT_LIMIT`]; `None` means [`DEFAULT_OUTPUT_LIMIT`]).
    ///
    /// # Errors
    /// An empty `argv`, an unsafe environment variable name (see
    /// [`is_safe_env_name`]), or the OS refusing to start the program.
    pub fn spawn(
        argv: &[String],
        cwd: &Path,
        env: &[(String, String)],
        output_limit: Option<u64>,
    ) -> io::Result<Self> {
        let (exe, rest) = argv
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
        for (k, v) in env {
            if !is_safe_env_name(k) || v.contains('\0') {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("unsafe environment variable: {k}"),
                ));
            }
        }
        let limit = output_limit
            .map_or(DEFAULT_OUTPUT_LIMIT, |l| {
                usize::try_from(l).unwrap_or(MAX_OUTPUT_LIMIT)
            })
            .min(MAX_OUTPUT_LIMIT);
        let mut child = Command::new(exe)
            .args(rest)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let captured = Arc::new(Mutex::new(Captured {
            open: u8::from(out.is_some()).saturating_add(u8::from(err.is_some())),
            ..Captured::default()
        }));
        if let Some(out) = out {
            pump(out, Arc::clone(&captured), limit);
        }
        if let Some(err) = err {
            pump(err, Arc::clone(&captured), limit);
        }
        Ok(Self {
            child,
            captured,
            ended: None,
            exit: None,
        })
    }

    /// The output kept so far and whether older output was dropped. A cut that
    /// lands inside a UTF-8 character is moved forward to the next boundary.
    #[must_use]
    pub fn output(&self) -> (String, bool) {
        let Ok(c) = self.captured.lock() else {
            return (String::new(), false);
        };
        let mut start = 0;
        if c.truncated {
            // 0b10xx_xxxx is a continuation byte: never begin on one.
            while c.bytes.get(start).is_some_and(|b| b & 0xC0 == 0x80) {
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "RCA-EXC-2: get(start) returned a byte, so start is below the length"
                )]
                {
                    start += 1;
                }
            }
        }
        (
            String::from_utf8_lossy(c.bytes.get(start..).map_or(&[][..], |t| t)).into_owned(),
            c.truncated,
        )
    }

    /// A counter that changes whenever new output arrives, so a display can
    /// skip copying [`Terminal::output`] when nothing is new.
    #[must_use]
    pub fn output_generation(&self) -> u64 {
        self.captured.lock().map_or(0, |c| c.chunks)
    }

    /// How the command ended, or `None` while it still runs or its output is
    /// still being read: once this is `Some`, [`Terminal::output`] holds all
    /// of it. (A command that leaves a background process holding its output
    /// open is reported [`DRAIN_GRACE`] after it exits.)
    pub fn try_exit(&mut self) -> Option<TerminalExit> {
        if self.exit.is_none() {
            if self.ended.is_none()
                && let Ok(Some(status)) = self.child.try_wait()
            {
                self.ended = Some((exit_of(status), Instant::now()));
            }
            if let Some((exit, at)) = &self.ended
                && (self.drained() || at.elapsed() >= DRAIN_GRACE)
            {
                self.exit = Some(exit.clone());
            }
        }
        self.exit.clone()
    }

    /// Whether both output pipes have been read to their end (a poisoned
    /// capture lock counts as done: its output is lost either way).
    fn drained(&self) -> bool {
        !matches!(self.captured.lock(), Ok(c) if c.open > 0)
    }

    /// Kill the command (the terminal and its output stay readable).
    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }
}

/// Translate an OS exit status.
fn exit_of(status: std::process::ExitStatus) -> TerminalExit {
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(|n| format!("SIG{n}"))
    };
    #[cfg(not(unix))]
    let signal = None;
    TerminalExit {
        code: status.code().and_then(|c| u32::try_from(c).ok()),
        signal,
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(ToString::to_string).collect()
    }

    fn wait(t: &mut Terminal) -> TerminalExit {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // No pause for the reader threads: an exit is reported only once
            // they have read the output to its end.
            if let Some(e) = t.try_exit() {
                return e;
            }
            assert!(Instant::now() < deadline, "the command never exited");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn captures_output_and_exit_code_without_a_shell() {
        let dir = std::env::temp_dir();
        let mut t = Terminal::spawn(&argv(&["echo", "a;b $HOME"]), &dir, &[], None).unwrap();
        let exit = wait(&mut t);
        assert_eq!(exit.code, Some(0));
        // No shell: the metacharacters arrive as plain text.
        assert_eq!(t.output(), ("a;b $HOME\n".to_string(), false));
    }

    #[test]
    fn passes_the_environment_and_merges_stderr() {
        let dir = std::env::temp_dir();
        let env = [("VIX_T635".to_string(), "yes".to_string())];
        let mut t = Terminal::spawn(
            &argv(&["sh", "-c", "echo $VIX_T635; echo oops >&2; exit 3"]),
            &dir,
            &env,
            None,
        )
        .unwrap();
        assert_eq!(wait(&mut t).code, Some(3));
        let (out, _) = t.output();
        assert!(out.contains("yes") && out.contains("oops"), "{out}");
    }

    #[test]
    fn output_is_capped_keeping_the_newest_bytes() {
        let dir = std::env::temp_dir();
        let mut t = Terminal::spawn(
            &argv(&["sh", "-c", "printf 0123456789abcdefghij"]),
            &dir,
            &[],
            Some(5),
        )
        .unwrap();
        wait(&mut t);
        assert_eq!(t.output(), ("fghij".to_string(), true));
        assert!(t.output_generation() > 0, "output bumps the generation");
    }

    #[test]
    fn kill_ends_a_long_command_with_a_signal() {
        let dir = std::env::temp_dir();
        let mut t = Terminal::spawn(&argv(&["sleep", "30"]), &dir, &[], None).unwrap();
        assert!(t.try_exit().is_none());
        t.kill();
        let exit = wait(&mut t);
        assert!(exit.signal.is_some() || exit.code != Some(0), "{exit:?}");
    }

    #[test]
    fn a_missing_program_or_empty_command_is_an_error() {
        let dir = std::env::temp_dir();
        assert!(Terminal::spawn(&[], &dir, &[], None).is_err());
        assert!(Terminal::spawn(&argv(&["/nonexistent/vix-t635"]), &dir, &[], None).is_err());
    }

    #[test]
    fn unsafe_env_vars_are_rejected() {
        for bad in [
            "",
            "A=B",
            "NUL\0",
            "LD_PRELOAD",
            "ld_library_path",
            "DYLD_INSERT_LIBRARIES",
            "BASH_FUNC_ls%%",
            "BASH_ENV",
            "ENV",
            "ZDOTDIR",
            "PYTHONSTARTUP",
            "NODE_OPTIONS",
            "perl5opt",
            "RUBYOPT",
            "JAVA_TOOL_OPTIONS",
        ] {
            assert!(!is_safe_env_name(bad), "should reject {bad}");
        }
        // Ordinary variables an agent legitimately sets stay allowed; the
        // approval prompt shows them to the user.
        for good in [
            "VIX_T635",
            "CARGO_TERM_COLOR",
            "PATH",
            "HOME",
            "RUST_LOG",
            "EDITOR",
            "HTTPS_PROXY",
            "ENVIRONMENT",
            "LD",
        ] {
            assert!(is_safe_env_name(good), "should allow {good}");
        }

        let dir = std::env::temp_dir();
        let err = Terminal::spawn(
            &argv(&["true"]),
            &dir,
            &[("LD_PRELOAD".to_string(), "/tmp/evil.so".to_string())],
            None,
        )
        .err()
        .expect("LD_PRELOAD must be refused");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn truncated_multibyte_utf8_skips_leading_continuation_bytes() {
        let dir = std::env::temp_dir();
        // Each 'é' is 2 bytes (0xC3 0xA9); a 5-byte cap cuts mid-character.
        let mut t =
            Terminal::spawn(&argv(&["sh", "-c", "printf 'éééééé'"]), &dir, &[], Some(5)).unwrap();
        wait(&mut t);
        let (text, truncated) = t.output();
        assert!(truncated);
        assert_eq!(text, "éé");
    }

    #[test]
    fn the_exit_waits_for_the_output_and_a_held_pipe_only_for_the_grace() {
        let dir = std::env::temp_dir();
        // Many small writes just before exiting: every byte is there the
        // moment the exit is reported, on any machine load.
        let mut t = Terminal::spawn(
            &argv(&[
                "sh",
                "-c",
                "i=0; while [ $i -lt 200 ]; do echo line$i; i=$((i+1)); done",
            ]),
            &dir,
            &[],
            None,
        )
        .unwrap();
        wait(&mut t);
        assert!(t.output().0.ends_with("line199\n"), "{:?}", t.output());
        // A background child keeps the pipes open past the command's exit:
        // the exit is held back for the grace, then reported anyway.
        let mut t = Terminal::spawn(
            &argv(&["sh", "-c", "sleep 20 & echo started"]),
            &dir,
            &[],
            None,
        )
        .unwrap();
        let deadline = Instant::now() + DRAIN_GRACE + Duration::from_secs(20);
        let exit = loop {
            if let Some(e) = t.try_exit() {
                break e;
            }
            assert!(Instant::now() < deadline, "the exit was never reported");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(exit.code, Some(0));
        let (_, seen) = t.ended.clone().unwrap();
        assert!(seen.elapsed() >= DRAIN_GRACE, "reported before the grace");
        assert!(t.output().0.contains("started"));
    }

    #[test]
    fn poisoned_capture_lock_is_tolerated_without_panicking() {
        let cap = Arc::new(Mutex::new(Captured::default()));
        let clone = Arc::clone(&cap);
        let _ = std::thread::spawn(move || {
            let _g = clone.lock().unwrap();
            panic!("poison capture mutex");
        })
        .join();
        // `push_capped` returns quietly when the mutex is poisoned.
        push_capped(&cap, b"hello", 16);
        let dir = std::env::temp_dir();
        let mut t = Terminal::spawn(&argv(&["true"]), &dir, &[], None).unwrap();
        wait(&mut t);
        t.captured = cap;
        assert_eq!(t.output(), (String::new(), false));
    }
}

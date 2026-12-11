//! API-key resolution for HTTP AI providers — the same two-step waterfall
//! `vix-db`'s `secret` module uses for database passwords (see
//! `crates/vix-db/src/secret.rs`), generalized from one saved connection to
//! one provider name: a configured command's stdout first, then the OS
//! keyring. There is no third, interactive-prompt step here (unlike a DB
//! connection, an AI request has no natural place to pause and ask) — a
//! request that needs a key and finds none simply fails with a clear reason
//! instead.
//!
//! Keys are never logged or stored by Vix itself; this module only reads them
//! at request time. See `crates/vix-ai-core/spec/index.md`.

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a key command or `secret-tool` may take (T1003, rule 4 of
/// `spec/external-programs`): long enough to answer a passphrase prompt
/// that `pass` or `op` opens, then it is stopped.
const TIMEOUT: Duration = Duration::from_secs(120);

/// The most of its output read (T1004, rule 5): a key is short.
const MAX_OUTPUT: u64 = 64 << 10;

/// The keyring service name under which Vix stores AI provider API keys.
const SERVICE: &str = "vix-ai";

/// Run `program` with `args`, returning its trimmed stdout on a zero exit,
/// or `None` on any failure (missing program, non-zero exit, unreadable
/// output, past [`TIMEOUT`], more than [`MAX_OUTPUT`]).
fn run(program: &str, args: &[&str]) -> Option<String> {
    run_bounded(program, args, TIMEOUT, MAX_OUTPUT)
}

/// [`run`] with its deadline and output cap. Past the deadline the program
/// is stopped; past the cap the pipe is closed, so it ends.
fn run_bounded(program: &str, args: &[&str], timeout: Duration, cap: u64) -> Option<String> {
    let deadline = Instant::now().checked_add(timeout)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut pipe = stdout?;
        let mut buf = Vec::new();
        (&mut pipe).take(cap).read_to_end(&mut buf).ok()?;
        let mut one = [0u8; 1];
        // Over the cap the pipe is dropped here, so the writer ends.
        (pipe.read(&mut one).ok()? == 0).then_some(buf)
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let stdout = reader.join().ok().flatten()?;
    if !status.success() {
        return None;
    }
    // Lossy decode: a key with invalid UTF-8 is not a usable key anyway, and
    // trimming drops the trailing newline most commands print.
    let text = String::from_utf8_lossy(&stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// Read `provider`'s key from the OS keyring, or `None` when it is absent or
/// the platform has no supported keyring. On macOS this uses the native
/// Security framework, on Windows the native Credential Manager (no secret on
/// the process argument list either way); on Linux it runs `secret-tool
/// lookup`. (Run H, T548: Windows support added — the `keyring` crate already
/// had it, just not enabled.)
///
/// On macOS and Windows the entry comes from `keyring-core`'s process-default
/// store, which the App shell installs once at startup (T790,
/// `vix::use_system_keyring`). A process that never installs one (the test
/// suite above all) gets `None` here without touching the OS keyring.
#[must_use]
pub fn keyring_get(provider: &str) -> Option<String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        keyring_core::Entry::new(SERVICE, provider)
            .ok()?
            .get_password()
            .ok()
            .filter(|key| !key.is_empty())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        run(
            "secret-tool",
            &["lookup", "service", SERVICE, "account", provider],
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = provider;
        None
    }
}

/// Resolve `provider`'s API key non-interactively: try `api_key_command`
/// (any command that prints the key to stdout — `pass`, `op read`, a
/// wrapper script; run via `sh -c`, same as `vix-db`'s `password_command`),
/// then the OS keyring. `None` means neither source produced one.
#[must_use]
pub fn resolve(provider: &str, api_key_command: &str) -> Option<String> {
    let command = api_key_command.trim();
    // A failing or empty command falls through to the keyring instead of
    // aborting, so a misconfigured command does not hide a stored key.
    if !command.is_empty()
        && let Some(key) = run("sh", &["-c", command]).filter(|key| !key.is_empty())
    {
        return Some(key);
    }
    keyring_get(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_skips_an_empty_command_and_falls_through_to_the_keyring() {
        // No command and (very likely) no keyring entry for this name in a
        // test environment.
        assert_eq!(resolve("vix-ai-core-test-provider-no-such-entry", ""), None);
    }

    #[test]
    fn api_key_command_stdout_is_used_and_trimmed() {
        assert_eq!(
            resolve("anthropic", "printf '  sk-ant-test\\n'"),
            Some("sk-ant-test".to_string())
        );
    }

    /// T1003, T1004: a key command that hangs is stopped at the deadline, and
    /// one that floods its output at the cap.
    #[cfg(unix)]
    #[test]
    fn a_hanging_or_flooding_key_command_is_stopped() {
        let start = Instant::now();
        assert_eq!(
            run_bounded(
                "sh",
                &["-c", "exec sleep 30"],
                Duration::from_millis(200),
                100
            ),
            None
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the deadline"
        );
        let start = Instant::now();
        assert_eq!(
            run_bounded("sh", &["-c", "exec yes"], Duration::from_secs(30), 1000),
            None
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the cap"
        );
        assert_eq!(
            run_bounded(
                "sh",
                &["-c", "printf 'sk-1\\n'"],
                Duration::from_secs(30),
                5
            )
            .as_deref(),
            Some("sk-1")
        );
    }

    #[test]
    fn a_failing_command_falls_through_rather_than_short_circuiting() {
        // `false` always exits non-zero and prints nothing; resolve should
        // fall through to the keyring lookup (which also finds nothing here)
        // rather than treating a non-zero exit as the key itself.
        assert_eq!(
            resolve("vix-ai-core-test-provider-no-such-entry", "false"),
            None
        );
    }
}

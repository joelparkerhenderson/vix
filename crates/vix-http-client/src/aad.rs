//! `{{$aadToken}}`: an Azure AD access token from the Azure CLI.
//!
//! The token is fetched by running `az account get-access-token` with an `argv`
//! array (never a shell, so a crafted `.http` file cannot inject a command).
//! It is held in memory only: never cached, logged or written to disk, and
//! errors deliberately carry nothing the CLI printed.
//!
//! Called by [`crate::rest`] when expanding `{{$aadToken ...}}` in a request.
//! Owning spec: `crates/vix-http-client/spec/index.md`.

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `az` may take before it is stopped (T1003, rule 4 of
/// `spec/external-programs`); getting a token is usually a second or two.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The most of `az`'s output read (T1004, rule 5): a token is a few
/// kilobytes.
const MAX_OUTPUT: u64 = 64 << 10;

/// Why a token could not be acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AadError {
    /// The `az` program is not installed (or not on `PATH`).
    CliMissing,
    /// An argument is not a plausible resource or tenant id.
    BadArgument,
    /// `az` ran but produced no token (not signed in, unknown resource).
    Failed,
}

impl std::fmt::Display for AadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CliMissing => "the Azure CLI (az) is not installed",
            Self::BadArgument => "bad $aadToken argument",
            Self::Failed => "the Azure CLI could not get a token",
        })
    }
}

impl std::error::Error for AadError {}

/// Used when `{{$aadToken}}` names no resource.
pub const DEFAULT_RESOURCE: &str = "https://management.azure.com/";

/// The Azure CLI's program name (Windows installs a `.cmd` shim).
const AZ: &str = if cfg!(windows) { "az.cmd" } else { "az" };

/// Acquire a token. `args` are the words after `$aadToken`: an optional
/// resource (a URL or app id), an optional `tenantid:<id>`; the VS Code
/// `new` keyword is accepted and ignored (nothing is cached).
///
/// # Errors
/// An [`AadError`].
pub fn token(args: &[&str]) -> Result<String, AadError> {
    token_with(AZ, args)
}

/// [`token`] with an explicit program, so tests need not have `az`.
///
/// # Errors
/// An [`AadError`].
pub fn token_with(program: &str, args: &[&str]) -> Result<String, AadError> {
    let command_line = build_args(args)?;
    let stdout = run_bounded(program, &command_line, TIMEOUT, MAX_OUTPUT)?;
    // `--output tsv --query accessToken` prints the bare token plus a newline.
    let token = String::from_utf8_lossy(&stdout).trim().to_string();
    if token.is_empty() {
        Err(AadError::Failed)
    } else {
        Ok(token)
    }
}

/// Run `program` with `command_line` and return its stdout, stopping it after
/// `timeout` and refusing more than `cap` bytes of output (past it the pipe
/// is closed, so the CLI gets a broken pipe and ends). A timeout, too much
/// output or a non-zero exit is [`AadError::Failed`].
fn run_bounded(
    program: &str,
    command_line: &[String],
    timeout: Duration,
    cap: u64,
) -> Result<Vec<u8>, AadError> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or(AadError::Failed)?;
    let mut child = Command::new(program)
        .args(command_line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // Discarded on purpose: `az` can print account details or hints that
        // must never leak into an error shown in the UI.
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            // Distinguishing "not installed" lets the UI suggest installing
            // `az`; every other spawn failure collapses to `Failed`.
            if e.kind() == std::io::ErrorKind::NotFound {
                AadError::CliMissing
            } else {
                AadError::Failed
            }
        })?;
    let stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let Some(mut pipe) = stdout else {
            return (buf, false);
        };
        let _ = (&mut pipe).take(cap).read_to_end(&mut buf);
        let mut one = [0u8; 1];
        // Over the cap, the pipe is closed here (dropped), so a CLI still
        // writing gets a broken pipe and ends instead of running on.
        let more = pipe.read(&mut one).is_ok_and(|n| n > 0);
        (buf, more)
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            // Past the deadline, or the child cannot be waited on: stop it.
            // The reader ends when the pipe closes with the child.
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AadError::Failed);
            }
        }
    };
    let (stdout, too_much) = reader.join().map_err(|_| AadError::Failed)?;
    if !status.success() || too_much {
        return Err(AadError::Failed);
    }
    Ok(stdout)
}

/// The `az` argument vector for `args`. Each user-supplied word is validated
/// by [`checked`] so it can only ever be a value, never an extra option.
fn build_args(args: &[&str]) -> Result<Vec<String>, AadError> {
    let mut resource = DEFAULT_RESOURCE.to_string();
    let mut tenant = None;
    for a in args {
        if *a == "new" {
            continue;
        }
        if let Some(t) = a.strip_prefix("tenantid:") {
            tenant = Some(checked(t)?);
        } else {
            resource = checked(a)?;
        }
    }
    let mut command_line: Vec<String> = ["account", "get-access-token", "--resource"]
        .map(String::from)
        .into();
    command_line.push(resource);
    if let Some(t) = tenant {
        command_line.push("--tenant".into());
        command_line.push(t);
    }
    command_line.extend(["--query", "accessToken", "--output", "tsv"].map(String::from));
    Ok(command_line)
}

/// `s` if it is a plain id/URL: no leading `-` (an option), no whitespace.
/// The allowed set (`alphanumerics` and `-._:/@`) covers URLs, GUIDs and
/// `api://` ids but rejects shell metacharacters as defence in depth, even
/// though no shell is involved.
fn checked(s: &str) -> Result<String, AadError> {
    let ok = !s.is_empty()
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:/@".contains(c));
    if ok {
        Ok(s.to_string())
    } else {
        Err(AadError::BadArgument)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_an_argv_not_a_shell_line() {
        let command_line =
            build_args(&["new", "https://vault.azure.net", "tenantid:abc-123"]).unwrap();
        assert_eq!(
            command_line,
            [
                "account",
                "get-access-token",
                "--resource",
                "https://vault.azure.net",
                "--tenant",
                "abc-123",
                "--query",
                "accessToken",
                "--output",
                "tsv"
            ]
        );
        assert_eq!(build_args(&[]).unwrap()[3], DEFAULT_RESOURCE);
    }

    #[test]
    fn refuses_option_like_or_shell_looking_arguments() {
        for bad in ["--help", "a b", "x;rm", "$(id)", "tenantid:-x", ""] {
            assert_eq!(build_args(&[bad]), Err(AadError::BadArgument), "{bad}");
        }
    }

    #[test]
    fn a_missing_cli_is_reported_as_such() {
        assert_eq!(
            token_with("vix-no-such-az-program", &[]),
            Err(AadError::CliMissing)
        );
    }

    #[cfg(unix)]
    #[test]
    fn failure_and_success_never_echo_cli_output() {
        // `false` exits non-zero; `echo` stands in for a signed-in CLI.
        assert_eq!(token_with("false", &[]), Err(AadError::Failed));
        assert_eq!(
            token_with("echo", &[]).unwrap().split(' ').next(),
            Some("account")
        );
    }
}

#[cfg(test)]
mod cov_tests {
    use super::*;

    #[test]
    fn errors_have_distinct_messages() {
        let msgs = [
            AadError::CliMissing.to_string(),
            AadError::BadArgument.to_string(),
            AadError::Failed.to_string(),
        ];
        assert!(msgs[0].contains("not installed"));
        assert!(msgs[1].contains("$aadToken"));
        assert_ne!(msgs[0], msgs[2]);
    }

    #[test]
    fn options_and_odd_characters_are_rejected_as_arguments() {
        for bad in ["--resource", "a b", "x;y", "", "tenantid:-x"] {
            assert_eq!(build_args(&[bad]), Err(AadError::BadArgument), "{bad:?}");
        }
        assert!(build_args(&["api://abc-123/.default"]).is_ok());
    }

    /// T1003, T1004: a CLI that never ends is stopped at the deadline, and
    /// one that prints without end at the cap, both well before the test's
    /// own patience runs out.
    #[cfg(unix)]
    #[test]
    fn a_hanging_or_flooding_cli_is_stopped() {
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let start = Instant::now();
        assert_eq!(
            run_bounded(
                "sleep",
                &args(&["30"]),
                Duration::from_millis(200),
                MAX_OUTPUT
            ),
            Err(AadError::Failed)
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the deadline"
        );
        let start = Instant::now();
        assert_eq!(
            run_bounded("yes", &[], Duration::from_secs(30), 1000),
            Err(AadError::Failed)
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the cap"
        );
        assert_eq!(
            run_bounded("printf", &args(&["abc"]), Duration::from_secs(30), 3),
            Ok(b"abc".to_vec())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cli_that_prints_nothing_or_cannot_run_is_a_failure() {
        // `true` succeeds but prints no token.
        assert_eq!(token_with("true", &[]), Err(AadError::Failed));
        // A directory is not an executable: a spawn error that is not "not found".
        assert_eq!(token_with("/", &[]), Err(AadError::Failed));
        assert_eq!(
            token_with("/definitely/missing/az", &[]),
            Err(AadError::CliMissing)
        );
    }
}

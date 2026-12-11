//! The process-spawning half of the Prettier integration (T683), behind the
//! `process` feature so a minimal build never starts a child process.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::prettier::PrettierError;

/// Run `binary --stdin-filepath <file>` on `input` and return the formatted
/// text. The working directory is `file`'s directory so config lookup
/// matches what the user gets on the command line.
///
/// # Errors
/// [`PrettierError::BadTimeout`] if `timeout` is too long to become a deadline
/// (nothing is spawned), [`PrettierError::Io`] if it cannot be spawned,
/// [`PrettierError::TimedOut`] after `timeout`, [`PrettierError::Failed`] on a non-zero exit, and
/// [`PrettierError::BadOutput`] if the output is not UTF-8.
pub fn format(
    binary: &Path,
    file: &Path,
    input: &str,
    timeout: Duration,
) -> Result<String, PrettierError> {
    // T1004: formatted text tracks its input, so twice the input, and never
    // less than 64 MiB; the error text is only ever shown, so 64 KiB.
    let out_cap = u64::try_from(input.len())
        .ok()
        .and_then(|n| n.checked_mul(2))
        .map_or(u64::MAX, |n| n.max(MIN_OUTPUT_CAP));
    format_capped(binary, file, input, timeout, out_cap, STDERR_CAP)
}

/// The least [`format`] reads of Prettier's output (T1004).
const MIN_OUTPUT_CAP: u64 = 64 << 20;

/// What [`format`] keeps of Prettier's error text (T1004).
const STDERR_CAP: u64 = 64 << 10;

/// Read `pipe` up to `cap` bytes, then read and drop the rest so the writer
/// is never blocked on a full pipe. Whether there was more is returned
/// beside the bytes kept.
fn read_capped(pipe: Option<impl Read>, cap: u64) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return (buf, false);
    };
    let _ = (&mut pipe).take(cap).read_to_end(&mut buf);
    let mut one = [0u8; 1];
    let more = pipe.read(&mut one).is_ok_and(|n| n > 0);
    if more {
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    }
    (buf, more)
}

/// [`format`] with the caps on Prettier's output and error text.
pub(crate) fn format_capped(
    binary: &Path,
    file: &Path,
    input: &str,
    timeout: Duration,
    out_cap: u64,
    err_cap: u64,
) -> Result<String, PrettierError> {
    // Built by the workspace authority (T710): Prettier runs where the
    // file is.
    // An unrepresentable timeout is an invalid input: refuse it before anything
    // is spawned, instead of running with no deadline.
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or(PrettierError::BadTimeout)?;
    let auth = vix_authority::current();
    let mut spec = vix_authority::ProcessSpec::new(binary)
        .arg("--stdin-filepath")
        .arg(file);
    if let Some(dir) = file.parent().filter(|d| auth.is_dir(d)) {
        spec = spec.current_dir(dir);
    }
    let mut cmd = auth.command(&spec).map_err(PrettierError::Io)?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(PrettierError::Io)?;
    let mut stdin = child.stdin.take();
    let text = input.to_owned();
    // Feed stdin and drain the pipes on threads so a large buffer cannot
    // deadlock against a full pipe while we poll for the timeout.
    let writer = std::thread::spawn(move || {
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(text.as_bytes());
        }
        drop(stdin);
    });
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out = std::thread::spawn(move || read_capped(out_pipe, out_cap));
    let err = std::thread::spawn(move || read_capped(err_pipe, err_cap).0);
    let status = loop {
        match child.try_wait().map_err(PrettierError::Io)? {
            Some(s) => break s,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PrettierError::TimedOut);
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    let _ = writer.join();
    let (stdout, too_much) = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if !status.success() {
        let msg = String::from_utf8_lossy(&stderr).trim().to_owned();
        return Err(PrettierError::Failed(msg));
    }
    if too_much {
        return Err(PrettierError::TooMuchOutput(out_cap));
    }
    String::from_utf8(stdout).map_err(|_| PrettierError::BadOutput)
}

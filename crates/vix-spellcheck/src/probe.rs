//! Asking `hunspell -D` where it looks for dictionaries (behind the
//! `hunspell` feature), bounded in time and size (T1003, T1004; rules 4 and
//! 5 of `spec/external-programs`).

use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `hunspell -D` may take; it answers at once.
const TIMEOUT: Duration = Duration::from_secs(5);

/// The most of its error output read; the search path is a line or two.
const MAX_STDERR: u64 = 64 << 10;

/// Parse the `SEARCH PATH:` section of `hunspell -D` stderr output.
pub(crate) fn parse_hunspell_search_dirs(stderr: &str) -> Vec<PathBuf> {
    let mut lines = stderr.lines();
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("SEARCH PATH:")
            && let Some(paths) = lines.next()
        {
            return paths
                .split(':')
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    Vec::new()
}

/// The search paths reported by `hunspell -D` (printed to stderr under a
/// `SEARCH PATH:` header as a colon-separated list); none when `hunspell` is
/// missing, fails, takes longer than [`TIMEOUT`] or prints more than
/// [`MAX_STDERR`].
pub(crate) fn hunspell_search_dirs() -> Vec<PathBuf> {
    let Some(hunspell) = super::which_on_path("hunspell") else {
        return Vec::new();
    };
    run_bounded(&hunspell, &["-D"], TIMEOUT, MAX_STDERR)
        .map_or_default(|stderr| parse_hunspell_search_dirs(&String::from_utf8_lossy(&stderr)))
}

/// Run `program args` with stdin and stdout closed and return what it wrote
/// to stderr, or `None` if it could not start, ran past `timeout` (it is
/// stopped) or wrote more than `cap` bytes (the pipe is closed so it ends).
fn run_bounded(
    program: &std::path::Path,
    args: &[&str],
    timeout: Duration,
    cap: u64,
) -> Option<Vec<u8>> {
    let deadline = Instant::now().checked_add(timeout)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut pipe = stderr?;
        let mut buf = Vec::new();
        (&mut pipe).take(cap).read_to_end(&mut buf).ok()?;
        let mut one = [0u8; 1];
        // Over the cap the pipe is dropped here, so the writer ends.
        (pipe.read(&mut one).ok()? == 0).then_some(buf)
    });
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok().flatten()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// T1003, T1004: a probe that hangs is stopped at the deadline, one that
    /// floods its stderr at the cap, and a normal answer is parsed.
    #[test]
    fn the_probe_is_bounded_in_time_and_size() {
        let sh = std::path::Path::new("/bin/sh");
        let start = Instant::now();
        assert_eq!(
            run_bounded(
                sh,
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
            run_bounded(sh, &["-c", "exec yes >&2"], Duration::from_secs(30), 1000),
            None
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the cap"
        );
        let out = run_bounded(
            sh,
            &["-c", "printf 'SEARCH PATH:\\n/a:/b\\n' >&2"],
            Duration::from_secs(30),
            MAX_STDERR,
        )
        .unwrap();
        assert_eq!(
            parse_hunspell_search_dirs(&String::from_utf8_lossy(&out)),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
    }
}

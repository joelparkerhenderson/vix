//! Running the search tool of a remote workspace search (T715): stopped at
//! once when the search is cancelled, even while it prints nothing (T1003),
//! with one line of its output cut at 64 KiB (T1004).

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::workspace_search::tool::{Tool, ToolLine};

/// Run `program` with `args` in `dir` under `auth` and parse its output.
/// `None` when it can't start, or failed (exit status other than 0 or 1)
/// without reporting a line; partial results from a tool that hit an
/// unreadable file are kept. A line that is not UTF-8 is skipped. A watcher
/// stops the tool as soon as `cancel` is set, rather than when its next line
/// arrives.
#[cfg(feature = "tasks")]
pub(super) fn run_tool(
    auth: &dyn crate::authority::Authority,
    tool: Tool,
    program: &Path,
    args: &[String],
    dir: &Path,
    known: &dyn Fn(&str) -> bool,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<ToolLine>> {
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, PoisonError};
    let spec = crate::authority::ProcessSpec::new(program)
        .args(args)
        .current_dir(dir);
    let mut command = auth.command(&spec).ok()?;
    super::super::detach_from_tty(&mut command);
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let child = Mutex::new(child);
    let kill = || {
        let _ = child.lock().unwrap_or_else(PoisonError::into_inner).kill();
    };
    let cancelled = || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    let done = AtomicBool::new(false);
    let mut lines = Vec::new();
    let mut capped = false;
    std::thread::scope(|scope| {
        if cancel.is_some() {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    if cancelled() {
                        // Nobody wants the lines: stop the tool (T869, T1003).
                        kill();
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            });
        }
        super::super::shell::for_each_raw_line(
            stdout,
            super::super::shell::MAX_DOCK_LINE,
            |raw, _cut| {
                if cancelled() {
                    kill();
                    return false;
                }
                let Ok(text) = std::str::from_utf8(&raw) else {
                    return true;
                };
                if let Some(line) = tool.parse(text, known) {
                    lines.push(line);
                    if lines.len() >= super::MAX_TOOL_LINES {
                        capped = true;
                        kill();
                        return false;
                    }
                }
                true
            },
        );
        done.store(true, Ordering::Relaxed);
    });
    let status = child
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .wait()
        .ok()?;
    let ok = capped || matches!(status.code(), Some(0 | 1)) || !lines.is_empty();
    ok.then_some(lines)
}

/// Without `tasks` no authority runs processes: always scan in-process.
#[cfg(not(feature = "tasks"))]
pub(super) fn run_tool(
    _auth: &dyn crate::authority::Authority,
    _tool: Tool,
    _program: &Path,
    _args: &[String],
    _dir: &Path,
    _known: &dyn Fn(&str) -> bool,
    _cancel: Option<&AtomicBool>,
) -> Option<Vec<ToolLine>> {
    None
}

#[cfg(all(test, unix, feature = "tasks"))]
mod tests {
    use super::run_tool;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// T1003: a tool that prints nothing is stopped as soon as the search is
    /// cancelled, not when its next line would arrive.
    #[test]
    fn a_silent_tool_is_stopped_when_the_search_is_cancelled() {
        let cancel = AtomicBool::new(false);
        let local = crate::authority::LocalAuthority;
        let args = vec!["-c".to_string(), "exec sleep 30".to_string()];
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                cancel.store(true, Ordering::Relaxed);
            });
            let _ = run_tool(
                &local,
                crate::workspace_search::tool::Tool::Grep,
                Path::new("/bin/sh"),
                &args,
                Path::new("/"),
                &|_| true,
                Some(&cancel),
            );
        });
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "stopped at the cancel"
        );
    }

    /// T1004: a hit on a huge line is kept, its text cut, instead of the line
    /// being read whole.
    #[test]
    fn a_huge_line_is_cut() {
        let local = crate::authority::LocalAuthority;
        let args = vec![
            "-c".to_string(),
            "printf 'a.rs:1:'; head -c 200000 /dev/zero | tr '\\0' x; printf '\\nb.rs:2:y\\n'"
                .to_string(),
        ];
        let lines = run_tool(
            &local,
            crate::workspace_search::tool::Tool::Grep,
            Path::new("/bin/sh"),
            &args,
            Path::new("/"),
            &|_| true,
            None,
        )
        .expect("ran");
        assert_eq!(lines.len(), 2, "both hits kept");
    }
}

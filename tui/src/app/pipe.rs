//! Pipe the selection through a shell command (T659): `edit.pipe_selection`
//! replaces the selection (or the whole buffer) with the command's output, and
//! `edit.insert_command_output` inserts that output at the cursor. See
//! `crates/vix-editor/spec/pipe-selection/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::cell::RefCell;

use super::{App, Prompt, PromptKind, Visible};

/// The least of a piped command's output kept (T1004, rule 5 of
/// `spec/external-programs`); more than twice the input past this is refused.
#[cfg(feature = "tasks")]
const MIN_OUTPUT_CAP: u64 = 64 << 20;

/// What is kept of a piped command's error text.
#[cfg(feature = "tasks")]
const STDERR_CAP: u64 = 64 << 10;

/// What [`run_shell_filter`] collected from a command that ran to completion.
pub(super) struct FilterOutput {
    /// Whether the command exited with status 0.
    pub(super) success: bool,
    /// Everything the command wrote to stdout.
    pub(super) stdout: Vec<u8>,
    /// Everything the command wrote to stderr.
    pub(super) stderr: Vec<u8>,
}

/// Run `script` in the platform shell in `dir` as a filter: `input` goes to its
/// stdin, and its stdout and stderr are collected separately. Kills the command
/// and returns a `TimedOut` error if it runs longer than `timeout` (T659).
#[cfg(feature = "tasks")]
pub(super) fn run_shell_filter(
    script: &str,
    dir: &std::path::Path,
    input: &[u8],
    timeout: std::time::Duration,
) -> std::io::Result<FilterOutput> {
    // The output replaces text, so it may be twice the input and never less
    // than MIN_OUTPUT_CAP; the error text is only shown.
    let out_cap = u64::try_from(input.len())
        .ok()
        .and_then(|n| n.checked_mul(2))
        .map_or(u64::MAX, |n| n.max(MIN_OUTPUT_CAP));
    run_shell_filter_capped(script, dir, input, timeout, out_cap, STDERR_CAP)
}

/// [`run_shell_filter`] with the caps on the output and the error text.
#[cfg(feature = "tasks")]
fn run_shell_filter_capped(
    script: &str,
    dir: &std::path::Path,
    input: &[u8],
    timeout: std::time::Duration,
    out_cap: u64,
    err_cap: u64,
) -> std::io::Result<FilterOutput> {
    use std::io::{Read, Write};
    // Read a child's pipe on its own thread, so a full stdout or stderr pipe
    // can never block the child while the other is waited on. At most `cap`
    // bytes are kept; past that the rest is read and dropped, and `true` says
    // there was more (T1004).
    fn drain<R: Read + Send + 'static>(
        r: Option<R>,
        cap: u64,
    ) -> std::thread::JoinHandle<(Vec<u8>, bool)> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let Some(mut r) = r else {
                return (buf, false);
            };
            let _ = (&mut r).take(cap).read_to_end(&mut buf);
            let mut one = [0u8; 1];
            let more = r.read(&mut one).is_ok_and(|n| n > 0);
            if more {
                let _ = std::io::copy(&mut r, &mut std::io::sink());
            }
            (buf, more)
        })
    }
    let auth = crate::authority::current();
    let mut command = auth.command(&super::no_tty_prompts(
        super::shell_command(&*auth, script).current_dir(dir),
    ))?;
    super::apply_project_env(&*auth, &mut command);
    super::detach_from_tty(&mut command);
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Write stdin on its own thread so a command that fills its stdout pipe
    // before reading all of its input can't deadlock us.
    let stdin = child.stdin.take();
    let owned = input.to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(mut w) = stdin {
            // A command that exits without reading its input closes the pipe;
            // that is not an error here.
            let _ = w.write_all(&owned);
        }
    });
    let stdout = drain(child.stdout.take(), out_cap);
    let stderr = drain(child.stderr.take(), err_cap);
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                t!("msg.pipe_timed_out", seconds = timeout.as_secs()).to_string(),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let _ = writer.join();
    let (stdout, too_much) = stdout.join().unwrap_or_default();
    if too_much {
        return Err(std::io::Error::other(
            t!("msg.pipe_too_much_output").to_string(),
        ));
    }
    Ok(FilterOutput {
        success: status.success(),
        stdout,
        stderr: stderr.join().unwrap_or_default().0,
    })
}

/// Without `tasks` Vix never starts a shell.
#[cfg(not(feature = "tasks"))]
pub(super) fn run_shell_filter(
    _script: &str,
    _dir: &std::path::Path,
    _input: &[u8],
    _timeout: std::time::Duration,
) -> std::io::Result<FilterOutput> {
    Err(std::io::Error::other(
        t!("msg.capability_missing", name = "tasks").to_string(),
    ))
}

/// How long a piped command may run before it is killed.
pub(super) const PIPE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

impl App {
    /// Open the command prompt for `edit.pipe_selection` (`replace`) or
    /// `edit.insert_command_output`.
    pub(super) fn begin_pipe_selection(&mut self, replace: bool) {
        let (kind, label) = if replace {
            (PromptKind::PipeSelection, t!("prompt.pipe_selection"))
        } else {
            (
                PromptKind::InsertCommandOutput,
                t!("prompt.insert_command_output"),
            )
        };
        self.prompt = Some(Prompt::new(kind, label.to_string()));
    }

    /// Open the plain Run Command prompt (`tools.run_command`, `shell_mode`).
    pub(super) fn begin_run_command(&mut self) {
        self.prompt = Some(Prompt::new(
            PromptKind::RunCommand,
            t!("prompt.run_command").to_string(),
        ));
    }

    /// Run `cmd` with the selection (or the whole buffer) on stdin. On success
    /// the output replaces that text (`replace`) or is inserted at the cursor;
    /// on failure the buffer is untouched and stderr goes to the bottom dock.
    pub(super) fn pipe_selection(&mut self, cmd: &str, replace: bool) {
        let cmd = cmd.trim();
        if cmd.is_empty() {
            return;
        }
        let root = self.root.clone();
        let failure: RefCell<Option<String>> = RefCell::new(None);
        let run = |input: &str| -> Result<String, String> {
            match run_shell_filter(cmd, &root, input.as_bytes(), PIPE_TIMEOUT) {
                Ok(out) if out.success => Ok(trim_added_newline(
                    input,
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                )),
                Ok(out) => {
                    *failure.borrow_mut() = Some(String::from_utf8_lossy(&out.stderr).into_owned());
                    Err(String::new())
                }
                Err(e) => {
                    *failure.borrow_mut() = Some(e.to_string());
                    Err(String::new())
                }
            }
        };
        if replace {
            self.transform_selection_or_buffer_try(run);
        } else {
            self.insert_command_output(&run);
        }
        if let Some(stderr) = failure.into_inner() {
            self.visible.set(Visible::BOTTOM_DOCK, true);
            self.settings.panels.show_bottom_dock = true;
            self.bottom_dock.push(format!("$ {cmd}"));
            for line in stderr.lines() {
                self.bottom_dock.push(line.to_string());
            }
            self.status = t!("status.pipe_failed", command = cmd).to_string();
        }
    }

    /// Feed the selection (or the whole buffer) to `run` and insert its output
    /// at the cursor, leaving the input in place.
    fn insert_command_output(&mut self, run: &dyn Fn(&str) -> Result<String, String>) {
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").into();
            return;
        }
        let area = self.editor_view();
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() {
            return;
        }
        let input = match tab.editor.get_selection() {
            Some(sel) if !sel.is_empty() => tab.editor.get_content_slice(sel.start, sel.end),
            _ => tab.editor.get_content(),
        };
        match run(&input) {
            Ok(output) => {
                tab.editor.set_selection(None);
                self.editor.insert_str(&output, area);
            }
            Err(e) => self.status = e,
        }
    }
}

/// Drop the one trailing newline a command like `sort` adds when `input` had
/// none, so piping a mid-line selection doesn't introduce a line break.
fn trim_added_newline(input: &str, mut output: String) -> String {
    if input.ends_with('\n') {
        return output;
    }
    for ending in ["\r\n", "\n"] {
        if let Some(rest) = output.strip_suffix(ending)
            && !rest.ends_with('\n')
        {
            output.truncate(rest.len());
            break;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::trim_added_newline;

    /// T1004: output over its cap is refused (the text stays as it was), and
    /// error text is cut to its cap; both are drained, so the command ends.
    #[cfg(all(unix, feature = "tasks"))]
    #[test]
    fn filter_output_and_error_text_are_capped() {
        use super::run_shell_filter_capped;
        use std::time::Duration;
        let dir = std::env::temp_dir();
        let long = Duration::from_secs(30);
        let ok = run_shell_filter_capped("printf 0123456789", &dir, b"", long, 10, 10).unwrap();
        assert_eq!(ok.stdout, b"0123456789");
        let err = run_shell_filter_capped("printf 0123456789x", &dir, b"", long, 10, 10)
            .err()
            .expect("too much output is an error");
        assert_eq!(err.to_string(), t!("msg.pipe_too_much_output").to_string());
        let start = std::time::Instant::now();
        assert!(
            run_shell_filter_capped("head -c 2000000 /dev/zero", &dir, b"", long, 1000, 10)
                .is_err()
        );
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "drained, not timed out"
        );
        let failed =
            run_shell_filter_capped("printf abcdefghij >&2; exit 1", &dir, b"", long, 10, 4)
                .unwrap();
        assert!(!failed.success);
        assert_eq!(failed.stderr, b"abcd");
    }

    #[test]
    fn keeps_newline_when_input_had_one() {
        assert_eq!(trim_added_newline("b\na\n", "a\nb\n".into()), "a\nb\n");
    }

    #[test]
    fn drops_one_added_newline() {
        assert_eq!(trim_added_newline("b\na", "a\nb\n".into()), "a\nb");
        assert_eq!(trim_added_newline("x", "X\r\n".into()), "X");
    }

    #[test]
    fn keeps_deliberate_blank_line() {
        assert_eq!(trim_added_newline("x", "X\n\n".into()), "X\n\n");
    }

    #[test]
    fn k4_pipe_edge_branches() {
        use crate::app::cov4::{app_at, temp};
        let dir = temp("k4-pipe");
        let mut app = app_at(&dir);

        // Blank command in pipe_selection -> early return
        app.pipe_selection("   ", true);

        // insert_command_output with non-empty selection
        app.editor.new_tab_with_content("hello world");
        app.editor
            .active_tab_mut()
            .expect("tab")
            .editor
            .set_selection_range(0, 5);
        app.insert_command_output(&|s| Ok(s.to_uppercase()));

        // insert_command_output on read-only tab
        app.editor.active_tab_mut().expect("tab").read_only = true;
        app.insert_command_output(&|s| Ok(s.to_string()));
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());

        // insert_command_output with no active tab
        app.editor.tabs.clear();
        app.insert_command_output(&|s| Ok(s.to_string()));

        // insert_command_output on image tab
        #[cfg(feature = "image")]
        {
            let picker = crate::app::ImagePicker::halfblocks();
            let proto = picker.new_resize_protocol(image::DynamicImage::new_rgb8(4, 4));
            app.editor.open_image(&dir.join("pic.png"), proto);
            app.insert_command_output(&|s| Ok(s.to_string()));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}

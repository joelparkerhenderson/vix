//! The Test panel's runs (T818, `crates/vix-test-runner/spec`): run the
//! configured test command (or one test, from test-at-point, a code lens or
//! the panel's own rerun) with its output captured, parse it into a
//! [`Suite`](crate::test_runner::Suite) on exit, and walk it from the
//! keyboard: next failed test → its source → rerun only that case → its raw
//! output.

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

use super::{App, AppFlags, Focus, Visible};
use crate::geo::Geo;
use crate::test_runner::{Runner, Status, Suite, SuiteOutcome, TestId};

/// How a captured run's results reach the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum TestRunMode {
    /// Replace the panel's suite (Tools → Run Tests).
    #[default]
    Fresh,
    /// Fold the results into the panel's suite, keeping every other row
    /// (a rerun, test-at-point, a "Run test" lens).
    Merge,
}

impl App {
    /// `tools.test`: run the configured test command, replacing the panel.
    pub(super) fn run_tests(&mut self) {
        let cmd = self.settings.test_command.clone();
        self.start_test_run(&cmd, TestRunMode::Fresh);
    }

    /// Run `cmd` with its output captured for the Test panel, parsed when it
    /// exits ([`Self::finish_test_run`]).
    pub(super) fn start_test_run(&mut self, cmd: &str, mode: TestRunMode) {
        if self.running_command.is_some() {
            self.status = t!("status.command_busy").to_string();
            return;
        }
        self.flags.insert(AppFlags::TEST_CAPTURE);
        self.flags.remove(AppFlags::TEST_CANCELLED);
        self.test_buffer.clear();
        self.test_mode = mode;
        self.visible.set(Visible::TEST_PANEL, true);
        self.run_command(cmd);
        if self.running_command.is_none() {
            // Refused or failed to start: nothing will arrive to capture.
            self.flags.remove(AppFlags::TEST_CAPTURE);
        }
    }

    /// Parse the captured test output into the panel's suite, and report the
    /// suite's outcome.
    pub(crate) fn finish_test_run(&mut self, exit_code: i32) {
        self.flags.remove(AppFlags::TEST_CAPTURE);
        let cancelled = self.flags.contains(AppFlags::TEST_CANCELLED);
        self.flags.remove(AppFlags::TEST_CANCELLED);
        let output = std::mem::take(&mut self.test_buffer);
        let suite = crate::test_runner::parse_suite(&output.join("\n"), exit_code, cancelled);
        let selected = self.selected_test_id();
        if let (TestRunMode::Merge, Some(prev)) = (self.test_mode, self.test_suite.as_mut()) {
            let offset = self.test_output.len();
            self.test_output.extend(output);
            prev.merge(suite, offset);
            // Stay on the same case, wherever the merge moved it.
            self.test_selected = selected
                .and_then(|id| prev.cases.iter().position(|c| c.id == id))
                .unwrap_or(0);
        } else {
            self.test_output = output;
            self.test_suite = Some(suite);
            self.test_selected = 0;
        }
        self.test_mode = TestRunMode::Fresh;
        self.report_test_outcome();
    }

    /// Put the suite's outcome in the status line and the message drawer.
    fn report_test_outcome(&mut self) {
        let Some((note, level)) = self.test_suite.as_ref().map(outcome_note) else {
            return;
        };
        self.messages.push(level, note.clone());
        self.status = note;
    }

    /// The short outcome the panel's title adds when the tally alone would
    /// mislead: no tests, a failed process, unrecognised output, cancelled.
    pub(crate) fn test_outcome_label(&self) -> Option<String> {
        let key = match self.test_suite.as_ref()?.outcome {
            SuiteOutcome::NoTests => "ui.tests_outcome_no_tests",
            SuiteOutcome::ProcessFailed { .. } => "ui.tests_outcome_process_failed",
            SuiteOutcome::Unrecognized => "ui.tests_outcome_unrecognized",
            SuiteOutcome::Cancelled => "ui.tests_outcome_cancelled",
            _ => return None,
        };
        Some(t!(key).to_string())
    }

    /// What the empty panel says: the idle hint before any run, else the
    /// suite's outcome.
    pub(crate) fn test_panel_hint(&self) -> String {
        self.test_suite
            .as_ref()
            .map_or_else(|| t!("ui.tests_idle").to_string(), |s| outcome_note(s).0)
    }

    /// The identity of the highlighted row, if any.
    fn selected_test_id(&self) -> Option<TestId> {
        self.test_suite
            .as_ref()
            .and_then(|s| s.cases.get(self.test_selected))
            .map(|c| c.id.clone())
    }

    /// The panel's rows (empty before the first run).
    pub(crate) fn test_cases(&self) -> &[crate::test_runner::TestCase] {
        self.test_suite.as_ref().map_or(&[], |s| s.cases.as_slice())
    }

    /// Highlight row `idx` and jump to its source: the failure location, or,
    /// for a pytest case without one, its `def` in the case's file.
    pub(crate) fn jump_to_test(&mut self, idx: usize) {
        self.test_selected = idx;
        let Some(case) = self.test_cases().get(idx) else {
            return;
        };
        let target = case
            .location
            .clone()
            .or_else(|| (case.id.runner == Runner::Pytest).then(|| (case.id.target.clone(), 0)));
        let Some((file, mut line)) = target else {
            return;
        };
        let path = self.resolve(&file);
        let auth = crate::authority::current();
        if !auth.is_file(&path) {
            return;
        }
        if line == 0 {
            line = pytest_def_line(
                &auth.read_to_string(&path).unwrap_or_default(),
                &case.id.case,
            )
            .unwrap_or(1);
        }
        self.with_jump(|s| {
            if s.open_target(&path) {
                let area = s.editor_view();
                s.editor.goto(line, None, area);
            }
            s.focus = Focus::Editor;
        });
    }

    /// `tools.test_next_failure`: highlight the next failed row after the
    /// current one (wrapping) and jump to its source.
    pub(super) fn test_next_failure(&mut self) {
        let cases = self.test_cases();
        let n = cases.len();
        let start = self.test_selected.plus(1);
        let next = (0..n)
            .map(|k| start.plus(k).checked_rem(n).unwrap_or(0))
            .find(|&i| cases.get(i).is_some_and(|c| c.status == Status::Fail));
        match next {
            Some(i) => {
                self.visible.set(Visible::TEST_PANEL, true);
                self.jump_to_test(i);
            }
            None => self.status = t!("status.tests_no_failures").to_string(),
        }
    }

    /// `tools.test_rerun`: rerun only the highlighted case of only its target,
    /// folding the result into the panel.
    pub(super) fn test_rerun_selected(&mut self) {
        let Some(case) = self.test_cases().get(self.test_selected) else {
            self.status = t!("status.tests_no_selection").to_string();
            return;
        };
        let label = case.label.clone();
        let Some(cmd) = case.id.rerun_command() else {
            self.status = t!("status.tests_no_rerun", name = label).to_string();
            return;
        };
        self.start_test_run(&cmd, TestRunMode::Merge);
        if self.running_command.is_some() {
            self.status = t!("status.tests_rerunning", name = label).to_string();
        }
    }

    /// `tools.test_output`: open the captured raw output read-only, at the
    /// highlighted case's lines (or the suite's first error).
    pub(super) fn show_test_output(&mut self) {
        if self.test_output.is_empty() {
            self.status = t!("status.tests_no_output").to_string();
            return;
        }
        let line = self
            .test_cases()
            .get(self.test_selected)
            .map(|c| c.output_line)
            .or_else(|| self.test_suite.as_ref().and_then(|s| s.error_line))
            .unwrap_or(0);
        let content = self.test_output.join("\n");
        let title = t!("ui.tests_output_title").to_string();
        self.open_readonly_text_tab(&title, &content);
        let area = self.editor_view();
        self.editor.goto(line.plus(1), None, area);
    }
}

/// The status note and message level for a suite's outcome.
fn outcome_note(suite: &Suite) -> (String, crate::messages::Level) {
    use crate::messages::Level;
    let (pass, fail, ignore) = suite.tally();
    let done = || {
        t!(
            "status.tests_done",
            pass = pass,
            fail = fail,
            ignore = ignore
        )
        .to_string()
    };
    match suite.outcome {
        SuiteOutcome::Failed => (done(), Level::Error),
        // A nonzero exit with no parsed failure (compile error, aborted run)
        // is still a failed suite, never a quiet info line.
        SuiteOutcome::ProcessFailed { exit_code } => (
            t!("status.tests_run_failed", code = exit_code, pass = pass).to_string(),
            Level::Error,
        ),
        SuiteOutcome::NoTests => (t!("status.tests_none_found").to_string(), Level::Warn),
        SuiteOutcome::Unrecognized => (t!("status.tests_unrecognized").to_string(), Level::Warn),
        SuiteOutcome::Cancelled => (t!("status.tests_cancelled").to_string(), Level::Info),
        _ => (done(), Level::Info),
    }
}

/// The 1-based line of `def NAME(` for a pytest case id (`Class::test_x[1]`
/// looks for `test_x`).
fn pytest_def_line(text: &str, case: &str) -> Option<usize> {
    let last = case.rsplit("::").next().unwrap_or(case);
    let name = last.split('[').next().unwrap_or(last);
    let needle = format!("def {name}(");
    text.lines()
        .position(|l| l.trim_start().starts_with(&needle))
        .map(|i| i.plus(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use crate::test_runner::parse_suite;

    /// Finish a captured run of `output` with `exit` in `mode`.
    fn finish(app: &mut App, output: &str, exit: i32, mode: TestRunMode) {
        app.flags.insert(AppFlags::TEST_CAPTURE);
        app.test_mode = mode;
        app.test_buffer = output.lines().map(str::to_string).collect();
        app.finish_test_run(exit);
    }

    #[cfg(feature = "tasks")]
    const TWO: &str = "Running unittests src/lib.rs (target/debug/deps/my_pkg-1)\n\
                       test tests::round_trip ... FAILED\n\
                       \n---- tests::round_trip stdout ----\n\
                       thread 'tests::round_trip' panicked at src/lib.rs:2:1:\n\
                       Running tests/it.rs (target/debug/deps/it-2)\n\
                       test tests::round_trip ... ok\n";

    #[test]
    fn each_suite_outcome_reaches_the_status_line() {
        let dir = temp("t818-outcomes");
        let mut app = app_at(&dir);
        finish(&mut app, "running 0 tests\n", 0, TestRunMode::Fresh);
        assert_eq!(app.status, t!("status.tests_none_found").to_string());
        assert_eq!(
            app.test_outcome_label(),
            Some(t!("ui.tests_outcome_no_tests").to_string())
        );
        finish(&mut app, "hello\n", 0, TestRunMode::Fresh);
        assert_eq!(app.status, t!("status.tests_unrecognized").to_string());
        assert_eq!(app.test_panel_hint(), app.status);
        finish(&mut app, "error[E0001]: nope\n", 101, TestRunMode::Fresh);
        assert_eq!(
            app.status,
            t!("status.tests_run_failed", code = 101, pass = 0).to_string()
        );
        app.flags.insert(AppFlags::TEST_CANCELLED);
        finish(&mut app, "test a ... ok\n", -1, TestRunMode::Fresh);
        assert_eq!(app.status, t!("status.tests_cancelled").to_string());
        assert!(
            !app.flags.contains(AppFlags::TEST_CANCELLED),
            "cleared for the next run"
        );
        finish(&mut app, "test a ... ok\n", 0, TestRunMode::Fresh);
        assert_eq!(app.test_outcome_label(), None);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn keyboard_path_from_a_failed_row_to_source_rerun_and_output() {
        let dir = temp("t818-path");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "a\nb\nc\n").unwrap();
        let mut app = app_at(&dir);
        // Nothing to walk yet.
        app.run_action("tools.test_next_failure");
        assert_eq!(app.status, t!("status.tests_no_failures").to_string());
        app.run_action("tools.test_rerun");
        assert_eq!(app.status, t!("status.tests_no_selection").to_string());
        app.run_action("tools.test_output");
        assert_eq!(app.status, t!("status.tests_no_output").to_string());

        finish(&mut app, TWO, 101, TestRunMode::Fresh);
        assert_eq!(app.test_cases().len(), 2, "both same-name cases are shown");
        // Sorted by label, the passing one (`[tests/it.rs]`) comes first.
        app.test_selected = 1;
        app.run_action("tools.test_next_failure");
        assert_eq!(app.test_selected, 1, "wraps around to the failed row");
        assert_eq!(app.test_cases()[1].status, Status::Fail);
        assert!(app.active_path().unwrap().ends_with("src/lib.rs"));
        assert_eq!(app.editor.cursor_line(), 1);
        let id = app.test_cases()[1].id.clone();
        assert_eq!(
            id.rerun_command().as_deref(),
            Some("cargo test -p my-pkg --lib -- --exact tests::round_trip")
        );

        // The rerun's result folds in: same row, now passing, selection kept.
        let rerun = "Running unittests src/lib.rs (target/debug/deps/my_pkg-1)\n\
                     test tests::round_trip ... ok\n";
        finish(&mut app, rerun, 0, TestRunMode::Merge);
        assert_eq!(app.test_cases().len(), 2);
        assert_eq!(app.test_cases()[app.test_selected].id, id);
        assert_eq!(app.test_cases()[app.test_selected].status, Status::Pass);
        assert_eq!(app.test_output.len(), 9, "the rerun's output is appended");
        assert_eq!(app.test_cases()[app.test_selected].output_line, 8);

        // Its raw output opens read-only at the case's line.
        app.run_action("tools.test_output");
        let tab = app.editor.active_tab().unwrap();
        assert!(tab.read_only);
        assert_eq!(app.editor.cursor_line(), 8);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn a_runner_without_a_rerun_says_so() {
        let mut app = app_at(&temp("t818-other"));
        app.test_suite = Some(parse_suite("spec_one FAILED\n", 1, false));
        app.run_action("tools.test_rerun");
        assert_eq!(
            app.status,
            t!("status.tests_no_rerun", name = "spec_one").to_string()
        );
    }

    #[test]
    fn a_pytest_row_without_a_location_opens_its_def() {
        let dir = temp("t818-pytest");
        std::fs::write(
            dir.join("test_a.py"),
            "import os\n\ndef test_b():\n    pass\n",
        )
        .unwrap();
        let mut app = app_at(&dir);
        app.test_suite = Some(parse_suite("test_a.py::test_b FAILED\n", 1, false));
        app.jump_to_test(0);
        assert!(app.active_path().unwrap().ends_with("test_a.py"));
        assert_eq!(app.editor.cursor_line(), 2);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn cancelling_a_test_run_marks_it_cancelled() {
        let dir = temp("t818-cancel");
        let mut app = app_at(&dir);
        let cmd = if cfg!(windows) {
            "ping -n 3 127.0.0.1"
        } else {
            "sleep 2"
        };
        app.start_test_run(cmd, TestRunMode::Fresh);
        assert!(app.flags.contains(AppFlags::TEST_CAPTURE));
        app.cancel_command();
        assert!(app.flags.contains(AppFlags::TEST_CANCELLED));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.command_running() && std::time::Instant::now() < deadline {
            app.poll_command();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!app.command_running());
        assert_eq!(
            app.test_suite.as_ref().map(|s| s.outcome),
            Some(SuiteOutcome::Cancelled)
        );
        // A second run while one is going is refused.
        app.start_test_run(cmd, TestRunMode::Fresh);
        app.start_test_run(cmd, TestRunMode::Fresh);
        assert_eq!(app.status, t!("status.command_busy").to_string());
        app.cancel_command();
    }

    #[test]
    fn pytest_def_line_finds_methods_and_parametrized_cases() {
        let src = "class TestA:\n    def test_x(self):\n        pass\ndef test_y():\n    pass\n";
        assert_eq!(pytest_def_line(src, "TestA::test_x[1]"), Some(2));
        assert_eq!(pytest_def_line(src, "test_y"), Some(4));
        assert_eq!(pytest_def_line(src, "test_z"), None);
    }
}

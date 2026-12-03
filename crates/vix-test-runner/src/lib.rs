//! Parse test-runner output into a pass/fail list with jump-to-failure
//! locations, a stable identity per case, and an outcome for the whole suite.
//! Supports `cargo test`'s libtest format, `go test -v`, CTest, Node's test
//! runner (`spec` reporter) and the common `name PASSED/FAILED/SKIPPED`
//! shape (pytest `-v`, many others).
//!
//! Pure text → data, so it is unit-testable; the host runs the command (via the
//! async pipeline) and renders the [`Suite`]. Spec:
//! `crates/vix-test-runner/spec/index.md`.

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

/// Outcome of a single test.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// The test passed.
    Pass,
    /// The test failed.
    Fail,
    /// The test was ignored / skipped.
    Ignore,
}

/// One parsed test result, keyed by its display name (the older, label-only
/// view of [`TestCase`]; see [`parse`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestResult {
    /// Test name / path (e.g. `module::it_works`).
    pub name: String,
    /// Pass / fail / ignore.
    pub status: Status,
    /// Source location of a failure, if found: `(file, 1-based line)`.
    pub location: Option<(String, usize)>,
}

/// Which runner reported a case: decides how the case is rerun.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Runner {
    /// `cargo test` (libtest), recognised by its `test NAME ... STATUS` lines.
    Cargo,
    /// pytest, recognised by a `FILE.py::CASE STATUS` line.
    Pytest,
    /// `go test -v`, recognised by its `--- PASS|FAIL|SKIP: NAME (…)` lines;
    /// the target is the package its `ok`/`FAIL` line names.
    GoTest,
    /// CTest, recognised by its `N/M Test #K: NAME ...   Passed` lines; the
    /// target is the build directory its `Test project DIR` header names.
    Ctest,
    /// Node's test runner with the `spec` reporter, recognised by its
    /// `✔ NAME (…ms)` / `✖ NAME (…ms)` lines.
    NodeTest,
    /// Any other runner printing `NAME PASSED|FAILED|SKIPPED`; cannot be rerun
    /// on its own.
    Other,
}

/// A test's identity, independent of the label the panel shows: the runner,
/// the target (cargo test binary or pytest file), the package (cargo), and the
/// case id inside the target. The panel row, its source location and its
/// rerun all hang off this one value.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub struct TestId {
    /// The runner that reported it.
    pub runner: Runner,
    /// Cargo: the target named by the `Running …`/`Doc-tests …` header in
    /// force (`unittests src/lib.rs`, `tests/it.rs`, `doc-tests my_crate`);
    /// pytest: the file of the node id; go test: the package; CTest: the
    /// build directory. Empty when unknown.
    pub target: String,
    /// Cargo: the package the target belongs to, when the output names it
    /// (see the spec); empty otherwise.
    pub package: String,
    /// The case inside the target: the libtest path (`tests::round_trip`),
    /// the pytest node id after the file (`TestX::test_y[1]`), the Go test
    /// (`TestX/sub`), the CTest test or the Node test's name.
    pub case: String,
}

impl TestId {
    /// An identity from its parts.
    #[must_use]
    pub fn new(runner: Runner, target: &str, package: &str, case: &str) -> Self {
        TestId {
            runner,
            target: target.to_string(),
            package: package.to_string(),
            case: case.to_string(),
        }
    }

    /// The shell command that reruns only this case of only this target, or
    /// `None` for a runner Vix cannot address one case of.
    ///
    /// # Examples
    /// ```
    /// use vix_test_runner::{Runner, TestId};
    /// let id = TestId::new(Runner::Cargo, "tests/it.rs", "my-pkg", "tests::round_trip");
    /// assert_eq!(
    ///     id.rerun_command().as_deref(),
    ///     Some("cargo test -p my-pkg --test it -- --exact tests::round_trip")
    /// );
    /// ```
    #[must_use]
    pub fn rerun_command(&self) -> Option<String> {
        if self.case.is_empty() {
            return None;
        }
        match self.runner {
            Runner::Cargo => {
                let mut cmd = String::from("cargo test");
                if !self.package.is_empty() {
                    cmd.push_str(" -p ");
                    cmd.push_str(&shell_quote(&self.package));
                }
                if let Some(selector) = cargo_selector(&self.target) {
                    cmd.push(' ');
                    cmd.push_str(&selector);
                }
                cmd.push_str(" -- --exact ");
                cmd.push_str(&shell_quote(&self.case));
                Some(cmd)
            }
            Runner::Pytest if !self.target.is_empty() => Some(format!(
                "python -m pytest -v {}",
                shell_quote(&format!("{}::{}", self.target, self.case))
            )),
            Runner::GoTest => {
                let pattern: Vec<String> = self
                    .case
                    .split('/')
                    .map(|part| format!("^{}$", regex_escape(part)))
                    .collect();
                let package = if self.target.is_empty() {
                    "./..."
                } else {
                    self.target.as_str()
                };
                Some(format!(
                    "go test -v -run {} {}",
                    shell_quote(&pattern.join("/")),
                    shell_quote(package)
                ))
            }
            Runner::Ctest if !self.target.is_empty() => Some(format!(
                "ctest --test-dir {} -R {} --output-on-failure",
                shell_quote(&self.target),
                shell_quote(&format!("^{}$", regex_escape(&self.case)))
            )),
            Runner::NodeTest => Some(format!(
                "node --test --test-reporter=spec {}",
                shell_quote(&format!(
                    "--test-name-pattern=^{}$",
                    regex_escape(&self.case)
                ))
            )),
            Runner::Pytest | Runner::Ctest | Runner::Other => None,
        }
    }
}

/// One test case of a run: its identity, the label the panel shows, its
/// status, where it failed, and where it was reported in the raw output.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TestCase {
    /// The stable identity (rerun, matching across runs).
    pub id: TestId,
    /// The display label: the case, qualified with its target only when
    /// another target reported a case of the same name.
    pub label: String,
    /// Pass / fail / ignore.
    pub status: Status,
    /// Source location of a failure, if found: `(file, 1-based line)`.
    pub location: Option<(String, usize)>,
    /// The 0-based line of the captured output that best explains the case:
    /// its failure block's header when there is one, else its result line.
    pub output_line: usize,
}

/// The outcome of the whole run, separate from the per-case statuses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum SuiteOutcome {
    /// Every case passed (or was ignored) and the process exited 0.
    Passed,
    /// At least one case failed.
    Failed,
    /// The runner ran and found no tests to run.
    NoTests,
    /// The process failed without a failing case: a compile or collection
    /// error, a crash, or a runner that died part-way.
    ProcessFailed {
        /// The process's exit code.
        exit_code: i32,
    },
    /// The process exited 0 but printed nothing Vix recognises as a result.
    Unrecognized,
    /// The user cancelled the run.
    Cancelled,
}

/// A parsed run: its outcome, its cases, and where its first error was.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Suite {
    /// What happened to the run as a whole.
    pub outcome: SuiteOutcome,
    /// Every case, sorted by label (grouping by module prefix).
    pub cases: Vec<TestCase>,
    /// The 0-based output line of the first compile/collection error, if any:
    /// the raw-output link for a suite that failed with no failing case.
    pub error_line: Option<usize>,
}

impl Suite {
    /// `(passed, failed, ignored)` counts of the cases.
    #[must_use]
    pub fn tally(&self) -> (usize, usize, usize) {
        let count = |status: Status| self.cases.iter().filter(|c| c.status == status).count();
        (
            count(Status::Pass),
            count(Status::Fail),
            count(Status::Ignore),
        )
    }

    /// Fold a rerun's suite into this one: a case with the same identity is
    /// replaced, a new one is added, every other case is kept. The outcome
    /// becomes the rerun's when it did not produce cases (cancelled, process
    /// failure) and is otherwise recomputed over the merged cases.
    ///
    /// `output_offset` is where the rerun's output starts in the host's
    /// combined raw output (the earlier runs' lines come first), so the
    /// rerun's `output_line`s and `error_line` are shifted by it and every
    /// case's link points into that one text.
    pub fn merge(&mut self, mut rerun: Suite, output_offset: usize) {
        for case in &mut rerun.cases {
            case.output_line = case.output_line.saturating_add(output_offset);
        }
        rerun.error_line = rerun.error_line.map(|l| l.saturating_add(output_offset));
        let produced = !rerun.cases.is_empty();
        for case in rerun.cases {
            if let Some(old) = self.cases.iter_mut().find(|c| c.id == case.id) {
                let label = std::mem::take(&mut old.label);
                *old = case;
                old.label = label;
            } else {
                self.cases.push(case);
            }
        }
        self.cases.sort_by(|a, b| a.label.cmp(&b.label));
        self.error_line = rerun.error_line;
        self.outcome = if !produced {
            rerun.outcome
        } else if self.cases.iter().any(|c| c.status == Status::Fail) {
            SuiteOutcome::Failed
        } else {
            match rerun.outcome {
                SuiteOutcome::Failed => SuiteOutcome::Passed,
                other => other,
            }
        };
    }
}

/// Counts of passed / failed / ignored in a result set, as
/// `(passed, failed, ignored)`.
///
/// # Examples
/// ```
/// use vix_test_runner::{parse, tally};
/// let r = parse("test a ... ok\ntest b ... FAILED\n");
/// assert_eq!(tally(&r), (1, 1, 0));
/// ```
#[must_use]
pub fn tally(results: &[TestResult]) -> (usize, usize, usize) {
    let count = |status: Status| results.iter().filter(|r| r.status == status).count();
    (
        count(Status::Pass),
        count(Status::Fail),
        count(Status::Ignore),
    )
}

/// Parse test-runner `output` lines into results, attaching failure locations
/// found in libtest failure blocks. Results are sorted by name (which groups
/// them by module prefix). The label-only view of [`parse_suite`]: each
/// result's `name` is its case's label.
///
/// Lines are tried in order: a cargo `Running …`/`Doc-tests …` header, which
/// sets the target of the cases after it; a libtest `test NAME ... STATUS`
/// line; the generic `NAME PASSED|FAILED|SKIPPED` shape (a trailing pytest
/// progress marker such as `[100%]` is ignored); a libtest
/// `---- NAME stdout ----` or pytest `____ NAME ____` header, which selects
/// which failure the next location line belongs to. Unrecognised lines are
/// ignored, so noisy compiler output is harmless and a run with no recognised
/// lines yields an empty list.
///
/// # Examples
/// ```
/// use vix_test_runner::{parse, Status};
/// let out = "test m::bad ... FAILED\n\n---- m::bad stdout ----\n\
///            thread 'm::bad' panicked at src/lib.rs:7:5:\n";
/// let r = parse(out);
/// assert_eq!(r[0].status, Status::Fail);
/// assert_eq!(r[0].location, Some(("src/lib.rs".to_string(), 7)));
/// ```
#[must_use]
pub fn parse(output: &str) -> Vec<TestResult> {
    parse_suite(output, 0, false)
        .cases
        .into_iter()
        .map(|c| TestResult {
            name: c.label,
            status: c.status,
            location: c.location,
        })
        .collect()
}

/// Parse a finished run: its `output`, the process's `exit_code`, and whether
/// the user `cancelled` it. The cases are keyed by [`TestId`] (so the same
/// case name in two cargo targets stays two cases), and the suite gets its own
/// [`SuiteOutcome`], decided in this order: cancelled; any failing case is
/// `Failed`; a nonzero exit after a compile or collection error is
/// `ProcessFailed`; no cases and a runner line saying it found none is
/// `NoTests`; any other nonzero exit is `ProcessFailed`; no cases at all is
/// `Unrecognized`; otherwise `Passed`.
///
/// # Examples
/// ```
/// use vix_test_runner::{parse_suite, SuiteOutcome};
/// let s = parse_suite("error[E0425]: cannot find value `x`\nerror: could not compile `a`\n", 101, false);
/// assert_eq!(s.outcome, SuiteOutcome::ProcessFailed { exit_code: 101 });
/// assert_eq!(s.error_line, Some(0));
/// ```
#[must_use]
pub fn parse_suite(output: &str, exit_code: i32, cancelled: bool) -> Suite {
    let scan = scan(output);
    let mut cases = scan.cases;
    // Same case in two targets stays two rows: qualify each label with its target.
    let keys: Vec<(Runner, String)> = cases
        .iter()
        .map(|c| (c.id.runner, c.label.clone()))
        .collect();
    for case in &mut cases {
        let twins = keys
            .iter()
            .filter(|(r, l)| *r == case.id.runner && *l == case.label)
            .count();
        if twins > 1 && !case.id.target.is_empty() && case.id.runner == Runner::Cargo {
            case.label = format!("{} [{}]", case.label, case.id.target);
        }
    }
    cases.sort_by(|a, b| (&a.label, &a.id.target).cmp(&(&b.label, &b.id.target)));
    let outcome = if cancelled {
        SuiteOutcome::Cancelled
    } else if cases.iter().any(|c| c.status == Status::Fail) {
        SuiteOutcome::Failed
    } else if exit_code != 0 && scan.error_line.is_some() {
        SuiteOutcome::ProcessFailed { exit_code }
    } else if cases.is_empty() && scan.saw_zero_tests {
        SuiteOutcome::NoTests
    } else if exit_code != 0 {
        SuiteOutcome::ProcessFailed { exit_code }
    } else if cases.is_empty() {
        SuiteOutcome::Unrecognized
    } else {
        SuiteOutcome::Passed
    };
    Suite {
        outcome,
        cases,
        error_line: scan.error_line,
    }
}

/// What one pass over the output found.
struct Scan {
    /// The cases, in first-seen order, labelled by bare case name.
    cases: Vec<TestCase>,
    /// The first compile/collection error line.
    error_line: Option<usize>,
    /// Whether a runner said it ran or collected zero tests.
    saw_zero_tests: bool,
}

/// The cargo target in force: its label and package.
#[derive(Default)]
struct Target {
    /// The header's target label (empty before any header).
    label: String,
    /// The package, when the header names it.
    package: String,
}

/// One pass over `output`, collecting cases, failure locations, the first
/// error line and whether a zero-test marker appeared.
fn scan(output: &str) -> Scan {
    let mut cases: Vec<TestCase> = Vec::new();
    let mut error_line = None;
    let mut saw_zero_tests = false;
    let mut target = Target::default();
    // The failure block being read: (runner, target label, case name).
    let mut failure: Option<(Runner, String, String)> = None;
    let mut other = OtherRunners::default();

    for (n, line) in output.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(t) = target_header(trimmed) {
            target = t;
            failure = None;
            continue;
        }
        match other.line(line, n, &mut cases) {
            Some(Seen::Result(fail)) => {
                failure = fail;
                continue;
            }
            Some(Seen::Other) => continue,
            None => {}
        }
        if is_zero_tests_line(trimmed) {
            saw_zero_tests = true;
        }
        if error_line.is_none() && is_error_line(trimmed) {
            error_line = Some(n);
        }
        // libtest: `test module::name ... ok | FAILED | ignored`
        if let Some(rest) = trimmed.strip_prefix("test ")
            && let Some((name, tail)) = rest.rsplit_once(" ... ")
        {
            let status = match tail.trim() {
                "ok" => Some(Status::Pass),
                t if t.starts_with("FAILED") => Some(Status::Fail),
                t if t.starts_with("ignored") => Some(Status::Ignore),
                _ => None,
            };
            if let Some(status) = status {
                let id = TestId::new(Runner::Cargo, &target.label, &target.package, name.trim());
                upsert(&mut cases, id, status, n);
                continue;
            }
        }
        // Reached when the libtest branch did not match (or its tail was an
        // unknown status). Generic: `path::name PASSED | FAILED | SKIPPED`
        // (pytest -v, etc.), with any pytest progress suffix dropped.
        if let Some((name, verdict)) = strip_progress(trimmed).rsplit_once(' ') {
            let status = match verdict {
                "PASSED" => Some(Status::Pass),
                "FAILED" => Some(Status::Fail),
                "SKIPPED" => Some(Status::Ignore),
                _ => None,
            };
            if let Some(status) = status
                && !name.is_empty()
            {
                upsert(&mut cases, generic_id(name), status, n);
                continue;
            }
        }
        // libtest failure detail: `---- name stdout ----` then a panic location.
        if let Some(name) = trimmed
            .strip_prefix("---- ")
            .and_then(|s| s.strip_suffix(" stdout ----"))
        {
            let name = name.trim().to_string();
            mark_output(&mut cases, Runner::Cargo, &target.label, &name, n);
            failure = Some((Runner::Cargo, target.label.clone(), name));
            continue;
        }
        // pytest failure detail: `____ test_name ____` (`Class.test` for a
        // method), then `file.py:LINE: …` lines.
        if let Some(name) = pytest_failure_header(trimmed) {
            if let Some(case) = cases
                .iter_mut()
                .find(|c| c.id.runner == Runner::Pytest && c.id.case.replace("::", ".") == name)
            {
                case.output_line = n;
                failure = Some((Runner::Pytest, case.id.target.clone(), case.id.case.clone()));
            } else {
                failure = None;
            }
            continue;
        }
        let Some((runner, label, name)) = failure.as_ref() else {
            continue;
        };
        let loc = match runner {
            Runner::Pytest => pytest_location(trimmed).filter(|(file, _)| file == label),
            _ => panic_location(trimmed),
        };
        if let Some(loc) = loc
            && let Some(case) = cases
                .iter_mut()
                .find(|c| c.id.runner == *runner && c.id.target == *label && c.id.case == *name)
            && case.location.is_none()
        {
            case.location = Some(loc);
        }
    }
    Scan {
        cases,
        error_line,
        saw_zero_tests,
    }
}

/// What [`OtherRunners::line`] made of a line.
enum Seen {
    /// A case's result; for a failure, the block its location lines follow.
    Result(Option<(Runner, String, String)>),
    /// Another line of one of these runners (a header, a location).
    Other,
}

/// The state the Go, CTest and Node runners need across lines.
#[derive(Default)]
struct OtherRunners {
    /// The Go test whose `=== RUN` line came last.
    go_running: String,
    /// The first `file.go:LINE:` location printed under each Go test.
    go_locations: Vec<(String, (String, usize))>,
    /// The CTest build directory from the `Test project DIR` header.
    ctest_dir: String,
    /// A Node `test at FILE:LINE:COL` line waiting for the `✖ NAME` after it.
    node_at: Option<(String, usize)>,
    /// Node suites (`▶ NAME`), whose closing `✔`/`✖` line is no case.
    node_suites: Vec<String>,
}

impl OtherRunners {
    /// Read one line of go test, CTest or Node output into `cases`, or
    /// `None` when it is none of theirs.
    fn line(&mut self, line: &str, n: usize, cases: &mut Vec<TestCase>) -> Option<Seen> {
        let trimmed = line.trim();
        if let Some(name) = trimmed
            .strip_prefix("=== RUN ")
            .or_else(|| trimmed.strip_prefix("=== CONT "))
        {
            self.go_running = name.trim().to_string();
            return Some(Seen::Other);
        }
        if let Some(result) = self.go_result(trimmed, n, cases) {
            return Some(result);
        }
        if let Some(package) = go_package_line(trimmed) {
            for case in cases
                .iter_mut()
                .filter(|c| c.id.runner == Runner::GoTest && c.id.target.is_empty())
            {
                case.id.target = package.to_string();
            }
            return Some(Seen::Other);
        }
        if line.starts_with([' ', '\t'])
            && !self.go_running.is_empty()
            && let Some(loc) = go_location(trimmed)
        {
            if !self.go_locations.iter().any(|(t, _)| *t == self.go_running) {
                self.go_locations.push((self.go_running.clone(), loc));
            }
            return Some(Seen::Other);
        }
        if let Some(dir) = trimmed.strip_prefix("Test project ") {
            self.ctest_dir = dir.trim().to_string();
            return Some(Seen::Other);
        }
        if let Some((name, status)) = ctest_result(trimmed) {
            let id = TestId::new(Runner::Ctest, &self.ctest_dir, "", name);
            upsert(cases, id, status, n);
            let fail = (status == Status::Fail)
                .then(|| (Runner::Ctest, self.ctest_dir.clone(), name.to_string()));
            return Some(Seen::Result(fail));
        }
        self.node_line(trimmed, n, cases)
    }

    /// A `--- PASS|FAIL|SKIP: NAME (…)` line, with the location its test printed.
    fn go_result(&mut self, line: &str, n: usize, cases: &mut Vec<TestCase>) -> Option<Seen> {
        let rest = line.strip_prefix("--- ")?;
        let (verdict, rest) = rest.split_once(": ")?;
        let status = match verdict {
            "PASS" => Status::Pass,
            "FAIL" => Status::Fail,
            "SKIP" => Status::Ignore,
            _ => return None,
        };
        let name = rest.rsplit_once(" (").map_or(rest, |(name, _)| name).trim();
        if name.is_empty() {
            return None;
        }
        upsert(cases, TestId::new(Runner::GoTest, "", "", name), status, n);
        if status == Status::Fail
            && let Some((_, loc)) = self.go_locations.iter().find(|(t, _)| t == name)
            && let Some(case) = cases
                .iter_mut()
                .find(|c| c.id.runner == Runner::GoTest && c.id.case == name)
            && case.location.is_none()
        {
            case.location = Some(loc.clone());
        }
        Some(Seen::Result(None))
    }

    /// A Node spec-reporter line: a suite, a result, or a failure's location.
    fn node_line(&mut self, line: &str, n: usize, cases: &mut Vec<TestCase>) -> Option<Seen> {
        if let Some(name) = line.strip_prefix("▶ ") {
            self.node_suites.push(name.trim().to_string());
            return Some(Seen::Other);
        }
        if let Some(at) = line.strip_prefix("test at ") {
            self.node_at = node_location(at.trim());
            return Some(Seen::Other);
        }
        let (status, rest) = if let Some(rest) = line.strip_prefix("✔ ") {
            (Status::Pass, rest)
        } else if let Some(rest) = line.strip_prefix("✖ ") {
            (Status::Fail, rest)
        } else {
            (Status::Ignore, line.strip_prefix("﹣ ")?)
        };
        let (name, tail) = rest.rsplit_once(" (")?;
        let name = name.trim();
        if !tail.contains("ms)") || name.is_empty() {
            return None;
        }
        if let Some(i) = self.node_suites.iter().position(|s| s == name) {
            self.node_suites.remove(i);
            return Some(Seen::Other);
        }
        let status = if tail.contains("# SKIP") || tail.contains("# TODO") {
            Status::Ignore
        } else {
            status
        };
        let id = TestId::new(Runner::NodeTest, "", "", name);
        let known = cases.iter().any(|c| c.id == id);
        upsert(cases, id, status, n);
        if let Some(loc) = self.node_at.take()
            && let Some(case) = cases
                .iter_mut()
                .find(|c| c.id.runner == Runner::NodeTest && c.id.case == name)
        {
            // The failure summary repeats the case under its location.
            if known {
                case.output_line = n;
            }
            case.location = Some(loc);
        }
        Some(Seen::Result(None))
    }
}

/// The package of a `go test` summary line: `ok  \tPKG\t0.1s` or
/// `FAIL\tPKG\t0.1s`.
fn go_package_line(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("ok ")
        .or_else(|| line.strip_prefix("ok\t"))
        .or_else(|| line.strip_prefix("FAIL\t"))?;
    let package = rest.trim_start().split(['\t', ' ']).next()?;
    (!package.is_empty()).then_some(package)
}

/// `(file, line)` from a Go test's `file_test.go:12: message`.
fn go_location(line: &str) -> Option<(String, usize)> {
    let mut parts = line.splitn(3, ':');
    let file = parts.next()?.trim();
    let line_no: usize = parts.next()?.trim().parse().ok()?;
    parts.next()?;
    std::path::Path::new(file)
        .extension()
        .is_some_and(|ext| ext == "go")
        .then(|| (file.to_string(), line_no))
}

/// The name and status of a CTest result line,
/// `1/3 Test #1: name .......   Passed    0.01 sec` (or `***Failed`,
/// `***Not Run`, `***Skipped`, `***Timeout`, `***Exception: …`).
fn ctest_result(line: &str) -> Option<(&str, Status)> {
    let (count, rest) = line.split_once(' ')?;
    let (done, total) = count.split_once('/')?;
    if done.is_empty()
        || total.is_empty()
        || !done
            .chars()
            .chain(total.chars())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let rest = rest.trim_start().strip_prefix("Test")?.trim_start();
    let rest = rest.strip_prefix('#')?;
    let (_, rest) = rest.split_once(": ")?;
    let (left, verdict) = if let Some((left, verdict)) = rest.split_once("***") {
        (left, verdict)
    } else {
        let (left, _) = rest.rsplit_once(" Passed")?;
        (left, "Passed")
    };
    let status = if verdict.starts_with("Passed") {
        Status::Pass
    } else if verdict.starts_with("Not Run")
        || verdict.starts_with("Skipped")
        || verdict.starts_with("Disabled")
    {
        Status::Ignore
    } else {
        Status::Fail
    };
    let name = left.trim_end().trim_end_matches('.').trim_end();
    (!name.is_empty()).then_some((name, status))
}

/// `(file, line)` from Node's `test at FILE:LINE:COL`.
fn node_location(at: &str) -> Option<(String, usize)> {
    let at = at.strip_prefix("file://").unwrap_or(at);
    let (rest, _col) = at.rsplit_once(':')?;
    let (file, line_no) = rest.rsplit_once(':')?;
    let line_no: usize = line_no.parse().ok()?;
    (!file.is_empty()).then(|| (file.to_string(), line_no))
}

/// `s` with every regular-expression metacharacter escaped, for Go's
/// `-run`, CTest's `-R` and Node's `--test-name-pattern`.
fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The identity of a generic `NAME VERDICT` line: a pytest node id
/// (`file.py::case`) or another runner's bare name.
fn generic_id(name: &str) -> TestId {
    match name.split_once("::") {
        Some((file, case)) if is_python_file(file) && !case.is_empty() => {
            TestId::new(Runner::Pytest, file, "", case)
        }
        _ => TestId::new(Runner::Other, "", "", name),
    }
}

/// Insert or update a case by identity (a later status wins, e.g. the failure
/// summary after the run).
fn upsert(cases: &mut Vec<TestCase>, id: TestId, status: Status, line: usize) {
    if let Some(c) = cases.iter_mut().find(|c| c.id == id) {
        c.status = status;
    } else {
        let label = match id.runner {
            Runner::Pytest => format!("{}::{}", id.target, id.case),
            Runner::Cargo | Runner::GoTest | Runner::Ctest | Runner::NodeTest | Runner::Other => {
                id.case.clone()
            }
        };
        cases.push(TestCase {
            id,
            label,
            status,
            location: None,
            output_line: line,
        });
    }
}

/// Point a case's raw-output link at its failure block's header.
fn mark_output(cases: &mut [TestCase], runner: Runner, target: &str, name: &str, line: usize) {
    if let Some(c) = cases
        .iter_mut()
        .find(|c| c.id.runner == runner && c.id.target == target && c.id.case == name)
    {
        c.output_line = line;
    }
}

/// The target named by a cargo `Running <what> (<path>)` or `Doc-tests <crate>`
/// header line, or `None` for any other line.
fn target_header(line: &str) -> Option<Target> {
    if let Some(krate) = line.strip_prefix("Doc-tests ") {
        let krate = krate.trim();
        return (!krate.is_empty()).then(|| Target {
            label: format!("doc-tests {krate}"),
            package: krate.replace('_', "-"),
        });
    }
    let rest = line.strip_prefix("Running ")?;
    let (label, binary) = match rest.split_once(" (") {
        Some((label, path)) => (label.trim(), path.trim_end_matches(')')),
        None => (rest.trim(), ""),
    };
    if label.is_empty() {
        return None;
    }
    Some(Target {
        label: label.to_string(),
        package: package_of(label, binary),
    })
}

/// The package a cargo test binary belongs to: the directory after `build/`
/// in cargo's per-package build-dir layout (`target/debug/build/PKG/HASH/out/…`),
/// else, for a unit-test binary (`deps/CRATE-HASH`), the crate name with `_`
/// read as `-`. Empty when the binary does not say (an integration test in
/// the flat `deps/` layout is named after its file, not its package).
fn package_of(label: &str, binary: &str) -> String {
    let parts: Vec<&str> = binary.split(['/', '\\']).collect();
    for (i, part) in parts.iter().enumerate() {
        if *part == "build"
            && let Some(pkg) = parts.get(i.saturating_add(1))
            && parts.get(i.saturating_add(3)) == Some(&"out")
        {
            return (*pkg).to_string();
        }
    }
    if label.starts_with("unittests ")
        && let Some(file) = parts.last()
    {
        let stem = file.trim_end_matches(".exe");
        let krate = stem.rsplit_once('-').map_or(stem, |(k, _)| k);
        return krate.replace('_', "-");
    }
    String::new()
}

/// The cargo target-selection flag for a target label: `--lib`, `--bins`,
/// `--bin NAME`, `--test NAME`, `--bench NAME`, `--example NAME` or `--doc`.
fn cargo_selector(label: &str) -> Option<String> {
    if label.starts_with("doc-tests ") {
        return Some("--doc".to_string());
    }
    if let Some(path) = label.strip_prefix("unittests ") {
        let path = path.trim().replace('\\', "/");
        if path == "src/main.rs" {
            return Some("--bins".to_string());
        }
        if let Some(bin) = path.strip_prefix("src/bin/") {
            return Some(format!("--bin {}", shell_quote(&target_stem(bin))));
        }
        return Some("--lib".to_string());
    }
    let path = label.trim().replace('\\', "/");
    let (kind, rest) = path.split_once('/')?;
    let flag = match kind {
        "tests" => "--test",
        "benches" => "--bench",
        "examples" => "--example",
        _ => return None,
    };
    Some(format!("{flag} {}", shell_quote(&target_stem(rest))))
}

/// A target's name from its path under `tests/`, `src/bin/`, …: the file
/// stem, or the directory of a `NAME/main.rs`.
fn target_stem(rest: &str) -> String {
    match rest.split_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => rest.trim_end_matches(".rs").to_string(),
    }
}

/// `s` as one shell word: unchanged when it needs no quoting, else
/// single-quoted with any `'` spelled `'\''`.
fn shell_quote(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.:/=@%+,".contains(c));
    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// Whether a line says the runner found no tests: libtest's `running 0 tests`,
/// pytest's `collected 0 items` or `no tests ran`.
fn is_zero_tests_line(line: &str) -> bool {
    line == "running 0 tests"
        || line.starts_with("collected 0 items")
        || line.contains("no tests ran")
        || line.contains("no tests to run")
        || line.starts_with("No tests were found")
        || line == "ℹ tests 0"
}

/// Whether a line starts a compile or collection error: rustc's
/// `error:`/`error[E…]` (but not cargo's own `error: test failed` note after
/// failing tests), or pytest's `ERROR collecting` / `ERROR ` summary lines.
fn is_error_line(line: &str) -> bool {
    (line.starts_with("error:") && !line.starts_with("error: test failed"))
        || line.starts_with("error[")
        || line.starts_with("ERROR ")
        || line.contains("= ERRORS =")
        || line.ends_with("[build failed]")
        || line.ends_with("[setup failed]")
}

/// The test named by a pytest failure-section header `____ NAME ____`.
fn pytest_failure_header(line: &str) -> Option<&str> {
    let inner = line.strip_prefix("__")?.strip_suffix("__")?;
    let name = inner.trim_matches('_').trim();
    (!name.is_empty() && !name.contains(' ')).then_some(name)
}

/// `(file, line)` from a pytest traceback line `path/to/test_x.py:12: …`.
fn pytest_location(line: &str) -> Option<(String, usize)> {
    let mut parts = line.splitn(3, ':');
    let file = parts.next()?.trim();
    let line_no: usize = parts.next()?.trim().parse().ok()?;
    parts.next()?;
    is_python_file(file).then(|| (file.to_string(), line_no))
}

/// Whether `file` names a Python source file (`.py`, any case).
fn is_python_file(file: &str) -> bool {
    std::path::Path::new(file)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
}

/// Drop a trailing pytest progress marker such as ` [ 50%]` or ` [100%]`, so
/// `name PASSED [100%]` reads as `name PASSED`.
fn strip_progress(line: &str) -> &str {
    if let Some(i) = line.rfind(" [")
        && line.ends_with("%]")
        && let Some(pct) = line.get(i.saturating_add(2)..line.len().saturating_sub(2))
        && pct.trim().chars().all(|c| c.is_ascii_digit())
        && let Some(head) = line.get(..i)
    {
        return head.trim_end();
    }
    line
}

/// Extract a `<file>:<line>` from a `thread '…' panicked at <file>:<line>:<col>`
/// line (or a bare `<file>:<line>:<col>` prefix).
fn panic_location(line: &str) -> Option<(String, usize)> {
    let after = line
        .rsplit_once("panicked at ")
        .map_or(line, |(_, after)| after);
    let mut parts = after.trim().splitn(3, ':');
    let file = parts.next()?.trim();
    let line_no: usize = parts.next()?.trim().parse().ok()?;
    // Reject prose like `note: 3 failed` that merely contains a colon: a real
    // path has a separator or an extension.
    if file.is_empty() || !file.contains(['/', '.']) {
        return None;
    }
    Some((file.to_string(), line_no))
}

#[cfg(test)]
mod tests;

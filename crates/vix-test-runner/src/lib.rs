//! Parse test-runner output into a pass/fail list with jump-to-failure
//! locations, a stable identity per case, and an outcome for the whole suite.
//! Supports `cargo test`'s libtest format and the common
//! `name PASSED/FAILED/SKIPPED` shape (pytest `-v`, many others).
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
    /// pytest: the file of the node id. Empty when unknown.
    pub target: String,
    /// Cargo: the package the target belongs to, when the output names it
    /// (see the spec); empty otherwise.
    pub package: String,
    /// The case inside the target: the libtest path (`tests::round_trip`) or
    /// the pytest node id after the file (`TestX::test_y[1]`).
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
            Runner::Pytest | Runner::Other => None,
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

    for (n, line) in output.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(t) = target_header(trimmed) {
            target = t;
            failure = None;
            continue;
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
            Runner::Cargo | Runner::Other => id.case.clone(),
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
}

/// Whether a line starts a compile or collection error: rustc's
/// `error:`/`error[E…]` (but not cargo's own `error: test failed` note after
/// failing tests), or pytest's `ERROR collecting` / `ERROR ` summary lines.
fn is_error_line(line: &str) -> bool {
    (line.starts_with("error:") && !line.starts_with("error: test failed"))
        || line.starts_with("error[")
        || line.starts_with("ERROR ")
        || line.contains("= ERRORS =")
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

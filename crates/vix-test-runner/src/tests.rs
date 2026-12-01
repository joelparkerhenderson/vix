//! Unit tests of the output parser, the identities and the suite outcome.

use super::*;

#[test]
fn unknown_libtest_tails_and_pytest_skips() {
    // A bench line is no test result.
    assert_eq!(
        parse("test bench_x ... bench:       12 ns/iter (+/- 1)"),
        []
    );
    let r = parse("tests/a.py::t SKIPPED");
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].status, Status::Ignore);
}

#[test]
fn panic_location_rejects_prose_with_a_number() {
    assert_eq!(panic_location("warning: 3: oops"), None);
    assert_eq!(panic_location(":3:4"), None);
    assert_eq!(
        panic_location("src/a.rs:3:4"),
        Some(("src/a.rs".to_string(), 3))
    );
}

#[test]
fn parses_cargo_test_output() {
    let out = "\
running 3 tests
test mod_a::works ... ok
test mod_a::ignored_one ... ignored
test mod_b::breaks ... FAILED

failures:

---- mod_b::breaks stdout ----
thread 'mod_b::breaks' panicked at src/lib.rs:42:5:
assertion failed

test result: FAILED. 1 passed; 1 failed; 1 ignored;
";
    let results = parse(out);
    assert_eq!(results.len(), 3);
    let (p, f, i) = tally(&results);
    assert_eq!((p, f, i), (1, 1, 1));
    let broken = results.iter().find(|r| r.name == "mod_b::breaks").unwrap();
    assert_eq!(broken.status, Status::Fail);
    assert_eq!(broken.location, Some(("src/lib.rs".to_string(), 42)));
    // The suite view links the failure to its block in the raw output.
    let suite = parse_suite(out, 101, false);
    assert_eq!(suite.outcome, SuiteOutcome::Failed);
    let case = suite
        .cases
        .iter()
        .find(|c| c.id.case == "mod_b::breaks")
        .unwrap();
    assert_eq!(case.output_line, 7);
    assert_eq!(case.id.runner, Runner::Cargo);
}

#[test]
fn parses_pytest_style() {
    let out = "tests/test_x.py::test_ok PASSED\ntests/test_x.py::test_bad FAILED\n";
    let results = parse(out);
    assert_eq!(tally(&results), (1, 1, 0));
}

#[test]
fn empty_output_has_no_results() {
    assert_eq!(
        parse("compiling...\nwarning: unused\n"),
        [] as [TestResult; 0]
    );
}

const TWO_TARGETS: &str = "\
     Running unittests src/lib.rs (target/debug/deps/my_pkg-1a2b)
test tests::round_trip ... FAILED
     Running tests/it.rs (target/debug/deps/it-3c4d)
test tests::round_trip ... ok

failures:

---- tests::round_trip stdout ----
";

#[test]
fn same_name_in_two_targets_stays_distinct() {
    let r = parse(TWO_TARGETS);
    assert_eq!(r.len(), 2);
    assert_eq!(tally(&r), (1, 1, 0));
    assert!(
        r.iter()
            .any(|t| t.status == Status::Fail && t.name.ends_with("[unittests src/lib.rs]"))
    );
}

#[test]
fn same_name_cases_keep_their_own_identity_and_rerun() {
    let suite = parse_suite(TWO_TARGETS, 101, false);
    assert_eq!(suite.outcome, SuiteOutcome::Failed);
    assert_eq!(suite.cases.len(), 2);
    let failed = suite
        .cases
        .iter()
        .find(|c| c.status == Status::Fail)
        .unwrap();
    assert_eq!(failed.id.target, "unittests src/lib.rs");
    assert_eq!(failed.id.package, "my-pkg");
    assert_eq!(failed.id.case, "tests::round_trip");
    assert_eq!(
        failed.id.rerun_command().as_deref(),
        Some("cargo test -p my-pkg --lib -- --exact tests::round_trip")
    );
    let passed = suite
        .cases
        .iter()
        .find(|c| c.status == Status::Pass)
        .unwrap();
    assert_eq!(
        passed.id.package, "",
        "the flat deps/ layout names no package"
    );
    assert_eq!(
        passed.id.rerun_command().as_deref(),
        Some("cargo test --test it -- --exact tests::round_trip")
    );
    assert_ne!(failed.id, passed.id);
}

#[test]
fn the_build_dir_layout_names_the_package() {
    let out = "Running unittests src/lib.rs (target/debug/build/vix-x/0abc/out/vix_x-0abc)\n\
               test t::a ... ok\n";
    let suite = parse_suite(out, 0, false);
    assert_eq!(suite.cases[0].id.package, "vix-x");
    assert_eq!(suite.outcome, SuiteOutcome::Passed);
}

#[test]
fn cargo_selectors_cover_every_target_kind() {
    let sel = |l: &str| cargo_selector(l);
    assert_eq!(sel("unittests src/lib.rs").as_deref(), Some("--lib"));
    assert_eq!(sel("unittests src/main.rs").as_deref(), Some("--bins"));
    assert_eq!(
        sel("unittests src/bin/tool.rs").as_deref(),
        Some("--bin tool")
    );
    assert_eq!(
        sel("unittests src/bin/tool/main.rs").as_deref(),
        Some("--bin tool")
    );
    assert_eq!(sel("tests/it/main.rs").as_deref(), Some("--test it"));
    assert_eq!(sel("benches/b.rs").as_deref(), Some("--bench b"));
    assert_eq!(sel("examples/e.rs").as_deref(), Some("--example e"));
    assert_eq!(sel("doc-tests my_pkg").as_deref(), Some("--doc"));
    assert_eq!(sel("elsewhere.rs"), None);
    assert_eq!(sel(""), None);
}

#[test]
fn doc_tests_rerun_with_a_quoted_case() {
    let out = "Doc-tests my_pkg\n\
               test src/lib.rs - parse (line 7) ... FAILED\n";
    let suite = parse_suite(out, 101, false);
    let case = &suite.cases[0];
    assert_eq!(case.id.package, "my-pkg");
    assert_eq!(
        case.id.rerun_command().as_deref(),
        Some("cargo test -p my-pkg --doc -- --exact 'src/lib.rs - parse (line 7)'")
    );
    assert_eq!(shell_quote("it's"), r"'it'\''s'");
}

#[test]
fn pytest_progress_suffix_is_ignored() {
    let r = parse("tests/a.py::t PASSED [100%]\ntests/a.py::u FAILED [ 50%]\n");
    assert_eq!(tally(&r), (1, 1, 0));
    assert_eq!(r[0].name, "tests/a.py::t");
}

#[test]
fn pytest_cases_have_file_identity_location_and_rerun() {
    let out = "\
collected 2 items

tests/test_x.py::TestA::test_ok[1] PASSED                                 [ 50%]
tests/test_x.py::test_bad FAILED                                          [100%]

=================================== FAILURES ===================================
___________________________________ test_bad ___________________________________

    def test_bad():
>       assert 1 == 2
E       assert 1 == 2

tests/test_x.py:5: AssertionError
=========================== short test summary info ============================
FAILED tests/test_x.py::test_bad - assert 1 == 2
========================= 1 failed, 1 passed in 0.01s ==========================
";
    let suite = parse_suite(out, 1, false);
    assert_eq!(suite.outcome, SuiteOutcome::Failed);
    assert_eq!(suite.tally(), (1, 1, 0));
    let bad = suite
        .cases
        .iter()
        .find(|c| c.status == Status::Fail)
        .unwrap();
    assert_eq!(bad.id.runner, Runner::Pytest);
    assert_eq!(bad.id.target, "tests/test_x.py");
    assert_eq!(bad.id.case, "test_bad");
    assert_eq!(bad.label, "tests/test_x.py::test_bad");
    assert_eq!(bad.location, Some(("tests/test_x.py".to_string(), 5)));
    assert_eq!(bad.output_line, 6);
    assert_eq!(
        bad.id.rerun_command().as_deref(),
        Some("python -m pytest -v tests/test_x.py::test_bad")
    );
    let ok = suite
        .cases
        .iter()
        .find(|c| c.status == Status::Pass)
        .unwrap();
    assert_eq!(ok.id.case, "TestA::test_ok[1]");
    assert_eq!(
        ok.id.rerun_command().as_deref(),
        Some("python -m pytest -v 'tests/test_x.py::TestA::test_ok[1]'")
    );
}

#[test]
fn a_compile_failure_is_a_process_failure_with_its_error_line() {
    let out = "   Compiling a v0.1.0\nerror[E0425]: cannot find value `x`\n\
               error: could not compile `a` (lib test) due to 1 previous error\n";
    let suite = parse_suite(out, 101, false);
    assert_eq!(
        suite.outcome,
        SuiteOutcome::ProcessFailed { exit_code: 101 }
    );
    assert_eq!(suite.error_line, Some(1));
    assert_eq!(suite.cases, [] as [TestCase; 0]);
}

#[test]
fn a_pytest_collection_error_is_a_process_failure() {
    let out = "collected 0 items / 1 error\n\n==================================== ERRORS ====================================\n\
               ________________________ ERROR collecting tests/test_y.py ________________________\n\
               E   ModuleNotFoundError: No module named 'nope'\n\
               ERROR tests/test_y.py\n!!!!!!!!!!!!!!!!!!!! Interrupted: 1 error during collection !!!!!!!!!!!!!!!!!!!!\n";
    let suite = parse_suite(out, 2, false);
    assert_eq!(suite.outcome, SuiteOutcome::ProcessFailed { exit_code: 2 });
    assert_eq!(suite.error_line, Some(2));
}

#[test]
fn a_runner_that_finds_no_tests_says_so() {
    let cargo = parse_suite(
        "running 0 tests\n\ntest result: ok. 0 passed; 0 failed\n",
        0,
        false,
    );
    assert_eq!(cargo.outcome, SuiteOutcome::NoTests);
    // pytest exits 5 when it collects nothing.
    let pytest = parse_suite(
        "collected 0 items\n\n=== no tests ran in 0.01s ===\n",
        5,
        false,
    );
    assert_eq!(pytest.outcome, SuiteOutcome::NoTests);
}

#[test]
fn unrecognised_cancelled_and_crashed_runs_have_their_own_outcome() {
    assert_eq!(
        parse_suite("all good!\n", 0, false).outcome,
        SuiteOutcome::Unrecognized
    );
    assert_eq!(
        parse_suite("test a ... FAILED\n", 1, true).outcome,
        SuiteOutcome::Cancelled
    );
    // Passing cases, then the process died: still a failed suite.
    assert_eq!(
        parse_suite("test a ... ok\n", 101, false).outcome,
        SuiteOutcome::ProcessFailed { exit_code: 101 }
    );
    assert_eq!(
        parse_suite("test a ... ok\n", 0, false).outcome,
        SuiteOutcome::Passed
    );
}

#[test]
fn other_runners_have_no_rerun() {
    let suite = parse_suite("spec_one PASSED\n", 0, false);
    assert_eq!(suite.cases[0].id.runner, Runner::Other);
    assert_eq!(suite.cases[0].id.rerun_command(), None);
    assert_eq!(
        TestId::new(Runner::Pytest, "", "", "t").rerun_command(),
        None
    );
    assert_eq!(TestId::new(Runner::Cargo, "", "", "").rerun_command(), None);
    assert_eq!(
        TestId::new(Runner::Cargo, "", "", "a::b")
            .rerun_command()
            .as_deref(),
        Some("cargo test -- --exact a::b")
    );
}

#[test]
fn a_rerun_merges_into_the_previous_suite() {
    let mut suite = parse_suite(TWO_TARGETS, 101, false);
    let failed = suite
        .cases
        .iter()
        .find(|c| c.status == Status::Fail)
        .unwrap()
        .clone();
    let label = failed.label.clone();
    // Rerunning only the failed case, now passing, replaces just that row.
    let rerun_out = "Running unittests src/lib.rs (target/debug/deps/my_pkg-1a2b)\n\
                     test tests::round_trip ... ok\n";
    suite.merge(parse_suite(rerun_out, 0, false), 10);
    assert_eq!(suite.cases.len(), 2);
    assert_eq!(suite.tally(), (2, 0, 0));
    assert_eq!(suite.outcome, SuiteOutcome::Passed);
    let row = suite.cases.iter().find(|c| c.id == failed.id).unwrap();
    assert_eq!(row.label, label, "the qualified label survives the rerun");
    assert_eq!(
        row.output_line, 11,
        "its link points past the earlier output"
    );
    // A rerun that fails to build keeps the rows and reports the failure.
    suite.merge(
        parse_suite("error: could not compile `a`\n", 101, false),
        12,
    );
    assert_eq!(suite.cases.len(), 2);
    assert_eq!(
        suite.outcome,
        SuiteOutcome::ProcessFailed { exit_code: 101 }
    );
    assert_eq!(suite.error_line, Some(12));
    // A new failing case is added.
    suite.merge(parse_suite("test other ... FAILED\n", 101, false), 13);
    assert_eq!(suite.cases.len(), 3);
    assert_eq!(suite.outcome, SuiteOutcome::Failed);
}

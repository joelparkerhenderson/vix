//! Every test a spec names exists (T920, `spec/test/index.md`, "Every test a
//! spec names exists").
//!
//! `IntelliJ`'s plugin specs link a test beside each requirement and fail when
//! a link breaks (`spec/lessons/intellij`, lesson 1). Vix's specs name their
//! tests in backticks, so this reads every markdown page under `spec/`,
//! `crates/*/spec/` and `gui/**/spec/` and checks each code span that has
//! the shape of a test reference (`support/spec_refs.rs`):
//!
//! - `<path>.rs::<name>` with the path under a `tests/` directory: a
//!   `#[test]` fn `name` must be in that file;
//! - `<module>::<name>` where `<module>.rs` is a file under a `tests/`
//!   directory and `name` is lower case with at least three words (test
//!   names are sentences; `org::agenda` is a function, `pdf::MAX_FILE_BYTES`
//!   a constant): a `#[test]` fn `name` must be in a file of that name.
//!
//! A span of that shape that is not a test goes in [`NOT_TESTS`] with its
//! reason. A requirement with no test says so on a line that starts
//! `Untested:` followed by what is missing; the lines are counted in
//! `docs/reference/quality-metrics.md`.

use std::collections::BTreeSet;

use crate::quality_metrics::metrics::{spec_pages, untested_reason};
use crate::spec_refs::{TestIndex, TestRef, code_spans, repo};

/// Spans that have a test reference's shape but name something else, each
/// with its reason. An entry no spec writes any more fails, so the list only
/// holds live exceptions.
const NOT_TESTS: &[(&str, &str)] = &[
    (
        "catalog::read_sqlite_schema",
        "a function of vix_db::catalog; catalog.rs is also a test file name",
    ),
    (
        "catalog::sqlite_read_only_url",
        "a function of vix_db::catalog; catalog.rs is also a test file name",
    ),
    (
        "menu::set_theme_names",
        "a function of vix_menu; menu.rs is also a test file name",
    ),
    (
        "palette::symbol_in_line",
        "a function of vix_palette; palette.rs is also a test file name",
    ),
];

/// The test `span` refers to, when it has the shape this check reads.
fn test_reference(span: &str, index: &TestIndex) -> Option<TestRef> {
    let reference = TestRef::parse(span)?;
    let checked = match &reference {
        TestRef::InFile { path, .. } => path.contains("/tests/") || path.starts_with("tests/"),
        TestRef::InModule { module, name } => {
            index.is_test_module(module)
                && name.split('_').count() >= 3
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }
    };
    checked.then_some(reference)
}

/// The problems of one page: `rel` is its path, for the message. Spans in
/// `allowed` are skipped and recorded in `used`.
fn page_problems(
    rel: &str,
    text: &str,
    index: &TestIndex,
    allowed: &BTreeSet<&str>,
    used: &mut BTreeSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for span in code_spans(text) {
        if allowed.contains(span) {
            used.insert(span.to_string());
            continue;
        }
        if let Some(reference) = test_reference(span, index)
            && let Err(why) = index.check(&reference)
        {
            out.push(format!("{rel}: `{span}`: {why}"));
        }
    }
    for (n, line) in text.lines().enumerate() {
        if untested_reason(line).is_some_and(str::is_empty) {
            out.push(format!(
                "{rel}:{}: an \"Untested:\" line says what has no test",
                n + 1
            ));
        }
    }
    out
}

#[test]
fn every_test_a_spec_names_exists() {
    let root = repo();
    let index = TestIndex::build(&root);
    let allowed: BTreeSet<&str> = NOT_TESTS.iter().map(|(span, _)| *span).collect();
    let mut used = BTreeSet::new();
    let mut problems = Vec::new();
    let pages = spec_pages(&root);
    assert!(
        pages.len() > 100,
        "the spec pages are found: {}",
        pages.len()
    );
    for page in &pages {
        let text = std::fs::read_to_string(page).expect("read spec page");
        let rel = page
            .strip_prefix(&root)
            .unwrap_or(page)
            .display()
            .to_string();
        problems.extend(page_problems(&rel, &text, &index, &allowed, &mut used));
    }
    for (span, why) in NOT_TESTS {
        assert!(!why.is_empty(), "{span}: an allowlist entry says why");
        if !used.contains(*span) {
            problems.push(format!(
                "NOT_TESTS: `{span}` is in no spec any more; drop it"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_planted_broken_test_name_fails() {
    let root = repo();
    let index = TestIndex::from_modules(&root, &[("keymaps", &["a_test_that_exists"])]);
    let allowed = BTreeSet::new();
    let mut used = BTreeSet::new();
    let page = "Kept by `keymaps::a_test_that_exists`.\n\
                Renamed: `keymaps::a_test_that_was_renamed`.\n\
                A function, not a test: `keymaps::lookup`, `org::agenda_items_for_today`.\n\
                In a file: `tui/tests/no_such_file.rs::some_test_name`.\n\
                Untested:\n\
                Untested: the Windows renderer.\n";
    let problems = page_problems("planted.md", page, &index, &allowed, &mut used);
    assert_eq!(problems.len(), 3, "{problems:#?}");
    assert!(
        problems[0].contains("a_test_that_was_renamed"),
        "{problems:#?}"
    );
    assert!(
        problems[1].contains("no_such_file.rs does not exist"),
        "{problems:#?}"
    );
    assert!(problems[2].starts_with("planted.md:5:"), "{problems:#?}");
    // The real index finds this very test by its module.
    let real = TestIndex::build(&root);
    let me = TestRef::parse("spec_test_names::a_planted_broken_test_name_fails").expect("shape");
    assert_eq!(real.check(&me), Ok(()));
}

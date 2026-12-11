//! The quality-metrics dashboard's counters (T833,
//! `tests/support/quality_metrics.rs`, which writes
//! `docs/reference/quality-metrics.md` through `list_commands --write`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

#[path = "support/quality_metrics.rs"]
pub(crate) mod metrics;

use metrics::{
    Catalog, LONG_FILE_LINES, Smells, add_catalog_file, allowlist, count_file, count_smells, mask,
    percent, round_to, rounded_lines, smells, smells_tsv, thousands,
};

/// T995: calls and attributes in code count; ones in comments, strings and
/// the test module, and lines marked `SMELL(reason)`, do not.
#[test]
fn smells_count_code_outside_tests_and_skip_declared_lines() {
    let src = r##"
#![allow(dead_code, reason = "x")]
// a.unwrap() in a comment, and "#[allow(" too
fn f(a: Option<u8>) -> u8 {
    let s = "b.unwrap() .expect(";
    let n = a.unwrap();
    let m = a.expect("set"); // SMELL(checked above)
    #[expect(unused, reason = "x")]
    let k = a.unwrap_or(0).max(a.expect("set"));
    n + m + k
}
// TODO: tidy this
// TODO(T123): tracked
// FIXME later, see T9
// FIXME now
// TODO SMELL(waiting for upstream)
// Org's TODO keyword in a sentence is no note
const NOTE: &str = "TODO: in a string // TODO: still the string";
/// FIXME(someone) in a doc comment counts
#[cfg(test)]
mod tests {
    #[allow(clippy::unwrap_used)]
    fn t() { None::<u8>.unwrap(); } // TODO
}
"##;
    assert_eq!(
        count_smells(src),
        Smells {
            long: 0,
            unwraps: 2,
            suppressions: 2,
            todos: 3,
        }
    );
    // A file with a test outside a test module is a test module itself.
    assert_eq!(
        count_smells("#[test]\nfn t() { None::<u8>.unwrap(); } // TODO\n"),
        Smells::default()
    );
}

/// T995: a file over the limit reports its length, unless its first ten
/// lines declare it.
#[test]
fn a_long_file_reports_its_length_unless_declared() {
    let body = "fn f() {}\n".repeat(LONG_FILE_LINES);
    assert_eq!(count_smells(&body).long, 0, "exactly the limit is fine");
    let long = format!("{body}fn g() {{}}\n");
    assert_eq!(count_smells(&long).long, LONG_FILE_LINES + 1);
    let declared = format!("// SMELL(generated table)\n{long}");
    assert_eq!(count_smells(&declared).long, 0);
    let late = format!("{long}// SMELL(too late to count)\n");
    assert_eq!(count_smells(&late).long, LONG_FILE_LINES + 2);
}

/// T995: only non-test files under a package's `src/` are scanned, and the
/// table has one tab-separated line per file with a smell.
#[test]
fn the_smell_table_covers_non_test_source_files_only() {
    let root = std::env::temp_dir().join(format!("vix-smells-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let put = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let smelly = "fn f() { None::<u8>.unwrap(); }\n";
    put("tui/Cargo.toml", "");
    put("tui/src/app.rs", smelly);
    put("tui/src/app/tests.rs", smelly);
    put("tui/src/app/git_tests.rs", smelly);
    put("tui/tests/it.rs", smelly);
    put("tui/examples/ex.rs", smelly);
    put("crates/vix-a/Cargo.toml", "");
    put("crates/vix-a/src/lib.rs", "// TODO one\nfn g() {}\n");
    put("crates/vix-a/src/clean.rs", "fn h() {}\n");
    put("crates/not-a-crate/src/lib.rs", smelly);
    put("gui/vix-g/Cargo.toml", "");
    put("gui/vix-g/src/main.rs", "#[allow(dead_code)]\nfn m() {}\n");
    let found = smells(&root);
    assert_eq!(
        found.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "crates/vix-a/src/lib.rs",
            "gui/vix-g/src/main.rs",
            "tui/src/app.rs"
        ]
    );
    assert_eq!(
        smells_tsv(&root),
        "crates/vix-a/src/lib.rs\t0\t0\t0\t1\n\
         gui/vix-g/src/main.rs\t0\t0\t1\t0\n\
         tui/src/app.rs\t0\t1\t0\t0\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mask_keeps_offsets_and_blanks_comments_and_literals() {
    let src = "let s = \"#[test] é\"; // #[test]\n/* a /* #[test] */ b */ fn f<'a>(c: char) { 'x'; '\\''; r#\"#[test]\"#; }\n";
    let m = mask(src);
    assert_eq!(m.len(), src.len());
    assert!(!m.contains("#[test]"), "{m}");
    assert!(m.contains("fn f<'a>(c: char)"), "lifetimes stay code: {m}");
    assert_eq!(m.lines().count(), src.lines().count());
    assert!(m.contains("r#\"") && m.contains("\"#;"), "{m}");
}

#[test]
fn raw_identifiers_and_byte_strings_are_handled() {
    let m = mask("let r#type = br\"#[test]\"; #[test] fn t() {}");
    assert_eq!(m.matches("#[test]").count(), 1, "{m}");
    assert!(m.contains("r#type"));
}

#[test]
fn counts_tests_properties_ignores_and_suppressions() {
    let src = r##"
#![allow(dead_code, reason = "x")]
#[test]
fn a() {}
#[tokio::test(flavor = "current_thread")]
async fn b() {}
#[test]
#[ignore = "needs a real Vim"]
fn c() {}
#[test]
#[ignore = "flaky: T9, races the watcher"]
fn d() {}
#[test]
#[ignore]
fn e() {}
#[ignore_me]
fn f() {}
proptest! {
    #[test]
    fn p1(x in 0..3u8) { prop_assert!(x < 3, "{}", "}"); }
    #[test]
    fn p2(x in any::<u8>()) { let _ = x; }
}
#[expect(clippy::too_many_lines, reason = "y")]
fn g() { let _ = "#[test] #[ignore] proptest! {"; }
// #[test] #[ignore]
"##;
    let c = count_file(src);
    assert_eq!(c.tests, 7, "{c:?}");
    assert_eq!(c.properties, 2);
    assert_eq!(c.proptest_blocks, 1);
    assert_eq!(c.ignored, 3);
    assert_eq!(c.flaky, 1);
    assert_eq!(c.suppressions, 2);
    assert_eq!(c.lines, src.lines().count());
}

#[test]
fn catalog_counts_keys_per_locale() {
    let mut cat = Catalog::default();
    add_catalog_file(
        &mut cat,
        "_version: 2\na.one:\n  en: \"One\"\n  fr: \"Un\"\na.two:\n  en: |\n    Two\n  fr: \"\"\n",
    )
    .unwrap();
    add_catalog_file(&mut cat, "b.three:\n  en: \"Three\"\n  tlh: \"wej\"\n").unwrap();
    assert_eq!(cat.files, 2);
    assert_eq!(cat.keys, 3);
    assert_eq!(cat.per_locale.get("en"), Some(&3));
    assert_eq!(
        cat.per_locale.get("fr"),
        Some(&1),
        "an empty string is missing"
    );
    assert_eq!(cat.per_locale.get("tlh"), Some(&1));
    assert!(add_catalog_file(&mut cat, "- a list").is_err());
}

#[test]
fn allowlists_count_entries_and_their_numbers() {
    let src = "const PRINT_ALLOWED: &[(&str, usize, &str)] = &[\n    (\n        \"a.rs\",\n        13,\n        \"why\",\n    ),\n    (\n        \"b.rs\",\n        2,\n        \"3\",\n    ),\n];\nconst SINK_ALLOWED: &[(&str, &str, &str)] = &[];\n";
    assert_eq!(allowlist(src, "PRINT_ALLOWED"), Some((2, 15)));
    assert_eq!(allowlist(src, "SINK_ALLOWED"), Some((0, 0)));
    assert_eq!(allowlist(src, "MISSING"), None);
}

#[test]
fn percent_rounds_down_to_one_decimal() {
    assert_eq!(percent(4020, 4024), "99.9%");
    assert_eq!(percent(5, 5), "100.0%");
    assert_eq!(percent(0, 7), "0.0%");
    assert_eq!(percent(1, 0), "n/a");
}

#[test]
fn the_real_allowlists_are_found() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let lints = std::fs::read_to_string(root.join("tests/code_lints.rs")).unwrap();
    let (files, prints) = allowlist(&lints, "PRINT_ALLOWED").expect("PRINT_ALLOWED moved");
    assert!(
        files > 0 && prints >= files,
        "{files} files, {prints} prints"
    );
    assert!(
        allowlist(&lints, "SINK_ALLOWED").is_some(),
        "SINK_ALLOWED moved"
    );
}

#[test]
fn thousands_groups_digits() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1000), "1,000");
    assert_eq!(thousands(330_838), "330,838");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

#[test]
fn round_to_rounds_halves_up_and_never_overflows() {
    assert_eq!(round_to(1_249, 100), 1_200);
    assert_eq!(round_to(1_250, 100), 1_300);
    assert_eq!(round_to(340_985, 1000), 341_000);
    assert_eq!(round_to(49, 100), 0);
    assert_eq!(round_to(7, 0), 7, "a zero step leaves the count alone");
    assert_eq!(
        round_to(usize::MAX, 1000),
        usize::MAX,
        "overflow keeps the count"
    );
}

#[test]
fn rounded_lines_hide_small_edits() {
    assert_eq!(rounded_lines(0, 100), "0");
    assert_eq!(rounded_lines(1, 100), "<50");
    assert_eq!(rounded_lines(49, 100), "<50");
    assert_eq!(rounded_lines(50, 100), "100");
    assert_eq!(rounded_lines(114_112, 100), "114,100");
    assert_eq!(
        rounded_lines(114_140, 100),
        "114,100",
        "a 28-line edit does not show"
    );
    assert_eq!(rounded_lines(499, 1000), "<500");
    assert_eq!(rounded_lines(340_985, 1000), "341,000");
}

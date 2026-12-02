//! The App acceptance table (T813, `spec/acceptance/index.md`) agrees with
//! the tests and the specs it names.
//!
//! Each row (`AT-n`, the promise, `module::test`, the owning spec links)
//! names one cross-feature promise, the `#[test]` in
//! `tui/tests/integration/<module>.rs` that keeps it, and at least two owning
//! specs, each of which must name the test and link the table. Every test in
//! `tui/tests/integration/acceptance.rs` must be in the table.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// One promise of the table.
struct Row {
    id: String,
    module: String,
    test: String,
    specs: Vec<PathBuf>,
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tui/ has a parent")
        .to_path_buf()
}

/// The targets of the markdown links in `cell`.
fn links(cell: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find("](") {
        let after = &rest[start + 2..];
        let Some(end) = after.find(')') else { break };
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

fn rows(page: &Path) -> Vec<Row> {
    let text = fs::read_to_string(page).expect("spec/acceptance/index.md exists");
    let dir = page.parent().expect("the page has a directory");
    text.lines()
        .filter(|l| l.starts_with("| AT-"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            assert!(cells.len() >= 6, "a row has four cells: {line}");
            let cell = cells[3].trim_matches('`');
            let (module, function) = cell
                .split_once("::")
                .unwrap_or_else(|| panic!("the test is `module::name`: {line}"));
            let specs = links(cells[4])
                .into_iter()
                .map(|href| {
                    let path = dir.join(href.split('#').next().unwrap_or(href));
                    fs::canonicalize(&path)
                        .unwrap_or_else(|e| panic!("{}: owning spec {href}: {e}", cells[1]))
                })
                .collect();
            Row {
                id: cells[1].to_string(),
                module: module.to_string(),
                test: function.to_string(),
                specs,
            }
        })
        .collect()
}

/// The names of the `#[test]` functions in `source`.
fn test_fns(source: &str) -> BTreeSet<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(rest) = line.trim_start().strip_prefix("fn ") else {
            continue;
        };
        let Some(name) = rest.split('(').next() else {
            continue;
        };
        let attrs = lines[..i]
            .iter()
            .rev()
            .map(|l| l.trim())
            .take_while(|l| l.starts_with("#[") || l.starts_with("///"));
        if attrs.into_iter().any(|l| l == "#[test]") {
            out.insert(name.to_string());
        }
    }
    out
}

#[test]
fn the_acceptance_table_names_real_tests_linked_from_both_owning_specs() {
    let root = repo();
    let page = root.join("spec/acceptance/index.md");
    let rows = rows(&page);
    assert!(rows.len() >= 2, "the table lists its promises");
    let integration = root.join("tui/tests/integration");
    let mut ids = BTreeSet::new();
    let mut tests = BTreeSet::new();
    let mut problems = Vec::new();
    for row in &rows {
        if !ids.insert(row.id.clone()) {
            problems.push(format!("{}: listed twice", row.id));
        }
        if !tests.insert(format!("{}::{}", row.module, row.test)) {
            problems.push(format!("{}: {} is another row's test", row.id, row.test));
        }
        let file = integration.join(format!("{}.rs", row.module));
        let source = fs::read_to_string(&file).unwrap_or_default();
        if !test_fns(&source).contains(&row.test) {
            problems.push(format!(
                "{}: no #[test] fn {} in {}",
                row.id,
                row.test,
                file.display()
            ));
        }
        let distinct: BTreeSet<&PathBuf> = row.specs.iter().collect();
        if distinct.len() < 2 {
            problems.push(format!("{}: needs two distinct owning specs", row.id));
        }
        for spec in distinct {
            let text = fs::read_to_string(spec).unwrap_or_default();
            if !text.contains(&row.test) || !text.contains("acceptance/index.md") {
                problems.push(format!(
                    "{}: {} must name {} and link spec/acceptance/index.md",
                    row.id,
                    spec.display(),
                    row.test
                ));
            }
        }
    }
    let own = fs::read_to_string(integration.join("acceptance.rs")).expect("acceptance.rs");
    for name in test_fns(&own) {
        if !tests.contains(&format!("acceptance::{name}")) {
            problems.push(format!("acceptance::{name} is not in spec/acceptance"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_link_reader_finds_each_target() {
    assert_eq!(
        links("[A](../a/index.md), [B](../../b/index.md#x)"),
        ["../a/index.md", "../../b/index.md#x"]
    );
    assert_eq!(links("no link"), Vec::<&str>::new());
    let fns =
        test_fns("#[test]\n#[cfg(unix)]\nfn a() {}\nfn helper() {}\n/// doc\n#[test]\nfn b() {}\n");
    assert_eq!(fns.into_iter().collect::<Vec<_>>(), ["a", "b"]);
}

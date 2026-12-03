//! Guard for the inventory of blocking work on the input thread (T922): the
//! table under "Blocking work on the input thread" in `spec/test/index.md`
//! lists each known call that can block the thread that reads keys, with its
//! worst measured time and a task number or a reason it stays.
//!
//! Each row names a file, the exact text of a call and how many times it
//! appears in that file's non-test code. This test fails when
//!
//! - a listed call is no longer there that many times (it moved, went to a
//!   worker or was removed: update the row, or drop it), or
//! - the App (`tui/src/app.rs` and `tui/src/app/`) gains a call to
//!   `std::process::Command::output` (`.output()`), `std::fs::read` or
//!   `std::fs::write` that no row counts: add a row saying what it waits on
//!   and why it may, or move it off the input thread.
//!
//! Like `spawn_sites.rs` this is a text scan, not a type check: test code
//! (`#[cfg(test)]` items and the module files they declare) and comment
//! lines are skipped, and a match that is not a blocking call (another type's
//! `output()`) is listed with that reason rather than special-cased here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The spec holding the table.
const SPEC: &str = "spec/test/index.md";

/// The heading the table sits under.
const HEADING: &str = "### Blocking work on the input thread (T922)";

/// Calls that block and are looked for everywhere in the App.
const MARKERS: &[&str] = &[".output()", "fs::read(", "fs::write("];

/// One row of the table: file, call text, count.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    file: String,
    call: String,
    count: usize,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// The text between two backquotes in a table cell.
fn code_cell(cell: &str) -> Option<String> {
    let cell = cell.trim();
    let inner = cell.strip_prefix('`')?.strip_suffix('`')?;
    Some(inner.replace("\\|", "|"))
}

/// The rows of the table under [`HEADING`] in `spec`.
fn parse_table(spec: &str) -> Result<Vec<Row>, String> {
    let mut lines = spec.lines().skip_while(|l| l.trim() != HEADING);
    if lines.next().is_none() {
        return Err(format!("no \"{HEADING}\" section"));
    }
    let mut rows = Vec::new();
    for line in lines.take_while(|l| !l.starts_with('#')) {
        let line = line.trim();
        if !line.starts_with("| `") {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split(" | ").collect();
        let (Some(file), Some(call), Some(count)) = (
            cells.first().and_then(|c| code_cell(c)),
            cells.get(1).and_then(|c| code_cell(c)),
            cells.get(2).and_then(|c| c.trim().parse::<usize>().ok()),
        ) else {
            return Err(format!("row is not `file` | `call` | count | …: {line}"));
        };
        rows.push(Row { file, call, count });
    }
    if rows.is_empty() {
        return Err(format!("the \"{HEADING}\" section has no rows"));
    }
    Ok(rows)
}

/// Whether `line` is a `#[cfg(...)]` that only compiles under test.
fn is_test_cfg(line: &str) -> bool {
    let l = line.trim();
    l == "#[cfg(test)]" || (l.starts_with("#[cfg(all(test") && l.ends_with(")]"))
}

/// Net `{` minus `}` on a line (string contents are not told apart; test
/// items are short and balanced, which is all this needs).
fn brace_delta(line: &str) -> i64 {
    line.chars().fold(0, |n, c| match c {
        '{' => n + 1,
        '}' => n - 1,
        _ => n,
    })
}

/// The file's non-test code, without comment lines, and the module files its
/// `#[cfg(test)] mod name;` items declare (as paths relative to `file`'s
/// directory, with the `#[path]` attribute when one is given).
fn split_tests(file: &Path, text: &str) -> (String, Vec<PathBuf>) {
    let mut code = String::new();
    let mut test_files = Vec::new();
    if text.lines().any(|l| l.trim() == "#![cfg(test)]") {
        return (code, test_files);
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
    let own_dir = file.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    // `a.rs` declares its children in `a/`; `mod.rs` in its own folder.
    let child_dir = match stem.as_deref() {
        Some("mod" | "lib" | "main") | None => own_dir.clone(),
        Some(s) => own_dir.join(s),
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        if !is_test_cfg(line) {
            let t = line.trim_start();
            if !t.starts_with("//") {
                code.push_str(line);
                code.push('\n');
            }
            i += 1;
            continue;
        }
        // Skip the item the attribute applies to, with any further attributes.
        i += 1;
        let mut path_attr = None;
        while let Some(l) = lines.get(i) {
            let t = l.trim();
            if let Some(p) = t
                .strip_prefix("#[path = \"")
                .and_then(|p| p.strip_suffix("\"]"))
            {
                path_attr = Some(p.to_owned());
            }
            if t.starts_with("#[") || t.is_empty() {
                i += 1;
            } else {
                break;
            }
        }
        let Some(item) = lines.get(i) else { break };
        let t = item.trim();
        if t.ends_with(';') && !t.contains('{') {
            let name = t
                .trim_end_matches(';')
                .split_whitespace()
                .last()
                .unwrap_or_default();
            if t.contains("mod ") {
                test_files.push(match &path_attr {
                    Some(p) => own_dir.join(p),
                    None => child_dir.join(format!("{name}.rs")),
                });
                test_files.push(child_dir.join(name));
            }
            i += 1;
            continue;
        }
        let mut depth = 0_i64;
        let mut opened = false;
        while let Some(l) = lines.get(i) {
            depth += brace_delta(l);
            opened |= l.contains('{');
            i += 1;
            if opened && depth <= 0 {
                break;
            }
            if !opened && l.trim_end().ends_with(';') {
                break;
            }
        }
    }
    (code, test_files)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every App source file's non-test code, by repository-relative path.
fn app_code(root: &Path) -> BTreeMap<String, String> {
    let mut files = vec![root.join("tui/src/app.rs")];
    rust_files(&root.join("tui/src/app"), &mut files);
    let mut code = BTreeMap::new();
    let mut test_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let (c, tests) = split_tests(f, &text);
        test_paths.extend(tests);
        code.insert(f.clone(), c);
    }
    code.into_iter()
        .filter(|(f, _)| !test_paths.iter().any(|t| f == t || f.starts_with(t)))
        .map(|(f, c)| (rel(root, &f), c))
        .collect()
}

/// Every `(file, marker)` the App's non-test code calls, with its count.
fn scanned(code: &BTreeMap<String, String>) -> BTreeMap<(String, String), usize> {
    let mut found = BTreeMap::new();
    for (file, text) in code {
        for m in MARKERS {
            let n = text.matches(m).count();
            if n > 0 {
                found.insert((file.clone(), (*m).to_owned()), n);
            }
        }
    }
    found
}

/// Compare the table with the code; the problems found, if any.
fn check(
    rows: &[Row],
    code: &BTreeMap<String, String>,
    other: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let found = scanned(code);
    for ((file, marker), n) in &found {
        let listed: usize = rows
            .iter()
            .filter(|r| &r.file == file && &r.call == marker)
            .map(|r| r.count)
            .sum();
        if listed != *n {
            problems.push(format!(
                "{file}: {n} non-test `{marker}` call(s), the table lists {listed}"
            ));
        }
    }
    for r in rows {
        let text = code
            .get(&r.file)
            .cloned()
            .or_else(|| other(&r.file).map(|t| split_tests(Path::new(&r.file), &t).0));
        let Some(text) = text else {
            problems.push(format!("{}: listed but missing", r.file));
            continue;
        };
        let n = text.matches(r.call.as_str()).count();
        if n != r.count {
            problems.push(format!(
                "{}: the table lists {} `{}`, the code has {n}",
                r.file, r.count, r.call
            ));
        }
    }
    problems
}

#[test]
fn every_blocking_call_on_the_input_thread_is_in_the_inventory() {
    let root = root();
    let spec = std::fs::read_to_string(root.join(SPEC)).unwrap();
    let rows = parse_table(&spec).unwrap_or_else(|e| panic!("{SPEC}: {e}"));
    let code = app_code(&root);
    let problems = check(&rows, &code, &|f| {
        std::fs::read_to_string(root.join(f)).ok()
    });
    assert!(
        problems.is_empty(),
        "the inventory in {SPEC} (\"{HEADING}\") is out of date:\n  {}\n\
         Add a row for a new blocking call (what it waits on, its worst measured time, \
         a task or the reason it stays), or update the row of one that moved.",
        problems.join("\n  ")
    );
}

#[test]
fn the_check_catches_a_new_call_and_a_vanished_one() {
    let mut code = BTreeMap::new();
    code.insert(
        "tui/src/app/x.rs".to_owned(),
        "fn a() { std::fs::write(p, b); }\n".to_owned(),
    );
    let none = |_: &str| None;
    // Unlisted: the new call is reported.
    let rows = vec![Row {
        file: "tui/src/app/y.rs".into(),
        call: "fs::read(".into(),
        count: 1,
    }];
    let problems = check(&rows, &code, &none);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("x.rs: 1 non-test `fs::write(`")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("y.rs: listed but missing")),
        "{problems:?}"
    );
    // Listed with the right count: clean.
    let rows = vec![Row {
        file: "tui/src/app/x.rs".into(),
        call: "fs::write(".into(),
        count: 1,
    }];
    assert_eq!(check(&rows, &code, &none), Vec::<String>::new());
    // A listed call outside the scan that went away.
    let rows = vec![
        rows[0].clone(),
        Row {
            file: "crates/c/src/lib.rs".into(),
            call: "slow_thing(".into(),
            count: 1,
        },
    ];
    let other = |_: &str| Some("fn moved() {}\n".to_owned());
    let problems = check(&rows, &code, &other);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("lists 1 `slow_thing(`, the code has 0")),
        "{problems:?}"
    );
}

#[test]
fn test_code_and_comments_are_not_counted() {
    let text = "fn real() { std::fs::read(p); }\n\
                // std::fs::write(p, b) in a comment\n\
                #[cfg(test)]\n\
                #[path = \"app/tests_x.rs\"]\n\
                mod tests_x;\n\
                #[cfg(test)]\n\
                mod tests;\n\
                #[cfg(test)]\n\
                fn helper() {\n    std::fs::write(p, b);\n}\n\
                fn after() { cmd.output(); }\n\
                #[cfg(test)]\n\
                mod inline {\n    fn t() { std::fs::write(p, b); }\n}\n";
    let (code, tests) = split_tests(Path::new("tui/src/app.rs"), text);
    assert_eq!(code.matches("fs::read(").count(), 1);
    assert_eq!(code.matches("fs::write(").count(), 0, "{code}");
    assert_eq!(code.matches(".output()").count(), 1);
    assert!(
        tests.contains(&PathBuf::from("tui/src/app/tests_x.rs")),
        "{tests:?}"
    );
    assert!(
        tests.contains(&PathBuf::from("tui/src/app/tests.rs")),
        "{tests:?}"
    );
    assert_eq!(
        split_tests(Path::new("x.rs"), "#![cfg(test)]\nfn a() {}\n").0,
        ""
    );
}

#[test]
fn the_table_parser_reads_rows_and_rejects_a_broken_one() {
    let spec = format!(
        "# T\n\n{HEADING}\n\n| Site | Call | Count | Waits on | Worst | Task or reason |\n\
         | --- | --- | ---: | --- | --- | --- |\n\
         | `tui/src/app/a.rs` | `fs::read(` | 2 | x | 1 ms | stays |\n\n## Next\n\
         | `tui/src/app/b.rs` | `fs::read(` | 9 | x | 1 ms | stays |\n"
    );
    assert_eq!(
        parse_table(&spec).unwrap(),
        vec![Row {
            file: "tui/src/app/a.rs".into(),
            call: "fs::read(".into(),
            count: 2
        }]
    );
    let broken = format!("{HEADING}\n| `a.rs` | fs::read( | two | x |\n");
    assert!(parse_table(&broken).is_err());
    assert!(parse_table("# nothing\n").is_err());
}

//! Snippets (T828): parse a VS Code-style snippet file with
//! `vix_snippets::parse_json`, layer it over the bundled library with
//! `merge` (a later scope wins a name), find the snippet a typed word
//! expands with `find_by_prefix` (the Tab-expansion lookup), and write the
//! library back out with `to_json`.
//!
//! Self-checking: it panics if a prefix finds the wrong snippet, if the
//! project scope does not override the bundled one of the same name, or if
//! the JSON round trip loses a snippet.
//!
//! Run with: `cargo run --example snippet_library`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use vix::snippets::{Scope, bundled, find_by_prefix, merge, parse_json, to_json};

const PROJECT: &str = r##"{
    "Test function": {
        "prefix": ["test", "tfn"],
        "body": ["#[test]", "fn ${1:name}() {", "    $0", "}"],
        "description": "A unit test"
    },
    "Todo": { "prefix": "todo", "body": "// TODO(${1:who}): $0" },
    "No body": { "prefix": "nothing" }
}"##;

fn main() {
    let project = parse_json(PROJECT, &Scope::Project);
    assert_eq!(project.len(), 2, "an entry with no body is skipped");
    let test = find_by_prefix(&project, "tfn").expect("tfn is a prefix");
    assert_eq!(test.name, "Test function");
    assert_eq!(
        test.body, "#[test]\nfn ${1:name}() {\n    $0\n}",
        "body lines are joined"
    );
    assert!(
        find_by_prefix(&project, "Test").is_none(),
        "prefixes are case-sensitive"
    );

    let library = bundled();
    println!("bundled snippets: {}", library.len());
    // Shadow one bundled snippet by name, to show the project scope winning.
    let mut shadow = project.clone();
    if let Some(first) = library.first() {
        let mut mine = first.clone();
        mine.body = "project version".to_string();
        mine.scope = Scope::Project;
        shadow.push(mine);
    }
    let merged = merge(library.clone(), shadow);
    if let Some(first) = library.first() {
        let winner = merged
            .iter()
            .find(|s| s.name == first.name)
            .expect("still there");
        assert_eq!(winner.scope, Scope::Project);
        assert_eq!(winner.body, "project version");
        println!(
            "{:?} now comes from scope {:?}",
            winner.name,
            winner.scope.label()
        );
    }
    assert_eq!(
        find_by_prefix(&merged, "todo").map(|s| s.name.as_str()),
        Some("Todo")
    );

    let json = to_json(&project);
    let back = parse_json(&json, &Scope::Project);
    let pairs = |v: &[vix::snippets::Snippet]| {
        v.iter()
            .map(|s| (s.name.clone(), s.prefixes.clone(), s.body.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        pairs(&back),
        pairs(&project),
        "the JSON round trip is lossless"
    );
    println!("{json}");
    println!("ok: snippet_library");
}

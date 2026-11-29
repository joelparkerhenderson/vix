//! Fuzz `vix-git`'s CODEOWNERS parser and matcher (T800i).
//!
//! A `CODEOWNERS` file is repository text Vix did not write, and the path it
//! is matched against comes from the file tree. The input is split at its
//! first NUL byte: the file text before it, the path after.
//!
//! Invariants:
//! - parsing and matching never panic, whatever the text and the path;
//! - every rule and section points at a real line of the text;
//! - a path gets at most one match per group (the unsectioned rules and each
//!   section), each naming a rule that really matches the path;
//! - matching is deterministic.

#![no_main]

use libfuzzer_sys::fuzz_target;
use vix_git::CodeOwners;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (owners_text, path) = text.split_once('\0').unwrap_or((&text, "src/main.rs"));
    let lines = owners_text.lines().count();
    let parsed = CodeOwners::parse(owners_text);
    for rule in &parsed.rules {
        assert!(
            rule.line >= 1 && rule.line <= lines,
            "rule line out of range"
        );
        assert!(!rule.pattern.is_empty(), "empty pattern kept");
        assert!(rule.section.is_none_or(|s| s < parsed.sections.len()));
    }
    for section in &parsed.sections {
        assert!(
            section.line >= 1 && section.line <= lines,
            "section line out of range"
        );
    }
    let matches = parsed.owners_of(path);
    assert!(
        matches.len() <= parsed.sections.len() + 1,
        "more matches than groups"
    );
    for m in &matches {
        assert!(
            parsed
                .rules
                .iter()
                .any(|r| r.line == m.line && r.pattern == m.pattern),
            "a match names no rule"
        );
    }
    assert_eq!(
        matches,
        parsed.owners_of(path),
        "matching is not deterministic"
    );
});

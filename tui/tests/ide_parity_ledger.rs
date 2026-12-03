//! The IDE parity ledger (T905, `spec/ide-parity/index.md`): every row has a
//! known status, a covered row names real tests, every action id is one Vix
//! dispatches, a "won't" row says why and sits in the Won't do section, and
//! the statuses in the user guide (`docs/ide-parity/index.md`) are current.

use std::collections::BTreeSet;
use std::fs;

use vix_action_catalog::dispatch_scan::DYNAMIC_PREFIXES;

use crate::ledger::{
    NONE, PARITY_END, PARITY_GUIDE, PARITY_LEDGER, PARITY_START, PARITY_STATUSES, Row,
    WONT_SECTION, parity_rows, parity_summary, with_block,
};
use crate::spec_refs::{TestIndex, TestRef, code_spans, repo};
use crate::vscode_ledger::known_commands;

/// What is wrong with the ledger rows.
fn ledger_problems(rows: &[Row], index: &TestIndex, commands: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = BTreeSet::new();
    for row in rows {
        let id = row.get("ID");
        let at = format!("{id} (line {})", row.line);
        if !ids.insert(id.to_string()) {
            out.push(format!("{at}: listed twice"));
        }
        let status = row.get("Status");
        if !PARITY_STATUSES.contains(&status) {
            out.push(format!("{at}: unknown status {status:?}"));
        }
        if (status == "won't") != (row.section == WONT_SECTION) {
            out.push(format!(
                "{at}: a \"won't\" row, and only such a row, is in {WONT_SECTION}"
            ));
        }
        for (header, cell) in [("Action", row.get("Action")), ("Test", row.get("Test"))] {
            if cell != NONE && code_spans(cell).is_empty() {
                out.push(format!("{at}: the {header} cell is code spans or {NONE}"));
            }
        }
        for action in code_spans(row.get("Action")) {
            if !commands.contains(action) && !DYNAMIC_PREFIXES.iter().any(|p| action.starts_with(p))
            {
                out.push(format!("{at}: Vix has no command {action}"));
            }
        }
        let tests = code_spans(row.get("Test"));
        if status == "covered" && tests.is_empty() {
            out.push(format!("{at}: a \"covered\" row names its test"));
        }
        for span in tests {
            match TestRef::parse(span) {
                None => out.push(format!("{at}: `{span}` is not a test reference")),
                Some(reference) => {
                    if let Err(why) = index.check(&reference) {
                        out.push(format!("{at}: `{span}`: {why}"));
                    }
                }
            }
        }
        if status != "covered" && row.get("Notes").is_empty() {
            out.push(format!("{at}: a \"{status}\" row says why in its Notes"));
        }
    }
    out
}

fn ledger_text() -> String {
    fs::read_to_string(repo().join(PARITY_LEDGER)).expect("the IDE parity ledger")
}

#[test]
fn every_ide_parity_row_is_checked_against_actions_and_tests() {
    let root = repo();
    let text = ledger_text();
    let rows = parity_rows(&text);
    assert!(rows.len() >= 25, "the ledger is read: {}", rows.len());
    assert!(
        rows.iter().any(|r| r.section == WONT_SECTION),
        "the ledger has a {WONT_SECTION} section"
    );
    assert!(
        !text.contains("not an audit"),
        "every row is checked, so the ledger no longer calls itself a signal"
    );
    let problems = ledger_problems(&rows, &TestIndex::build(&root), &known_commands(&root));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_ide_parity_guide_shows_the_ledger_statuses() {
    let rows = parity_rows(&ledger_text());
    let page = repo().join(PARITY_GUIDE);
    let doc = fs::read_to_string(&page).expect("the IDE parity guide");
    let expected = with_block(&doc, PARITY_START, PARITY_END, &parity_summary(&rows))
        .unwrap_or_else(|| panic!("the guide has no {PARITY_START} … {PARITY_END} block"));
    assert!(
        doc == expected,
        "the IDE parity statuses in {} are stale: run \
         cargo run --example list_commands -p vix-tui -- --write",
        page.display()
    );
}

#[test]
fn a_planted_unknown_action_in_a_covered_row_fails() {
    let root = repo();
    let index = TestIndex::from_modules(&root, &[("ide_parity", &["a_real_parity_test"])]);
    let commands: BTreeSet<String> = ["file.save".to_string()].into();
    let page = "## Features\n\n\
                | ID | Feature | Status | Action | Test | Notes |\n\
                |---|---|---|---|---|---|\n\
                | IDE-1 | Save | covered | `file.save` | `ide_parity::a_real_parity_test` | |\n\
                | IDE-2 | Teleport | covered | `file.teleport` | `ide_parity::a_real_parity_test` | |\n\
                | IDE-3 | Save | covered | `file.save` | — | |\n\
                | IDE-4 | Save | covered | `file.save` | `ide_parity::a_test_nobody_wrote` | |\n\
                | IDE-5 | Save | almost | `file.save` | — | a note |\n\
                | IDE-6 | Save | partial | `file.save` | — | |\n\
                | IDE-7 | Profiler | won't | — | — | no pixels |\n\
                \n## Won't do\n\n\
                | ID | Feature | Status | Action | Test | Notes |\n\
                |---|---|---|---|---|---|\n\
                | IDE-8 | Profiler | won't | — | — | |\n\
                | IDE-9 | Save | covered | `file.save` | `ide_parity::a_real_parity_test` | |\n";
    let problems = ledger_problems(&parity_rows(page), &index, &commands);
    let expect = [
        "IDE-2 (line 6): Vix has no command file.teleport",
        "IDE-3 (line 7): a \"covered\" row names its test",
        "IDE-4 (line 8): `ide_parity::a_test_nobody_wrote`",
        "IDE-5 (line 9): unknown status",
        "IDE-6 (line 10): a \"partial\" row says why",
        "IDE-7 (line 11): a \"won't\" row, and only such a row",
        "IDE-8 (line 17): a \"won't\" row says why",
        "IDE-9 (line 18): a \"won't\" row, and only such a row",
    ];
    assert_eq!(problems.len(), expect.len(), "{problems:#?}");
    for (problem, want) in problems.iter().zip(expect) {
        assert!(
            problem.starts_with(want),
            "{problem:?} should start {want:?}"
        );
    }
}

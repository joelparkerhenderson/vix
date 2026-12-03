//! The VS Code migration ledger (T890, `spec/vscode-migration/index.md`) names
//! real tests, commands and settings, covers the VS Code keymap and Run Z's
//! VS Code audit, and its summary in the VS Code guide is current.
//!
//! The key rows' upstream keys and Vix bindings are checked by
//! `keymap_upstream.rs` (T904); this file checks the rest of each row.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use vix_action_catalog::dispatch_scan::{DYNAMIC_PREFIXES, every_dispatchable_action_id};

use crate::ledger::{
    NONE, Row, STATUSES, SUMMARY_END, SUMMARY_START, ledger_rows, summary, with_summary,
};
use crate::spec_refs::{TestIndex, TestRef, code_spans, links, repo};

/// The tasks of Run Z's VS Code migration audit; each needs a row.
const AUDIT_TASKS: &[&str] = &["T817", "T818", "T819", "T820", "T821", "T822"];

/// Every action id Vix has: what `App::run_action` dispatches, plus the
/// editor commands the keymap tables bind (`cut_line`, `delete_line`, …).
pub(crate) fn known_commands(root: &Path) -> BTreeSet<String> {
    let mut out = every_dispatchable_action_id(root).expect("scan the dispatchers");
    for table in vix_keybindings::TABLES {
        for context in table.contexts {
            out.extend(context.bindings.iter().map(|b| b.action_id.to_string()));
        }
    }
    out.extend(
        vix_keybindings::SHARED
            .iter()
            .map(|b| b.action_id.to_string()),
    );
    out
}

/// Every setting key the generated settings reference lists.
fn known_settings(root: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(root.join("docs/reference/settings.md")).expect("settings.md");
    text.lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split_once('`').map(|(k, _)| k.to_string()))
        .collect()
}

/// What is wrong with the ledger rows.
fn ledger_problems(
    rows: &[Row],
    index: &TestIndex,
    commands: &BTreeSet<String>,
    settings: &BTreeSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = BTreeSet::new();
    for row in rows {
        let id = row.get("ID");
        let at = format!("{id} (line {})", row.line);
        if !ids.insert(id.to_string()) {
            out.push(format!("{at}: listed twice"));
        }
        let status = row.get("Status");
        if !STATUSES.contains(&status) {
            out.push(format!("{at}: unknown status {status:?}"));
        }
        let test = row.get("Test");
        let spans = code_spans(test);
        if status == "same" && spans.is_empty() {
            out.push(format!("{at}: a \"same\" row names its test"));
        }
        if test != NONE && spans.is_empty() {
            out.push(format!(
                "{at}: the Test cell is a test in backticks or {NONE}"
            ));
        }
        for span in spans {
            match TestRef::parse(span) {
                None => out.push(format!("{at}: `{span}` is not a test reference")),
                Some(reference) => {
                    if let Err(why) = index.check(&reference) {
                        out.push(format!("{at}: `{span}`: {why}"));
                    }
                }
            }
        }
        let notes = row.get("Notes");
        if status == "left out by decision" && links(notes).is_empty() {
            out.push(format!("{at}: \"left out by decision\" links its decision"));
        }
        if status != "same" && notes.is_empty() {
            out.push(format!("{at}: a row that is not \"same\" has a note"));
        }
        if let Some(action) = row.code("Vix action")
            && !commands.contains(action)
            && !DYNAMIC_PREFIXES.iter().any(|p| action.starts_with(p))
        {
            out.push(format!("{at}: Vix has no command {action}"));
        }
        if let Some(setting) = row.code("Vix setting")
            && !settings.contains(setting)
        {
            out.push(format!("{at}: Vix has no setting {setting}"));
        }
    }
    out
}

fn ledger_text() -> String {
    fs::read_to_string(repo().join("spec/vscode-migration/index.md")).expect("the ledger")
}

#[test]
fn the_vscode_ledger_names_real_tests_commands_and_settings() {
    let root = repo();
    let rows = ledger_rows(&ledger_text());
    assert!(rows.len() >= 80, "the ledger is read: {}", rows.len());
    let problems = ledger_problems(
        &rows,
        &TestIndex::build(&root),
        &known_commands(&root),
        &known_settings(&root),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_vscode_ledger_covers_the_run_z_audit() {
    let rows = ledger_rows(&ledger_text());
    for task in AUDIT_TASKS {
        assert!(
            rows.iter()
                .any(|r| r.section == "Run Z audit" && r.get("Finding").contains(task)),
            "{task} of Run Z's VS Code audit has no row"
        );
    }
}

#[test]
fn the_vscode_guide_summary_is_current() {
    let rows = ledger_rows(&ledger_text());
    let page = repo().join("docs/vix-for-visual-studio-code-users/index.md");
    let doc = fs::read_to_string(&page).expect("the VS Code guide");
    let expected = with_summary(&doc, &summary(&rows))
        .unwrap_or_else(|| panic!("the guide has no {SUMMARY_START} … {SUMMARY_END} block"));
    assert!(
        doc == expected,
        "the ledger summary in {} is stale: run \
         cargo run --example list_commands -p vix-tui -- --write",
        page.display()
    );
}

#[test]
fn a_planted_citation_of_a_missing_test_fails() {
    let root = repo();
    let index = TestIndex::from_modules(&root, &[("keymaps", &["a_real_keymap_test"])]);
    let commands: BTreeSet<String> = ["file.save".to_string()].into();
    let settings: BTreeSet<String> = ["tab_width".to_string()].into();
    let page = "## Keys\n\n\
                | ID | VS Code command | Vix action | Status | Test | Notes |\n\
                |---|---|---|---|---|---|\n\
                | VSC-1 | `save` | `file.save` | same | `keymaps::a_real_keymap_test` | |\n\
                | VSC-2 | `save` | `file.save` | same | `keymaps::a_test_nobody_wrote` | |\n\
                | VSC-3 | `save` | `file.save` | almost | — | a note |\n\
                | VSC-4 | `go` | `file.teleport` | missing | — | a note |\n\
                | VSC-5 | `font` | — | left out by decision | — | no link |\n\
                \n## Settings\n\n\
                | ID | VS Code setting | Vix setting | Status | Test | Notes |\n\
                |---|---|---|---|---|---|\n\
                | VSC-6 | `editor.tabSize` | `tab_size` | same | `keymaps::a_real_keymap_test` | |\n";
    let problems = ledger_problems(&ledger_rows(page), &index, &commands, &settings);
    assert_eq!(problems.len(), 5, "{problems:#?}");
    assert!(problems[0].contains("a_test_nobody_wrote"), "{problems:#?}");
    assert!(problems[1].contains("unknown status"), "{problems:#?}");
    assert!(
        problems[2].contains("no command file.teleport"),
        "{problems:#?}"
    );
    assert!(problems[3].contains("links its decision"), "{problems:#?}");
    assert!(problems[4].contains("no setting tab_size"), "{problems:#?}");
}

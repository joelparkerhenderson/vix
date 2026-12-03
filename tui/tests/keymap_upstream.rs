//! Vix's `IntelliJ` and VS Code keymaps against the editors' own default
//! keybindings (T904, `crates/vix-keymap-model/spec/upstream/index.md`).
//! T926 widened the `IntelliJ` table to the 60 most-used actions in both
//! `IntelliJ` keymaps; the generated keybinding reference shows its coverage.
//!
//! The `IntelliJ` table (that page) records, per keymap, the `IntelliJ` action id
//! and its default key at the cited intellij-community commit; the VS Code
//! key rows of the migration ledger (`spec/vscode-migration/index.md`, T890)
//! record the VS Code command and its default macOS and Windows keys, which
//! this test also finds in VS Code's own lists vendored in `keymaps/`. Both
//! are then checked against Vix's keymap tables, so a changed Vix binding, or
//! a refreshed VS Code list that moved a key, fails here until its row is
//! updated with a reason.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use vix_keybindings::{TABLES, lookup, lookup_shared};

use crate::ledger::{INTELLIJ_TABLE, Row, intellij_coverage, ledger_rows, tables};
use crate::spec_refs::repo;

/// Bindings in Vix's tables that need no row, each with its reason.
const ALIASES: &[(&str, &str, &str, &str)] = &[
    (
        "*",
        "C-7",
        "edit.toggle_comment",
        "some terminals send Ctrl+/ as Ctrl+7",
    ),
    (
        "*",
        "C-_",
        "edit.toggle_comment",
        "some terminals send Ctrl+/ as Ctrl+_",
    ),
    (
        "intellij-macos",
        "C-S-n",
        "file.new",
        "the unguarded-Shift quirk of the old dispatch (vix-keybindings intellij.rs)",
    ),
    (
        "intellij-windows",
        "C-S-g",
        "nav.goto_line",
        "the unguarded-Shift quirk of the old dispatch (vix-keybindings intellij.rs)",
    ),
    (
        "intellij-*",
        "C-S-w",
        "file.close_all",
        "IntelliJ has no default key for Close All",
    ),
    (
        "intellij-*",
        "C-s",
        "file.save",
        "IntelliJ's Ctrl+S is Save All; the SaveAll row says why Vix differs",
    ),
    (
        "vscode-*",
        "C-]",
        "edit.match_bracket",
        "a second key for Match Bracket; the ledger's indentLines row says why",
    ),
];

/// The action `token` runs in `keymap`: its own top-level table, then the
/// keys every keymap shares.
fn effective(keymap: &str, token: &str) -> Option<&'static str> {
    lookup(keymap, "", token).or_else(|| lookup_shared(token))
}

/// Vix's name for a key, from its upstream name (`a`, `F3`, `SLASH`,
/// `left`, `\\`, …).
fn key_name(key: &str) -> String {
    let named = match key.to_ascii_uppercase().as_str() {
        "SLASH" => "/",
        "COMMA" => ",",
        "EQUALS" => "=",
        "PERIOD" => ".",
        "MINUS" => "-",
        "OPEN_BRACKET" => "[",
        "CLOSE_BRACKET" => "]",
        "BACK_SLASH" => "\\",
        "BACK_QUOTE" => "`",
        "BACK_SPACE" | "BACKSPACE" => "Backspace",
        "SPACE" => "Space",
        "ENTER" => "Enter",
        "TAB" => "Tab",
        "ESCAPE" => "Esc",
        "INSERT" => "Insert",
        "DELETE" => "Delete",
        "HOME" => "Home",
        "END" => "End",
        "LEFT" => "Left",
        "RIGHT" => "Right",
        "UP" => "Up",
        "DOWN" => "Down",
        "PAGEUP" | "PAGE_UP" => "PageUp",
        "PAGEDOWN" | "PAGE_DOWN" => "PageDown",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    let upper = key.to_ascii_uppercase();
    if upper.len() > 1 && upper.starts_with('F') && upper[1..].bytes().all(|b| b.is_ascii_digit()) {
        return upper;
    }
    key.to_ascii_lowercase()
}

/// One keystroke in Vix's notation from its modifier words and key.
fn token<'a>(modifiers: impl Iterator<Item = &'a str>, key: &str) -> String {
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    for m in modifiers {
        match m {
            // A terminal folds macOS's Cmd into Ctrl before any keymap sees it.
            "ctrl" | "control" | "cmd" | "meta" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            other => panic!("unknown modifier {other:?}"),
        }
    }
    let mut out = String::new();
    for (on, prefix) in [(ctrl, "C-"), (alt, "A-"), (shift, "S-")] {
        if on {
            out.push_str(prefix);
        }
    }
    out.push_str(&key_name(key));
    out
}

/// A VS Code key (`shift+cmd+p`, `cmd+k cmd+w`) in Vix's notation.
fn vscode_token(keys: &str) -> String {
    keys.split(' ')
        .map(|stroke| {
            // `ctrl+-` and `ctrl+shift+-`: the key itself may be `-`, never `+`.
            let (mods, key) = stroke.rsplit_once('+').unwrap_or(("", stroke));
            token(mods.split('+').filter(|m| !m.is_empty()), key)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// An `IntelliJ` keystroke (`meta shift O`) in Vix's notation.
fn intellij_token(stroke: &str) -> String {
    let words: Vec<&str> = stroke.split(' ').collect();
    let (key, mods) = words.split_last().expect("a keystroke has a key");
    token(mods.iter().copied(), key)
}

/// Every (key, command) pair of a vendored VS Code keybindings file.
fn vscode_defaults(file: &str) -> BTreeSet<(String, String)> {
    let path = repo().join("keymaps").join(file);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let value: serde_json::Value =
        serde_json::from_str(&vix_oci::devcontainer::strip_jsonc(&text)).expect("JSONC");
    value
        .as_array()
        .expect("an array")
        .iter()
        .filter_map(|b| {
            Some((
                b["key"].as_str()?.to_string(),
                b["command"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// The upstream keys of one row, per Vix keymap, with each one's status
/// rule applied: what goes wrong, if anything.
fn key_problems(
    what: &str,
    keymaps: &[(&str, Option<&str>)],
    vix_key: Option<&str>,
    action: Option<&str>,
    status: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    if let (Some(key), Some(action)) = (vix_key, action) {
        for (keymap, _) in keymaps {
            let got = effective(keymap, key);
            if got != Some(action) {
                out.push(format!(
                    "{what}: {keymap}: {key} runs {got:?}, not {action}"
                ));
            }
        }
    }
    let runs = |keymap: &str, upstream: &str| {
        let derived = upstream_token(keymap, upstream);
        match action {
            Some(action) => effective(keymap, &derived) == Some(action),
            // A key the editor handles itself: the row's test proves it.
            None => vix_key == Some(derived.as_str()),
        }
    };
    let present: Vec<(&str, &str)> = keymaps
        .iter()
        .filter_map(|(k, up)| up.map(|u| (*k, u)))
        .collect();
    match status {
        "same" => {
            for (keymap, upstream) in &present {
                if !runs(keymap, upstream) {
                    out.push(format!(
                        "{what}: {keymap}: upstream {upstream} does not run it in Vix, so the row is not \"same\""
                    ));
                }
            }
        }
        "different key" | "not bound" | "missing" | "left out by decision" => {
            if status == "different key" && vix_key.is_none() {
                out.push(format!("{what}: \"different key\" names the Vix key"));
            }
            if status != "different key" && vix_key.is_some() {
                out.push(format!("{what}: \"{status}\" has no Vix key"));
            }
            if !present.is_empty() && present.iter().all(|(k, u)| runs(k, u)) {
                out.push(format!(
                    "{what}: every upstream key runs it in Vix, so the row is \"same\""
                ));
            }
        }
        other => out.push(format!("{what}: unknown status {other:?}")),
    }
    out
}

/// `upstream` in Vix's notation, read as an `IntelliJ` keystroke for the
/// `IntelliJ` keymaps and as a VS Code key otherwise.
fn upstream_token(keymap: &str, upstream: &str) -> String {
    if keymap.starts_with("intellij") {
        intellij_token(upstream)
    } else {
        vscode_token(upstream)
    }
}

/// Whether `keymap`'s binding of `key` to `action` is a listed alias.
fn is_alias(keymap: &str, key: &str, action: &str) -> bool {
    ALIASES.iter().any(|(k, t, a, _)| {
        *t == key
            && *a == action
            && (*k == "*"
                || *k == keymap
                || k.strip_suffix('*').is_some_and(|p| keymap.starts_with(p)))
    })
}

/// The `IntelliJ` table's problems.
fn intellij_problems(rows: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        let keymap = row.code("Keymap").unwrap_or_default();
        let what = format!(
            "line {} ({keymap} {})",
            row.line,
            row.get("IntelliJ action")
        );
        let status = row.get("Status");
        if status != "same" && row.get("Reason").is_empty() {
            out.push(format!("{what}: a row that is not \"same\" says why"));
        }
        out.extend(key_problems(
            &what,
            &[(keymap, row.code("Upstream key"))],
            row.code("Vix key"),
            row.code("Vix action"),
            status,
        ));
    }
    out
}

/// The VS Code key rows' problems, against the vendored upstream lists.
fn vscode_problems(
    rows: &[Row],
    mac: &BTreeSet<(String, String)>,
    win: &BTreeSet<(String, String)>,
) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        let command = row.code("VS Code command").unwrap_or_default();
        let what = format!("{} ({command})", row.get("ID"));
        for (column, list) in [("macOS", mac), ("Windows", win)] {
            if let Some(key) = row.code(column)
                && !list.contains(&(key.to_string(), command.to_string()))
            {
                out.push(format!(
                    "{what}: VS Code's {column} list has no {key} for {command}"
                ));
            }
        }
        out.extend(key_problems(
            &what,
            &[
                ("vscode-macos", row.code("macOS")),
                ("vscode-windows", row.code("Windows")),
            ],
            row.code("Vix key"),
            row.code("Vix action"),
            row.get("Status"),
        ));
    }
    out
}

/// The bindings of Vix's tables for `prefix`'s keymaps that no row names.
fn uncovered(prefix: &str, named: &BTreeSet<(String, String, String)>) -> Vec<String> {
    let mut out = Vec::new();
    for table in TABLES.iter().filter(|t| t.keymap_id.starts_with(prefix)) {
        for context in table.contexts {
            for b in context.bindings {
                let key = (
                    table.keymap_id.to_string(),
                    b.key_token.to_string(),
                    b.action_id.to_string(),
                );
                if !named.contains(&key) && !is_alias(table.keymap_id, b.key_token, b.action_id) {
                    out.push(format!(
                        "{} {} → {} has no row",
                        table.keymap_id, b.key_token, b.action_id
                    ));
                }
            }
        }
    }
    out
}

fn intellij_text() -> String {
    fs::read_to_string(repo().join(INTELLIJ_TABLE)).expect("the IntelliJ upstream page")
}

fn intellij_rows() -> Vec<Row> {
    crate::ledger::intellij_rows(&intellij_text())
}

/// The `IntelliJ` keymaps the table covers.
const INTELLIJ_KEYMAPS: [&str; 2] = ["intellij-windows", "intellij-macos"];

/// How many `IntelliJ` actions the table covers (T926).
const MOST_USED: usize = 60;

/// What is wrong with the table's coverage: fewer than `MOST_USED` actions,
/// an action listed in one `IntelliJ` keymap but not the other, an action
/// listed twice for one keymap, or a Vix action id Vix does not have.
fn coverage_problems(rows: &[Row], commands: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut by_keymap: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in rows {
        let keymap = row.code("Keymap").unwrap_or_default();
        let action = row.code("IntelliJ action").unwrap_or_default();
        let at = format!("line {} ({keymap} {action})", row.line);
        if !INTELLIJ_KEYMAPS.contains(&keymap) {
            out.push(format!("{at}: not an IntelliJ keymap"));
        }
        if !by_keymap.entry(keymap).or_default().insert(action) {
            out.push(format!("{at}: listed twice"));
        }
        if let Some(vix) = row.code("Vix action")
            && !commands.contains(vix)
        {
            out.push(format!("{at}: Vix has no command {vix}"));
        }
    }
    let empty = BTreeSet::new();
    let [windows, macos] = INTELLIJ_KEYMAPS.map(|k| by_keymap.get(k).unwrap_or(&empty));
    for action in windows.symmetric_difference(macos) {
        out.push(format!("{action}: listed for one IntelliJ keymap only"));
    }
    for keymap in INTELLIJ_KEYMAPS {
        let n = by_keymap.get(keymap).map_or(0, BTreeSet::len);
        if n < MOST_USED {
            out.push(format!(
                "{keymap}: {n} IntelliJ actions, fewer than the {MOST_USED} most-used"
            ));
        }
    }
    out
}

fn vscode_key_rows() -> Vec<Row> {
    let text = fs::read_to_string(repo().join("spec/vscode-migration/index.md")).expect("ledger");
    ledger_rows(&text)
        .into_iter()
        .filter(|r| r.cells.contains_key("VS Code command"))
        .collect()
}

#[test]
fn intellij_keys_match_upstream_and_vix() {
    let rows = intellij_rows();
    assert!(
        rows.len() >= 40,
        "the IntelliJ table is read: {}",
        rows.len()
    );
    let mut problems = intellij_problems(&rows);
    let named = rows
        .iter()
        .filter_map(|r| {
            Some((
                r.code("Keymap")?.to_string(),
                r.code("Vix key")?.to_string(),
                r.code("Vix action")?.to_string(),
            ))
        })
        .collect();
    problems.extend(uncovered("intellij", &named));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn intellij_table_covers_the_most_used_actions_in_both_keymaps() {
    let root = repo();
    let problems = coverage_problems(
        &intellij_rows(),
        &crate::vscode_ledger::known_commands(&root),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_keybinding_reference_shows_intellij_coverage() {
    let text = intellij_text();
    for keymap in INTELLIJ_KEYMAPS {
        let page = repo().join(format!("docs/reference/keybindings-{keymap}.md"));
        let doc = fs::read_to_string(&page).expect("the generated keybinding reference");
        let figure = intellij_coverage(&text, keymap);
        assert!(
            doc.contains(&figure),
            "{} lacks the current coverage figure {figure:?}: run \
             cargo run --example list_commands -p vix-tui -- --write",
            page.display()
        );
    }
}

#[test]
fn a_missing_or_one_sided_action_fails_the_coverage() {
    let page = "| Keymap | IntelliJ action | Upstream key | Vix key | Vix action | Status | Reason |\n\
                |---|---|---|---|---|---|---|\n\
                | `intellij-windows` | `Find` | `control F` | `C-f` | `edit.find` | same | |\n\
                | `intellij-macos` | `Find` | `meta F` | `C-f` | `edit.find` | same | |\n\
                | `intellij-macos` | `Find` | `meta F` | `C-f` | `edit.find` | same | |\n\
                | `intellij-windows` | `Replace` | `control R` | `C-r` | `edit.teleport` | same | |\n";
    let commands: BTreeSet<String> = ["edit.find".to_string()].into();
    let problems = coverage_problems(&tables(page), &commands);
    assert_eq!(problems.len(), 5, "{problems:#?}");
    assert!(problems[0].contains("listed twice"), "{problems:#?}");
    assert!(
        problems[1].contains("no command edit.teleport"),
        "{problems:#?}"
    );
    assert!(
        problems[2].contains("Replace: listed for one"),
        "{problems:#?}"
    );
    assert!(
        problems[3].contains("intellij-windows: 2 IntelliJ"),
        "{problems:#?}"
    );
    assert!(
        problems[4].contains("intellij-macos: 1 IntelliJ"),
        "{problems:#?}"
    );
}

#[test]
fn vscode_keys_match_upstream_and_vix() {
    let rows = vscode_key_rows();
    assert!(
        rows.len() >= 40,
        "the ledger's key rows are read: {}",
        rows.len()
    );
    let mac = vscode_defaults("visual-studio-code-for-macos/keybindings.json");
    let win = vscode_defaults("visual-studio-code-for-windows/keybindings.json");
    let mut problems = vscode_problems(&rows, &mac, &win);
    let mut named = BTreeSet::new();
    for r in &rows {
        if let (Some(key), Some(action)) = (r.code("Vix key"), r.code("Vix action")) {
            for keymap in ["vscode-macos", "vscode-windows"] {
                named.insert((keymap.to_string(), key.to_string(), action.to_string()));
            }
        }
    }
    problems.extend(uncovered("vscode", &named));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn upstream_keys_read_in_vix_notation() {
    assert_eq!(vscode_token("shift+cmd+p"), "C-S-p");
    assert_eq!(vscode_token("ctrl+shift+-"), "C-S--");
    assert_eq!(vscode_token("cmd+k cmd+w"), "C-k C-w");
    assert_eq!(vscode_token("ctrl+`"), "C-`");
    assert_eq!(vscode_token("shift+f5"), "S-F5");
    assert_eq!(vscode_token("alt+left"), "A-Left");
    assert_eq!(vscode_token("ctrl+space"), "C-Space");
    assert_eq!(intellij_token("meta shift O"), "C-S-o");
    assert_eq!(intellij_token("control shift alt N"), "C-A-S-n");
    assert_eq!(intellij_token("control SLASH"), "C-/");
    assert_eq!(intellij_token("shift F9"), "S-F9");
    assert_eq!(intellij_token("meta BACK_SPACE"), "C-Backspace");
    assert_eq!(intellij_token("control shift EQUALS"), "C-S-=");
}

#[test]
fn a_changed_binding_fails_its_row() {
    let page = "| Keymap | IntelliJ action | Upstream key | Vix key | Vix action | Status | Reason |\n\
                |---|---|---|---|---|---|---|\n\
                | `intellij-macos` | `Find` | `meta F` | `C-f` | `edit.find` | same | |\n\
                | `intellij-macos` | `Find` | `meta F` | `C-f` | `edit.replace` | same | |\n\
                | `intellij-macos` | `Debug` | `control D` | `S-F9` | `run.start_or_continue` | different key | |\n\
                | `intellij-macos` | `Find` | `meta F` | — | `edit.find` | not bound | why |\n";
    let problems = intellij_problems(&tables(page));
    assert_eq!(problems.len(), 4, "{problems:#?}");
    assert!(problems[0].contains("not edit.replace"), "{problems:#?}");
    assert!(problems[1].contains("is not \"same\""), "{problems:#?}");
    assert!(problems[2].contains("says why"), "{problems:#?}");
    assert!(
        problems[3].contains("so the row is \"same\""),
        "{problems:#?}"
    );
}

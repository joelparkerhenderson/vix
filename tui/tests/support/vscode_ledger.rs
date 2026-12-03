//! Reads the markdown tables of the keymap and migration ledgers: the VS Code
//! migration ledger (T890, `spec/vscode-migration/index.md`) and the
//! `IntelliJ` upstream keymap table (T904,
//! `crates/vix-keymap-model/spec/upstream/index.md`). Shared by
//! `tests/vscode_ledger.rs`, `tests/keymap_upstream.rs` and the
//! `list_commands` example, which writes the ledger's summary into
//! `docs/vix-for-visual-studio-code-users/index.md` with `--write`.
#![allow(
    dead_code,
    reason = "shared by a test binary and an example, each using a part"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The ledger's statuses, in the order the summary lists them.
pub const STATUSES: &[&str] = &["same", "different key", "left out by decision", "missing"];

/// The marker lines around the generated summary in the VS Code guide.
pub const SUMMARY_START: &str = "<!-- vscode-ledger:start -->";
/// See [`SUMMARY_START`].
pub const SUMMARY_END: &str = "<!-- vscode-ledger:end -->";

/// The `IntelliJ` upstream keymap table (T904, T926), from the repository root.
pub const INTELLIJ_TABLE: &str = "crates/vix-keymap-model/spec/upstream/index.md";

/// The cell that means "none".
pub const NONE: &str = "—";

/// One data row of a table, its cells keyed by the table's header.
#[derive(Debug, Clone)]
pub struct Row {
    /// 1-based line number in the page.
    pub line: usize,
    /// The `## ` heading the table sits under.
    pub section: String,
    /// Header → cell text, trimmed.
    pub cells: BTreeMap<String, String>,
}

impl Row {
    /// The cell under `header`, or `""` when the table has no such column.
    pub fn get(&self, header: &str) -> &str {
        self.cells.get(header).map_or("", String::as_str)
    }

    /// The single code span of the cell under `header`, or `None` for an
    /// empty cell or [`NONE`].
    pub fn code(&self, header: &str) -> Option<&str> {
        let cell = self.get(header);
        if cell.is_empty() || cell == NONE {
            return None;
        }
        Some(cell.trim_matches('`').trim())
    }
}

/// Split a table line into its trimmed cells.
fn cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_start_matches('|')
        .trim_end_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

/// Every data row of every table in `text`.
pub fn tables(text: &str) -> Vec<Row> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut header: Option<Vec<String>> = None;
    let mut fenced = false;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if let Some(h) = t.strip_prefix("## ") {
            section = h.trim().to_string();
        }
        if !t.starts_with('|') {
            header = None;
            continue;
        }
        let row = cells(t);
        let Some(names) = &header else {
            header = Some(row);
            continue;
        };
        if row
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':')))
        {
            continue;
        }
        out.push(Row {
            line: n + 1,
            section: section.clone(),
            cells: names.iter().cloned().zip(row).collect(),
        });
    }
    out
}

/// The rows of the VS Code migration ledger: those whose `ID` is `VSC-n`.
pub fn ledger_rows(text: &str) -> Vec<Row> {
    tables(text)
        .into_iter()
        .filter(|r| r.get("ID").starts_with("VSC-"))
        .collect()
}

/// The summary table: rows per status, a column per ledger section.
pub fn summary(rows: &[Row]) -> String {
    let mut sections: Vec<&str> = Vec::new();
    for r in rows {
        if !sections.contains(&r.section.as_str()) {
            sections.push(&r.section);
        }
    }
    let count = |status: &str, section: Option<&str>| {
        rows.iter()
            .filter(|r| status.is_empty() || r.get("Status") == status)
            .filter(|r| section.is_none_or(|s| r.section == s))
            .count()
    };
    let mut out = String::from("| Status |");
    for s in &sections {
        let _ = write!(out, " {s} |");
    }
    out.push_str(" All |\n|---|");
    for _ in &sections {
        out.push_str("---:|");
    }
    out.push_str("---:|\n");
    for status in STATUSES.iter().copied().chain([""]) {
        let label = if status.is_empty() { "**All**" } else { status };
        let _ = write!(out, "| {label} |");
        for s in &sections {
            let _ = write!(out, " {} |", count(status, Some(s)));
        }
        let _ = writeln!(out, " {} |", count(status, None));
    }
    out
}

/// `doc` with the text between the summary markers replaced by `summary`,
/// or `None` when the markers are missing.
pub fn with_summary(doc: &str, summary: &str) -> Option<String> {
    let start = doc.find(SUMMARY_START)? + SUMMARY_START.len();
    let end = doc[start..].find(SUMMARY_END)? + start;
    Some(format!("{}\n\n{summary}\n{}", &doc[..start], &doc[end..]))
}

/// The rows of the `IntelliJ` upstream table: those whose `Keymap` is code.
pub fn intellij_rows(text: &str) -> Vec<Row> {
    tables(text)
        .into_iter()
        .filter(|r| r.get("Keymap").starts_with('`'))
        .collect()
}

/// The coverage figure for `keymap` that the generated keybinding reference
/// shows (T926): how many of the table's `IntelliJ` actions run from
/// `IntelliJ`'s own key, from another key, or from no key.
pub fn intellij_coverage(text: &str, keymap: &str) -> String {
    let rows: Vec<Row> = intellij_rows(text)
        .into_iter()
        .filter(|r| r.code("Keymap") == Some(keymap))
        .collect();
    let count = |status: &str| rows.iter().filter(|r| r.get("Status") == status).count();
    format!(
        "**Parity with `IntelliJ`:** of the {} most-used `IntelliJ` actions in the \
         [upstream parity table](../../{INTELLIJ_TABLE}), {} run from `IntelliJ`'s \
         own key, {} from another key and {} have no key (T926).",
        rows.len(),
        count("same"),
        count("different key"),
        count("not bound"),
    )
}

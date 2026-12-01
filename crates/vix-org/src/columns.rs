//! Org [Column View](https://orgmode.org/manual/Column-View.html) (`C-c C-x C-c`):
//! a spreadsheet-like overlay on the outline, driven by a `#+COLUMNS`/`:COLUMNS:`
//! format spec, arbitrary entry properties, Org's built-in *special properties*,
//! and recursive per-column summaries rolled up from direct children.
//!
//! This module is the pure engine: parsing the format spec, resolving which spec
//! applies at a given line (nearest enclosing `:COLUMNS:` wins over the file-level
//! `#+COLUMNS:` wins over a hardcoded default), building the display table,
//! recomputing+rewriting summary values into property drawers, single-cell edits,
//! and the `#+BEGIN: columnview` dynamic-block capture. It has no notion of a live
//! editor or cursor beyond the 0-based line numbers callers already use elsewhere
//! in this crate.
//!
//! All functions are pure so they can be unit-tested without a live editor.

use crate::{add_or, line_at, next, sub_or};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

/// Special property names resolved from the entry itself rather than looked up
/// in its `:PROPERTIES:` drawer. Matched case-insensitively.
const SPECIAL_PROPERTIES: &[&str] = &[
    "ITEM",
    "TODO",
    "PRIORITY",
    "TAGS",
    "ALLTAGS",
    "DEADLINE",
    "SCHEDULED",
    "CLOSED",
    "CATEGORY",
    "FILE",
    "TIMESTAMP",
    "TIMESTAMP_IA",
    "CLOCKSUM",
    "CLOCKSUM_T",
    "BLOCKED",
];

/// TODO-like keywords this crate recognizes when scanning a headline's text for
/// column view (beyond the crate-wide literal `TODO`/`DONE` pair other helpers
/// hardcode): a fixed, conservative word list rather than a general "any
/// uppercase word" heuristic, so an all-caps title word (an acronym like `URL`)
/// is never mistaken for a keyword.
const KEYWORDS: &[&str] = &[
    "TODO",
    "DONE",
    "NEXT",
    "WAITING",
    "SOMEDAY",
    "CANCELLED",
    "CANCELED",
    "HOLD",
    "STARTED",
    "INPROGRESS",
];

/// One `%[WIDTH]PROPERTY[(TITLE)]{SUMMARY}` token inside a `#+COLUMNS`/`:COLUMNS:`
/// spec.
#[expect(
    clippy::expect_used,
    reason = "fixed regex literal, compiled once and covered by tests"
)]
static COL_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"%(\d+)?([A-Za-z_][A-Za-z0-9_]*)(?:\(([^)]*)\))?(?:\{([^}]*)\})?")
        .expect("column token regex")
});

/// One parsed column definition from a `COLUMNS` spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    /// The property name to display (a special property like `ITEM`, or an
    /// arbitrary entry property).
    pub property: String,
    /// The column header, if given; defaults to `property` when absent.
    pub title: Option<String>,
    /// The column's fixed display width, if given; auto-width from content
    /// when absent.
    pub width: Option<u16>,
    /// The raw summary-type token (e.g. `"+"`, `"X/"`, `":mean"`, `"est+"`),
    /// if this column rolls up a recursive summary for parent headings.
    pub summary: Option<String>,
}

/// A full parsed `COLUMNS` spec: ordered column definitions plus any `*_ALL`
/// allowed-value lists found alongside it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColumnsSpec {
    /// The columns, in display order.
    pub columns: Vec<ColumnDef>,
    /// `PROPERTY -> allowed values` from `:PROPERTY_ALL:` lines, for cycling.
    pub allowed_values: BTreeMap<String, Vec<String>>,
}

/// Parse one `%...` format line (the value of a `#+COLUMNS:` keyword or a
/// `:COLUMNS:` property) into its column definitions. Returns `None` if the
/// line has no `%PROPERTY` tokens at all. The `*_ALL` allowed-value lists are
/// not part of this line; see [`parse_all_values`].
#[must_use]
pub fn parse_columns_spec(line: &str) -> Option<ColumnsSpec> {
    let mut rest = line.trim();
    for prefix in ["#+COLUMNS:", ":COLUMNS:"] {
        if rest.len() >= prefix.len()
            && rest
                .get(..prefix.len())
                .unwrap_or_default()
                .eq_ignore_ascii_case(prefix)
        {
            rest = rest.get(prefix.len()..).unwrap_or_default().trim();
            break;
        }
    }
    let mut columns = Vec::new();
    for cap in COL_TOKEN.captures_iter(rest) {
        let width = cap.get(1).and_then(|m| m.as_str().parse::<u16>().ok());
        let property = cap[2].to_string();
        let title = cap
            .get(3)
            .map(|m| m.as_str().to_string())
            .filter(|s| !s.is_empty());
        let summary = cap
            .get(4)
            .map(|m| m.as_str().to_string())
            .filter(|s| !s.is_empty());
        columns.push(ColumnDef {
            property,
            title,
            width,
            summary,
        });
    }
    if columns.is_empty() {
        None
    } else {
        Some(ColumnsSpec {
            columns,
            allowed_values: BTreeMap::new(),
        })
    }
}

/// Tokenize a value list: a double-quoted run (which may contain spaces)
/// counts as one token; otherwise tokens are whitespace-separated.
fn tokenize_quoted(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut tok = String::new();
            for c2 in chars.by_ref() {
                if c2 == '"' {
                    break;
                }
                tok.push(c2);
            }
            out.push(tok);
        } else {
            let mut tok = String::new();
            while let Some(&c2) = chars.peek() {
                if c2.is_whitespace() {
                    break;
                }
                tok.push(c2);
                chars.next();
            }
            out.push(tok);
        }
    }
    out
}

/// Scan `drawer_lines` for `:PROPERTY_ALL:` lines (Org's allowed-value lists),
/// tokenizing each value list (quoted-with-spaces tokens count as one value;
/// see `tokenize_quoted`, private).
#[must_use]
pub fn parse_all_values(drawer_lines: &[&str]) -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    for line in drawer_lines {
        let t = line.trim();
        let Some(rest) = t.strip_prefix(':') else {
            continue;
        };
        let Some((name, value)) = rest.split_once(':') else {
            continue;
        };
        let Some(prop) = name.trim().strip_suffix("_ALL") else {
            continue;
        };
        if prop.is_empty() {
            continue;
        }
        map.insert(prop.to_string(), tokenize_quoted(value.trim()));
    }
    map
}

/// The hardcoded fallback spec when no `COLUMNS` definition applies anywhere:
/// `%ITEM %TODO %PRIORITY %TAGS`.
fn default_columns_spec() -> ColumnsSpec {
    let plain = |property: &str| ColumnDef {
        property: property.to_string(),
        title: None,
        width: None,
        summary: None,
    };
    ColumnsSpec {
        columns: vec![
            plain("ITEM"),
            plain("TODO"),
            plain("PRIORITY"),
            plain("TAGS"),
        ],
        allowed_values: BTreeMap::new(),
    }
}

/// Resolve the effective [`ColumnsSpec`] for column view at `line`: the nearest
/// enclosing headline's own `:COLUMNS:` property wins; else the file-level
/// `#+COLUMNS:` keyword (or an equivalent `COLUMNS` property in a drawer before
/// the first headline); else the hardcoded default.
#[must_use]
pub fn resolve_columns_spec(text: &str, line: usize) -> ColumnsSpec {
    let lines: Vec<&str> = text.split('\n').collect();
    ancestor_columns_spec(&lines, line)
        .or_else(|| file_level_columns_spec(&lines))
        .unwrap_or_else(default_columns_spec)
}

/// Search upward from the headline governing `line` through its ancestors for
/// the nearest `:COLUMNS:` entry property.
fn ancestor_columns_spec(lines: &[&str], line: usize) -> Option<ColumnsSpec> {
    let mut cur = crate::headline_nav::governing(lines, line);
    while let Some(h) = cur {
        if let Some((start, end)) = own_property_drawer(lines, h) {
            let drawer = lines.get(next(start)..end).unwrap_or(&[]);
            if let Some(val) = property_value_in_drawer(drawer, "COLUMNS")
                && let Some(mut spec) = parse_columns_spec(&val)
            {
                spec.allowed_values = parse_all_values(drawer);
                return Some(spec);
            }
        }
        cur = parent_headline(lines, h);
    }
    None
}

/// Look for a file-wide `COLUMNS` definition: a `#+COLUMNS:` keyword line, or a
/// `:COLUMNS:` property in a drawer, either one before the first headline.
fn file_level_columns_spec(lines: &[&str]) -> Option<ColumnsSpec> {
    let first_headline = lines
        .iter()
        .position(|l| crate::headline_level(l).is_some())
        .unwrap_or(lines.len());
    let top = lines.get(..first_headline).unwrap_or(&[]);
    for line in top {
        let t = line.trim();
        // `t.get(..10)` (T559): a byte-length check alone doesn't prove
        // offset 10 is a char boundary -- a multi-byte character
        // straddling it panics the raw slice before the comparison runs.
        if t.get(..10)
            .is_some_and(|p| p.eq_ignore_ascii_case("#+COLUMNS:"))
            && let Some(mut spec) = parse_columns_spec(t)
        {
            spec.allowed_values = parse_all_values(top);
            return Some(spec);
        }
    }
    let mut i = 0;
    while i < top.len() {
        if line_at(top, i).trim().eq_ignore_ascii_case(":PROPERTIES:")
            && let Some((_, end)) = crate::drawer_range(top, i)
        {
            for l in top.get(next(i)..end).unwrap_or(&[]) {
                let t = l.trim();
                let Some(rest) = t.strip_prefix(':') else {
                    continue;
                };
                let Some((k, v)) = rest.split_once(':') else {
                    continue;
                };
                if k.trim().eq_ignore_ascii_case("COLUMNS")
                    && let Some(mut spec) = parse_columns_spec(v.trim())
                {
                    spec.allowed_values = parse_all_values(top);
                    return Some(spec);
                }
            }
        }
        i = next(i);
    }
    None
}

// ----- Entry-level lookups shared by the special properties --------------

/// The `[header, end]` line range of the `:PROPERTIES:` drawer immediately
/// owned by headline `h` (after any planning line), or `None` if it has none.
fn own_property_drawer(lines: &[&str], h: usize) -> Option<(usize, usize)> {
    let mut at = next(h);
    if at < lines.len() && crate::properties_and_dates::is_planning(line_at(lines, at)) {
        at = next(at);
    }
    if at < lines.len()
        && line_at(lines, at)
            .trim()
            .eq_ignore_ascii_case(":PROPERTIES:")
    {
        crate::drawer_range(lines, at)
    } else {
        None
    }
}

/// The value of property `key` (case-insensitive) inside `drawer` lines, only
/// if present and non-empty.
fn property_value_in_drawer(drawer: &[&str], key: &str) -> Option<String> {
    for line in drawer {
        let t = line.trim();
        let Some(rest) = t.strip_prefix(':') else {
            continue;
        };
        if let Some((k, v)) = rest.split_once(':')
            && k.trim().eq_ignore_ascii_case(key)
        {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

/// The value of property `key` (case-insensitive) in headline `h`'s own
/// drawer, only if present and non-empty.
fn property_value_opt(lines: &[&str], h: usize, key: &str) -> Option<String> {
    let (start, end) = own_property_drawer(lines, h)?;
    property_value_in_drawer(lines.get(next(start)..end).unwrap_or(&[]), key)
}

/// The value of property `key` in headline `h`'s own drawer (not inherited),
/// or `""` if absent — the general (non-special) `PROPERTY` lookup rule.
fn property_value(lines: &[&str], h: usize, key: &str) -> String {
    property_value_opt(lines, h, key).unwrap_or_default()
}

/// The nearest headline above `h` with a smaller level (its outline parent),
/// or `None` at top level.
fn parent_headline(lines: &[&str], h: usize) -> Option<usize> {
    let level = crate::headline_level(line_at(lines, h))?;
    (0..h)
        .rev()
        .find(|&i| crate::headline_level(line_at(lines, i)).is_some_and(|l| l < level))
}

/// The direct children of headline `h`: headlines immediately inside its
/// subtree, skipping over each child's own (deeper) descendants.
fn direct_children(lines: &[&str], h: usize) -> Vec<usize> {
    let Some((_, end)) = crate::subtree_range(lines, h) else {
        return Vec::new();
    };
    let mut kids = Vec::new();
    let mut i = next(h);
    while i < end {
        if crate::headline_level(line_at(lines, i)).is_some() {
            kids.push(i);
            i = crate::subtree_range(lines, i).map_or(next(i), |(_, e)| e);
        } else {
            i = next(i);
        }
    }
    kids
}

/// Split a headline's post-stars text into its recognized TODO-like keyword
/// (see [`KEYWORDS`]) and the remaining body. Unlike `crate::todo_meta::split_keyword`
/// (hardcoded to literal `TODO`/`DONE`), this also recognizes the common
/// extra states column view needs to display and edit.
fn split_keyword_generic(rest: &str) -> (&str, &str) {
    let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = rest.get(..word_end).unwrap_or_default();
    if KEYWORDS.contains(&word) {
        (word, rest.get(word_end..).unwrap_or_default().trim_start())
    } else {
        ("", rest)
    }
}

/// A headline's `(keyword, priority-cookie-display, title)`, with the trailing
/// tags group already stripped.
fn parse_headline_parts(line: &str) -> (String, String, String) {
    let Some(level) = crate::headline_level(line) else {
        return (String::new(), String::new(), String::new());
    };
    let bare = crate::properties_and_dates::TAGS.replace(line, "");
    let rest = bare.get(level..).unwrap_or_default().trim();
    let (kw, body) = split_keyword_generic(rest);
    let (prio, title) = match crate::todo_meta::strip_priority(body) {
        Some((p, after)) => (format!("[#{p}]"), after),
        None => (String::new(), body),
    };
    (kw.to_string(), prio, title.trim().to_string())
}

/// The `ITEM` column value: the headline title with stars, TODO keyword,
/// priority cookie and tags stripped.
fn item_text(lines: &[&str], h: usize) -> String {
    parse_headline_parts(line_at(lines, h)).2
}

/// The `TODO` column value: the leading keyword (`""` if none).
fn item_keyword(line: &str) -> String {
    parse_headline_parts(line).0
}

/// The `PRIORITY` column value, rendered as `[#A]` (`""` if none).
fn item_priority(lines: &[&str], h: usize) -> String {
    parse_headline_parts(line_at(lines, h)).1
}

/// A headline's own trailing `:tag:tag:` group, colon-wrapped (`""` if none).
fn item_tags(lines: &[&str], h: usize) -> String {
    match crate::properties_and_dates::TAGS.captures(line_at(lines, h)) {
        Some(c) => format!(":{}:", c[1].trim_matches(':').replace("::", ":")),
        None => String::new(),
    }
}

/// A headline's own tags plus every ancestor's tags, deduplicated in
/// nearest-first order, colon-wrapped.
fn item_alltags(lines: &[&str], h: usize) -> String {
    let mut tags: Vec<String> = Vec::new();
    let mut cur = Some(h);
    while let Some(c) = cur {
        let own = item_tags(lines, c);
        for t in own.trim_matches(':').split(':').filter(|s| !s.is_empty()) {
            if !tags.iter().any(|x| x == t) {
                tags.push(t.to_string());
            }
        }
        cur = parent_headline(lines, c);
    }
    if tags.is_empty() {
        String::new()
    } else {
        format!(":{}:", tags.join(":"))
    }
}

/// The raw `<...>`/`[...]` timestamp text following `KEYWORD:` on headline
/// `h`'s planning line(s), or `""` if absent.
fn planning_value(lines: &[&str], h: usize, keyword: &str) -> String {
    let mut i = next(h);
    let mut combined = String::new();
    while i < lines.len() && crate::properties_and_dates::is_planning(line_at(lines, i)) {
        combined.push_str(line_at(lines, i));
        combined.push(' ');
        i = next(i);
    }
    let needle = format!("{keyword}:");
    let Some(pos) = combined.find(&needle) else {
        return String::new();
    };
    let after = combined
        .get(add_or(pos, needle.len(), usize::MAX)..)
        .unwrap_or_default()
        .trim_start();
    let Some(open) = after.find(['<', '[']) else {
        return String::new();
    };
    let close_char = if after.as_bytes().get(open) == Some(&b'<') {
        '>'
    } else {
        ']'
    };
    let Some(close) = after.get(open..).unwrap_or_default().find(close_char) else {
        return String::new();
    };
    after
        .get(open..=add_or(open, close, usize::MAX))
        .unwrap_or_default()
        .to_string()
}

/// `#+CATEGORY:` value from the filename, stripping any directory and
/// extension; `""` when no filename was given.
fn category_from_filename(file_name: Option<&str>) -> String {
    file_name.map_or_else(String::new, |f| {
        let base = f.rsplit('/').next().unwrap_or(f);
        base.rsplit_once('.').map_or(base, |(n, _)| n).to_string()
    })
}

/// `CATEGORY`: inherited from the entry's own drawer, then its ancestors, then
/// a file-level `#+CATEGORY:` keyword, then the filename without extension.
fn category_value(lines: &[&str], h: usize, file_name: Option<&str>) -> String {
    let mut cur = Some(h);
    while let Some(c) = cur {
        if let Some(v) = property_value_opt(lines, c, "CATEGORY") {
            return v;
        }
        cur = parent_headline(lines, c);
    }
    for line in lines {
        let t = line.trim();
        // `t.get(..11)` (T559, same reasoning as above): proves offset 11
        // is a char boundary before the later `t[11..]` slice.
        if t.get(..11)
            .is_some_and(|p| p.eq_ignore_ascii_case("#+CATEGORY:"))
        {
            let v = t.get(11..).unwrap_or_default().trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    category_from_filename(file_name)
}

/// The line one past the end of headline `h`'s own *entry* text (its body up
/// to the next headline of any level — unlike a subtree, this excludes
/// children).
fn entry_end(lines: &[&str], h: usize) -> usize {
    let mut i = next(h);
    while i < lines.len() && crate::headline_level(line_at(lines, i)).is_none() {
        i = next(i);
    }
    i
}

/// `TIMESTAMP`/`TIMESTAMP_IA`: the first active (`<...>`) or inactive
/// (`[...]`) plain timestamp anywhere in the entry's own body text, skipping
/// its property drawer, `CLOCK:` lines and planning lines (`SCHEDULED:`,
/// `DEADLINE:`, `CLOSED:`): Org's "first keyword-less timestamp".
fn entry_timestamp(lines: &[&str], h: usize, active: bool) -> String {
    let end = entry_end(lines, h);
    let drawer = own_property_drawer(lines, h);
    let (open, close) = if active { ('<', '>') } else { ('[', ']') };
    for (i, line) in lines.iter().enumerate().take(end).skip(next(h)) {
        if let Some((ds, de)) = drawer
            && i >= ds
            && i <= de
        {
            continue;
        }
        // `CLOCK:` lines and planning lines hold keyword timestamps, which
        // Org's TIMESTAMP/TIMESTAMP_IA ("the first keyword-less timestamp")
        // skip.
        let t = line.trim_start();
        if ["CLOCK:", "SCHEDULED:", "DEADLINE:", "CLOSED:"]
            .iter()
            .any(|k| t.starts_with(k))
        {
            continue;
        }
        let Some(pos) = line.find(open) else {
            continue;
        };
        let rest = line.get(pos..).unwrap_or_default();
        let Some(cp) = rest.find(close) else {
            continue;
        };
        let cand = rest.get(..=cp).unwrap_or_default();
        if cand.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
            return cand.to_string();
        }
    }
    String::new()
}

/// `CLOCKSUM`/`CLOCKSUM_T`: the total of every `CLOCK: [start]--[end] =>
/// H:MM` interval anywhere in headline `h`'s whole subtree (not a per-level
/// rollup), optionally restricted to intervals starting on `today`.
fn clocksum_value(lines: &[&str], h: usize, today_filter: Option<(i32, u32, u32)>) -> String {
    let Some((_, end)) = crate::subtree_range(lines, h) else {
        return String::new();
    };
    let mut total = 0u32;
    for line in lines.get(h..end).unwrap_or(&[]) {
        if let Some(filter) = today_filter {
            let Some(start_ts) = crate::agenda::clock_start(line) else {
                continue;
            };
            let Some(date) = start_ts.get(0..10) else {
                continue;
            };
            let want = format!("{:04}-{:02}-{:02}", filter.0, filter.1, filter.2);
            if date != want {
                continue;
            }
        }
        if let Some(min) = crate::agenda::clock_minutes(line) {
            total = total.saturating_add(min);
        }
    }
    crate::agenda::hhmm(total)
}

/// `BLOCKED`: `"t"` if headline `h` has at least one direct child whose TODO
/// keyword is not the literal `DONE`, else `""`.
fn blocked_value(lines: &[&str], h: usize) -> String {
    let kids = direct_children(lines, h);
    if !kids.is_empty()
        && kids
            .iter()
            .any(|&k| item_keyword(line_at(lines, k)) != crate::DONE)
    {
        "t".to_string()
    } else {
        String::new()
    }
}

/// Resolve one column's *own* (unrolled) value for headline `h`: a special
/// property computed from the entry itself, or a general property looked up
/// (case-insensitively, not inherited) in its drawer.
fn entry_value(
    lines: &[&str],
    h: usize,
    col: &ColumnDef,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> String {
    match col.property.to_ascii_uppercase().as_str() {
        "ITEM" => item_text(lines, h),
        "TODO" => item_keyword(line_at(lines, h)),
        "PRIORITY" => item_priority(lines, h),
        "TAGS" => item_tags(lines, h),
        "ALLTAGS" => item_alltags(lines, h),
        "DEADLINE" => planning_value(lines, h, "DEADLINE"),
        "SCHEDULED" => planning_value(lines, h, "SCHEDULED"),
        "CLOSED" => planning_value(lines, h, "CLOSED"),
        "CATEGORY" => category_value(lines, h, file_name),
        "FILE" => file_name.unwrap_or_default().to_string(),
        "TIMESTAMP" => entry_timestamp(lines, h, true),
        "TIMESTAMP_IA" => entry_timestamp(lines, h, false),
        "CLOCKSUM" => clocksum_value(lines, h, None),
        "CLOCKSUM_T" => clocksum_value(lines, h, Some(today)),
        "BLOCKED" => blocked_value(lines, h),
        _ => property_value(lines, h, &col.property),
    }
}

/// Whether `name` is one of Org's computed special properties (case-insensitive),
/// as opposed to an entry property read from a `:PROPERTIES:` drawer.
fn is_special_property(name: &str) -> bool {
    SPECIAL_PROPERTIES
        .iter()
        .any(|s| s.eq_ignore_ascii_case(name))
}

/// The fixed TODO-like keyword list this crate recognizes (see `KEYWORDS`, private),
/// for callers (the interactive column-view overlay) that need a fallback
/// cycle for a `TODO` column with no explicit `TODO_ALL` allowed-value list —
/// matching real Org, where `TODO` always has *some* cycle even undeclared.
#[must_use]
pub fn todo_keywords() -> &'static [&'static str] {
    KEYWORDS
}

/// Resolve which ancestor headline (if any) owns the effective `COLUMNS`
/// spec at `line`: `Some(line)` of the ancestor headline whose own
/// `:COLUMNS:` property is in effect, or `None` when the effective spec came
/// from the file level (`#+COLUMNS:`/a pre-first-headline `COLUMNS`
/// property) or the hardcoded default — callers writing a `PROPERTY_ALL`
/// allowed-value list back should target that headline's drawer, or a
/// file-level drawer before the first headline in the `None` case.
#[must_use]
pub fn columns_spec_anchor(text: &str, line: usize) -> Option<usize> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut cur = crate::headline_nav::governing(&lines, line);
    while let Some(h) = cur {
        if property_value_opt(&lines, h, "COLUMNS").is_some() {
            return Some(h);
        }
        cur = parent_headline(&lines, h);
    }
    None
}

// ----- Summary types --------------------------------------------------------

/// The children's values that parse as `f64`; non-numeric/blank cells are
/// skipped so they do not poison a rollup.
fn numeric_values(values: &[&str]) -> Vec<f64> {
    values
        .iter()
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .collect()
}

/// Default number rendering for summaries (Rust `Display`, so `3` stays `3`
/// and `1.5` stays `1.5`).
fn format_plain_number(n: f64) -> String {
    format!("{n}")
}

/// A pragmatic subset of printf float formatting: only the `%.<N>f` shape
/// used by Org's `+;FORMAT` summary type. Any other format string falls back
/// to the default `Display` rendering.
fn format_printf_float(fmt: &str, value: f64) -> String {
    if let Some(rest) = fmt.strip_prefix("%.")
        && let Some(prec_str) = rest.strip_suffix('f')
        && let Ok(prec) = prec_str.parse::<usize>()
    {
        return format!("{value:.prec$}");
    }
    format_plain_number(value)
}

/// `+` / `+;FORMAT` / `$`: the sum of numeric children, optionally printf-formatted.
/// Unlike min/max/mean, an all-non-numeric set sums to `0` rather than blank.
fn sum_numeric(values: &[&str], fmt: Option<&str>) -> String {
    // `0.0 +` turns the empty sum's negative zero into a plain `0`.
    let sum: f64 = 0.0 + numeric_values(values).iter().sum::<f64>();
    fmt.map_or_else(|| format_plain_number(sum), |f| format_printf_float(f, sum))
}

/// Fold the numeric children with `f` (used for `min`/`max`); empty when none parse.
fn numeric_reduce(values: &[&str], f: impl Fn(f64, f64) -> f64) -> String {
    let nums = numeric_values(values);
    if nums.is_empty() {
        return String::new();
    }
    format_plain_number(nums.into_iter().reduce(f).unwrap_or(0.0))
}

/// `mean`: arithmetic mean of numeric children; empty when none parse.
fn numeric_mean(values: &[&str]) -> String {
    let nums = numeric_values(values);
    if nums.is_empty() {
        return String::new();
    }
    let len = u32::try_from(nums.len()).unwrap_or(u32::MAX);
    format_plain_number(nums.iter().sum::<f64>() / f64::from(len))
}

/// `(checked, total)` over all children. The total counts every child, not just
/// those that carry a checkbox, so a non-checkbox child counts as unchecked.
fn checkbox_counts(values: &[&str]) -> (usize, usize) {
    let total = values.len();
    let done = values.iter().filter(|v| v.trim() == "[X]").count();
    (done, total)
}

/// `X`: `[X]` only when every child is checked, else `[ ]`; empty with no children.
fn checkbox_all(values: &[&str]) -> String {
    if values.is_empty() {
        return String::new();
    }
    if values.iter().all(|v| v.trim() == "[X]") {
        "[X]".to_string()
    } else {
        "[ ]".to_string()
    }
}

/// `X/`: `[done/total]`.
fn checkbox_fraction(values: &[&str]) -> String {
    let (done, total) = checkbox_counts(values);
    format!("[{done}/{total}]")
}

/// `X%`: `[pct%]`, integer-truncated; `[0%]` with no children (no divide-by-zero).
fn checkbox_percent(values: &[&str]) -> String {
    let (done, total) = checkbox_counts(values);
    let pct = done
        .checked_mul(100)
        .and_then(|scaled| scaled.checked_div(total))
        .unwrap_or(0);
    format!("[{pct}%]")
}

/// Parse a time-column value into minutes: `H:MM`, a bare integer (minutes),
/// or an Org-duration-style token run (`1h`, `1h 30min`, `2d`, ...).
fn parse_duration_minutes(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((h, m)) = s.split_once(':')
        && let (Ok(h), Ok(m)) = (h.trim().parse::<i64>(), m.trim().parse::<i64>())
        && let Some(minutes) = h.checked_mul(60).and_then(|hm| hm.checked_add(m))
    {
        return Some(minutes);
    }
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    parse_unit_duration(s, true)
}

/// Parse an age-column value into seconds: a bare number (seconds), or a
/// unit-token run (`3d 1h`, `90m`, ...).
fn parse_age_seconds(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<f64>() {
        return round_to_i64(n);
    }
    parse_unit_duration(s, false)
}

/// Shared unit-token parser: reads `<number><unit>` pairs (whitespace
/// optional between them) and sums them. `minutes = true` returns whole
/// minutes (for time columns); `false` returns whole seconds (for age
/// columns, where a bare `m` unit means minutes, not months).
fn parse_unit_duration(s: &str, minutes: bool) -> Option<i64> {
    let mut total_seconds = 0.0f64;
    let mut any = false;
    let mut num = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        if num.is_empty() {
            return None;
        }
        let mut unit = String::new();
        unit.push(c);
        while let Some(&nc) = chars.peek() {
            if nc.is_ascii_alphabetic() {
                unit.push(nc);
                chars.next();
            } else {
                break;
            }
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        let secs_per_unit = match unit.to_ascii_lowercase().as_str() {
            "d" | "day" | "days" => 86400.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "w" | "week" | "weeks" => 604_800.0,
            _ => return None,
        };
        total_seconds += n * secs_per_unit;
        any = true;
    }
    if !num.trim().is_empty() || !any {
        return None;
    }
    if minutes {
        round_to_i64(total_seconds / 60.0)
    } else {
        round_to_i64(total_seconds)
    }
}

/// `values` summed, or `None` when the sum does not fit (a sum that large is
/// not a duration, so the cell stays empty).
fn sum_i64(values: &[i64]) -> Option<i64> {
    values.iter().try_fold(0i64, |sum, &v| sum.checked_add(v))
}

/// `x` rounded to the nearest whole number, or `None` when `x` is not finite
/// or does not fit an `i64`.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "RCA-EXC-2: the rounded value is finite and checked against the i64 range just above"
)]
fn round_to_i64(x: f64) -> Option<i64> {
    let r = x.round();
    // -2^63 and 2^63 are exact in f64: the half-open range is exactly i64.
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&r) {
        Some(r as i64)
    } else {
        None
    }
}

/// Format minutes back as Org-duration style: `"1h 0min"` for whole hours,
/// `"Ymin"` under an hour. Chosen (rather than the terser `H:MM` clock
/// style) because that is the literal round-trip format Org's own manual
/// shows for a recursively-summarized `EFFORT` property.
fn format_duration_minutes(total: i64) -> String {
    let sign = if total < 0 { "-" } else { "" };
    let total = total.unsigned_abs();
    if total >= 60 {
        format!(
            "{sign}{}h {}min",
            total.div_euclid(60),
            total.rem_euclid(60)
        )
    } else {
        format!("{sign}{total}min")
    }
}

/// Reduction applied by `time_reduce` to time-column (`:`, `:min`, ...) values.
enum TimeOp {
    Sum,
    Min,
    Max,
    Mean,
}

/// Reduce time-column children (parsed as minutes) with `op`, formatted by
/// `format_duration_minutes`; empty when no child parses.
fn time_reduce(values: &[&str], op: &TimeOp) -> String {
    let mins: Vec<i64> = values
        .iter()
        .filter_map(|v| parse_duration_minutes(v))
        .collect();
    if mins.is_empty() {
        return String::new();
    }
    let result = match op {
        TimeOp::Sum => match sum_i64(&mins) {
            Some(sum) => sum,
            None => return String::new(),
        },
        TimeOp::Min => *mins.iter().min().unwrap_or(&0),
        TimeOp::Max => *mins.iter().max().unwrap_or(&0),
        TimeOp::Mean => {
            let len = i64::try_from(mins.len()).unwrap_or(1).max(1);
            match sum_i64(&mins).and_then(|sum| sum.checked_div(len)) {
                Some(mean) => mean,
                None => return String::new(),
            }
        }
    };
    format_duration_minutes(result)
}

/// Format seconds as the largest whole unit that still leaves a non-zero
/// remainder in the next-smaller unit: days(+hours) > hours(+minutes) >
/// minutes > seconds. A pragmatic, documented choice — Org itself does not
/// prescribe an exact age-summary display format.
fn format_age_seconds(total: i64) -> String {
    let sign = if total < 0 { "-" } else { "" };
    let secs = total.unsigned_abs();
    let days = secs.div_euclid(86400);
    let rem1 = secs.rem_euclid(86400);
    let hours = rem1.div_euclid(3600);
    let rem2 = rem1.rem_euclid(3600);
    let minutes = rem2.div_euclid(60);
    let seconds = rem2.rem_euclid(60);
    if days > 0 {
        if hours > 0 {
            format!("{sign}{days}d {hours}h")
        } else {
            format!("{sign}{days}d")
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{sign}{hours}h {minutes}m")
        } else {
            format!("{sign}{hours}h")
        }
    } else if minutes > 0 {
        format!("{sign}{minutes}m")
    } else {
        format!("{sign}{seconds}s")
    }
}

/// Reduction applied by `age_reduce` to age-column (`@min`, `@max`, `@mean`) values.
/// There is no sum: summing ages is not meaningful in Org.
enum AgeOp {
    Min,
    Max,
    Mean,
}

/// Reduce age-column children (parsed as seconds) with `op`, formatted by
/// `format_age_seconds`; empty when no child parses.
fn age_reduce(values: &[&str], op: &AgeOp) -> String {
    let secs: Vec<i64> = values.iter().filter_map(|v| parse_age_seconds(v)).collect();
    if secs.is_empty() {
        return String::new();
    }
    let result = match op {
        AgeOp::Min => *secs.iter().min().unwrap_or(&0),
        AgeOp::Max => *secs.iter().max().unwrap_or(&0),
        AgeOp::Mean => {
            let len = i64::try_from(secs.len()).unwrap_or(1).max(1);
            match sum_i64(&secs).and_then(|sum| sum.checked_div(len)) {
                Some(mean) => mean,
                None => return String::new(),
            }
        }
    };
    format_age_seconds(result)
}

/// `est+`: combine `LOW-HIGH` estimate ranges by summing each child's
/// approximate mean (`(low+high)/2`) and variance (`((high-low)/4)^2`,
/// treating the range as a pragmatic ~95%-interval approximation — *not*
/// Org's exact Calc statistics, which are out of scope here), then reporting
/// `mean - 2*sqrt(variance_sum)` .. `mean + 2*sqrt(variance_sum)`, rounded to
/// one decimal.
fn est_combine(values: &[&str]) -> String {
    let mut mean_sum = 0.0f64;
    let mut var_sum = 0.0f64;
    let mut any = false;
    for v in values {
        let Some((lo, hi)) = v.trim().split_once('-') else {
            continue;
        };
        let (Ok(lo), Ok(hi)) = (lo.trim().parse::<f64>(), hi.trim().parse::<f64>()) else {
            continue;
        };
        let mean = f64::midpoint(lo, hi);
        let variance = ((hi - lo) / 4.0).powi(2);
        mean_sum += mean;
        var_sum += variance;
        any = true;
    }
    if !any {
        return String::new();
    }
    let spread = 2.0 * var_sum.sqrt();
    format!("{:.1}-{:.1}", mean_sum - spread, mean_sum + spread)
}

/// Dispatch a summary-type `token` (the `{...}` part of a column spec) over the
/// children's `child_values`. An unknown token yields the empty string, so a
/// typo renders a blank rollup rather than an error.
fn apply_summary(token: &str, child_values: &[&str]) -> String {
    match token {
        "+" => sum_numeric(child_values, None),
        t if t.starts_with("+;") => sum_numeric(child_values, Some(t.get(2..).unwrap_or_default())),
        "$" => sum_numeric(child_values, Some("%.2f")),
        "min" => numeric_reduce(child_values, f64::min),
        "max" => numeric_reduce(child_values, f64::max),
        "mean" => numeric_mean(child_values),
        "X" => checkbox_all(child_values),
        "X/" => checkbox_fraction(child_values),
        "X%" => checkbox_percent(child_values),
        ":" => time_reduce(child_values, &TimeOp::Sum),
        ":min" => time_reduce(child_values, &TimeOp::Min),
        ":max" => time_reduce(child_values, &TimeOp::Max),
        ":mean" => time_reduce(child_values, &TimeOp::Mean),
        "@min" => age_reduce(child_values, &AgeOp::Min),
        "@max" => age_reduce(child_values, &AgeOp::Max),
        "@mean" => age_reduce(child_values, &AgeOp::Mean),
        "est+" => est_combine(child_values),
        _ => String::new(),
    }
}

// ----- Table building & write-back ------------------------------------------

/// One row of the column-view table: the source headline's line number (for
/// write-back targeting), its outline level, and the resolved display string
/// for each column in the active [`ColumnsSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnRow {
    /// The 0-based source line of the headline this row displays.
    pub line: usize,
    /// The headline's outline level (star count).
    pub level: usize,
    /// One resolved display string per column of the active spec, in order.
    pub values: Vec<String>,
}

/// Immutable inputs shared by every recursive rollup step, bundled to keep
/// the recursive helper's argument count small.
struct RollupCtx<'a> {
    spec: &'a ColumnsSpec,
    children: &'a HashMap<usize, Vec<usize>>,
    own_values: &'a HashMap<(usize, usize), String>,
    write_back_idx: &'a HashMap<String, usize>,
}

/// Post-order (deepest first) recursive rollup: fill `display` for `h` and
/// every descendant, and record any write-back-eligible summary cells into
/// `pending`.
fn visit(
    h: usize,
    ctx: &RollupCtx<'_>,
    display: &mut HashMap<(usize, usize), String>,
    pending: &mut Vec<(usize, String, String)>,
) {
    let kids = ctx.children.get(&h).cloned().unwrap_or_default();
    for &k in &kids {
        visit(k, ctx, display, pending);
    }
    for (ci, col) in ctx.spec.columns.iter().enumerate() {
        let is_special = is_special_property(&col.property);
        let value = if !is_special && !kids.is_empty() {
            if let Some(summary) = &col.summary {
                let child_vals: Vec<&str> =
                    kids.iter().map(|k| display[&(*k, ci)].as_str()).collect();
                let rolled = apply_summary(summary, &child_vals);
                if ctx.write_back_idx.get(&col.property) == Some(&ci) {
                    pending.push((h, col.property.clone(), rolled.clone()));
                }
                rolled
            } else {
                ctx.own_values[&(h, ci)].clone()
            }
        } else {
            ctx.own_values[&(h, ci)].clone()
        };
        display.insert((h, ci), value);
    }
}

/// Build a column-view table over the headlines in `[start, end)`, applying
/// every summary rollup and writing computed values back into the source
/// text (only the first column definition for a property, if it carries a
/// summary type, triggers a write-back — see the module docs).
fn compute_table_in_scope(
    text: &str,
    scope: (usize, usize),
    spec: &ColumnsSpec,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> (Vec<ColumnRow>, String) {
    let lines: Vec<&str> = text.split('\n').collect();
    let (start, end) = (scope.0, scope.1.min(lines.len()));
    let heads: Vec<usize> = (start..end)
        .filter(|&i| crate::headline_level(line_at(&lines, i)).is_some())
        .collect();
    if heads.is_empty() || spec.columns.is_empty() {
        return (Vec::new(), text.to_string());
    }

    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for &h in &heads {
        children.insert(h, direct_children(&lines, h));
    }
    let child_set: HashSet<usize> = children.values().flatten().copied().collect();
    let roots: Vec<usize> = heads
        .iter()
        .copied()
        .filter(|h| !child_set.contains(h))
        .collect();

    let mut first_idx_for_prop: HashMap<String, usize> = HashMap::new();
    for (i, c) in spec.columns.iter().enumerate() {
        first_idx_for_prop.entry(c.property.clone()).or_insert(i);
    }
    let write_back_idx: HashMap<String, usize> = first_idx_for_prop
        .into_iter()
        .filter(|(_, idx)| spec.columns.get(*idx).is_some_and(|c| c.summary.is_some()))
        .collect();

    let mut own_values: HashMap<(usize, usize), String> = HashMap::new();
    for &h in &heads {
        for (ci, col) in spec.columns.iter().enumerate() {
            own_values.insert((h, ci), entry_value(&lines, h, col, today, file_name));
        }
    }

    let ctx = RollupCtx {
        spec,
        children: &children,
        own_values: &own_values,
        write_back_idx: &write_back_idx,
    };
    let mut display: HashMap<(usize, usize), String> = HashMap::new();
    let mut pending: Vec<(usize, String, String)> = Vec::new();
    for &r in &roots {
        visit(r, &ctx, &mut display, &mut pending);
    }

    pending.sort_by_key(|p| std::cmp::Reverse(p.0));
    let mut out_text = text.to_string();
    for (line_no, prop, val) in pending {
        out_text = crate::set_property(&out_text, line_no, &prop, &val).unwrap_or(out_text);
    }

    let rows: Vec<ColumnRow> = heads
        .iter()
        .map(|&h| {
            let level = crate::headline_level(line_at(&lines, h)).unwrap_or(1);
            let values: Vec<String> = (0..spec.columns.len())
                .map(|ci| display.get(&(h, ci)).cloned().unwrap_or_default())
                .collect();
            ColumnRow {
                line: h,
                level,
                values,
            }
        })
        .collect();
    (rows, out_text)
}

/// Build the full column-view table for the subtree/file rooted at `line`
/// (the subtree governing `line`, or the whole file when `line` sits before
/// any headline), given `today` for age/`CLOCKSUM_T` calculations and
/// `file_name` for the `FILE` special property. Returns the display rows
/// plus the buffer text, possibly rewritten with summary write-backs.
#[must_use]
pub fn build_column_table(
    text: &str,
    line: usize,
    spec: &ColumnsSpec,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> (Vec<ColumnRow>, String) {
    let lines: Vec<&str> = text.split('\n').collect();
    let scope = match crate::headline_nav::governing(&lines, line) {
        Some(h) => crate::subtree_range(&lines, h).unwrap_or((0, lines.len())),
        None => (0, lines.len()),
    };
    compute_table_in_scope(text, scope, spec, today, file_name)
}

// ----- Single-cell edits ----------------------------------------------------

/// Rewrite a headline's title, preserving its stars, TODO keyword, priority
/// cookie and trailing tags. `None` if `line` is out of range or not a headline.
fn set_item_text(text: &str, line: usize, new_title: &str) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let original = lines.get(line)?.clone();
    let level = crate::headline_level(&original)?;
    let tags_suffix = crate::properties_and_dates::TAGS
        .captures(&original)
        .map_or_else(String::new, |c| format!(" {}", &c[1]));
    let bare = crate::properties_and_dates::TAGS
        .replace(&original, "")
        .to_string();
    let rest = bare.get(level..).unwrap_or_default().trim();
    let (kw, body) = split_keyword_generic(rest);
    let kw_prefix = if kw.is_empty() {
        String::new()
    } else {
        format!("{kw} ")
    };
    let priority_prefix = match crate::todo_meta::strip_priority(body) {
        Some((p, _)) => format!("[#{p}] "),
        None => String::new(),
    };
    let stars = "*".repeat(level);
    *lines.get_mut(line)? = format!("{stars} {kw_prefix}{priority_prefix}{new_title}{tags_suffix}");
    Some(lines.join("\n"))
}

/// Replace (or, with an empty `new_keyword`, remove) a headline's TODO keyword,
/// leaving the rest of the line untouched. `None` if `line` is not a headline.
fn set_item_todo(text: &str, line: usize, new_keyword: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let original = *lines.get(line)?;
    let level = crate::headline_level(original)?;
    let (prefix, rest) = original.split_at_checked(next(level))?;
    let (_, body) = split_keyword_generic(rest);
    let new_keyword = new_keyword.trim();
    let new_rest = if new_keyword.is_empty() {
        body.to_string()
    } else if body.is_empty() {
        new_keyword.to_string()
    } else {
        format!("{new_keyword} {body}")
    };
    let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    *out.get_mut(line)? = format!("{prefix}{new_rest}");
    Some(out.join("\n"))
}

/// Set the priority from a cell value (`A` or `[#A]`); an empty value clears it.
/// Delegates to [`crate::set_priority`].
fn set_item_priority(text: &str, line: usize, new_value: &str) -> Option<String> {
    let v = new_value.trim();
    if v.is_empty() {
        return crate::set_priority(text, line, None);
    }
    let ch = v
        .trim_start_matches("[#")
        .trim_end_matches(']')
        .chars()
        .next();
    crate::set_priority(text, line, ch)
}

/// Route a single-cell edit to the right writer by column property. Read-only
/// computed properties return `None`; any other name is an entry property
/// written into the `:PROPERTIES:` drawer.
fn write_single_field(
    text: &str,
    row_line: usize,
    property: &str,
    new_value: &str,
) -> Option<String> {
    match property.to_ascii_uppercase().as_str() {
        "ITEM" => set_item_text(text, row_line, new_value),
        "TODO" => set_item_todo(text, row_line, new_value),
        "PRIORITY" => set_item_priority(text, row_line, new_value),
        "TAGS" => crate::set_tags(text, row_line, new_value),
        name @ ("DEADLINE" | "SCHEDULED" | "CLOSED") => {
            crate::plan(text, row_line, name, new_value)
        }
        "CATEGORY" => crate::set_property(text, row_line, "CATEGORY", new_value),
        "ALLTAGS" | "FILE" | "TIMESTAMP" | "TIMESTAMP_IA" | "CLOCKSUM" | "CLOCKSUM_T"
        | "BLOCKED" => None,
        _ => crate::set_property(text, row_line, property, new_value),
    }
}

/// Apply a single in-place edit: the user changed column `col_index` of the
/// row at `row_line` to `new_value`. Writes the new value back at its source
/// location (the headline itself for `ITEM`/`TODO`/`PRIORITY`/`TAGS`, the
/// planning line for `DEADLINE`/`SCHEDULED`/`CLOSED`, or the property drawer
/// otherwise), then recomputes and rewrites every summary column across the
/// whole buffer so ancestor rollups stay in sync. Read-only special
/// properties (`ALLTAGS`, `FILE`, `TIMESTAMP`, `TIMESTAMP_IA`, `CLOCKSUM`,
/// `CLOCKSUM_T`, `BLOCKED`) cannot be edited and return `None`, as does an
/// out-of-range `col_index` or a `row_line` that is not a headline.
#[must_use]
pub fn apply_column_edit(
    text: &str,
    row_line: usize,
    spec: &ColumnsSpec,
    col_index: usize,
    new_value: &str,
) -> Option<String> {
    let col = spec.columns.get(col_index)?;
    let edited = write_single_field(text, row_line, &col.property, new_value)?;
    let end = edited.split('\n').count();
    let (_, rewritten) = compute_table_in_scope(&edited, (0, end), spec, (1970, 1, 1), None);
    Some(rewritten)
}

// ----- Dynamic-block capture -------------------------------------------------

bitflags::bitflags! {
    /// [`DblockParams`]'s independent on/off switches (T149), mirroring
    /// Org's own `:vlines`/`:skip-empty-rows`/`:indent`/`:link` dblock
    /// parameters — grouping them into a plain sub-struct would only
    /// relocate `clippy::struct_excessive_bools`, not the shape of the
    /// syntax being parsed.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DblockFlags: u8 {
        /// Whether `:vlines t` was given.
        const VLINES = 1 << 0;
        /// Whether `:skip-empty-rows t` was given.
        const SKIP_EMPTY_ROWS = 1 << 1;
        /// Whether `:indent t` was given (indent the `ITEM` cell by level).
        const INDENT = 1 << 2;
        /// Whether `:link t` was given (wrap the `ITEM` cell as an internal link).
        const LINK = 1 << 3;
    }
}

/// Parameters parsed from a `#+BEGIN: columnview ...` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DblockParams {
    /// The capture scope: `"local"` (the dblock's own subtree), `"global"`
    /// (the whole file), `"file:NAME"` (see the module docs — treated the
    /// same as `"global"`, same-buffer only), or an arbitrary label matched
    /// against an entry's `:ID:` property.
    pub id: String,
    /// The raw `:hlines` value (`"t"` or a count), if given.
    pub hlines: Option<String>,
    /// The `:maxlevel` depth limit, if given.
    pub maxlevel: Option<usize>,
    /// Tags to exclude from `:exclude-tags`.
    pub exclude_tags: Vec<String>,
    /// The `:format` override, if given — a `COLUMNS` spec string used
    /// instead of the one [`resolve_columns_spec`] would find.
    pub format: Option<String>,
    /// Independent on/off switches: `:vlines`/`:skip-empty-rows`/`:indent`/`:link`.
    pub flags: DblockFlags,
}

/// Parse a `#+BEGIN: columnview :key value ...` line into its parameters.
/// `None` if the line does not name the `columnview` dynamic block. `:id`
/// defaults to `"local"` when omitted.
#[must_use]
pub fn parse_dblock_params(begin_line: &str) -> Option<DblockParams> {
    let trimmed = begin_line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let idx = lower.find("columnview")?;
    let rest = trimmed
        .get(add_or(idx, "columnview".len(), usize::MAX)..)
        .unwrap_or_default();
    let tokens = tokenize_quoted(rest);

    let mut id = String::new();
    let mut hlines = None;
    let mut maxlevel = None;
    let mut exclude_tags = Vec::new();
    let mut format = None;
    let mut flags = DblockFlags::empty();

    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        let key = token.to_ascii_lowercase();
        let val = tokens.get(next(i)).cloned();
        match key.as_str() {
            ":id" => id = val.unwrap_or_default(),
            ":hlines" => hlines = val,
            ":vlines" => flags.set(DblockFlags::VLINES, val.as_deref() == Some("t")),
            ":maxlevel" => maxlevel = val.as_deref().and_then(|s| s.parse().ok()),
            ":skip-empty-rows" => {
                flags.set(DblockFlags::SKIP_EMPTY_ROWS, val.as_deref() == Some("t"));
            }
            ":exclude-tags" => {
                // Org's list form, `("a" "b")`, which the tokenizer splits at
                // its spaces, or the older quoted string `"a b"`.
                let mut raw = val.unwrap_or_default();
                if raw.starts_with('(') {
                    while !raw.ends_with(')')
                        && add_or(i, 2, usize::MAX) < tokens.len()
                        && let Some(more) = tokens.get(add_or(i, 2, usize::MAX))
                    {
                        i = next(i);
                        raw.push(' ');
                        raw.push_str(more);
                    }
                }
                exclude_tags = raw
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .split_whitespace()
                    .map(|t| t.trim_matches('"').to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
            }
            ":indent" => flags.set(DblockFlags::INDENT, val.as_deref() == Some("t")),
            ":link" => flags.set(DblockFlags::LINK, val.as_deref() == Some("t")),
            ":format" => format = val,
            _ => {
                i = next(i);
                continue;
            }
        }
        i = add_or(i, 2, usize::MAX);
    }
    if id.is_empty() {
        id = "local".to_string();
    }
    Some(DblockParams {
        id,
        hlines,
        maxlevel,
        exclude_tags,
        format,
        flags,
    })
}

/// Serialize `params` back into a `#+BEGIN: columnview ...` line.
fn render_begin_line(params: &DblockParams) -> String {
    let mut out = format!("#+BEGIN: columnview :id {}", params.id);
    if let Some(h) = &params.hlines {
        let _ = write!(out, " :hlines {h}");
    }
    if params.flags.contains(DblockFlags::VLINES) {
        out.push_str(" :vlines t");
    }
    if let Some(m) = params.maxlevel {
        let _ = write!(out, " :maxlevel {m}");
    }
    if params.flags.contains(DblockFlags::SKIP_EMPTY_ROWS) {
        out.push_str(" :skip-empty-rows t");
    }
    if !params.exclude_tags.is_empty() {
        let quoted: Vec<String> = params
            .exclude_tags
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect();
        let _ = write!(out, " :exclude-tags ({})", quoted.join(" "));
    }
    if params.flags.contains(DblockFlags::INDENT) {
        out.push_str(" :indent t");
    }
    if params.flags.contains(DblockFlags::LINK) {
        out.push_str(" :link t");
    }
    if let Some(f) = &params.format {
        let _ = write!(out, " :format \"{f}\"");
    }
    out
}

/// Resolve the `[start, end)` headline scope a dblock's `:id` selects.
fn dblock_scope(lines: &[&str], at_line: usize, id: &str) -> (usize, usize) {
    if id == "local" {
        if let Some(h) = crate::headline_nav::governing(lines, at_line) {
            return crate::subtree_range(lines, h).unwrap_or((0, lines.len()));
        }
        return (0, lines.len());
    }
    if id == "global" || id.starts_with("file:") {
        return (0, lines.len());
    }
    // An arbitrary label: the subtree whose entry has `:ID: LABEL`.
    for (i, line) in lines.iter().enumerate() {
        if crate::headline_level(line).is_some()
            && property_value_opt(lines, i, "ID").as_deref() == Some(id)
        {
            return crate::subtree_range(lines, i).unwrap_or((i, next(i)));
        }
    }
    (0, 0)
}

/// Render the `#+BEGIN: columnview ... \n <table> \n#+END:` block content for
/// the dblock at `at_line`, used both for fresh insertion and for updating an
/// existing block in place.
#[must_use]
pub fn render_columnview_dblock(
    text: &str,
    at_line: usize,
    params: &DblockParams,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let spec = params
        .format
        .as_deref()
        .and_then(parse_columns_spec)
        .unwrap_or_else(|| resolve_columns_spec(text, at_line));
    let scope = dblock_scope(&lines, at_line, &params.id);
    let root_level = (scope.0..scope.1.min(lines.len()))
        .find_map(|i| crate::headline_level(line_at(&lines, i)))
        .unwrap_or(1);
    let (rows, _) = compute_table_in_scope(text, scope, &spec, today, file_name);

    let item_idx = spec
        .columns
        .iter()
        .position(|c| c.property.eq_ignore_ascii_case("ITEM"));

    let mut body = String::new();
    let header: Vec<String> = spec
        .columns
        .iter()
        .map(|c| c.title.clone().unwrap_or_else(|| c.property.clone()))
        .collect();
    let _ = writeln!(body, "| {} |", header.join(" | "));
    let _ = writeln!(body, "|{}|", "---|".repeat(header.len()));
    for row in &rows {
        if params.flags.contains(DblockFlags::SKIP_EMPTY_ROWS)
            && row
                .values
                .iter()
                .enumerate()
                .all(|(i, v)| v.is_empty() || Some(i) == item_idx)
        {
            continue;
        }
        if let Some(max) = params.maxlevel
            && row.level >= add_or(root_level, max, usize::MAX)
        {
            continue;
        }
        if !params.exclude_tags.is_empty() {
            let tags = item_tags(&lines, row.line);
            if params
                .exclude_tags
                .iter()
                .any(|t| tags.contains(&format!(":{t}:")))
            {
                continue;
            }
        }
        if params.hlines.is_some() && row.level == root_level && !body.ends_with("---|\n") {
            let _ = writeln!(body, "|{}|", "---|".repeat(header.len()));
        }
        let mut cells: Vec<String> = row.values.clone();
        if let Some(ii) = item_idx
            && let Some(cell) = cells.get_mut(ii)
        {
            if params.flags.contains(DblockFlags::INDENT) {
                *cell = format!("{}{}", "  ".repeat(sub_or(row.level, root_level, 0)), cell);
            }
            if params.flags.contains(DblockFlags::LINK) {
                *cell = format!("[[*{cell}]]");
            }
        }
        let cells: Vec<String> = cells.iter().map(|c| c.replace('|', "\\vert{}")).collect();
        let _ = writeln!(body, "| {} |", cells.join(" | "));
    }
    format!("{}\n{}#+END:", render_begin_line(params), body)
}

/// Whether `line` opens a `columnview` dynamic block.
fn is_columnview_begin(line: &str) -> bool {
    let t = line.trim().to_ascii_lowercase();
    t.starts_with("#+begin:") && t.contains("columnview")
}

/// Find the matching `#+END:` line for the `#+BEGIN:` at `begin_line`,
/// stopping (returning `None`) if a headline is reached first.
fn dblock_end(lines: &[&str], begin_line: usize) -> Option<usize> {
    let mut i = next(begin_line);
    while i < lines.len() {
        if crate::headline_level(line_at(lines, i)).is_some() {
            return None;
        }
        if line_at(lines, i).trim().eq_ignore_ascii_case("#+END:") {
            return Some(i);
        }
        i = next(i);
    }
    None
}

/// Find and update the `columnview` dblock whose `#+BEGIN:` line is at
/// `begin_line`. `None` if there is no `#+BEGIN: columnview` there, or no
/// matching `#+END:` below it.
#[must_use]
pub fn update_columnview_dblock(
    text: &str,
    begin_line: usize,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    if !is_columnview_begin(lines.get(begin_line)?) {
        return None;
    }
    let params = parse_dblock_params(line_at(&lines, begin_line))?;
    let end_line = dblock_end(&lines, begin_line)?;
    let rendered = render_columnview_dblock(text, begin_line, &params, today, file_name);
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    out.extend_from_slice(lines.get(..begin_line).unwrap_or(&[]));
    let rendered_lines: Vec<&str> = rendered.split('\n').collect();
    out.extend_from_slice(&rendered_lines);
    out.extend_from_slice(lines.get(next(end_line)..).unwrap_or(&[]));
    Some(out.join("\n"))
}

/// Update every `columnview` dblock found anywhere in the buffer.
#[must_use]
pub fn update_all_columnview_dblocks(
    text: &str,
    today: (i32, u32, u32),
    file_name: Option<&str>,
) -> String {
    let mut out = text.to_string();
    let mut search_from = 0usize;
    loop {
        let lines: Vec<&str> = out.split('\n').collect();
        let found = lines
            .iter()
            .enumerate()
            .skip(search_from)
            .find(|(_, l)| is_columnview_begin(l));
        let Some((idx, _)) = found else { break };
        match update_columnview_dblock(&out, idx, today, file_name) {
            Some(updated) => {
                out = updated;
                search_from = next(idx);
            }
            None => search_from = next(idx),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_columns_spec_matches_the_org_manual_example() {
        let line =
            ":COLUMNS:  %25ITEM %9Approved(Approved?){X} %Owner %11Status %10Time_Estimate{:}";
        let spec = parse_columns_spec(line).expect("parses");
        assert_eq!(spec.columns.len(), 5);
        assert_eq!(
            spec.columns[0],
            ColumnDef {
                property: "ITEM".into(),
                title: None,
                width: Some(25),
                summary: None
            }
        );
        assert_eq!(
            spec.columns[1],
            ColumnDef {
                property: "Approved".into(),
                title: Some("Approved?".into()),
                width: Some(9),
                summary: Some("X".into()),
            }
        );
        assert_eq!(
            spec.columns[2],
            ColumnDef {
                property: "Owner".into(),
                title: None,
                width: None,
                summary: None
            }
        );
        assert_eq!(
            spec.columns[3],
            ColumnDef {
                property: "Status".into(),
                title: None,
                width: Some(11),
                summary: None
            }
        );
        assert_eq!(
            spec.columns[4],
            ColumnDef {
                property: "Time_Estimate".into(),
                title: None,
                width: Some(10),
                summary: Some(":".into()),
            }
        );
    }

    #[test]
    fn parse_all_values_tokenizes_quoted_and_bare_lists() {
        let drawer = [
            ":Owner_ALL:    Tammy Mark Karl Lisa Don",
            r#":Status_ALL:   "In progress" "Not started yet" "Finished" """#,
            r#":Approved_ALL: "[ ]" "[X]""#,
        ];
        let map = parse_all_values(&drawer);
        assert_eq!(
            map.get("Owner").unwrap(),
            &vec!["Tammy", "Mark", "Karl", "Lisa", "Don"]
        );
        assert_eq!(
            map.get("Status").unwrap(),
            &vec!["In progress", "Not started yet", "Finished", ""]
        );
        assert_eq!(map.get("Approved").unwrap(), &vec!["[ ]", "[X]"]);
    }

    #[test]
    fn resolve_columns_spec_prefers_nearest_ancestor_then_file_then_default() {
        let doc = "#+COLUMNS: %ITEM %TODO\n\
* A\n\
:PROPERTIES:\n\
:COLUMNS: %ITEM %PRIORITY\n\
:END:\n\
** B\nbody\n\
* C\nbody\n";
        let lines: Vec<&str> = doc.split('\n').collect();
        let b_line = lines.iter().position(|l| *l == "** B").unwrap();
        let spec = resolve_columns_spec(doc, b_line);
        assert_eq!(spec.columns.len(), 2);
        assert_eq!(
            spec.columns[1].property, "PRIORITY",
            "nearest ancestor wins"
        );

        let c_line = lines.iter().position(|l| *l == "* C").unwrap();
        let spec = resolve_columns_spec(doc, c_line);
        assert_eq!(spec.columns[1].property, "TODO", "falls back to file level");

        let default = resolve_columns_spec("* Bare\n", 0);
        let names: Vec<&str> = default
            .columns
            .iter()
            .map(|c| c.property.as_str())
            .collect();
        assert_eq!(
            names,
            ["ITEM", "TODO", "PRIORITY", "TAGS"],
            "hardcoded default"
        );
    }

    /// Build a `ColumnsSpec` from `(property, summary)` pairs for tests.
    fn spec_of(cols: &[(&str, Option<&str>)]) -> ColumnsSpec {
        ColumnsSpec {
            columns: cols
                .iter()
                .map(|(p, s)| ColumnDef {
                    property: (*p).to_string(),
                    title: None,
                    width: None,
                    summary: s.map(str::to_string),
                })
                .collect(),
            allowed_values: BTreeMap::new(),
        }
    }

    #[test]
    fn build_column_table_reads_special_properties() {
        let doc = "* TODO [#A] Write report :work:urgent:\nSCHEDULED: <2026-08-20 Thu>\n";
        let spec = spec_of(&[
            ("ITEM", None),
            ("TODO", None),
            ("PRIORITY", None),
            ("TAGS", None),
        ]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), Some("report.org"));
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].values,
            ["Write report", "TODO", "[#A]", ":work:urgent:"]
        );

        let spec2 = spec_of(&[("SCHEDULED", None), ("CATEGORY", None), ("FILE", None)]);
        let (rows2, _) = build_column_table(doc, 0, &spec2, (2026, 8, 12), Some("report.org"));
        assert_eq!(rows2[0].values[0], "<2026-08-20 Thu>");
        assert_eq!(
            rows2[0].values[1], "report",
            "CATEGORY falls back to the filename"
        );
        assert_eq!(rows2[0].values[2], "report.org");
    }

    #[test]
    fn build_column_table_general_property_is_not_inherited() {
        let doc = "* Parent\n:PROPERTIES:\n:OWNER: Tammy\n:END:\n** Child\nbody\n";
        let spec = spec_of(&[("ITEM", None), ("OWNER", None)]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(rows[0].values, ["Parent", "Tammy"]);
        assert_eq!(rows[1].values, ["Child", ""], "OWNER is not inherited");
    }

    #[test]
    fn summary_plus_sums_numbers() {
        assert_eq!(apply_summary("+", &["1", "2.5", "3"]), "6.5");
        assert_eq!(apply_summary("+;%.1f", &["1", "2", "3"]), "6.0");
        assert_eq!(apply_summary("$", &["1", "2"]), "3.00");
    }

    #[test]
    fn summary_min_max_mean() {
        assert_eq!(apply_summary("min", &["3", "1", "2"]), "1");
        assert_eq!(apply_summary("max", &["3", "1", "2"]), "3");
        assert_eq!(apply_summary("mean", &["1", "2", "3"]), "2");
    }

    #[test]
    fn summary_checkbox_variants() {
        assert_eq!(apply_summary("X", &["[X]", "[X]"]), "[X]");
        assert_eq!(apply_summary("X", &["[X]", "[ ]"]), "[ ]");
        assert_eq!(apply_summary("X/", &["[X]", "[ ]", "junk"]), "[1/3]");
        assert_eq!(apply_summary("X%", &["[X]", "[X]", "[ ]", "[ ]"]), "[50%]");
    }

    #[test]
    fn summary_time_family() {
        assert_eq!(apply_summary(":", &["1:00", "0:30"]), "1h 30min");
        assert_eq!(apply_summary(":mean", &["1h", "1h", "1h"]), "1h 0min");
        assert_eq!(apply_summary(":min", &["2h", "30min"]), "30min");
        assert_eq!(apply_summary(":max", &["2h", "30min"]), "2h 0min");
    }

    #[test]
    fn summary_age_family() {
        assert_eq!(apply_summary("@min", &["3d 1h", "1h"]), "1h");
        assert_eq!(apply_summary("@max", &["3d 1h", "1h"]), "3d 1h");
    }

    #[test]
    fn summary_est_plus_combines_ranges_within_a_sane_band() {
        let ten = ["0.5-2"; 10];
        let combined = apply_summary("est+", &ten);
        let (lo, hi) = combined.split_once('-').expect("range");
        let lo: f64 = lo.parse().expect("low");
        let hi: f64 = hi.parse().expect("high");
        assert!((8.0..=12.0).contains(&lo), "low {lo} out of band");
        assert!((13.0..=17.0).contains(&hi), "high {hi} out of band");
    }

    #[test]
    fn summary_unsupported_token_is_blank() {
        assert_eq!(apply_summary("bogus", &["1", "2"]), "");
    }

    #[test]
    fn nested_effort_mean_rolls_up_and_writes_back() {
        let doc = "\
* Top level
** Intermediate 1
:PROPERTIES:
:EFFORT: unused
:END:
*** Leaf 1
:PROPERTIES:
:EFFORT: 1h
:END:
*** Leaf 2
:PROPERTIES:
:EFFORT: 1h
:END:
*** Leaf 3
:PROPERTIES:
:EFFORT: 1h
:END:
** Intermediate 2
:PROPERTIES:
:EFFORT: 5h
:END:
";
        let spec = spec_of(&[("ITEM", None), ("EFFORT", Some(":mean"))]);
        let (rows, rewritten) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);

        let by_item: HashMap<&str, &str> = rows
            .iter()
            .map(|r| (r.values[0].as_str(), r.values[1].as_str()))
            .collect();
        assert_eq!(by_item["Top level"], "3h 0min");
        assert_eq!(by_item["Intermediate 1"], "1h 0min");
        assert_eq!(
            by_item["Intermediate 2"], "5h",
            "no children: kept as its own literal value"
        );
        assert_eq!(by_item["Leaf 1"], "1h", "leaf keeps its own literal value");

        let intermediate_1_line = rewritten
            .lines()
            .position(|l| l.trim() == "** Intermediate 1")
            .unwrap();
        assert_eq!(
            rewritten
                .lines()
                .nth(intermediate_1_line + 2)
                .unwrap()
                .trim(),
            ":EFFORT: 1h 0min"
        );
    }

    #[test]
    fn only_first_duplicate_column_definition_writes_back() {
        let doc = "\
* Top
** Child
:PROPERTIES:
:EFFORT: 1h
:END:
";
        // First definition has no summary type: nothing should be written,
        // even though the second (duplicate) definition does have one.
        let spec = spec_of(&[("ITEM", None), ("EFFORT", None), ("EFFORT", Some(":mean"))]);
        let (_, rewritten) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(
            rewritten, doc,
            "no write-back when the first definition has no summary"
        );
    }

    #[test]
    fn apply_column_edit_round_trips_tags_todo_and_property_then_recomputes_ancestor() {
        let doc = "\
* Parent
:PROPERTIES:
:EFFORT: unused
:END:
** Child
:PROPERTIES:
:EFFORT: 2h
:END:
";
        let spec = spec_of(&[("ITEM", None), ("EFFORT", Some(":mean"))]);
        let edited = apply_column_edit(doc, 4, &spec, 1, "4h").expect("edit applies");
        assert!(edited.contains(":EFFORT: 4h"), "child's own value updated");
        let parent_line = edited.lines().position(|l| l.trim() == "* Parent").unwrap();
        assert_eq!(
            edited.lines().nth(parent_line + 2).unwrap().trim(),
            ":EFFORT: 4h 0min",
            "ancestor rollup recomputed"
        );

        let tags_spec = spec_of(&[("ITEM", None), ("TAGS", None)]);
        let edited =
            apply_column_edit("* Plain\n", 0, &tags_spec, 1, "work urgent").expect("tags edit");
        assert_eq!(edited.trim_end(), "* Plain :work:urgent:");

        let todo_spec = spec_of(&[("ITEM", None), ("TODO", None)]);
        let edited = apply_column_edit("* Task\n", 0, &todo_spec, 1, "WAITING").expect("todo edit");
        assert_eq!(edited.trim_end(), "* WAITING Task");
    }

    #[test]
    fn parse_dblock_params_reads_the_manual_syntax() {
        let line = r#"#+BEGIN: columnview :id global :hlines t :maxlevel 2 :skip-empty-rows t :indent t :format "%ITEM %TODO""#;
        let params = parse_dblock_params(line).expect("parses");
        assert_eq!(params.id, "global");
        assert_eq!(params.hlines.as_deref(), Some("t"));
        assert_eq!(params.maxlevel, Some(2));
        assert!(params.flags.contains(DblockFlags::SKIP_EMPTY_ROWS));
        assert!(params.flags.contains(DblockFlags::INDENT));
        assert_eq!(params.format.as_deref(), Some("%ITEM %TODO"));

        let bare = parse_dblock_params("#+BEGIN: columnview").expect("parses with no params");
        assert_eq!(bare.id, "local");
    }

    #[test]
    fn render_and_update_columnview_dblock_round_trip() {
        let doc = "\
* Project
** TODO Task One
** DONE Task Two
#+BEGIN: columnview :id local
#+END:
";
        let begin_line = doc.lines().position(|l| l.starts_with("#+BEGIN:")).unwrap();
        let updated = update_columnview_dblock(doc, begin_line, (2026, 8, 12), Some("proj.org"))
            .expect("dblock updates");
        assert!(updated.contains("Task One"));
        assert!(updated.contains("Task Two"));
        assert!(updated.contains("#+END:"));

        // Not a columnview dblock at this line.
        assert_eq!(update_columnview_dblock(doc, 0, (2026, 8, 12), None), None);
    }

    #[test]
    fn update_all_columnview_dblocks_updates_every_block() {
        let doc = "\
* A
** TODO One
#+BEGIN: columnview :id local
#+END:
* B
** TODO Two
#+BEGIN: columnview :id local
#+END:
";
        let updated = update_all_columnview_dblocks(doc, (2026, 8, 12), None);
        let count = updated.lines().filter(|l| is_columnview_begin(l)).count();
        assert_eq!(count, 2);
        assert!(updated.contains("One"));
        assert!(updated.contains("Two"));
    }

    #[test]
    fn clocksum_scans_whole_subtree_not_per_level() {
        let doc = "\
* Top
CLOCK: [2026-08-10 Mon 09:00]--[2026-08-10 Mon 10:00] =>  1:00
** Child
CLOCK: [2026-08-11 Tue 09:00]--[2026-08-11 Tue 09:30] =>  0:30
";
        let spec = spec_of(&[("ITEM", None), ("CLOCKSUM", None)]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(
            rows[0].values[1], "1:30",
            "top's CLOCKSUM includes the child's clock"
        );
        assert_eq!(rows[1].values[1], "0:30");
    }

    #[test]
    fn clocksum_t_filters_to_todays_clocks() {
        let doc = "\
* Top
CLOCK: [2026-08-10 Mon 09:00]--[2026-08-10 Mon 10:00] =>  1:00
CLOCK: [2026-08-12 Wed 09:00]--[2026-08-12 Wed 09:15] =>  0:15
";
        let spec = spec_of(&[("ITEM", None), ("CLOCKSUM_T", None)]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(rows[0].values[1], "0:15");
    }

    #[test]
    fn blocked_reflects_unfinished_direct_children() {
        let doc = "* Parent\n** TODO Child A\n** DONE Child B\n";
        let spec = spec_of(&[("ITEM", None), ("BLOCKED", None)]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(rows[0].values[1], "t");

        let doc2 = "* Parent\n** DONE Child A\n";
        let (rows2, _) = build_column_table(doc2, 0, &spec, (2026, 8, 12), None);
        assert_eq!(rows2[0].values[1], "");
    }

    #[test]
    fn todo_keywords_exposes_the_fixed_list() {
        assert!(todo_keywords().contains(&"TODO"));
        assert!(todo_keywords().contains(&"WAITING"));
    }

    #[test]
    fn columns_spec_anchor_finds_nearest_ancestor_or_none() {
        let doc = "#+COLUMNS: %ITEM %TODO\n\
* A\n\
:PROPERTIES:\n\
:COLUMNS: %ITEM %PRIORITY\n\
:END:\n\
** B\nbody\n\
* C\nbody\n";
        let lines: Vec<&str> = doc.split('\n').collect();
        let a_line = lines.iter().position(|l| *l == "* A").unwrap();
        let b_line = lines.iter().position(|l| *l == "** B").unwrap();
        let c_line = lines.iter().position(|l| *l == "* C").unwrap();
        assert_eq!(columns_spec_anchor(doc, b_line), Some(a_line));
        assert_eq!(
            columns_spec_anchor(doc, c_line),
            None,
            "file-level spec has no owning headline"
        );
    }

    #[test]
    fn alltags_includes_ancestor_tags() {
        let doc = "* Top :outer:\n** Child :inner:\nbody\n";
        let spec = spec_of(&[("ITEM", None), ("TAGS", None), ("ALLTAGS", None)]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        assert_eq!(rows[1].values[1], ":inner:");
        assert_eq!(rows[1].values[2], ":inner:outer:");
    }

    // T559: `file_level_columns_spec`/`category_value` used to check byte
    // *length* before slicing at a fixed byte offset, not that the offset
    // was actually a char *boundary* -- a multi-byte character straddling
    // it panicked the slice before the keyword comparison even ran, on a
    // line that doesn't even match. These lines are exactly long enough in
    // bytes to reach the checked offset only by way of a multi-byte
    // character sitting right at it.

    #[test]
    fn file_level_columns_spec_does_not_panic_on_a_multibyte_char_at_the_checked_offset() {
        // Verified byte-for-byte (not eyeballed): 9 ASCII bytes then a
        // 2-byte 'é' starting at byte 9 -- byte offset 10 (the check's
        // slice point) lands inside that character, not on a boundary.
        let lines = ["123456789é rest of line, not a real keyword"];
        assert_eq!(file_level_columns_spec(&lines), None);
    }

    #[test]
    fn category_value_does_not_panic_on_a_multibyte_char_at_the_checked_offset() {
        // Same reasoning, one byte further out: 10 ASCII bytes then 'é'
        // starting at byte 10 -- offset 11 lands inside it.
        let lines = ["1234567890é rest of line, not a real keyword"];
        assert_eq!(category_value(&lines, 0, None), "");
    }

    #[test]
    fn timestamp_and_planning_columns_read_the_entry_body_only() {
        let doc = "\
* TODO Plan :team:
CLOSED: [2026-08-21 Fri 10:00] SCHEDULED: <2026-08-20 Thu> DEADLINE: <2026-08-25 Tue>
:PROPERTIES:
:STAMP: <1999-01-01 Fri>
:END:
CLOCK: [2026-08-19 Wed 09:00]--[2026-08-19 Wed 10:00] =>  1:00
Notes mention <2026-09-01 Tue> and [2026-07-04 Sat].
** Child
Child text <2030-01-01 Tue>.
";
        let spec = spec_of(&[
            ("TIMESTAMP", None),
            ("TIMESTAMP_IA", None),
            ("SCHEDULED", None),
            ("DEADLINE", None),
            ("CLOSED", None),
        ]);
        let (rows, _) = build_column_table(doc, 0, &spec, (2026, 8, 12), None);
        let top = &rows[0].values;
        assert_eq!(
            top[0], "<2026-09-01 Tue>",
            "the drawer and planning lines are skipped"
        );
        assert_eq!(top[1], "[2026-07-04 Sat]", "CLOCK lines are skipped");
        assert_eq!(top[2], "<2026-08-20 Thu>");
        assert_eq!(top[3], "<2026-08-25 Tue>");
        assert_eq!(top[4], "[2026-08-21 Fri 10:00]");
        let child = &rows[1].values;
        assert_eq!(
            child[0], "<2030-01-01 Tue>",
            "each entry reads only its own text"
        );
        assert_eq!(child[2], "", "no planning line");
    }

    #[test]
    fn item_and_priority_cells_edit_the_headline_in_place() {
        let spec = spec_of(&[("ITEM", None), ("PRIORITY", None)]);
        let doc = "* TODO [#B] Old title :work:\n";
        let edited = apply_column_edit(doc, 0, &spec, 0, "New title").expect("item edit");
        assert_eq!(edited.trim_end(), "* TODO [#B] New title :work:");
        let edited = apply_column_edit(&edited, 0, &spec, 1, "A").expect("priority edit");
        assert!(edited.contains("[#A]"), "{edited}");
        let edited = apply_column_edit(&edited, 0, &spec, 1, "").expect("priority clear");
        assert!(!edited.contains("[#"), "{edited}");
        // Not a headline, and out of range.
        assert_eq!(apply_column_edit("text\n", 0, &spec, 0, "x"), None);
        assert_eq!(apply_column_edit(doc, 9, &spec, 0, "x"), None);
        assert_eq!(
            apply_column_edit(doc, 0, &spec, 7, "x"),
            None,
            "no such column"
        );
    }

    #[test]
    fn computed_columns_are_read_only() {
        let spec = spec_of(&[
            ("ALLTAGS", None),
            ("FILE", None),
            ("TIMESTAMP", None),
            ("TIMESTAMP_IA", None),
            ("CLOCKSUM", None),
            ("CLOCKSUM_T", None),
            ("BLOCKED", None),
        ]);
        for col in 0..spec.columns.len() {
            assert_eq!(
                apply_column_edit("* Item\n", 0, &spec, col, "x"),
                None,
                "column {col}"
            );
        }
    }

    #[test]
    fn a_columnview_block_honours_its_parameters() {
        let doc = "\
#+COLUMNS: %ITEM %TODO %EFFORT{:}
* Project :proj:
:PROPERTIES:
:ID: p1
:END:
** TODO Task One
:PROPERTIES:
:EFFORT: 1:30
:END:
*** Deep detail
** DONE Task Two :skip:
** Empty one
";
        let full = parse_dblock_params(
            r#"#+BEGIN: columnview :id p1 :hlines 1 :maxlevel 2 :indent t :skip-empty-rows t :exclude-tags ("skip") :format "%ITEM %TODO %EFFORT""#,
        )
        .expect("parses");
        let out = render_columnview_dblock(doc, 1, &full, (2026, 8, 12), Some("p.org"));
        assert!(out.contains("Task One"), "{out}");
        assert!(
            !out.contains("Deep detail"),
            ":maxlevel 2 drops level 3\n{out}"
        );
        assert!(
            !out.contains("Task Two"),
            ":exclude-tags drops :skip:\n{out}"
        );
        assert!(out.contains("|-"), ":hlines draws a rule\n{out}");

        for id in ["global", "file", "local", "nosuch-id"] {
            let params = parse_dblock_params(&format!("#+BEGIN: columnview :id {id}")).unwrap();
            let out = render_columnview_dblock(doc, 1, &params, (2026, 8, 12), Some("p.org"));
            assert!(out.contains('|') || id == "nosuch-id", "{id}: {out}");
        }
        assert_eq!(parse_dblock_params("not a dblock"), None);

        let two = parse_dblock_params(r#"#+BEGIN: columnview :exclude-tags ("a" "b") :maxlevel 3"#)
            .unwrap();
        assert_eq!(two.exclude_tags, ["a", "b"]);
        assert_eq!(two.maxlevel, Some(3), "parsing resumes after the list");
        let old = parse_dblock_params(r#"#+BEGIN: columnview :exclude-tags "a b""#).unwrap();
        assert_eq!(
            old.exclude_tags,
            ["a", "b"],
            "the older quoted form still reads"
        );
        assert!(render_begin_line(&two).contains(r#":exclude-tags ("a" "b")"#));
    }
}

#[cfg(test)]
mod cov_tests {
    use super::*;

    #[test]
    fn numeric_summaries_sum_reduce_and_ignore_non_numbers() {
        assert_eq!(apply_summary("+", &["1", "2.5", "x", " 3 "]), "6.5");
        assert_eq!(apply_summary("+", &[]), "0");
        assert_eq!(apply_summary("+;%.2f", &["1", "2"]), "3.00");
        assert_eq!(apply_summary("+;weird", &["1", "2"]), "3");
        assert_eq!(apply_summary("$", &["1.005", "2"]), "3.00");
        assert_eq!(apply_summary("min", &["4", "2", "9", "n/a"]), "2");
        assert_eq!(apply_summary("max", &["4", "2", "9", "n/a"]), "9");
        assert_eq!(apply_summary("mean", &["2", "4"]), "3");
        // Nothing numeric: the cell stays empty rather than showing 0.
        assert_eq!(apply_summary("min", &["x"]), "");
        assert_eq!(apply_summary("max", &[]), "");
        assert_eq!(apply_summary("mean", &["x"]), "");
        assert_eq!(apply_summary("no-such-summary", &["1"]), "");
    }

    #[test]
    fn checkbox_summaries_report_all_fraction_and_percent() {
        assert_eq!(apply_summary("X", &["[X]", "[X]"]), "[X]");
        assert_eq!(apply_summary("X", &["[X]", "[ ]"]), "[ ]");
        assert_eq!(apply_summary("X", &[]), "");
        assert_eq!(apply_summary("X/", &["[X]", "[ ]", "[X]"]), "[2/3]");
        assert_eq!(apply_summary("X%", &["[X]", "[ ]", "[X]"]), "[66%]");
        assert_eq!(apply_summary("X%", &[]), "[0%]");
    }

    #[test]
    fn duration_summaries_accept_clock_numbers_and_unit_words() {
        assert_eq!(apply_summary(":", &["0:30", "1:00"]), "1h 30min");
        assert_eq!(apply_summary(":", &["45"]), "45min");
        assert_eq!(apply_summary(":", &["1h 30min", "2 hours"]), "3h 30min");
        assert_eq!(apply_summary(":", &["1d"]), "24h 0min");
        assert_eq!(apply_summary(":", &["1w"]), "168h 0min");
        assert_eq!(apply_summary(":", &["30 mins"]), "30min");
        assert_eq!(apply_summary(":min", &["0:30", "2:00"]), "30min");
        assert_eq!(apply_summary(":max", &["0:30", "2:00"]), "2h 0min");
        assert_eq!(apply_summary(":mean", &["0:30", "1:30"]), "1h 0min");
        // Unparseable values are skipped; nothing parseable leaves the cell empty.
        assert_eq!(
            apply_summary(":", &["1:00", "soon", "5x", "h", ""]),
            "1h 0min"
        );
        assert_eq!(apply_summary(":", &["soon"]), "");
        assert_eq!(apply_summary(":max", &[]), "");
        // A sum that overflows is not shown.
        let big = i64::MAX.to_string();
        assert_eq!(apply_summary(":", &[&big, &big]), "");
        assert_eq!(apply_summary(":mean", &[&big, &big]), "");
        assert_eq!(apply_summary(":", &["-0:30"]), "30min");
    }

    #[test]
    fn age_summaries_format_every_magnitude() {
        for (value, shown) in [
            ("30", "30s"),
            ("90", "1m"),
            ("7200", "2h"),
            ("3660", "1h 1m"),
            ("172800", "2d"),
            ("90000", "1d 1h"),
            ("2 days", "2d"),
            ("1h 30m", "1h 30m"),
            ("-90", "-1m"),
        ] {
            assert_eq!(apply_summary("@max", &[value]), shown, "{value}");
        }
        assert_eq!(apply_summary("@min", &["60", "3600"]), "1m");
        assert_eq!(apply_summary("@mean", &["60", "180"]), "2m");
        assert_eq!(apply_summary("@max", &["", "nonsense"]), "");
        assert_eq!(apply_summary("@max", &[]), "");
        let big = i64::MAX.to_string();
        assert_eq!(apply_summary("@mean", &[&big, &big]), "");
        // A float that cannot be an integer number of seconds is skipped.
        assert_eq!(apply_summary("@max", &["1e30"]), "");
    }

    #[test]
    fn estimate_ranges_combine_their_variances() {
        assert_eq!(
            apply_summary("est+", &["1-3", "2-4", "bad", "x-y"]),
            "3.6-6.4"
        );
        assert_eq!(apply_summary("est+", &["bad"]), "");
        assert_eq!(apply_summary("est+", &[]), "");
    }

    #[test]
    fn column_spec_parsing_and_resolution_corners() {
        assert_eq!(parse_columns_spec("no tokens at all"), None);
        // A file-level :COLUMNS: property inside a drawer before any headline.
        let text =
            ":PROPERTIES:\n:COLUMNS: %ITEM %Owner\n:Owner_ALL: ana bob\nbare line\n:END:\n* H";
        let spec = resolve_columns_spec(text, 5);
        let names: Vec<&str> = spec.columns.iter().map(|c| c.property.as_str()).collect();
        assert_eq!(names, ["ITEM", "Owner"]);
        assert_eq!(
            spec.allowed_values.get("Owner"),
            Some(&vec!["ana".to_string(), "bob".to_string()])
        );
        // An unusable :COLUMNS: value falls through to the built-in default.
        let junk = ":PROPERTIES:\n:COLUMNS: nothing\n:END:\n* H";
        let spec = resolve_columns_spec(junk, 3);
        assert_eq!(spec.columns.len(), 4);
        assert_eq!(spec.columns[0].property, "ITEM");
        // A heading's own :COLUMNS: wins over the file's, with its own _ALL values.
        let own =
            "#+COLUMNS: %ITEM\n* H\n:PROPERTIES:\n:COLUMNS: %TODO %Size\n:Size_ALL: s m l\n:END:";
        let spec = resolve_columns_spec(own, 1);
        assert_eq!(spec.columns.len(), 2);
        assert_eq!(spec.allowed_values["Size"], ["s", "m", "l"]);
        // `_ALL` lines with no property name are ignored.
        let all = parse_all_values(&[":_ALL: x y", ":Real_ALL: a \"b c\"", "plain"]);
        assert_eq!(all.len(), 1);
        assert_eq!(all["Real"], ["a", "b c"]);
    }

    fn table(text: &str, line: usize, columns: &str, file: Option<&str>) -> Vec<Vec<String>> {
        let spec = parse_columns_spec(columns).unwrap();
        let (rows, _) = build_column_table(text, line, &spec, (2026, 1, 15), file);
        rows.into_iter().map(|r| r.values).collect()
    }

    #[test]
    fn special_columns_resolve_category_tags_and_planning() {
        let text = "#+CATEGORY: Proj\n* TODO [#A] Top :a:b:\nSCHEDULED: <2026-01-10 Sat> DEADLINE: <2026-02-01 Sun>\n** Child :c:d:\nCLOSED: [2026-01-12 Mon]\n*** Leaf\n** Open\nSCHEDULED: <broken";
        let rows = table(
            text,
            1,
            "%ITEM %TODO %PRIORITY %TAGS %ALLTAGS %CATEGORY %SCHEDULED %DEADLINE %CLOSED %FILE",
            Some("dir/notes.org"),
        );
        assert_eq!(rows[0][0], "Top");
        assert_eq!(rows[0][1], "TODO");
        assert_eq!(rows[0][2], "[#A]");
        assert_eq!(rows[0][3], ":a:b:");
        assert_eq!(rows[0][5], "Proj");
        assert_eq!(rows[0][6], "<2026-01-10 Sat>");
        assert_eq!(rows[0][7], "<2026-02-01 Sun>");
        assert_eq!(rows[1][3], ":c:d:");
        assert_eq!(rows[1][4], ":c:d:a:b:");
        assert_eq!(rows[1][8], "[2026-01-12 Mon]");
        // A leaf's ALLTAGS inherits; an untagged top has none.
        assert_eq!(rows[2][4], ":c:d:a:b:");
        // Planning keywords with a missing or unterminated timestamp are blank.
        assert_eq!(rows[3][6], "");
    }

    #[test]
    fn category_falls_back_to_the_file_name_and_blank_keyword_is_ignored() {
        let text = "#+CATEGORY:   \n* H";
        let rows = table(text, 1, "%CATEGORY", Some("a/b/work.notes.org"));
        assert_eq!(rows[0][0], "work.notes");
        let rows = table(text, 1, "%CATEGORY", None);
        assert_eq!(rows[0][0], "");
        // A heading's own CATEGORY property beats the keyword and is inherited.
        let own = "#+CATEGORY: File\n* P\n:PROPERTIES:\n:CATEGORY: Mine\n:END:\n** C";
        let rows = table(own, 1, "%CATEGORY", None);
        assert_eq!(rows[0][0], "Mine");
        assert_eq!(rows[1][0], "Mine");
    }

    #[test]
    fn timestamps_and_clock_sums_come_from_the_entry_body() {
        let text = "* H\nmeeting <2026-01-15 Thu 10:00> and [2026-01-14 Wed 09:00]\nCLOCK: [2026-01-15 Thu 09:00]--[2026-01-15 Thu 10:30] =>  1:30\nCLOCK: [2026-01-14 Wed 09:00]--[2026-01-14 Wed 09:45] =>  0:45\n* Empty\nno stamps";
        let rows = table(
            text,
            0,
            "%TIMESTAMP %TIMESTAMP_IA %CLOCKSUM %CLOCKSUM_T",
            None,
        );
        assert_eq!(rows[0][0], "<2026-01-15 Thu 10:00>");
        assert_eq!(rows[0][1], "[2026-01-14 Wed 09:00]");
        assert!(
            rows[0][2].contains("2:15") || rows[0][2].contains("2h"),
            "{:?}",
            rows[0]
        );
        assert!(
            rows[0][3].contains("1:30") || rows[0][3].contains("1h"),
            "{:?}",
            rows[0]
        );
        let bare = table("* Empty\nno stamps", 0, "%TIMESTAMP %CLOCKSUM", None);
        assert_eq!(bare[0], ["", "0:00"]);
        // A stamp that is never closed is not a timestamp.
        let open = table("* H\nsee <2026-01-15", 0, "%TIMESTAMP", None);
        assert_eq!(open[0][0], "");
    }
    fn edit(text: &str, row: usize, columns: &str, col: usize, value: &str) -> Option<String> {
        let spec = parse_columns_spec(columns).unwrap();
        apply_column_edit(text, row, &spec, col, value)
    }

    #[test]
    fn editing_cells_rewrites_the_matching_part_of_the_headline() {
        let text = "* TODO [#B] Title :old:\n** Child";
        assert_eq!(
            edit(text, 0, "%ITEM", 0, "New").as_deref(),
            Some("* TODO [#B] New :old:\n** Child")
        );
        assert_eq!(
            edit(text, 0, "%TODO", 0, "DONE").as_deref(),
            Some("* DONE [#B] Title :old:\n** Child")
        );
        // An empty keyword clears it; a keyword on a keyword-less headline adds it.
        assert_eq!(
            edit(text, 0, "%TODO", 0, "").as_deref(),
            Some("* [#B] Title :old:\n** Child")
        );
        assert_eq!(
            edit("* Bare", 0, "%TODO", 0, "NEXT").as_deref(),
            Some("* NEXT Bare")
        );
        assert_eq!(edit("* TODO", 0, "%TODO", 0, "").as_deref(), Some("* "));
        assert_eq!(
            edit("* DONE", 0, "%TODO", 0, "TODO").as_deref(),
            Some("* TODO")
        );
        assert_eq!(
            edit(text, 0, "%PRIORITY", 0, "[#A]").as_deref(),
            Some("* TODO [#A] Title :old:\n** Child")
        );
        assert_eq!(
            edit(text, 0, "%PRIORITY", 0, "").as_deref(),
            Some("* TODO Title :old:\n** Child")
        );
        assert!(
            edit(text, 0, "%TAGS", 0, ":new:")
                .unwrap()
                .contains(":new:")
        );
        let planned = edit("* H", 0, "%DEADLINE", 0, "2026-03-04").unwrap();
        assert!(planned.contains("DEADLINE: 2026-03-04"), "{planned}");
        let cat = edit("* H", 0, "%CATEGORY", 0, "Work").unwrap();
        assert!(cat.contains(":CATEGORY: Work"), "{cat}");
        let custom = edit("* H", 0, "%Owner", 0, "ana").unwrap();
        assert!(custom.contains(":Owner: ana"), "{custom}");
        // Read-only columns, bad indexes and non-headlines refuse to edit.
        for ro in ["%ALLTAGS", "%FILE", "%TIMESTAMP", "%CLOCKSUM", "%BLOCKED"] {
            assert_eq!(edit(text, 0, ro, 0, "x"), None, "{ro}");
        }
        assert_eq!(edit(text, 0, "%ITEM", 5, "x"), None);
        assert_eq!(edit("plain", 0, "%ITEM", 0, "x"), None);
        assert_eq!(edit(text, 9, "%ITEM", 0, "x"), None);
    }

    #[test]
    fn editing_a_child_updates_the_summaries_of_its_parents() {
        let text = "* P\n** a\n:PROPERTIES:\n:Cost: 1\n:END:\n** b\n:PROPERTIES:\n:Cost: 2\n:END:";
        let out = edit(text, 5, "%ITEM %Cost{+}", 1, "10").unwrap();
        assert!(out.contains(":Cost: 11"), "{out}");
    }

    #[test]
    fn dblock_parameters_round_trip_through_the_begin_line() {
        let line = "#+BEGIN: columnview :hlines 1 :vlines t :maxlevel 2 :skip-empty-rows t :indent t :link t :id global :exclude-tags \"a b\" :format \"%ITEM %TODO\" :unknown thing";
        let p = parse_dblock_params(line).unwrap();
        assert_eq!(p.id, "global");
        assert_eq!(p.hlines.as_deref(), Some("1"));
        assert_eq!(p.maxlevel, Some(2));
        assert!(p.flags.contains(DblockFlags::VLINES));
        assert!(p.flags.contains(DblockFlags::INDENT));
        assert!(p.flags.contains(DblockFlags::LINK));
        assert!(p.flags.contains(DblockFlags::SKIP_EMPTY_ROWS));
        assert_eq!(p.format.as_deref(), Some("%ITEM %TODO"));
        let rendered = render_begin_line(&p);
        assert_eq!(
            parse_dblock_params(&rendered).as_ref(),
            Some(&p),
            "{rendered}"
        );
        assert!(rendered.contains(":vlines t") && rendered.contains(":link t"));
        assert_eq!(parse_dblock_params("#+BEGIN: other").map(|p| p.id), None);
        assert_eq!(
            parse_dblock_params("#+BEGIN: columnview").unwrap().id,
            "local"
        );
        // A switch given a value other than `t` stays off.
        let off =
            parse_dblock_params("#+BEGIN: columnview :vlines nil :indent nil :link nil").unwrap();
        assert!(off.flags.is_empty());
    }

    #[test]
    fn dblock_rendering_honours_scope_level_links_and_hlines() {
        let text = "* P\n** a\n*** deep\n** b\n#+BEGIN: columnview :id local :maxlevel 2 :link t :indent t :hlines t :format \"%ITEM\"\n#+END:";
        let params = parse_dblock_params("#+BEGIN: columnview :id local :maxlevel 2 :link t :indent t :hlines t :format \"%ITEM\"").unwrap();
        let out = render_columnview_dblock(text, 4, &params, (2026, 1, 1), None);
        assert!(out.contains("[[*"), "{out}");
        assert!(!out.contains("deep"), "{out}");
        assert!(out.contains("|---|"), "{out}");
        // An unknown label matches no entry, so the table is empty.
        let none = parse_dblock_params("#+BEGIN: columnview :id nowhere").unwrap();
        let out = render_columnview_dblock(text, 4, &none, (2026, 1, 1), None);
        assert!(!out.contains("deep"));
        // A label finds the subtree whose :ID: carries it.
        let id_text = "* One\n* Two\n:PROPERTIES:\n:ID: sel\n:END:\n** Inner\n#+BEGIN: columnview :id sel :format \"%ITEM\"\n#+END:";
        let sel = parse_dblock_params("#+BEGIN: columnview :id sel :format \"%ITEM\"").unwrap();
        let out = render_columnview_dblock(id_text, 6, &sel, (2026, 1, 1), None);
        assert!(out.contains("Inner") && !out.contains("One"), "{out}");
        // `file:` and `global` scopes cover the whole buffer.
        let file =
            parse_dblock_params("#+BEGIN: columnview :id file:x.org :format \"%ITEM\"").unwrap();
        let out = render_columnview_dblock(id_text, 6, &file, (2026, 1, 1), None);
        assert!(out.contains("One") && out.contains("Two"), "{out}");
    }

    #[test]
    fn updating_dblocks_needs_a_begin_and_a_matching_end() {
        let ok = "* H\n#+BEGIN: columnview :id local :format \"%ITEM\"\nstale\n#+END:\nafter";
        let updated = update_columnview_dblock(ok, 1, (2026, 1, 1), None).unwrap();
        assert!(
            !updated.contains("stale") && updated.contains("after"),
            "{updated}"
        );
        assert_eq!(update_columnview_dblock(ok, 0, (2026, 1, 1), None), None);
        assert_eq!(update_columnview_dblock(ok, 99, (2026, 1, 1), None), None);
        // A headline before the END means the block is unterminated.
        let open = "* H\n#+BEGIN: columnview :id local\n* Next\n#+END:";
        assert_eq!(update_columnview_dblock(open, 1, (2026, 1, 1), None), None);
        // update_all leaves an unterminated block alone and refreshes the rest.
        let two = format!("{open}\n{ok}");
        let all = update_all_columnview_dblocks(&two, (2026, 1, 1), None);
        assert!(!all.contains("stale"), "{all}");
        assert!(all.contains("#+BEGIN: columnview :id local\n* Next"));
        assert_eq!(
            update_all_columnview_dblocks("no blocks", (2026, 1, 1), None),
            "no blocks"
        );
        // Unterminated dblock reaching EOF without a following headline returns None.
        let eof_open = "* H\n#+BEGIN: columnview :id local\n| stale |";
        assert_eq!(
            update_columnview_dblock(eof_open, 1, (2026, 1, 1), None),
            None
        );
        // Seconds-unit durations in summary calculation (`s`, `sec`, `seconds`).
        let secs = "* Parent\n** A\n:PROPERTIES:\n:EFFORT: 30s\n:END:\n** B\n:PROPERTIES:\n:EFFORT: 90seconds\n:END:\n#+BEGIN: columnview :id global :format \"%ITEM %EFFORT{:}\"\n#+END:";
        let params =
            parse_dblock_params("#+BEGIN: columnview :id global :format \"%ITEM %EFFORT{:}\"")
                .unwrap();
        let rendered = render_columnview_dblock(secs, 9, &params, (2026, 1, 1), None);
        assert!(rendered.contains("Parent"), "{rendered}");

        // Edge helpers: non-headline inputs, tagless headline, plain headline title edit.
        assert_eq!(direct_children(&["plain"], 0), Vec::<usize>::new());
        assert_eq!(
            parse_headline_parts("plain"),
            (String::new(), String::new(), String::new())
        );
        assert_eq!(item_alltags(&["* Bare"], 0), "");
        assert_eq!(clocksum_value(&["plain"], 0, None), "");
        assert_eq!(
            set_item_text("* Plain", 0, "Renamed").as_deref(),
            Some("* Renamed")
        );
    }

    #[test]
    fn drawer_malformed_lines_tag_dedup_clock_duration_and_dblock_edges() {
        assert!(parse_all_values(&[":UNCLOSED_KEY"]).is_empty());

        let top_drawer = ":PROPERTIES:\nnot a property\n:unclosed\n:COLUMNS: %ITEM %FOO\n:END:\n* H\n:PROPERTIES:\nplain line\n:FOO:\n:END:\n";
        let spec = resolve_columns_spec(top_drawer, 5);
        assert_eq!(spec.columns.len(), 2);
        let lines: Vec<&str> = top_drawer.split('\n').collect();
        assert_eq!(property_value_opt(&lines, 5, "FOO"), None);

        // Duplicate tag between child and parent is not repeated.
        let dup_tags = vec!["* Parent :work:", "** Child :work:home:"];
        assert_eq!(item_alltags(&dup_tags, 1), ":work:home:");

        // Angle-bracket text that does not start with a digit is skipped.
        let non_ts = vec!["* H", "see <note> for details"];
        assert_eq!(entry_timestamp(&non_ts, 0, true), "");

        // Short clock start timestamp (< 10 bytes) is skipped under today filter.
        let short_clock = vec!["* H", "CLOCK: [2026]--[2026-01-01 Thu 10:00] =>  0:10"];
        assert_eq!(clocksum_value(&short_clock, 0, Some((2026, 1, 1))), "0:00");

        // Trailing bare number without a unit fails duration parsing.
        assert_eq!(parse_duration_minutes("1h 30"), None);

        // Overflowing @mean age sum returns blank instead of wrapping.
        assert_eq!(
            age_reduce(
                &["9000000000000000000s", "9000000000000000000s"],
                &AgeOp::Mean
            ),
            ""
        );

        // Dblock maxlevel filtering and format without an ITEM column.
        let doc = "* Top\n** Mid\n*** Deep\n";
        let params = parse_dblock_params(
            "#+BEGIN: columnview :id global :maxlevel 2 :format \"%TODO %TAGS\"",
        )
        .unwrap();
        let rendered = render_columnview_dblock(doc, 0, &params, (2026, 1, 1), None);
        assert!(rendered.contains("| TODO | TAGS |"), "{rendered}");
        assert_eq!(rendered.lines().filter(|l| l.starts_with("| ")).count(), 3);
    }
}

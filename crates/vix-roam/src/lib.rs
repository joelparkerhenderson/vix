//! Org-roam: networked, Zettelkasten-style note-taking over a directory of Org
//! files (<https://www.orgroam.com/>).
//!
//! A *node* is an `.org` file carrying an `:ID:` property and a `#+title:`. Nodes
//! link to one another with `[[id:<id>][Title]]` links; the set of nodes and
//! links forms a graph. This module is the pure, testable core: parsing a node's
//! title/id, building new node and daily-note skeletons, editing the file-level
//! property drawer and `#+filetags:`, and compiling cross-node views (backlinks,
//! a Mermaid graph, and a node index). The host (`app`) wires these to the
//! Org → Roam menu, prompting for input and reading/writing the files.
//!
//! All functions are pure so they can be unit-tested without a live editor or a
//! filesystem.
//!
//! # Layout
//!
//! * Node primitives: [`slugify`], [`node_title`], [`node_id`], [`new_node`],
//!   [`node_link`], [`transclusion`], [`nodeify`], [`all_ids`].
//! * Dailies: [`DAILIES_DIR`], [`is_valid_daily_date`], [`daily_filename`],
//!   [`daily_template`], [`daily_entry`].
//! * File-level edits: [`append_property`], [`add_filetag`].
//! * Cross-node views, each returning a ready-to-show Org buffer:
//!   [`backlinks`], [`graph`], [`index`], [`dead_links`]. These take
//!   `&[(String, String)]` slices of `(file name, file content)` so the host
//!   decides which directory to scan.
//!
//! The parsing here is line-oriented and deliberately forgiving rather than a
//! full Org parser: it only understands the shapes org-roam itself writes.
//!
//! Specs: `crates/vix-roam/spec/index.md` and its sub-specs `dailies-calendar`,
//! `live-backlinks` and `wiki-link-completion`.
//!
//! # Examples
//! ```
//! use vix_roam::{new_node, node_id, node_title};
//!
//! let note = new_node("My Note", "ABC-123");
//! assert_eq!(node_title(&note).as_deref(), Some("My Note"));
//! assert_eq!(node_id(&note).as_deref(), Some("ABC-123"));
//! ```

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]
#![warn(clippy::string_slice)]

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

/// The dailies sub-directory, matching org-roam's default `org-roam-dailies-directory`.
pub const DAILIES_DIR: &str = "daily";

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// Turn a node title into a filesystem-safe slug: lowercase, runs of
/// non-alphanumeric characters collapsed to a single `-`, with no leading or
/// trailing `-`. An all-punctuation title slugs to `"node"`.
///
/// "Alphanumeric" means ASCII only: accented and non-Latin letters are treated
/// as separators (`"café_2024"` becomes `"caf-2024"`), and a title with no ASCII
/// alphanumerics at all (e.g. entirely CJK) therefore slugs to `"node"`. This
/// keeps filenames portable across filesystems.
///
/// # Examples
/// ```
/// assert_eq!(vix_roam::slugify("Hello, World!"), "hello-world");
/// assert_eq!(vix_roam::slugify("!!!"), "node");
/// ```
#[must_use]
pub fn slugify(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut prev_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            out.extend(ch.to_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "node".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The value of the first `#+title:` keyword (case-insensitive), trimmed.
///
/// Leading whitespace before `#+title:` is tolerated. Returns `None` if there is
/// no title line; an empty `#+title:` yields `Some("")`.
#[must_use]
pub fn node_title(content: &str) -> Option<String> {
    const KEY: &str = "#+title:";
    for line in content.lines() {
        let trimmed = line.trim_start();
        // The key matches in any case; the value keeps the user's casing.
        if trimmed
            .get(..KEY.len())
            .is_some_and(|key| key.eq_ignore_ascii_case(KEY))
        {
            return Some(trimmed.get(KEY.len()..)?.trim().to_string());
        }
    }
    None
}

/// The `:ID:` value from the file-level property drawer, if any.
///
/// Scanning stops at the first `:END:` line, so only the top drawer is
/// consulted; use [`all_ids`] to include per-headline drawers.
#[must_use]
pub fn node_id(content: &str) -> Option<String> {
    property(content, "ID")
}

/// The value of a `:KEY:` line in the file-level property drawer.
///
/// `key` is matched case-insensitively. Stops at the first `:END:` (the drawer
/// close) so later headline drawers are not read.
fn property(content: &str, key: &str) -> Option<String> {
    let want = format!(":{}:", key.to_ascii_uppercase());
    for line in content.lines() {
        let t = line.trim();
        if t.eq_ignore_ascii_case(":END:") {
            break;
        }
        if let Some(rest) = t.get(..want.len())
            && rest.eq_ignore_ascii_case(&want)
        {
            #[expect(
                clippy::string_slice,
                reason = "`get(..want.len())` above succeeded, so the offset is a char boundary"
            )]
            let value = &t[want.len()..];
            return Some(value.trim().to_string());
        }
    }
    None
}

/// A fresh node file: a property drawer holding `id`, then the `#+title:`.
///
/// Neither argument is escaped; callers pass a single-line title.
#[must_use]
pub fn new_node(title: &str, id: &str) -> String {
    format!(":PROPERTIES:\n:ID:       {id}\n:END:\n#+title: {title}\n")
}

/// An `[[id:…][title]]` link to a node.
#[must_use]
pub fn node_link(id: &str, title: &str) -> String {
    format!("[[id:{id}][{title}]]")
}

/// An org-transclusion directive for a node: `#+transclude: [[id:…][title]]`.
#[must_use]
pub fn transclusion(id: &str, title: &str) -> String {
    format!("#+transclude: {}", node_link(id, title))
}

/// The number of leading `*` on a headline line (followed by a space), else
/// `None`. Mirrors `org::headline_level` so this module stays self-contained
/// (this crate must not depend on the Org crate).
fn headline_stars(line: &str) -> Option<usize> {
    let stars = line.chars().take_while(|c| *c == '*').count();
    let rest = line.trim_start_matches('*');
    (stars > 0 && rest.starts_with(' ')).then_some(stars)
}

/// Make the headline at `line` a node by giving it an `:ID:`. If the headline
/// already has a property drawer, the `:ID:` is inserted into it; otherwise a new
/// drawer is created directly beneath the headline. Returns `None` if `line` is
/// not a headline or already carries an `:ID:`.
///
/// `line` is a 0-based index into `text` split on `\n`; the line ending style
/// of the rest of the text is preserved apart from joins on `\n`.
///
/// # Examples
/// ```
/// let out = vix_roam::nodeify("* Heading\nbody\n", 0, "NID").unwrap();
/// assert_eq!(out, "* Heading\n:PROPERTIES:\n:ID:       NID\n:END:\nbody\n");
/// // Not a headline: nothing to do.
/// assert!(vix_roam::nodeify("plain\n", 0, "NID").is_none());
/// ```
#[must_use]
pub fn nodeify(text: &str, line: usize, id: &str) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    headline_stars(lines.get(line)?)?;
    // The line after the headline; `line` is an index, so this cannot overflow.
    let below = line.checked_add(1)?;
    // An existing drawer must start on the very next line.
    if lines
        .get(below)
        .is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
    {
        // (An unterminated drawer just runs to end of file; the ID is then
        // inserted right after `:PROPERTIES:`, which is still valid.)
        let already = lines
            .iter()
            .skip(below.checked_add(1)?)
            .take_while(|l| !l.trim().eq_ignore_ascii_case(":END:"))
            .any(|l| l.trim().to_ascii_uppercase().starts_with(":ID:"));
        if already {
            return None; // already a node
        }
        lines.insert(below.checked_add(1)?, format!(":ID:       {id}"));
    } else {
        // Three inserts at the same index, in reverse, build the drawer in
        // order: `:PROPERTIES:`, `:ID:`, `:END:` end up directly below the
        // headline.
        lines.insert(below, ":END:".to_string());
        lines.insert(below, format!(":ID:       {id}"));
        lines.insert(below, ":PROPERTIES:".to_string());
    }
    Some(lines.join("\n"))
}

/// Every `:ID:` value declared anywhere in `content` (file-level or per-subtree
/// property drawers), in document order, empty values skipped.
///
/// Used by [`dead_links`] to decide which `id:` link targets exist.
#[must_use]
pub fn all_ids(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            t.get(..4)
                .filter(|p| p.eq_ignore_ascii_case(":ID:"))
                .map(|_| {
                    #[expect(
                        clippy::string_slice,
                        reason = "`get(..4)` above succeeded, so 4 is a char boundary"
                    )]
                    let value = &t[4..];
                    value.trim().to_string()
                })
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether `date` is a well-formed `YYYY-MM-DD` string.
///
/// The daily-note date reaches [`daily_filename`] from a free-text prompt and is
/// then joined onto the dailies directory to build a path to write. Validating
/// the exact `YYYY-MM-DD` shape here stops path traversal — e.g. a prompt of
/// `../../../../tmp/pwned` would otherwise create/overwrite a file far outside
/// the notes directory.
///
/// Only the shape is checked, not calendar validity: `2026-99-99` passes.
///
/// # Examples
/// ```
/// assert!(vix_roam::is_valid_daily_date("2026-07-12"));
/// assert!(!vix_roam::is_valid_daily_date("../../etc/passwd"));
/// ```
#[must_use]
pub fn is_valid_daily_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && date
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// The filename for the daily note of `date` (a `YYYY-MM-DD` string). Returns
/// `None` when `date` is not a valid `YYYY-MM-DD`, so a crafted date can't be
/// turned into a traversal path.
///
/// # Examples
/// ```
/// assert_eq!(vix_roam::daily_filename("2026-06-28").as_deref(), Some("2026-06-28.org"));
/// assert_eq!(vix_roam::daily_filename("../x"), None);
/// ```
#[must_use]
pub fn daily_filename(date: &str) -> Option<String> {
    is_valid_daily_date(date).then(|| format!("{date}.org"))
}

/// A fresh daily-note file titled with its date, with `id` in its property
/// drawer.
///
/// The caller supplies the `id` (the host generates it); `date` should already
/// have passed [`is_valid_daily_date`].
#[must_use]
pub fn daily_template(date: &str, id: &str) -> String {
    format!(":PROPERTIES:\n:ID:       {id}\n:END:\n#+title: {date}\n")
}

/// A timestamped daily-note entry: a `* HH:MM text` headline, newline
/// terminated, ready to append to a daily file.
#[must_use]
pub fn daily_entry(time: &str, text: &str) -> String {
    format!("* {time} {text}\n")
}

/// Locate (start, end) line indices of the file-level property drawer — the
/// `:PROPERTIES:` … `:END:` block at the very top (allowing leading blank lines).
/// Returns the half-open line range covering both delimiters, so `end - 1` is the
/// index of the `:END:` line. `None` if the file does not open with a drawer or
/// the drawer is unterminated.
fn drawer_range(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| !l.trim().is_empty())?;
    if !lines
        .get(start)?
        .trim()
        .eq_ignore_ascii_case(":PROPERTIES:")
    {
        return None;
    }
    let end_at = lines
        .iter()
        .enumerate()
        .skip(start.checked_add(1)?)
        .find(|(_, l)| l.trim().eq_ignore_ascii_case(":END:"))?
        .0;
    Some((start, end_at.checked_add(1)?))
}

/// Append a `:KEY: value` line to the file-level property drawer (creating the
/// drawer at the top if absent). If a line for `key` already exists, `value` is
/// appended to it separated by a space (org-roam stores multi-valued properties
/// such as `ROAM_ALIASES` / `ROAM_REFS` this way).
///
/// `key` is upper-cased. Existing-key matching is by prefix (`:KEY:`), and the
/// caller is responsible for any quoting `value` needs (e.g. `"alias"`).
///
/// # Examples
/// ```
/// let note = vix_roam::new_node("N", "I1");
/// let note = vix_roam::append_property(&note, "ROAM_ALIASES", "\"alt\"");
/// let note = vix_roam::append_property(&note, "ROAM_ALIASES", "\"two\"");
/// assert!(note.contains(":ROAM_ALIASES: \"alt\" \"two\""));
/// ```
#[must_use]
pub fn append_property(content: &str, key: &str, value: &str) -> String {
    let key = key.to_ascii_uppercase();
    let mut lines: Vec<String> = content.split('\n').map(str::to_string).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    if let Some((start, end)) = drawer_range(&refs) {
        let want = format!(":{key}:");
        for line in lines
            .iter_mut()
            .take(end)
            .skip(add_or(start, 1, usize::MAX))
        {
            if line.trim().to_ascii_uppercase().starts_with(&want) {
                let _ = write!(line, " {value}");
                return lines.join("\n");
            }
        }
        // `end` is one past the `:END:` line, which the new line goes before.
        lines.insert(sub_or(end, 1, 0), format!(":{key}: {value}"));
        return lines.join("\n");
    }
    format!(":PROPERTIES:\n:{key}: {value}\n:END:\n{content}")
}

/// Add `tag` to the file's `#+filetags:` line (Org's `:tag1:tag2:` form),
/// creating the line just after `#+title:` (or at the top) if absent. A tag
/// already present is left untouched.
///
/// Surrounding colons and whitespace on `tag` are ignored; an empty tag returns
/// `content` unchanged.
///
/// # Examples
/// ```
/// let note = vix_roam::add_filetag("#+title: N\n", "work");
/// assert_eq!(note, "#+title: N\n#+filetags: :work:\n");
/// ```
#[must_use]
pub fn add_filetag(content: &str, tag: &str) -> String {
    let tag = tag.trim().trim_matches(':');
    if tag.is_empty() {
        return content.to_string();
    }
    let mut lines: Vec<String> = content.split('\n').map(str::to_string).collect();
    for line in &mut lines {
        let lower = line.trim_start().to_ascii_lowercase();
        if lower.starts_with("#+filetags:") {
            if line.split(':').any(|t| t == tag) {
                return content.to_string();
            }
            // Tags are `:a:b:`; make sure the existing list is closed before
            // appending, since hand-written lines may omit the trailing colon.
            if !line.trim_end().ends_with(':') {
                line.push(':');
            }
            let _ = write!(line, "{tag}:");
            return lines.join("\n");
        }
    }
    // No filetags line: add one right after #+title:, else at the very top.
    let new = format!("#+filetags: :{tag}:");
    let pos = lines
        .iter()
        .position(|l| l.trim_start().to_ascii_lowercase().starts_with("#+title:"))
        .map_or(0, |i| add_or(i, 1, usize::MAX));
    lines.insert(pos, new);
    lines.join("\n")
}

/// Matches the opening of an `[[id:<id>]` link and captures `<id>`. The closing
/// `]` of the link target is required but the description part is not matched,
/// so `[[id:X]]` and `[[id:X][label]]` both work.
#[expect(
    clippy::expect_used,
    reason = "fixed regex literal, compiled once and covered by tests"
)]
static ID_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[id:([^\]]+)\]").expect("id link regex"));

/// Compile a **backlinks** Org buffer for the node identified by `target_id`
/// (and shown as `target_title`). Scans `files` (`(name, content)`) for
/// `[[id:<target_id>]…]` links, listing each linking file with the line that
/// contains the link. Also lists *unlinked references*: files that mention
/// `target_title` in text but do not link to it.
///
/// Matching is plain substring search: links via `id:{target_id}]`, unlinked
/// mentions via a case-insensitive (ASCII) title search that skips `#+title:`
/// lines. A file with at least one link is never also listed as unlinked. An
/// empty id or title disables the corresponding section.
#[must_use]
pub fn backlinks(target_id: &str, target_title: &str, files: &[(String, String)]) -> String {
    let mut linked: Vec<(String, String)> = Vec::new();
    let mut unlinked: Vec<(String, String)> = Vec::new();
    let needle = format!("id:{target_id}]");
    let title_lc = target_title.to_ascii_lowercase();
    for (name, content) in files {
        let mut did_link = false;
        for line in content.lines() {
            if !target_id.is_empty() && line.contains(&needle) {
                linked.push((name.clone(), line.trim().to_string()));
                did_link = true;
            }
        }
        if !did_link && !title_lc.is_empty() {
            for line in content.lines() {
                if line.to_ascii_lowercase().contains(&title_lc)
                    && !line.trim_start().starts_with("#+title:")
                {
                    unlinked.push((name.clone(), line.trim().to_string()));
                }
            }
        }
    }
    let mut out = format!("#+title: Backlinks: {target_title}\n");
    let _ = write!(out, "\n* Linked references ({})\n", linked.len());
    for (name, line) in &linked {
        let _ = writeln!(out, "- [[file:{name}][{name}]] :: {line}");
    }
    let _ = write!(out, "\n* Unlinked references ({})\n", unlinked.len());
    for (name, line) in &unlinked {
        let _ = writeln!(out, "- [[file:{name}][{name}]] :: {line}");
    }
    out
}

/// Compile a **Mermaid** flowchart of the node graph: one node per file that has
/// both an `:ID:` and a `#+title:`, with an edge for every `[[id:…]]` link that
/// resolves to another node. Wrap the result in an Org `#+begin_src mermaid`
/// block so it renders in tools that support it.
///
/// Node labels are sanitised so a crafted title cannot inject Mermaid syntax
/// (see the inline comment and the `graph_label_cannot_break_out...` test).
/// Duplicate ids keep only the first file; self-links are not drawn.
///
/// # Examples
/// ```
/// let files = vec![
///     ("a.org".to_string(), ":PROPERTIES:\n:ID: A\n:END:\n#+title: Alpha\n[[id:B][Beta]]\n".to_string()),
///     ("b.org".to_string(), ":PROPERTIES:\n:ID: B\n:END:\n#+title: Beta\n".to_string()),
/// ];
/// let g = vix_roam::graph(&files);
/// assert!(g.contains("n0 --> n1"));
/// ```
#[must_use]
pub fn graph(files: &[(String, String)]) -> String {
    // Assign a stable index per id, in file order. Mermaid node names are
    // `n<index>` rather than the ids themselves, since ids may contain
    // characters Mermaid rejects in identifiers.
    let mut ids: Vec<(String, String)> = Vec::new(); // (id, title)
    for (_, content) in files {
        if let (Some(id), Some(title)) = (node_id(content), node_title(content))
            && !ids.iter().any(|(i, _)| *i == id)
        {
            ids.push((id, title));
        }
    }
    let index = |id: &str| ids.iter().position(|(i, _)| i == id);
    let mut out = String::from("#+title: Roam Graph\n\n#+begin_src mermaid\nflowchart LR\n");
    for (n, (_, title)) in ids.iter().enumerate() {
        // Neutralize characters that would break out of the quoted Mermaid node
        // label (`"`) or confuse its bracket parser (`[` `]` `{` `}`), plus any
        // stray control characters from a crafted node title.
        let safe: String = title
            .chars()
            .map(|c| match c {
                '"' => '\'',
                '[' | ']' | '{' | '}' => ' ',
                c if c.is_control() => ' ',
                c => c,
            })
            .collect();
        let _ = writeln!(out, "\tn{n}[\"{safe}\"]");
    }
    for (_, content) in files {
        let Some(from) = node_id(content).and_then(|id| index(&id)) else {
            continue;
        };
        for cap in ID_LINK.captures_iter(content) {
            if let Some(to) = index(cap[1].trim())
                && to != from
            {
                let _ = writeln!(out, "\tn{from} --> n{to}");
            }
        }
    }
    out.push_str("#+end_src\n");
    out
}

/// Compile a node **index**: a sortable Org table of every node's title, file,
/// and `#+filetags:`. Files without a `#+title:` are skipped.
///
/// Rows are sorted by `(title, file, tags)` (byte-wise, so uppercase sorts
/// before lowercase). Unlike [`graph`], a file need not have an `:ID:` to be
/// listed.
#[must_use]
pub fn index(files: &[(String, String)]) -> String {
    let mut rows: Vec<(String, String, String)> = Vec::new();
    for (name, content) in files {
        let Some(title) = node_title(content) else {
            continue;
        };
        let tags = content
            .lines()
            .find(|l| {
                l.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("#+filetags:")
            })
            .map_or_default(|l| {
                let value = l.split_once(':').map_or("", |(_, r)| r).trim();
                value
                    .split(':')
                    .filter(|t| !t.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            });
        rows.push((title, name.clone(), tags));
    }
    rows.sort();
    let mut out = format!(
        "#+title: Roam Nodes ({})\n\n| Title | File | Tags |\n|-+-+-|\n",
        rows.len()
    );
    for (title, name, tags) in &rows {
        let _ = writeln!(out, "| {title} | [[file:{name}][{name}]] | {tags} |");
    }
    out
}

/// Report **dead `id:` links**: `[[id:…]]` links whose target ID is not declared
/// by any node in `files`. Lists each broken link with its file and the line it
/// appears on, into an Org buffer.
///
/// A link is "dead" when its id is not declared by *any* `:ID:` line in the
/// scanned files, including per-headline drawers (via [`all_ids`]).
#[must_use]
pub fn dead_links(files: &[(String, String)]) -> String {
    let mut defined: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (_, content) in files {
        defined.extend(all_ids(content));
    }
    let mut dead: Vec<(String, String, String)> = Vec::new(); // file, id, line
    for (name, content) in files {
        for line in content.lines() {
            for cap in ID_LINK.captures_iter(line) {
                let id = cap[1].trim().to_string();
                if !defined.contains(&id) {
                    dead.push((name.clone(), id, line.trim().to_string()));
                }
            }
        }
    }
    let mut out = format!("#+title: Dead Links ({})\n\n", dead.len());
    for (name, id, line) in &dead {
        let _ = writeln!(out, "- [[file:{name}][{name}]] :: id:{id} :: {line}");
    }
    if dead.is_empty() {
        out.push_str("No dead links.\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_normalizes() {
        assert_eq!(slugify("Hello, World!"), "hello-world");
        assert_eq!(slugify("  Spaced   Out  "), "spaced-out");
        assert_eq!(slugify("café_2024"), "caf-2024");
        assert_eq!(slugify("!!!"), "node");
        assert_eq!(add_filetag("#+title: N\n", ":::"), "#+title: N\n");
        assert_eq!(add_filetag("#+filetags: :a\n", "b"), "#+filetags: :a:b:\n");
    }

    #[test]
    fn nodeify_adds_id_drawer() {
        // No drawer → a fresh one is created beneath the headline.
        let out = nodeify("* Heading\nbody\n", 0, "NID").unwrap();
        assert_eq!(
            out,
            "* Heading\n:PROPERTIES:\n:ID:       NID\n:END:\nbody\n"
        );
        // Existing drawer → the ID is inserted into it.
        let with_drawer = "* H\n:PROPERTIES:\n:FOO: bar\n:END:\n";
        let out = nodeify(with_drawer, 0, "NID").unwrap();
        assert!(out.contains(":ID:       NID"));
        assert!(out.contains(":FOO: bar"));
        // Already a node, or not a headline → None.
        assert!(nodeify(&out, 0, "X").is_none());
        assert!(nodeify("plain line\n", 0, "X").is_none());
    }

    #[test]
    fn all_ids_and_dead_links() {
        let files = vec![
            (
                "a.org".to_string(),
                ":PROPERTIES:\n:ID:       G1\n:END:\n#+title: A\nsee [[id:G2][B]] and [[id:GONE][x]]\n".to_string(),
            ),
            (":b".to_string(), ":PROPERTIES:\n:ID:       G2\n:END:\n#+title: B\n".to_string()),
        ];
        assert_eq!(all_ids(&files[0].1), vec!["G1".to_string()]);
        let report = dead_links(&files);
        assert!(report.contains("Dead Links (1)"));
        assert!(report.contains(":: id:GONE ::"));
        assert!(!report.contains(":: id:G2 ::"), "G2 is defined, not dead");
    }

    #[test]
    fn transclusion_directive() {
        assert_eq!(transclusion("I1", "T"), "#+transclude: [[id:I1][T]]");
    }

    #[test]
    fn parses_title_and_id() {
        let n = new_node("My Note", "ABC-123");
        assert_eq!(node_title(&n).as_deref(), Some("My Note"));
        assert_eq!(node_id(&n).as_deref(), Some("ABC-123"));
        assert_eq!(node_title("nothing here"), None);
    }

    #[test]
    fn node_link_format() {
        assert_eq!(node_link("ID1", "Title"), "[[id:ID1][Title]]");
    }

    #[test]
    fn append_property_creates_and_extends() {
        let n = new_node("N", "I1");
        let a = append_property(&n, "ROAM_ALIASES", "\"alt\"");
        assert!(a.contains(":ROAM_ALIASES: \"alt\""));
        let b = append_property(&a, "ROAM_ALIASES", "\"second\"");
        assert!(b.contains(":ROAM_ALIASES: \"alt\" \"second\""));
        // No drawer present → one is created at the top.
        let c = append_property("#+title: X\n", "ROAM_REFS", "https://e.com");
        assert!(c.starts_with(":PROPERTIES:\n:ROAM_REFS: https://e.com\n:END:\n#+title: X"));
    }

    #[test]
    fn add_filetag_dedups_and_creates() {
        let n = "#+title: N\nbody\n";
        let a = add_filetag(n, "work");
        assert!(a.contains("#+filetags: :work:"));
        // Tag goes right after the title line.
        assert_eq!(a.lines().nth(1), Some("#+filetags: :work:"));
        let b = add_filetag(&a, "urgent");
        assert!(b.contains("#+filetags: :work:urgent:"));
        // Re-adding an existing tag is a no-op.
        assert_eq!(add_filetag(&b, "work"), b);
    }

    #[test]
    fn backlinks_separate_linked_and_unlinked() {
        let files = vec![
            (
                "a.org".to_string(),
                "#+title: A\nSee [[id:T1][Target]] here\n".to_string(),
            ),
            (
                "b.org".to_string(),
                "#+title: B\nI mention Target in prose\n".to_string(),
            ),
            ("c.org".to_string(), "#+title: C\nunrelated\n".to_string()),
        ];
        let out = backlinks("T1", "Target", &files);
        assert!(out.contains("* Linked references (1)"));
        assert!(out.contains("[[file:a.org][a.org]]"));
        assert!(out.contains("* Unlinked references (1)"));
        assert!(out.contains("[[file:b.org][b.org]]"));
        assert!(!out.contains("c.org"));
    }

    #[test]
    fn graph_emits_nodes_and_edges() {
        let files = vec![
            (
                "a.org".to_string(),
                ":PROPERTIES:\n:ID:       T1\n:END:\n#+title: Alpha\nlink [[id:T2][Beta]]\n"
                    .to_string(),
            ),
            (
                ":b".to_string(),
                ":PROPERTIES:\n:ID:       T2\n:END:\n#+title: Beta\n".to_string(),
            ),
        ];
        let g = graph(&files);
        assert!(g.contains("flowchart LR"));
        assert!(g.contains("n0[\"Alpha\"]"));
        assert!(g.contains("n1[\"Beta\"]"));
        assert!(g.contains("n0 --> n1"));
        assert!(g.contains("#+begin_src mermaid"));
    }

    #[test]
    fn index_tabulates_titles() {
        let files = vec![
            (
                "z.org".to_string(),
                "#+title: Zebra\n#+filetags: :animal:\n".to_string(),
            ),
            ("a.org".to_string(), "#+title: Apple\n".to_string()),
            ("none.org".to_string(), "no title here\n".to_string()),
        ];
        let idx = index(&files);
        assert!(idx.contains("Roam Nodes (2)"));
        // Sorted by title: Apple before Zebra.
        assert!(idx.find("Apple").unwrap() < idx.find("Zebra").unwrap());
        assert!(idx.contains("| Zebra | [[file:z.org][z.org]] | animal |"));
        assert!(!idx.contains("none.org"));
    }

    #[test]
    fn daily_helpers() {
        assert_eq!(
            daily_filename("2026-06-28").as_deref(),
            Some("2026-06-28.org")
        );
        assert!(daily_template("2026-06-28", "D1").contains("#+title: 2026-06-28"));
        assert_eq!(daily_entry("09:30", "stand-up"), "* 09:30 stand-up\n");
    }

    #[test]
    fn daily_filename_rejects_traversal_and_junk() {
        assert!(is_valid_daily_date("2026-07-12"));
        for bad in [
            "../../../tmp/evil",
            "2026-07-12/../../etc",
            "2026-7-12",      // wrong widths
            "2026_07_12",     // wrong separators
            "20260712",       // no separators
            "abcd-ef-gh",     // non-digits
            "2026-07-12.org", // extra text
            "",
        ] {
            assert!(!is_valid_daily_date(bad), "should reject {bad:?}");
            assert_eq!(daily_filename(bad), None, "no filename for {bad:?}");
        }
    }

    #[test]
    fn graph_label_cannot_break_out_of_the_mermaid_node() {
        let files = vec![(
            "n.org".to_string(),
            ":PROPERTIES:\n:ID: a1\n:END:\n#+title: evil\"] ; click a1 \"x\n".to_string(),
        )];
        let g = graph(&files);
        let label_line = g.lines().find(|l| l.contains("n0[")).expect("node line");
        // The only quotes on the label line are the two that wrap the label.
        assert_eq!(label_line.matches('"').count(), 2, "line: {label_line}");
        assert!(!label_line.contains(']') || label_line.trim_end().ends_with("\"]"));
    }
}

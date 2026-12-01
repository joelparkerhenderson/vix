//! A small library of reusable text snippets, plus the picker's selection state.
//!
//! Vix's Tools → Snippets… picker lists each snippet by name; choosing one
//! inserts its body at the cursor. The set is curated and language-agnostic; the
//! host owns insertion.
//!
//! The crate has two halves:
//!
//! - the **catalogue** ([`SNIPPETS`]): static, compiled-in snippets, and
//! - the **parser** ([`parse`], [`parse_lsp`], [`parse_with`]): a small
//!   recursive-descent implementation of the LSP/VS Code snippet grammar that
//!   turns a body into literal text plus ordered tabstops ([`Parsed`]). The same
//!   parser serves user snippets (`vix-snippets`) and LSP completions (T613).
//! - the **variables** ([`parse_with_variables`], [`Variables`], T802): the
//!   TextMate/VS Code snippet variables (`$TM_FILENAME`, `${CURRENT_YEAR}`,
//!   `${TM_SELECTED_TEXT:default}`, `${NAME/regex/format/options}`, …), with
//!   the values supplied by the host through the [`Variables`] trait, so this
//!   crate reads no files, clocks or clipboards itself.
//!
//! Parsing is total: every input yields a `Parsed`, malformed constructs degrade
//! to literal text, and nesting depth is capped (`MAX_DEPTH` levels) so
//! untrusted LSP text cannot overflow the stack. All offsets are **char**
//! offsets, matching the editor buffer. Spec: `crates/vix-snippet-tool/spec/index.md`.
//!
//! # Examples
//! ```
//! let p = vix_snippet_tool::parse("fn ${1:name}() {\n    $0\n}");
//! assert_eq!(p.text, "fn name() {\n    \n}");
//! // Navigation order: $1 first, the final stop $0 last.
//! assert_eq!(p.stops.iter().map(|s| s.num).collect::<Vec<_>>(), vec![1, 0]);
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

/// The index `step` places after `from`. An index past the end of the input
/// reads as the end, so an overflowing one is `usize::MAX`.
fn ahead(from: usize, step: usize) -> usize {
    add_or(from, step, usize::MAX)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// One named, insertable snippet (a compiled-in entry of [`SNIPPETS`]).
pub struct Snippet {
    /// Display name shown in the picker.
    pub name: &'static str,
    /// Text inserted at the cursor when chosen.
    pub body: &'static str,
}

/// The bundled snippets, in display order. Bodies may contain **tabstops** —
/// `$1`, `$2`, …, `$0` (final), and `${1:placeholder}` — which [`parse`] turns
/// into navigable fields (Tab jumps between them).
pub static SNIPPETS: &[Snippet] = &[
    Snippet {
        name: "Bash shebang",
        body: "#!/usr/bin/env bash\nset -euo pipefail\n\n$0",
    },
    Snippet {
        name: "HTML5 boilerplate",
        body: "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>${1:Title}</title>\n</head>\n<body>\n  $0\n</body>\n</html>\n",
    },
    Snippet {
        name: "MIT license header",
        body: "SPDX-License-Identifier: MIT\nCopyright (c) ${1:2026} ${2:Your Name}\n$0",
    },
    Snippet {
        name: "TODO comment",
        body: "TODO: $0",
    },
    Snippet {
        name: "FIXME comment",
        body: "FIXME: $0",
    },
    Snippet {
        name: "Markdown link",
        body: "[${1:text}](${2:https://example.com})$0",
    },
    Snippet {
        name: "Markdown table",
        body: "| ${1:Column A} | ${2:Column B} |\n| -------- | -------- |\n| $3 | $4 |\n$0",
    },
    Snippet {
        name: "Rust function",
        body: "fn ${1:name}(${2}) -> ${3:()} {\n    $0\n}\n",
    },
    Snippet {
        name: "Lorem ipsum",
        body: "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n",
    },
];

/// One tabstop in a parsed snippet: its number (`0` is the final stop) and the
/// char range `[start, end)` of its placeholder text within the parsed body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    /// Tabstop number (`$1` → 1, `$0` → 0).
    pub num: u32,
    /// Start char offset of the placeholder in the parsed text.
    pub start: usize,
    /// End char offset (equals `start` for an empty tabstop).
    pub end: usize,
}

/// A snippet body with its tabstops resolved: the literal `text` to insert and
/// the ordered `stops` (ascending by number, with `$0` last).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Literal text to insert (tabstop markers removed, placeholders kept).
    pub text: String,
    /// Navigation-ordered tabstops, offsets relative to `text`.
    pub stops: Vec<Stop>,
}

/// Which snippet grammar [`parse_with`] accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dialect {
    /// Bundled and user snippet bodies: tabstops, (nested) placeholders,
    /// choices, and escapes. `$NAME` is literal text here, so a body like a
    /// shell `$HOME` survives unchanged.
    #[default]
    Tabstops,
    /// An LSP `InsertTextFormat.Snippet` body (T613): everything
    /// [`Dialect::Tabstops`] accepts, plus variables (`$NAME`, `${NAME}`,
    /// `${NAME:default}`, `${NAME/regex/format/}`), each resolved to its
    /// default text, or to nothing.
    Lsp,
}

/// The standard snippet variables (T802), as VS Code and `TextMate` name them.
///
/// A name on this list that the host's [`Variables`] has no value for
/// resolves to the empty string (say `TM_FILENAME` in an unsaved buffer); a
/// name *not* on it, with no value either, is an **unknown** variable: its
/// name is inserted as a placeholder, as VS Code does.
pub const VARIABLES: &[&str] = &[
    "TM_SELECTED_TEXT",
    "TM_CURRENT_LINE",
    "TM_CURRENT_WORD",
    "TM_LINE_INDEX",
    "TM_LINE_NUMBER",
    "TM_FILENAME",
    "TM_FILENAME_BASE",
    "TM_DIRECTORY",
    "TM_FILEPATH",
    "RELATIVE_FILEPATH",
    "CLIPBOARD",
    "WORKSPACE_NAME",
    "WORKSPACE_FOLDER",
    "CURSOR_INDEX",
    "CURSOR_NUMBER",
    "CURRENT_YEAR",
    "CURRENT_YEAR_SHORT",
    "CURRENT_MONTH",
    "CURRENT_MONTH_NAME",
    "CURRENT_MONTH_NAME_SHORT",
    "CURRENT_DATE",
    "CURRENT_DAY_NAME",
    "CURRENT_DAY_NAME_SHORT",
    "CURRENT_HOUR",
    "CURRENT_MINUTE",
    "CURRENT_SECOND",
    "CURRENT_SECONDS_UNIX",
    "CURRENT_TIMEZONE_OFFSET",
    "RANDOM",
    "RANDOM_HEX",
    "UUID",
    "BLOCK_COMMENT_START",
    "BLOCK_COMMENT_END",
    "LINE_COMMENT",
];

/// Whether `name` is one of the standard [`VARIABLES`].
#[must_use]
pub fn is_known_variable(name: &str) -> bool {
    VARIABLES.contains(&name)
}

/// Where a snippet's variables get their values (T802). The host — the App —
/// implements it from the active tab, the workspace, the clipboard and the
/// clock; tests use a fixed map ([`BTreeMap`](std::collections::BTreeMap) and
/// [`HashMap`](std::collections::HashMap) implement it).
pub trait Variables {
    /// The value of variable `name`, or `None` when the host has none. A
    /// `None` for one of the standard [`VARIABLES`] reads as the empty
    /// string; for any other name it makes the variable unknown.
    fn variable(&self, name: &str) -> Option<String>;
}

/// A [`Variables`] with no values: every standard variable is empty and
/// every other name is unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoVariables;

impl Variables for NoVariables {
    fn variable(&self, _name: &str) -> Option<String> {
        None
    }
}

impl Variables for std::collections::BTreeMap<String, String> {
    fn variable(&self, name: &str) -> Option<String> {
        self.get(name).cloned()
    }
}

impl<S: std::hash::BuildHasher> Variables for std::collections::HashMap<String, String, S> {
    fn variable(&self, name: &str) -> Option<String> {
        self.get(name).cloned()
    }
}

/// Maximum placeholder nesting depth followed; anything deeper is literal text, so
/// a hostile body cannot exhaust the stack.
const MAX_DEPTH: usize = 32;

/// Parse a snippet body, extracting `$N` / `${N}` / `${N:placeholder}` tabstops.
/// `\$` is a literal dollar sign. Stops are returned in navigation order
/// (`$1`, `$2`, …, then `$0`). Shorthand for [`parse_with`] with
/// [`Dialect::Tabstops`].
#[must_use]
pub fn parse(body: &str) -> Parsed {
    parse_with(body, Dialect::Tabstops)
}

/// Parse an LSP snippet body (`insertTextFormat` 2) — [`parse_with`] with
/// [`Dialect::Lsp`].
#[must_use]
pub fn parse_lsp(body: &str) -> Parsed {
    parse_with(body, Dialect::Lsp)
}

/// Parse a snippet body in `dialect`, following the LSP/VS Code snippet
/// grammar:
///
/// - `$N`, `${N}` — an empty tabstop; `${N:placeholder}` — one pre-filled
///   with `placeholder`, which may itself hold tabstops (nesting);
/// - `${N|one,two|}` — a choice, inserted as its first option;
/// - `\$`, `\}`, `\\` — literal `$`, `}`, `\` (any other `\` is literal);
/// - a malformed construct (say an unclosed `${1:`) is literal text.
///
/// A number used twice (a mirror) is navigated once, at its first
/// occurrence in *closing* order (so for nested placeholders an inner stop wins
/// over a same-numbered outer one, as it closes first). Stops come back in
/// navigation order: `$1`, `$2`, …, then `$0`.
///
/// In [`Dialect::Lsp`] variables resolve to their default text or to nothing;
/// `${NAME/regex/format/}` transforms are skipped rather than evaluated.
#[must_use]
pub fn parse_with(body: &str, dialect: Dialect) -> Parsed {
    run(body, dialect, None)
}

/// Parse a snippet body and resolve its variables from `vars` (T802) — the
/// path both user snippets and LSP snippet completions take in the App.
///
/// Everything [`parse`] accepts, plus the variable forms:
///
/// - `$NAME`, `${NAME}` — the value;
/// - `${NAME:default}` — the value, or `default` (which may hold tabstops)
///   when the variable is unset or empty;
/// - `${NAME:+text}` — `text` when the variable is set and non-empty, else
///   nothing; `${NAME:-text}` — the value, or `text`; `${NAME:?a:b}` — `a`
///   when set and non-empty, else `b` (these texts are plain text, with `\}`,
///   `\:`, `\$` and `\\` escapes);
/// - `${NAME/regex/format/options}` — the value with `regex` replaced by
///   `format` (first match, or every match with the `g` option; `i`, `m`
///   and `s` as in the `regex` crate). The format may use `$n`, `${n}`,
///   `${n:/upcase}`, `/downcase`, `/capitalize`, `/pascalcase`,
///   `/camelcase`, `${n:+if}`, `${n:-else}`, `${n:else}` and `${n:?if:else}`.
///
/// An **unknown** variable (not in [`VARIABLES`] and with no value from
/// `vars`) is inserted as its own name, made a placeholder numbered after the
/// body's highest tabstop (one per distinct name, in order of appearance,
/// before `$0`), as VS Code does. `\$NAME` stays the escape for a literal
/// `$NAME`. A value is inserted as literal text: it is never parsed again.
#[must_use]
pub fn parse_with_variables(body: &str, vars: &dyn Variables) -> Parsed {
    run(body, Dialect::Tabstops, Some(vars))
}

/// The shared body of [`parse_with`] and [`parse_with_variables`].
fn run(body: &str, dialect: Dialect, vars: Option<&dyn Variables>) -> Parsed {
    let chars: Vec<char> = body.chars().collect();
    let mut p = Parser {
        chars: &chars,
        dialect,
        vars,
        text: String::new(),
        len: 0,
        stops: Vec::new(),
    };
    p.seq(0, 0);
    let mut stops: Vec<Stop> = Vec::new();
    for s in number_unknown(p.stops) {
        if !stops.iter().any(|t| t.num == s.num) {
            stops.push(s);
        }
    }
    // Inner (nested) stops are recorded before their parent, but number
    // order decides navigation.
    stops.sort_by_key(|s| if s.num == 0 { u32::MAX } else { s.num });
    Parsed {
        text: p.text,
        stops,
    }
}

/// What a recorded stop is: a numbered tabstop, or the placeholder an
/// unknown variable becomes (numbered once parsing ends).
enum Key {
    /// `$N` / `${N…}`.
    Num(u32),
    /// An unknown variable, by name.
    Var(String),
}

/// A stop as the parser records it, before unknown variables are numbered.
struct Raw {
    /// Which stop.
    key: Key,
    /// Start char offset.
    start: usize,
    /// End char offset.
    end: usize,
}

/// Number the unknown-variable placeholders after the highest explicit
/// tabstop, one number per distinct name in order of first appearance; a
/// number that would overflow drops the placeholder (its text stays).
fn number_unknown(raw: Vec<Raw>) -> Vec<Stop> {
    let max = raw
        .iter()
        .filter_map(|r| match r.key {
            Key::Num(n) => Some(n),
            Key::Var(_) => None,
        })
        .max()
        .unwrap_or(0);
    let mut names: Vec<String> = Vec::new();
    for r in &raw {
        if let Key::Var(name) = &r.key
            && !names.contains(name)
        {
            names.push(name.clone());
        }
    }
    raw.into_iter()
        .filter_map(|r| {
            let num = match r.key {
                Key::Num(n) => n,
                Key::Var(name) => {
                    let idx = names.iter().position(|n| *n == name)?;
                    let idx = u32::try_from(idx).ok()?;
                    max.checked_add(1)?.checked_add(idx)?
                }
            };
            Some(Stop {
                num,
                start: r.start,
                end: r.end,
            })
        })
        .collect()
}

/// Recursive-descent state for [`parse_with`]. Works on a `Vec<char>` snapshot
/// of the body so all indices and recorded offsets are char-based.
struct Parser<'a> {
    /// The body being parsed.
    chars: &'a [char],
    /// Which grammar applies.
    dialect: Dialect,
    /// Where variables get their values; `None` keeps the pre-T802
    /// per-dialect behavior.
    vars: Option<&'a dyn Variables>,
    /// Literal output so far.
    text: String,
    /// `text`'s length in chars.
    len: usize,
    /// Stops in the order they closed.
    stops: Vec<Raw>,
}

impl Parser<'_> {
    /// The char at `i`, if any.
    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    /// Append one literal char.
    fn push(&mut self, c: char) {
        self.text.push(c);
        self.len = ahead(self.len, 1);
    }

    /// Append literal text.
    fn push_str(&mut self, s: &str) {
        for c in s.chars() {
            self.push(c);
        }
    }

    /// The output position, for [`Parser::restore`].
    fn save(&self) -> (usize, usize, usize) {
        (self.text.len(), self.len, self.stops.len())
    }

    /// Roll the output back to a [`Parser::save`]d position.
    fn restore(&mut self, saved: (usize, usize, usize)) {
        self.text.truncate(saved.0);
        self.len = saved.1;
        self.stops.truncate(saved.2);
    }

    /// Parse elements from `i` until the end, or — inside a placeholder
    /// (`depth > 0`) — until an unescaped `}`. Returns the index it stopped
    /// at.
    fn seq(&mut self, mut i: usize, depth: usize) -> usize {
        while let Some(c) = self.at(i) {
            if depth > 0 && c == '}' {
                return i;
            }
            i = match c {
                '\\' => {
                    if let Some(e @ ('$' | '}' | '\\')) = self.at(ahead(i, 1)) {
                        self.push(e);
                        ahead(i, 2)
                    } else {
                        self.push('\\');
                        ahead(i, 1)
                    }
                }
                '$' => self.dollar(i, depth).unwrap_or_else(|| {
                    self.push('$');
                    ahead(i, 1)
                }),
                _ => {
                    self.push(c);
                    ahead(i, 1)
                }
            };
        }
        i
    }

    /// Parse a `$` construct at `i`, returning the index after it — or
    /// `None`, with any partial output rolled back, when it is malformed.
    fn dollar(&mut self, i: usize, depth: usize) -> Option<usize> {
        let saved = self.save();
        let out = self.dollar_inner(i, depth);
        if out.is_none() {
            self.restore(saved);
        }
        out
    }

    /// [`Parser::dollar`] without the rollback.
    fn dollar_inner(&mut self, i: usize, depth: usize) -> Option<usize> {
        let lsp = self.dialect == Dialect::Lsp;
        // With a resolver, both dialects read variables (T802).
        let named = lsp || self.vars.is_some();
        // A trailing `$` (no next char) is malformed -> `None` -> literal `$`.
        let next = self.at(ahead(i, 1))?;
        if next.is_ascii_digit() {
            let (num, j) = self.number(ahead(i, 1))?;
            self.stop(num, self.len);
            return Some(j);
        }
        if named && is_ident_start(next) {
            let j = self.ident_end(ahead(i, 1));
            if let Some(vars) = self.vars {
                let name = self.slice(ahead(i, 1), j);
                let value = lookup(vars, &name);
                self.bare(name, value);
            }
            return Some(j);
        }
        // Past MAX_DEPTH a `${` is treated as literal text rather than recursing.
        if next != '{' || depth >= MAX_DEPTH {
            return None;
        }
        let first = self.at(ahead(i, 2))?;
        if first.is_ascii_digit() {
            let (num, j) = self.number(ahead(i, 2))?;
            let start = self.len;
            let end = match self.at(j)? {
                '}' => ahead(j, 1),
                ':' => {
                    let k = self.seq(ahead(j, 1), ahead(depth, 1));
                    self.closed(k)?
                }
                '|' => self.choice(ahead(j, 1))?,
                _ => return None,
            };
            self.stop(num, start);
            return Some(end);
        }
        if !(named && is_ident_start(first)) {
            return None;
        }
        let j = self.ident_end(ahead(i, 2));
        if let Some(vars) = self.vars {
            let name = self.slice(ahead(i, 2), j);
            let value = lookup(vars, &name);
            return self.variable(name, value, j, depth);
        }
        match self.at(j)? {
            '}' => Some(ahead(j, 1)),
            ':' => {
                let k = self.seq(ahead(j, 1), ahead(depth, 1));
                self.closed(k)
            }
            // A transform: nothing to transform, so it resolves to nothing.
            '/' => self.closed(self.skip_to_brace(ahead(j, 1))),
            _ => None,
        }
    }

    /// The chars `[from, to)` as a string.
    fn slice(&self, from: usize, to: usize) -> String {
        self.chars
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .collect()
    }

    /// Insert a bare variable: its value, or — unknown — its name as a
    /// placeholder.
    fn bare(&mut self, name: String, value: Option<String>) {
        if let Some(v) = value {
            self.push_str(&v);
        } else {
            let start = self.len;
            self.push_str(&name);
            self.stops.push(Raw {
                key: Key::Var(name),
                start,
                end: self.len,
            });
        }
    }

    /// Parse the rest of a `${NAME…}` construct (`j` is just past the name)
    /// whose variable has `value` (`None`: unknown), returning the index
    /// after it, or `None` when malformed.
    fn variable(
        &mut self,
        name: String,
        value: Option<String>,
        j: usize,
        depth: usize,
    ) -> Option<usize> {
        let set = value.as_deref().is_some_and(|v| !v.is_empty());
        let shown = value.as_deref().unwrap_or_default();
        match self.at(j)? {
            '}' => {
                self.bare(name, value);
                Some(ahead(j, 1))
            }
            ':' => {
                let k = ahead(j, 1);
                match self.at(k)? {
                    '+' => {
                        let (text, end) = self.plain(ahead(k, 1), false)?;
                        if set {
                            self.push_str(&text);
                        }
                        Some(ahead(end, 1))
                    }
                    '-' => {
                        let (text, end) = self.plain(ahead(k, 1), false)?;
                        self.push_str(if set { shown } else { &text });
                        Some(ahead(end, 1))
                    }
                    '?' => {
                        let (yes, mid) = self.plain(ahead(k, 1), true)?;
                        if self.at(mid)? != ':' {
                            return None;
                        }
                        let (no, end) = self.plain(ahead(mid, 1), false)?;
                        self.push_str(if set { &yes } else { &no });
                        Some(ahead(end, 1))
                    }
                    _ => {
                        let saved = self.save();
                        let end = self.seq(k, ahead(depth, 1));
                        let end = self.closed(end)?;
                        if set {
                            self.restore(saved);
                            self.push_str(shown);
                        }
                        Some(end)
                    }
                }
            }
            '/' => {
                let (regex, regex_end) = self.segment(ahead(j, 1), false)?;
                let (format, format_end) = self.segment(ahead(regex_end, 1), true)?;
                let mut at = ahead(format_end, 1);
                let mut options = String::new();
                loop {
                    match self.at(at)? {
                        '}' => break,
                        flag if flag.is_ascii_alphabetic() => options.push(flag),
                        _ => return None,
                    }
                    at = ahead(at, 1);
                }
                let out = transform(shown, &regex, &format, &options)?;
                self.push_str(&out);
                Some(ahead(at, 1))
            }
            _ => None,
        }
    }

    /// Plain text from `i` up to an unescaped `}` (or, with `colon`, an
    /// unescaped `:`): `(text, index of the terminator)`; `None` at the end
    /// of input. A backslash escapes `}`, `:`, `$`, `/` and itself.
    fn plain(&self, mut i: usize, colon: bool) -> Option<(String, usize)> {
        let mut out = String::new();
        loop {
            match self.at(i)? {
                '\\' if matches!(self.at(ahead(i, 1)), Some('}' | ':' | '$' | '/' | '\\')) => {
                    out.push(self.at(ahead(i, 1))?);
                    i = ahead(i, 2);
                }
                '}' => return Some((out, i)),
                ':' if colon => return Some((out, i)),
                c => {
                    out.push(c);
                    i = ahead(i, 1);
                }
            }
        }
    }

    /// A transform segment from `i` up to an unescaped `/`: `(text, index
    /// of that `/`)`. An escaped `/` reads as `/` and any other escape is
    /// kept as written; with `raw` (the format) every escape is kept, for the
    /// format parser to read, and a `/` inside a `${n:/upcase}` group does
    /// not end the segment.
    fn segment(&self, mut i: usize, raw: bool) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut groups = 0usize;
        loop {
            match self.at(i)? {
                '$' if raw && self.at(ahead(i, 1)) == Some('{') => {
                    groups = ahead(groups, 1);
                    out.push_str("${");
                    i = ahead(i, 2);
                }
                '}' if groups > 0 => {
                    groups = groups.checked_sub(1)?;
                    out.push('}');
                    i = ahead(i, 1);
                }
                '\\' => {
                    let e = self.at(ahead(i, 1))?;
                    if raw || e != '/' {
                        out.push('\\');
                    }
                    out.push(e);
                    i = ahead(i, 2);
                }
                '/' if groups == 0 => return Some((out, i)),
                c => {
                    out.push(c);
                    i = ahead(i, 1);
                }
            }
        }
    }

    /// `Some(ahead(k, 1))` when `k` is a closing `}`.
    fn closed(&self, k: usize) -> Option<usize> {
        (self.at(k) == Some('}')).then_some(ahead(k, 1))
    }

    /// Record a stop numbered `num` spanning `start..` the current end.
    fn stop(&mut self, num: u32, start: usize) {
        self.stops.push(Raw {
            key: Key::Num(num),
            start,
            end: self.len,
        });
    }

    /// Parse a choice's options from `i` (just past the opening `|`), insert
    /// the first, and return the index after the closing `|}`.
    fn choice(&mut self, mut i: usize) -> Option<usize> {
        let mut first = true;
        loop {
            match self.at(i)? {
                '\\' if matches!(self.at(ahead(i, 1)), Some('$' | '}' | '\\' | ',' | '|')) => {
                    if first {
                        let e = self.at(ahead(i, 1))?;
                        self.push(e);
                    }
                    i = ahead(i, 2);
                }
                ',' => {
                    first = false;
                    i = ahead(i, 1);
                }
                '|' => return self.closed(ahead(i, 1)),
                c => {
                    if first {
                        self.push(c);
                    }
                    i = ahead(i, 1);
                }
            }
        }
    }

    /// The index of the next unescaped `}` from `i` (or the end).
    fn skip_to_brace(&self, mut i: usize) -> usize {
        while let Some(c) = self.at(i) {
            match c {
                '\\' => i = ahead(i, 2),
                '}' => return i,
                _ => i = ahead(i, 1),
            }
        }
        i
    }

    /// Read a run of ASCII digits from `from`: `(value, next_index)`.
    ///
    /// `None` when the number does not fit a `u32`: such a stop number is
    /// malformed, so the `$` stays literal text.
    fn number(&self, from: usize) -> Option<(u32, usize)> {
        let mut j = from;
        let mut num = 0u32;
        while let Some(d) = self.at(j).and_then(|c| c.to_digit(10)) {
            num = num.checked_mul(10)?.checked_add(d)?;
            j = ahead(j, 1);
        }
        Some((num, j))
    }

    /// The index just past a variable name starting at `from`.
    fn ident_end(&self, from: usize) -> usize {
        let mut j = from;
        while self
            .at(j)
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            j = ahead(j, 1);
        }
        j
    }
}

/// A variable's value from `vars`: `Some` (empty for a standard variable
/// the host has no value for) or `None` when unknown.
fn lookup(vars: &dyn Variables, name: &str) -> Option<String> {
    vars.variable(name)
        .or_else(|| is_known_variable(name).then(String::new))
}

/// A case change a transform format can apply to a capture group.
#[derive(Clone, Copy)]
enum Case {
    /// `/upcase`.
    Up,
    /// `/downcase`.
    Down,
    /// `/capitalize`: the first char upper-cased.
    Capitalize,
    /// `/pascalcase`.
    Pascal,
    /// `/camelcase`.
    Camel,
}

/// One piece of a transform format.
enum Part {
    /// Literal text.
    Text(String),
    /// `$n` / `${n}`, optionally case-changed (`${n:/upcase}`).
    Group(usize, Option<Case>),
    /// `${n:+if}`, `${n:?if:else}`, `${n:-else}`, `${n:else}`: when group
    /// `n` matched non-empty, the `Some` text (`None`: the group itself),
    /// else the other text.
    Cond(usize, Option<String>, String),
}

/// Apply `${NAME/regex/format/options}` to `value`; `None` when the
/// regex or the format is malformed.
fn transform(value: &str, regex: &str, format: &str, options: &str) -> Option<String> {
    let re = regex::RegexBuilder::new(regex)
        .case_insensitive(options.contains('i'))
        .multi_line(options.contains('m'))
        .dot_matches_new_line(options.contains('s'))
        .size_limit(1 << 20)
        .build()
        .ok()?;
    let parts = parse_format(format)?;
    let limit = usize::from(!options.contains('g'));
    let out = re.replacen(value, limit, |caps: &regex::Captures<'_>| {
        let group = |n: usize| caps.get(n).map_or("", |m| m.as_str());
        let mut s = String::new();
        for part in &parts {
            match part {
                Part::Text(t) => s.push_str(t),
                Part::Group(n, None) => s.push_str(group(*n)),
                Part::Group(n, Some(case)) => s.push_str(&change_case(group(*n), *case)),
                Part::Cond(n, then, otherwise) => {
                    let g = group(*n);
                    if g.is_empty() {
                        s.push_str(otherwise);
                    } else {
                        s.push_str(then.as_deref().unwrap_or(g));
                    }
                }
            }
        }
        s
    });
    Some(out.into_owned())
}

/// The char at `i` of `chars`, if any.
fn char_at(chars: &[char], i: usize) -> Option<char> {
    chars.get(i).copied()
}

/// Format plain text from `i` up to an unescaped char in `stops`:
/// `(text, index of the terminator)`; `None` at the end of input.
fn format_text(chars: &[char], mut i: usize, stops: &[char]) -> Option<(String, usize)> {
    let mut out = String::new();
    loop {
        let c = char_at(chars, i)?;
        if c == '\\'
            && let Some(e @ ('$' | '\\' | '/' | '}' | ':')) = char_at(chars, ahead(i, 1))
        {
            out.push(e);
            i = ahead(i, 2);
        } else if stops.contains(&c) {
            return Some((out, i));
        } else {
            out.push(c);
            i = ahead(i, 1);
        }
    }
}

/// A run of ASCII digits at `j`: `(value, next index)`; `None` when there
/// is none or it overflows.
fn format_digits(chars: &[char], mut j: usize) -> Option<(usize, usize)> {
    let from = j;
    let mut n = 0usize;
    while let Some(d) = char_at(chars, j).and_then(|c| c.to_digit(10)) {
        n = n.checked_mul(10)?.checked_add(usize::try_from(d).ok()?)?;
        j = ahead(j, 1);
    }
    (j != from).then_some((n, j))
}

/// The `${n:…}` format construct whose `:` is at `k`'s left (`k` is
/// just past it): the part and the index after its `}`.
fn format_colon(chars: &[char], n: usize, k: usize) -> Option<(Part, usize)> {
    let (part, end) = match char_at(chars, k)? {
        '/' => {
            let (word, end) = format_text(chars, ahead(k, 1), &['}'])?;
            let case = match word.as_str() {
                "upcase" => Case::Up,
                "downcase" => Case::Down,
                "capitalize" => Case::Capitalize,
                "pascalcase" => Case::Pascal,
                "camelcase" => Case::Camel,
                _ => return None,
            };
            (Part::Group(n, Some(case)), end)
        }
        '+' => {
            let (then, end) = format_text(chars, ahead(k, 1), &['}'])?;
            (Part::Cond(n, Some(then), String::new()), end)
        }
        '?' => {
            let (then, mid) = format_text(chars, ahead(k, 1), &[':', '}'])?;
            if char_at(chars, mid)? != ':' {
                return None;
            }
            let (otherwise, end) = format_text(chars, ahead(mid, 1), &['}'])?;
            (Part::Cond(n, Some(then), otherwise), end)
        }
        '-' => {
            let (otherwise, end) = format_text(chars, ahead(k, 1), &['}'])?;
            (Part::Cond(n, None, otherwise), end)
        }
        _ => {
            let (otherwise, end) = format_text(chars, k, &['}'])?;
            (Part::Cond(n, None, otherwise), end)
        }
    };
    Some((part, ahead(end, 1)))
}

/// Parse a transform format into its [`Part`]s; `None` when a `${n…}`
/// construct is malformed (an unknown `/case`, a missing `}`). A `$` not
/// followed by a group number is literal.
fn parse_format(format: &str) -> Option<Vec<Part>> {
    let chars: Vec<char> = format.chars().collect();
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut i = 0usize;
    while let Some(c) = char_at(&chars, i) {
        match c {
            '\\' => {
                if let Some(e @ ('$' | '\\' | '/' | '}' | ':')) = char_at(&chars, ahead(i, 1)) {
                    text.push(e);
                    i = ahead(i, 2);
                } else {
                    text.push('\\');
                    i = ahead(i, 1);
                }
            }
            '$' => {
                let after = ahead(i, 1);
                let found = if let Some((n, j)) = format_digits(&chars, after) {
                    Some((Part::Group(n, None), j))
                } else if char_at(&chars, after) == Some('{')
                    && let Some((n, j)) = format_digits(&chars, ahead(i, 2))
                {
                    Some(match char_at(&chars, j)? {
                        '}' => (Part::Group(n, None), ahead(j, 1)),
                        ':' => format_colon(&chars, n, ahead(j, 1))?,
                        _ => return None,
                    })
                } else {
                    None
                };
                if let Some((part, next)) = found {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                    parts.push(part);
                    i = next;
                } else {
                    text.push('$');
                    i = after;
                }
            }
            _ => {
                text.push(c);
                i = ahead(i, 1);
            }
        }
    }
    parts.push(Part::Text(text));
    Some(parts)
}

/// Apply a format [`Case`] to `s`, as VS Code does: the words of
/// `/pascalcase` and `/camelcase` are runs of ASCII letters and digits (with
/// none, `s` comes back unchanged), each keeping the rest of its letters.
fn change_case(s: &str, case: Case) -> String {
    match case {
        Case::Up => s.to_uppercase(),
        Case::Down => s.to_lowercase(),
        Case::Capitalize => first_case(s, true),
        Case::Pascal | Case::Camel => {
            let words: Vec<&str> = s
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect();
            if words.is_empty() {
                return s.to_string();
            }
            words
                .iter()
                .enumerate()
                .map(|(i, w)| first_case(w, !(i == 0 && matches!(case, Case::Camel))))
                .collect()
        }
    }
}

/// `w` with its first char upper-cased (`upper`) or lower-cased.
fn first_case(w: &str, upper: bool) -> String {
    let mut it = w.chars();
    it.next().map_or_else(String::new, |f| {
        let mut head: String = if upper {
            f.to_uppercase().collect()
        } else {
            f.to_lowercase().collect()
        };
        head.push_str(it.as_str());
        head
    })
}

/// Whether `c` can begin a snippet variable name (`[A-Za-z_]`).
fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_extracts_ordered_tabstops() {
        let p = parse("fn ${1:name}($2) {\n    $0\n}");
        assert_eq!(p.text, "fn name() {\n    \n}");
        // Navigation order: $1, $2, then $0 last.
        assert_eq!(
            p.stops.iter().map(|s| s.num).collect::<Vec<_>>(),
            vec![1, 2, 0]
        );
        // $1 placeholder "name" spans chars 3..7.
        assert_eq!((p.stops[0].start, p.stops[0].end), (3, 7));
        // $2 is empty (start == end).
        assert_eq!(p.stops[1].start, p.stops[1].end);
    }

    #[test]
    fn parse_handles_escaped_dollar_and_plain_text() {
        let p = parse("cost is \\$5");
        assert_eq!(p.text, "cost is $5");
        assert_eq!(p.stops, [] as [Stop; 0]);
    }

    #[test]
    fn parse_plain_snippet_has_no_stops() {
        let p = parse("plain text\n");
        assert_eq!(p.text, "plain text\n");
        assert_eq!(p.stops, [] as [Stop; 0]);
    }

    fn spans(p: &Parsed) -> Vec<(u32, usize, usize)> {
        p.stops.iter().map(|s| (s.num, s.start, s.end)).collect()
    }

    #[test]
    fn nested_placeholders_keep_both_stops() {
        let p = parse("f(${1:a, ${2:b}})$0");
        assert_eq!(p.text, "f(a, b)");
        // $1 covers "a, b" (2..6), the nested $2 covers "b" (5..6).
        assert_eq!(spans(&p), [(1, 2, 6), (2, 5, 6), (0, 7, 7)]);
    }

    #[test]
    fn choices_insert_their_first_option() {
        let p = parse("${1|one,t\\,wo|} x");
        assert_eq!(p.text, "one x");
        assert_eq!(spans(&p), [(1, 0, 3)]);
    }

    #[test]
    fn escapes_and_malformed_constructs_are_literal() {
        assert_eq!(parse("a\\}b\\\\c\\n").text, "a}b\\c\\n");
        let p = parse("x ${1:open");
        assert_eq!(p.text, "x ${1:open");
        assert_eq!(p.stops, [] as [Stop; 0]);
        // The documented `${1:{}}` idiom: placeholder `{`, then a literal `}`.
        assert_eq!(parse("${1:{}}").text, "{}");
    }

    #[test]
    fn a_mirrored_number_is_navigated_once() {
        let p = parse("${1:x} = $1;$0");
        assert_eq!(p.text, "x = ;");
        assert_eq!(spans(&p), [(1, 0, 1), (0, 5, 5)]);
    }

    #[test]
    fn variables_are_literal_except_in_the_lsp_dialect() {
        assert_eq!(parse("echo $HOME ${HOME}").text, "echo $HOME ${HOME}");
        let p = parse_lsp("$TM_FILENAME|${TM_X:${1:dflt}}|${V/a/b/g}|${2}");
        assert_eq!(p.text, "|dflt||");
        assert_eq!(spans(&p), [(1, 1, 5), (2, 7, 7)]);
    }

    /// A fixed host for the T802 variable tests.
    fn fixed() -> std::collections::BTreeMap<String, String> {
        [
            ("TM_FILENAME", "main.rs"),
            ("TM_FILENAME_BASE", "main"),
            ("TM_SELECTED_TEXT", ""),
            ("TM_CURRENT_WORD", "hello_world"),
            ("CURRENT_YEAR", "2026"),
            ("LINE_COMMENT", "//"),
            ("PATH_LIKE", "a/b/c"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    fn vars(body: &str) -> Parsed {
        parse_with_variables(body, &fixed())
    }

    #[test]
    fn variables_resolve_in_every_simple_form() {
        assert_eq!(
            vars("$TM_FILENAME ${TM_FILENAME_BASE}").text,
            "main.rs main"
        );
        assert_eq!(vars("(c) $CURRENT_YEAR").text, "(c) 2026");
        // A value is literal text: a $1 inside a value is not a tabstop.
        let mut m = fixed();
        m.insert("CLIPBOARD".into(), "cost $1 ${2:x}".into());
        let p = parse_with_variables("[$CLIPBOARD]$0", &m);
        assert_eq!(p.text, "[cost $1 ${2:x}]");
        assert_eq!(spans(&p), [(0, 16, 16)]);
    }

    #[test]
    fn a_default_is_used_when_the_variable_is_unset_or_empty() {
        // Empty value: the default, with its tabstop.
        let p = vars("${TM_SELECTED_TEXT:${1:body}};");
        assert_eq!(p.text, "body;");
        assert_eq!(spans(&p), [(1, 0, 4)]);
        // A known variable the host has no value for is empty too.
        assert_eq!(vars("[${TM_DIRECTORY:none}]").text, "[none]");
        // Set: the value, and the default's stops are gone.
        let p = vars("${TM_FILENAME:${1:x}}");
        assert_eq!(p.text, "main.rs");
        assert_eq!(p.stops, [] as [Stop; 0]);
    }

    #[test]
    fn conditional_forms() {
        assert_eq!(
            vars("${TM_FILENAME:+yes}|${TM_SELECTED_TEXT:+yes}").text,
            "yes|"
        );
        assert_eq!(
            vars("${TM_FILENAME:-no}|${TM_SELECTED_TEXT:-no}").text,
            "main.rs|no"
        );
        assert_eq!(
            vars("${TM_FILENAME:?a:b}|${TM_SELECTED_TEXT:?a:b}").text,
            "a|b"
        );
        // Escapes inside the texts; a missing else branch is malformed.
        assert_eq!(vars("${TM_FILENAME:?x\\:y\\}:z}").text, "x:y}");
        assert_eq!(vars("${TM_FILENAME:?only}").text, "${TM_FILENAME:?only}");
    }

    #[test]
    fn transforms_apply_regex_and_format() {
        assert_eq!(
            vars("${TM_FILENAME/(.*)\\.rs/$1_test.rs/}").text,
            "main_test.rs"
        );
        assert_eq!(vars("${PATH_LIKE/\\//./g}").text, "a.b.c");
        assert_eq!(vars("${PATH_LIKE/\\//./}").text, "a.b/c");
        assert_eq!(vars("${TM_FILENAME/MAIN/X/i}").text, "X.rs");
        assert_eq!(vars("${TM_FILENAME/(.*)/${1:/upcase}/}").text, "MAIN.RS");
        assert_eq!(
            vars("${TM_FILENAME_BASE/(.*)/${1:/capitalize}/}").text,
            "Main"
        );
        assert_eq!(
            vars("${TM_CURRENT_WORD/(.*)/${1:/pascalcase}/}").text,
            "HelloWorld"
        );
        assert_eq!(
            vars("${TM_CURRENT_WORD/(.*)/${1:/camelcase}/}").text,
            "helloWorld"
        );
        assert_eq!(
            vars("${TM_CURRENT_WORD/(HELLO)/${1:/downcase}/i}").text,
            "hello_world"
        );
        // Conditional format groups.
        assert_eq!(
            vars("${TM_FILENAME/(main)|(other)/${1:+M}${2:?O:-}/}").text,
            "M-.rs"
        );
        assert_eq!(vars("${TM_FILENAME/(x)?main/${1:-none}/}").text, "none.rs");
        assert_eq!(vars("${TM_FILENAME/(x)?main/${1:none}/}").text, "none.rs");
        // An unknown variable transforms the empty string.
        assert_eq!(vars("[${NOPE/^$/empty/}]").text, "[empty]");
        // No match leaves the value; a bad regex or case is literal text.
        assert_eq!(vars("${TM_FILENAME/zzz/y/}").text, "main.rs");
        assert_eq!(vars("${TM_FILENAME/(/y/}").text, "${TM_FILENAME/(/y/}");
        // (The rest is read again, so the inner `${1:/nope}` is a tabstop.)
        let p = vars("${TM_FILENAME/(.*)/${1:/nope}/}");
        assert_eq!(p.text, "${TM_FILENAME/(.*)//nope/}");
    }

    #[test]
    fn unknown_variables_become_placeholders_named_after_them() {
        let p = vars("${1:a} $FOO $BAR ${FOO} $0");
        assert_eq!(p.text, "a FOO BAR FOO ");
        // Numbered after the highest tabstop, one per name, before $0.
        assert_eq!(spans(&p), [(1, 0, 1), (2, 2, 5), (3, 6, 9), (0, 14, 14)]);
        // An unknown with a default takes the default; an escape stays literal.
        assert_eq!(vars("${NOPE:d} \\$HOME").text, "d $HOME");
        // NoVariables: standard names are empty, others unknown.
        let p = parse_with_variables("[$TM_FILENAME][$X]", &NoVariables);
        assert_eq!(p.text, "[][X]");
        assert_eq!(spans(&p), [(1, 3, 4)]);
    }

    #[test]
    fn every_standard_variable_is_known() {
        assert_eq!(VARIABLES.len(), 34);
        assert!(VARIABLES.iter().all(|v| is_known_variable(v)));
        assert!(!is_known_variable("HOME"));
        let mut h = std::collections::HashMap::new();
        h.insert("X".to_string(), "1".to_string());
        assert_eq!(parse_with_variables("$X", &h).text, "1");
    }

    #[test]
    fn case_changes_follow_vs_code() {
        assert_eq!(change_case("foo-bar baz", Case::Pascal), "FooBarBaz");
        assert_eq!(change_case("Foo_bar", Case::Camel), "fooBar");
        assert_eq!(change_case("--", Case::Pascal), "--");
        assert_eq!(change_case("", Case::Capitalize), "");
    }

    #[test]
    fn deep_nesting_is_bounded() {
        let body = "${1:".repeat(10_000) + &"}".repeat(10_000);
        let p = parse(&body);
        assert!(p.text.len() < body.len(), "outer levels still parse");
    }

    #[test]
    fn a_tabstop_number_too_large_is_literal_text_not_a_capped_stop() {
        // 99999999999 does not fit a u32: the `$` is malformed, so it stays text.
        let p = parse("a $99999999999 b");
        assert_eq!(p.text, "a $99999999999 b");
        assert_eq!(p.stops.len(), 0);
        let p = parse("a ${99999999999:x} b");
        assert!(p.stops.is_empty(), "{:?}", p.stops);
    }

    #[test]
    fn transform_format_handles_escapes_conditionals_and_literal_dollars() {
        // Escapes inside format text and outside, `${1}` plain group,
        // `${1:?then:else}`, `${1:?missing_colon}`, literal `$`, unknown `\q`.
        assert!(parse_format(r"\$ \\ \/ \} \: \q $ ${1} ${1:?a\:b:c} ${1:fallback}").is_some());
        assert!(parse_format("${1:?no_colon}").is_none());
        assert!(parse_format("${1:/bogus}").is_none());
        assert!(parse_format("${1!bad}").is_none());
        // Choice escape (`\,`, `\|`) + `skip_to_brace` with `\}` and unterminated `{` + unknown syntax.
        let empty = std::collections::HashMap::new();
        assert_eq!(parse(r"${1|a\,b,c|}").text, "a,b");
        assert_eq!(parse(r"${1|a\|b,c|}").text, "a|b");
        assert_eq!(parse_lsp(r"${VAR}").text, "");
        assert_eq!(parse_lsp(r"${VAR/a/\}/g}").text, "");
        assert_eq!(parse_lsp(r"${VAR/unterminated").text, "${VAR/unterminated");
        assert_eq!(parse_lsp(r"${VAR!bad}").text, "${VAR!bad}");
        assert_eq!(parse_lsp(r"${1!bad}").text, "${1!bad}");
        assert_eq!(
            parse_with_variables(r"${TM_FILENAME!bad}", &empty).text,
            "${TM_FILENAME!bad}"
        );
    }
}

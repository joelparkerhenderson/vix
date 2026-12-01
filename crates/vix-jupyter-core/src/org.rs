//! The Org `#+RESULTS:` block that follows an evaluated `src` block.
//!
//! [`results_block`] formats a result the way Org does: `: ` lines for
//! short text, a `#+begin_example` block (with Org's comma escaping) for
//! [`MIN_LINES_FOR_BLOCK`] lines or more, and a `[[file:…]]` link for an
//! image. [`results_edit`] says where that block goes in a buffer: replacing
//! the existing results of the block, or inserted after `#+end_src` with
//! a blank line between, as Org writes it; [`results_append_edit`] adds
//! after them instead. [`apply`] performs an edit on a string.

/// Text with this many lines or more goes in an example block
/// (`org-babel-min-lines-for-block-output`).
pub const MIN_LINES_FOR_BLOCK: usize = 10;

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// A result to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultValue {
    /// Text output.
    Text(String),
    /// A link to a file, such as a saved image.
    File(String),
}

/// A line-range replacement: lines `start..end` (0-based, `end`
/// exclusive) become `text` (whole lines, each ending in `\n`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsEdit {
    /// First replaced line.
    pub start: usize,
    /// One past the last replaced line (`start` for a pure insertion).
    pub end: usize,
    /// The new lines.
    pub text: String,
}

/// Whether `line` would be mistaken for Org structure inside a block (a heading `*` or a `#+` keyword, ignoring leading blanks and any existing comma). Such lines get a leading comma, Org's own escape for block contents.
fn needs_escape(line: &str) -> bool {
    let rest = line.trim_start_matches([' ', '\t']).trim_start_matches(',');
    rest.starts_with('*') || rest.starts_with("#+")
}

/// The `#+RESULTS:` block for `value`, ending in a newline.
#[must_use]
pub fn results_block(value: &ResultValue) -> String {
    let mut out = String::from("#+RESULTS:\n");
    match value {
        ResultValue::File(path) => {
            out.push_str("[[file:");
            out.push_str(&path.replace(']', "%5D"));
            out.push_str("]]\n");
        }
        ResultValue::Text(text) => {
            let text = text.strip_suffix('\n').unwrap_or(text);
            if text.is_empty() {
                return out;
            }
            let lines: Vec<&str> = text.split('\n').collect();
            if lines.len() >= MIN_LINES_FOR_BLOCK {
                out.push_str("#+begin_example\n");
                for line in lines {
                    if needs_escape(line) {
                        out.push(',');
                    }
                    out.push_str(line);
                    out.push('\n');
                }
                out.push_str("#+end_example\n");
            } else {
                for line in lines {
                    if line.is_empty() {
                        out.push_str(":\n");
                    } else {
                        out.push_str(": ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
            }
        }
    }
    out
}

/// Whether `line` starts an Org results block (`#+RESULTS:` or `#+RESULTS[hash]:`), case-insensitively.
fn is_results_line(line: &str) -> bool {
    let t = line.trim_start().to_ascii_lowercase();
    t.starts_with("#+results:") || t.starts_with("#+results[")
}

/// The line range (`start..end`) of the results that belong to the `src`
/// block ending at line `end_src`, if there are any. Only blank lines may
/// separate `#+end_src` from `#+RESULTS:`.
#[must_use]
pub fn find_results(buffer: &str, end_src: usize) -> Option<(usize, usize)> {
    let lines: Vec<&str> = buffer.split('\n').collect();
    let after_src = add_or(end_src, 1, usize::MAX);
    // The first line after `#+end_src` that is not blank.
    let mut i = lines
        .iter()
        .enumerate()
        .skip(after_src)
        .find(|(_, l)| !l.trim().is_empty())
        .map_or(lines.len(), |(k, _)| k);
    if !lines.get(i).is_some_and(|l| is_results_line(l)) {
        return None;
    }
    let start = i;
    i = add_or(i, 1, usize::MAX);
    let Some(first) = lines.get(i).map(|l| l.trim_start().to_ascii_lowercase()) else {
        return Some((start, i.min(lines.len())));
    };
    if let Some(kind) = first.strip_prefix("#+begin_") {
        let kind = kind.split_whitespace().next().unwrap_or("").to_owned();
        let close = format!("#+end_{kind}");
        let closing = lines
            .iter()
            .enumerate()
            .skip(add_or(i, 1, usize::MAX))
            .find(|(_, l)| l.trim_start().to_ascii_lowercase().starts_with(&close));
        if let Some((j, _)) = closing {
            return Some((start, add_or(j, 1, usize::MAX)));
        }
        // Unclosed: take only the opening line rather than the rest of the file.
        return Some((start, add_or(i, 1, usize::MAX)));
    }
    if first.starts_with("[[") {
        return Some((start, add_or(i, 1, usize::MAX)));
    }
    while lines.get(i).is_some_and(|line| {
        let t = line.trim_start();
        t.starts_with(": ") || t == ":" || t.starts_with('|')
    }) {
        i = add_or(i, 1, usize::MAX);
    }
    Some((start, i))
}

/// The edit that writes `block` (from [`results_block`]) as the results of
/// the `src` block ending at line `end_src`, or removes them when `block` is
/// `None`.
#[must_use]
pub fn results_edit(buffer: &str, end_src: usize, block: Option<&str>) -> ResultsEdit {
    match (find_results(buffer, end_src), block) {
        (Some((start, end)), Some(block)) => ResultsEdit {
            start,
            end,
            text: block.to_owned(),
        },
        // Clearing also removes the blank lines Org put before the results.
        (Some((_, end)), None) => ResultsEdit {
            start: add_or(end_src, 1, usize::MAX),
            end,
            text: String::new(),
        },
        (None, Some(block)) => ResultsEdit {
            start: add_or(end_src, 1, usize::MAX),
            end: add_or(end_src, 1, usize::MAX),
            text: format!("\n{block}"),
        },
        (None, None) => ResultsEdit {
            start: add_or(end_src, 1, usize::MAX),
            end: add_or(end_src, 1, usize::MAX),
            text: String::new(),
        },
    }
}

/// The edit that adds `block` (from [`results_block`]) after the existing
/// results of the `src` block ending at line `end_src` (`:results append`):
/// its lines without the `#+RESULTS:` line go after the old ones. With no
/// results yet, it is the same as [`results_edit`].
#[must_use]
pub fn results_append_edit(buffer: &str, end_src: usize, block: &str) -> ResultsEdit {
    match find_results(buffer, end_src) {
        Some((_, end)) => {
            let body = block.split_once('\n').map_or("", |(_, rest)| rest);
            ResultsEdit {
                start: end,
                end,
                text: body.to_owned(),
            }
        }
        None => results_edit(buffer, end_src, Some(block)),
    }
}

/// Byte offset of the start of 0-based `line` in `buffer`; the buffer length when `line` is past the end.
fn line_offset(buffer: &str, line: usize) -> usize {
    let Some(before) = line.checked_sub(1) else {
        return 0;
    };
    buffer
        .match_indices('\n')
        .nth(before)
        .map_or(buffer.len(), |(i, _)| add_or(i, 1, usize::MAX))
}

/// `buffer` with `edit` applied.
#[must_use]
pub fn apply(buffer: &str, edit: &ResultsEdit) -> String {
    let start = line_offset(buffer, edit.start);
    let end = line_offset(buffer, edit.end).max(start);
    let mut out = String::new();
    out.push_str(buffer.get(..start).unwrap_or(""));
    if start == buffer.len()
        && !buffer.is_empty()
        && !buffer.ends_with('\n')
        && !edit.text.is_empty()
    {
        out.push('\n');
    }
    out.push_str(&edit.text);
    out.push_str(buffer.get(end..).unwrap_or(""));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "* Heading\n#+begin_src python\n1 + 1\n#+end_src\n\nAfter.\n";

    #[test]
    fn short_text_uses_colon_lines() {
        assert_eq!(
            results_block(&ResultValue::Text("2\n\nthree\n".into())),
            "#+RESULTS:\n: 2\n:\n: three\n"
        );
        assert_eq!(
            results_block(&ResultValue::Text(String::new())),
            "#+RESULTS:\n"
        );
    }

    #[test]
    fn long_text_uses_an_escaped_example_block() {
        let text: String = (0..10)
            .map(|i| {
                if i == 3 {
                    "* not a heading\n".to_owned()
                } else {
                    format!("{i}\n")
                }
            })
            .collect();
        let block = results_block(&ResultValue::Text(text));
        assert!(block.starts_with("#+RESULTS:\n#+begin_example\n0\n"));
        assert!(block.contains("\n,* not a heading\n"));
        assert!(block.ends_with("9\n#+end_example\n"));
    }

    #[test]
    fn file_link() {
        assert_eq!(
            results_block(&ResultValue::File("notes-images/ab.png".into())),
            "#+RESULTS:\n[[file:notes-images/ab.png]]\n"
        );
    }

    #[test]
    fn insert_then_replace_then_clear() {
        let first = results_block(&ResultValue::Text("2".into()));
        let edit = results_edit(SRC, 3, Some(&first));
        let once = apply(SRC, &edit);
        assert_eq!(
            once,
            "* Heading\n#+begin_src python\n1 + 1\n#+end_src\n\n#+RESULTS:\n: 2\n\nAfter.\n"
        );

        let second = results_block(&ResultValue::Text("3".into()));
        let twice = apply(&once, &results_edit(&once, 3, Some(&second)));
        assert_eq!(twice, once.replace(": 2", ": 3"));

        let cleared = apply(&twice, &results_edit(&twice, 3, None));
        assert_eq!(cleared, SRC);
    }

    #[test]
    fn replaces_an_example_block_whole() {
        let buf = "#+end_src\n\n#+RESULTS:\n#+begin_example\na\n\nb\n#+end_example\nkeep\n";
        let edit = results_edit(buf, 0, Some("#+RESULTS:\n: x\n"));
        assert_eq!(apply(buf, &edit), "#+end_src\n\n#+RESULTS:\n: x\nkeep\n");
    }

    #[test]
    fn does_not_steal_other_content() {
        let buf = "#+end_src\nText\n#+RESULTS:\n: old\n";
        assert_eq!(find_results(buf, 0), None);
        let buf = "#+end_src\n#+results[abc]:\n| 1 | 2 |\n| 3 | 4 |\nx\n";
        assert_eq!(find_results(buf, 0), Some((1, 4)));
    }

    #[test]
    fn append_after_existing_results() {
        let block = results_block(&ResultValue::Text("2".into()));
        let first = apply(SRC, &results_append_edit(SRC, 3, &block));
        assert_eq!(first, apply(SRC, &results_edit(SRC, 3, Some(&block))));
        let again = results_block(&ResultValue::Text("3".into()));
        let second = apply(&first, &results_append_edit(&first, 3, &again));
        assert_eq!(second, first.replace(": 2\n", ": 2\n: 3\n"));
    }

    #[test]
    fn insert_at_end_without_newline() {
        let buf = "#+begin_src sh\necho\n#+end_src";
        let out = apply(buf, &results_edit(buf, 2, Some("#+RESULTS:\n: hi\n")));
        assert_eq!(out, "#+begin_src sh\necho\n#+end_src\n\n#+RESULTS:\n: hi\n");
        assert_eq!(line_offset(buf, 0), 0);
    }
}

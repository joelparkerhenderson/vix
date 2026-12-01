//! Small pure text transforms used by Edit/Tools actions.
//!
//! Two shapes live here: whole-text transforms (`&str -> String`: line-ending
//! conversion, blank-line squeezing, ROT13, hard wrap) and cursor-relative
//! rewrites (`(&str, usize) -> Option<(String, usize)>`: increment number,
//! smart toggle, transpose characters/words/lines/sentences/paragraphs/
//! sections, wrap the paragraph at the cursor). The host applies the former via
//! `App::transform_selection_or_buffer` and the latter via
//! `App::rewrite_at_cursor`; everything here is unit-tested without a terminal.

/// Whitespace and final-newline cleanup (the text half of Code Cleanup).
pub mod cleanup;
pub mod symbol;

pub use symbol::{Symbol, symbol_in_line, symbols};

/// Convert all line endings to LF (`\n`), dropping any `\r`.
#[must_use]
pub fn to_lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Convert all line endings to CRLF (`\r\n`). Normalizes to LF first so mixed
/// input doesn't produce `\r\r\n`.
#[must_use]
pub fn to_crlf(text: &str) -> String {
    to_lf(text).replace('\n', "\r\n")
}

/// Collapse runs of two or more blank (empty or whitespace-only) lines into a
/// single empty line. A trailing newline is preserved.
#[must_use]
pub fn squeeze_blank_lines(text: &str) -> String {
    let had_trailing_newline = text.ends_with('\n');
    let mut out: Vec<&str> = Vec::new();
    let mut prev_blank = false;
    for line in text.split('\n') {
        let blank = line.trim().is_empty();
        if blank && prev_blank {
            continue;
        }
        out.push(line);
        prev_blank = blank;
    }
    let mut joined = out.join("\n");
    if had_trailing_newline && !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// ROT13: rotate ASCII letters by 13 (its own inverse); other chars unchanged.
#[must_use]
pub fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'a'..='z' => (b'a' + (c as u8 - b'a' + 13) % 26) as char,
            'A'..='Z' => (b'A' + (c as u8 - b'A' + 13) % 26) as char,
            _ => c,
        })
        .collect()
}

/// The first index in `from..end` whose char fails `keep`, or `end` when every
/// char passes. A bounded scan instead of a `while` loop with a counter, so no
/// change to the counter can loop forever.
fn scan_fwd(chars: &[char], from: usize, end: usize, keep: impl Fn(char) -> bool) -> usize {
    from + chars[from..end].iter().take_while(|&&c| keep(c)).count()
}

/// Scanning back from `from` down to `start`, the lowest index `i` such that
/// every char in `i..from` passes `keep`.
fn scan_back(chars: &[char], from: usize, start: usize, keep: impl Fn(char) -> bool) -> usize {
    from - chars[start..from]
        .iter()
        .rev()
        .take_while(|&&c| keep(c))
        .count()
}

/// Increment (or decrement, `delta = -1`) the integer at or immediately after the
/// cursor char offset `cursor` in `text`. Returns the rewritten text and the new
/// cursor offset (kept at the number's start), or `None` if no digit is found on
/// the cursor's line at/after the cursor. Handles an optional leading `-`.
#[must_use]
pub fn bump_number_at(text: &str, cursor: usize, delta: i64) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    // Search from the cursor to the end of the current line for a digit.
    let i = scan_fwd(&chars, cursor.min(n), n, |c| {
        c != '\n' && !c.is_ascii_digit()
    });
    if i >= n || chars[i] == '\n' {
        return None;
    }
    // Expand left over digits, then include a leading '-' if present.
    let mut start = scan_back(&chars, i, 0, |c| c.is_ascii_digit());
    if start > 0 && chars[start - 1] == '-' {
        start -= 1;
    }
    let end = scan_fwd(&chars, i, n, |c| c.is_ascii_digit());
    let token: String = chars[start..end].iter().collect();
    let value: i64 = token.parse().ok()?;
    let bumped = value.saturating_add(delta).to_string();
    let mut out: String = chars[..start].iter().collect();
    out.push_str(&bumped);
    out.extend(chars[end..].iter());
    Some((out, start))
}

/// Transpose the two characters around char offset `cursor` (Emacs `C-t`): swap
/// the char before the cursor with the one at it, advancing the cursor. At the
/// end of a line/buffer, swaps the last two characters. Never crosses newlines.
/// Returns the rewritten text and new cursor, or `None` if there is no pair.
#[must_use]
pub fn transpose_chars_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let mut chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    // The left index of the pair to swap.
    let i = if cursor >= 1 && cursor < n && chars[cursor] != '\n' {
        cursor - 1
    } else if cursor >= 2 {
        cursor - 2
    } else {
        return None;
    };
    if i + 1 >= n || chars[i] == '\n' || chars[i + 1] == '\n' {
        return None;
    }
    chars.swap(i, i + 1);
    Some((chars.iter().collect(), (i + 2).min(n)))
}

/// Transpose the word before the cursor with the word at/after it (Emacs `M-t`),
/// preserving the separator between them and leaving the cursor after the moved
/// pair. Returns `None` if two words can't be found.
#[must_use]
pub fn transpose_words_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // Start of the second word: the word containing the cursor, else the next one.
    let b = cursor.min(n);
    let b = if b < n && is_word(chars[b]) {
        scan_back(&chars, b, 0, is_word)
    } else {
        scan_fwd(&chars, b, n, |c| !is_word(c))
    };
    if b >= n {
        return None;
    }
    let b_end = scan_fwd(&chars, b, n, is_word);
    // The first word: the word ending before `b`.
    let a_end = scan_back(&chars, b, 0, |c| !is_word(c));
    let a = scan_back(&chars, a_end, 0, is_word);
    if a == a_end {
        return None; // no preceding word
    }
    let word1: String = chars[a..a_end].iter().collect();
    let sep: String = chars[a_end..b].iter().collect();
    let word2: String = chars[b..b_end].iter().collect();
    let mut out: String = chars[..a].iter().collect();
    out.push_str(&word2);
    out.push_str(&sep);
    out.push_str(&word1);
    out.extend(chars[b_end..].iter());
    let new_cursor = a + word2.chars().count() + sep.chars().count() + word1.chars().count();
    Some((out, new_cursor))
}

/// Whether `c` ends a sentence: `.`, `!` or `?`.
fn is_sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?')
}

/// Whether `c` may sit between a sentence end and the whitespace after it:
/// another end mark, or a closing quote or bracket.
fn is_sentence_closer(c: char) -> bool {
    is_sentence_end(c) || matches!(c, '"' | '\'' | ')' | ']' | '}')
}

/// Where a forward sentence scan stands after a character (T830): enough
/// to tell whether the next character starts a sentence, so the scan needs
/// neither the text behind it nor a decoded copy of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SentenceScan {
    /// Only whitespace so far: the next non-space char starts the first
    /// sentence.
    Leading,
    /// In a run of non-space chars that ends in something other than a
    /// closer.
    Plain,
    /// In a run of closers; `ended` when the run holds a sentence end.
    Closers {
        /// The run holds a `.`, `!` or `?`.
        ended: bool,
    },
    /// In whitespace after text; `ended` when a sentence ended just before
    /// it, so the next non-space char starts one.
    Space {
        /// A sentence ended just before this whitespace.
        ended: bool,
    },
}

impl SentenceScan {
    /// The state after `c`, and whether `c` starts a sentence.
    fn step(self, c: char) -> (Self, bool) {
        if c.is_whitespace() {
            let next = match self {
                Self::Leading => Self::Leading,
                Self::Plain => Self::Space { ended: false },
                Self::Closers { ended } | Self::Space { ended } => Self::Space { ended },
            };
            return (next, false);
        }
        let starts = matches!(self, Self::Leading | Self::Space { ended: true });
        let next = if is_sentence_closer(c) {
            let ended = matches!(self, Self::Closers { ended: true }) || is_sentence_end(c);
            Self::Closers { ended }
        } else {
            Self::Plain
        };
        (next, starts)
    }

    /// The state after the chars `before`, given nearest first. Reads back
    /// over trailing whitespace and the closers before it only.
    fn behind(before: impl IntoIterator<Item = char>) -> Self {
        let mut chars = before.into_iter();
        let mut spaced = false;
        let last = loop {
            match chars.next() {
                None => return Self::Leading,
                Some(c) if c.is_whitespace() => spaced = true,
                Some(c) => break c,
            }
        };
        let closer = is_sentence_closer(last);
        let ended = closer
            && (is_sentence_end(last)
                || chars
                    .take_while(|&c| is_sentence_closer(c))
                    .any(is_sentence_end));
        match (spaced, closer) {
            (true, _) => Self::Space { ended },
            (false, true) => Self::Closers { ended },
            (false, false) => Self::Plain,
        }
    }
}

/// Byte ranges of the first `cap` whole-word occurrences of `word` in the
/// text made of `chunks` (a rope's chunks, say), left to right, reading
/// the chunks once without joining them (T851).
///
/// A whole-word occurrence is not preceded or followed by a word char
/// (alphanumeric or `_`); after one, the search resumes at its end, after
/// a rejected match at the char after its start, as Highlight Word always
/// did. Empty `word` or `cap` of 0 finds nothing. Offsets are bytes into
/// the whole text; a caller holding a rope converts them with
/// `byte_to_char`.
///
/// # Examples
/// ```
/// let found = vix_textops::whole_word_matches(["foo bar fo", "o foobar foo"], "foo", 10);
/// assert_eq!(found, vec![(0, 3), (8, 11), (19, 22)]);
/// ```
#[must_use]
pub fn whole_word_matches<'a>(
    chunks: impl IntoIterator<Item = &'a str>,
    word: &str,
    cap: usize,
) -> Vec<(usize, usize)> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let Some(step) = word.chars().next().map(char::len_utf8) else {
        return out;
    };
    if cap == 0 {
        return out;
    }
    // `buf` holds the text from byte `base` on, of which only starts at or
    // after byte `next` are still to be decided; it keeps one char before
    // `next` so the char before a match is always in it.
    let mut buf = String::new();
    let mut base = 0usize;
    let mut next = 0usize;
    let mut chunks = chunks.into_iter().peekable();
    while let Some(chunk) = chunks.next() {
        buf.push_str(chunk);
        let last = chunks.peek().is_none();
        let mut from = floor_char_boundary(&buf, sub_or(next, base, 0));
        while let Some(k) = buf.get(from..).and_then(|rest| rest.find(word)) {
            let s = add_or(from, k, usize::MAX);
            let e = add_or(s, word.len(), usize::MAX);
            let abs = add_or(base, s, usize::MAX);
            if abs < next {
                from = s.checked_add(step).unwrap_or(buf.len());
                continue;
            }
            // The char after a match at the chunk's end comes with the next.
            if e == buf.len() && !last {
                break;
            }
            let before_ok = !buf
                .get(..s)
                .and_then(|b| b.chars().next_back())
                .is_some_and(is_word);
            let after_ok = !buf
                .get(e..)
                .and_then(|a| a.chars().next())
                .is_some_and(is_word);
            if before_ok && after_ok {
                out.push((abs, add_or(base, e, usize::MAX)));
                if out.len() >= cap {
                    return out;
                }
                from = e;
            } else {
                from = s.checked_add(step).unwrap_or(buf.len());
            }
            next = add_or(base, from, usize::MAX);
        }
        if last {
            break;
        }
        // Every start that leaves a char after the word is decided now.
        let decided = base.checked_add(sub_or(buf.len(), word.len(), 0));
        next = next.max(decided.unwrap_or(next));
        let keep_from = floor_char_boundary(&buf, sub_or(next, base, 0));
        let keep = buf
            .get(..keep_from)
            .and_then(|b| b.char_indices().next_back())
            .map_or(0, |(i, _)| i);
        buf.drain(..keep);
        base = base.checked_add(keep).unwrap_or(base);
    }
    out
}

/// `a - b`, or the declared `fallback` when it would go below zero. In
/// [`whole_word_matches`] every use has `a >= b` (the decided offset never
/// falls behind the buffer's base; a boundary search above byte 0), so the
/// fallback of 0 is never taken. A parameter, so each call names it;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit: byte
/// offsets into one text, which fit in `usize` (see [`sub_or`] for why the
/// fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// The largest char boundary of `s` at or below byte `i` (its length
/// when `i` is past it).
fn floor_char_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        // Byte 0 is always a boundary, so `i` is above 0 here.
        i = sub_or(i, 1, 0);
    }
    i
}

/// Char offsets where each sentence begins: the first non-space char, then the
/// first non-space char after any `.`/`!`/`?` (plus trailing quotes/brackets)
/// followed by whitespace. Shared by the Go → Sentence navigation and
/// [`transpose_sentences_at`], so both agree on where a sentence starts.
/// [`sentence_start_from`] and [`sentence_start_before`] find one start
/// near an offset without scanning the whole text.
#[must_use]
pub fn sentence_starts(text: &str) -> Vec<usize> {
    // A byte scan from one sentence end to the next: the marks and closers
    // are ASCII, so only the whitespace after them needs decoding, and the
    // char offset of each start is the count of non-continuation bytes
    // since the previous one (T830; no decoded copy of the text).
    let mut starts = Vec::new();
    let Some((first, _)) = text.char_indices().find(|&(_, c)| !c.is_whitespace()) else {
        return starts;
    };
    let bytes = text.as_bytes();
    let count_chars = |from: usize, to: usize| {
        bytes
            .get(from..to)
            .map_or(0, |b| b.iter().filter(|&&b| b & 0xC0 != 0x80).count())
    };
    // `pos` is a byte offset on a char boundary and `index` its char offset.
    let mut index = count_chars(0, first);
    let mut pos = first;
    starts.push(index);
    while let Some(rest) = bytes.get(pos..) {
        let Some(k) = rest.iter().position(|&b| matches!(b, b'.' | b'!' | b'?')) else {
            break;
        };
        // Past the mark and every closer after it (all one byte each).
        let mark_end = add_or(add_or(pos, k, usize::MAX), 1, usize::MAX);
        let closers = bytes.get(mark_end..).map_or(0, |b| {
            b.iter()
                .take_while(|&&b| is_sentence_closer(char::from(b)))
                .count()
        });
        let after = add_or(mark_end, closers, usize::MAX);
        let space: usize = text.get(after..).map_or(0, |s| {
            s.chars()
                .take_while(|c| c.is_whitespace())
                .map(char::len_utf8)
                .sum()
        });
        let next = add_or(after, space, usize::MAX);
        if next >= text.len() {
            break;
        }
        index = add_or(index, count_chars(pos, next), usize::MAX);
        pos = next;
        if space > 0 {
            starts.push(index);
        }
    }
    starts
}

/// The first sentence start (as [`sentence_starts`] defines it) at or after
/// char offset `at`, reading only as far as it needs (T830).
///
/// `before` is the text before `at`, nearest char first (offsets `at - 1`,
/// `at - 2`, …); only the whitespace and closing marks just before `at` are
/// read from it. `from` is the text from `at` on, in order; it is read up
/// to the start found. `None` when no sentence starts at or after `at`.
#[must_use]
pub fn sentence_start_from(
    before: impl IntoIterator<Item = char>,
    from: impl IntoIterator<Item = char>,
    at: usize,
) -> Option<usize> {
    let mut state = SentenceScan::behind(before);
    for (k, c) in from.into_iter().enumerate() {
        let (next, starts) = state.step(c);
        if starts {
            return at.checked_add(k);
        }
        state = next;
    }
    None
}

/// The last sentence start (as [`sentence_starts`] defines it) before char
/// offset `at`, reading back only as far as it needs (T830).
///
/// `before` is the text before `at`, nearest char first (offsets `at - 1`,
/// `at - 2`, …, `0`), and must hold exactly `at` chars. `None` when no
/// sentence starts before `at`.
#[must_use]
pub fn sentence_start_before(before: impl IntoIterator<Item = char>, at: usize) -> Option<usize> {
    /// What the backward scan has seen, nearest first.
    enum Back {
        /// Nothing yet.
        Nothing,
        /// A run of non-space chars whose lowest offset so far is this.
        Run(usize),
        /// Whitespace, after (in text order: before) the non-space char at
        /// this offset, which starts a sentence if a sentence end precedes
        /// the whitespace.
        Space(Option<usize>),
        /// Closers with no sentence end yet, before whitespace that follows
        /// this candidate start.
        Closers(usize),
    }
    let mut state = Back::Nothing;
    for (k, c) in before.into_iter().enumerate() {
        let i = at.checked_sub(k)?.checked_sub(1)?;
        let space = c.is_whitespace();
        state = match state {
            Back::Nothing if space => Back::Space(None),
            Back::Run(low) if space => Back::Space(Some(low)),
            Back::Space(candidate) if space => Back::Space(candidate),
            Back::Space(Some(s)) | Back::Closers(s) if is_sentence_closer(c) => {
                if is_sentence_end(c) {
                    return Some(s);
                }
                Back::Closers(s)
            }
            Back::Closers(_) if space => Back::Space(Some(i.checked_add(1)?)),
            Back::Nothing | Back::Run(_) | Back::Space(_) | Back::Closers(_) => Back::Run(i),
        };
    }
    match state {
        Back::Nothing => None,
        // The scan reached the text's start: the lowest non-space char read
        // is its first, which always starts a sentence.
        Back::Run(low) => Some(low),
        Back::Space(candidate) => candidate,
        Back::Closers(_) => Some(0),
    }
}

/// Swap the two units around `cursor`, keeping the text between them (the
/// separator) in place. `units` are sorted, non-overlapping `(start, end)` char
/// ranges; the pair is the unit holding the cursor and its predecessor, or the
/// last two when the cursor sits past every unit. Returns the rewritten text
/// and the cursor just after the swapped pair, or `None` when there is no pair.
fn transpose_units_at(
    text: &str,
    cursor: usize,
    units: &[(usize, usize)],
) -> Option<(String, usize)> {
    let i = units
        .iter()
        .position(|&(s, e)| cursor >= s && cursor <= e)
        .or_else(|| units.iter().position(|&(s, _)| s > cursor))
        .unwrap_or(units.len().saturating_sub(1));
    if i == 0 {
        return None;
    }
    let (a, a_end) = units[i - 1];
    let (b, b_end) = units[i];
    let chars: Vec<char> = text.chars().collect();
    let first: String = chars[a..a_end].iter().collect();
    let sep: String = chars[a_end..b].iter().collect();
    let second: String = chars[b..b_end].iter().collect();
    let mut out: String = chars[..a].iter().collect();
    out.push_str(&second);
    out.push_str(&sep);
    out.push_str(&first);
    out.extend(chars[b_end..].iter());
    Some((out, b_end))
}

/// The `(start, end)` char range of every line's content, the newline
/// excluded. A trailing newline does not add an empty final line. Public for
/// `vix-modal`'s line-based motions (`j`/`k`/`0`/`^`/`$`/`gg`/`G`), which need
/// the same line boundaries the transpose commands already use.
#[must_use]
pub fn line_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' {
            ranges.push((start, i));
            start = i + 1;
        }
    }
    if start < chars.len() || ranges.is_empty() {
        ranges.push((start, chars.len()));
    }
    ranges
}

/// Whether the char range `r` is blank (empty or whitespace-only).
fn range_is_blank(chars: &[char], r: (usize, usize)) -> bool {
    chars[r.0..r.1].iter().all(|c| c.is_whitespace())
}

/// Group consecutive lines into units, starting a new unit after every line for
/// which `is_break` holds; break lines and blank edges are left out of the units
/// (so they stay put as separators when two units are swapped).
fn line_group_units(
    chars: &[char],
    rows: &[(usize, usize)],
    is_break: impl Fn(usize) -> bool,
) -> Vec<(usize, usize)> {
    let mut units: Vec<(usize, usize)> = Vec::new();
    let mut group: Vec<(usize, usize)> = Vec::new();
    let flush = |group: &mut Vec<(usize, usize)>, units: &mut Vec<(usize, usize)>| {
        while group.last().is_some_and(|&r| range_is_blank(chars, r)) {
            group.pop();
        }
        while group.first().is_some_and(|&r| range_is_blank(chars, r)) {
            group.remove(0);
        }
        if let (Some(first), Some(last)) = (group.first(), group.last()) {
            units.push((first.0, last.1));
        }
        group.clear();
    };
    for (row, &range) in rows.iter().enumerate() {
        if is_break(row) {
            flush(&mut group, &mut units);
        } else {
            group.push(range);
        }
    }
    flush(&mut group, &mut units);
    units
}

/// Transpose the line before the cursor's line with the cursor's line (Emacs
/// `C-x C-t`), preserving the newline between them and leaving the cursor at the
/// end of the pair. `None` on the first line of the buffer.
#[must_use]
pub fn transpose_lines_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = line_ranges(&chars);
    transpose_units_at(text, cursor, &units)
}

/// The `(start, end)` char range of every sentence, trailing whitespace
/// excluded. Sentences begin where [`sentence_starts`] says they do, so the
/// transpose and delete commands agree with the Go → Sentence navigation.
/// Public for `vix-modal`'s `(`/`)` sentence motions
/// (`crates/vix-modal/spec/index.md`).
#[must_use]
pub fn sentence_units(text: &str, chars: &[char]) -> Vec<(usize, usize)> {
    let starts = sentence_starts(text);
    starts
        .iter()
        .enumerate()
        .map(|(i, &start)| {
            let end = starts.get(i + 1).copied().unwrap_or(chars.len());
            (start, scan_back(chars, end, start, char::is_whitespace))
        })
        .collect()
}

/// The `(start, end)` char range of every paragraph: a run of non-blank lines,
/// as in the Go → Paragraph navigation. Public for `vix-modal`'s `{`/`}`
/// paragraph motions (`crates/vix-modal/spec/index.md`).
#[must_use]
pub fn paragraph_units(chars: &[char]) -> Vec<(usize, usize)> {
    let rows = line_ranges(chars);
    line_group_units(chars, &rows, |row| range_is_blank(chars, rows[row]))
}

/// The `(start, end)` char range of every section: a run of lines delimited by
/// two or more blank lines, as in the Go → Section navigation.
fn section_units(chars: &[char]) -> Vec<(usize, usize)> {
    let rows = line_ranges(chars);
    let blank = |row: usize| range_is_blank(chars, rows[row]);
    line_group_units(chars, &rows, |row| {
        blank(row) && ((row > 0 && blank(row - 1)) || (row + 1 < rows.len() && blank(row + 1)))
    })
}

/// Transpose the sentence before the cursor with the sentence at/after it
/// (Emacs `M-x transpose-sentences`), preserving the whitespace between them.
/// Sentences are split as in the Go → Sentence navigation
/// ([`sentence_starts`]). `None` when there is no pair.
#[must_use]
pub fn transpose_sentences_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = sentence_units(text, &chars);
    transpose_units_at(text, cursor, &units)
}

/// Transpose the paragraph before the cursor with the paragraph at/after it
/// (Emacs `M-x transpose-paragraphs`), preserving the blank lines between them.
/// Paragraphs are runs of non-blank lines, as in the Go → Paragraph navigation.
/// `None` when there is no pair.
#[must_use]
pub fn transpose_paragraphs_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = paragraph_units(&chars);
    transpose_units_at(text, cursor, &units)
}

/// Transpose the section before the cursor with the section at/after it,
/// preserving the break between them. Sections are delimited by a run of two or
/// more blank lines, as in the Go → Section navigation. `None` when there is no
/// pair.
#[must_use]
pub fn transpose_sections_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = section_units(&chars);
    transpose_units_at(text, cursor, &units)
}

/// The `(start, end)` char range of every word: a run of alphanumeric or `_`
/// characters, as used by the word motions. Public for `vix-modal`'s
/// `w`/`b`/`e` word motions (`crates/vix-modal/spec/index.md`) — same
/// lowercase-only `word` definition the spec's v1 explicitly picks (no `WORD`
/// distinction), so punctuation is a separator, not its own word, unlike real
/// Vim's `word`; documented there as a deliberate v1 scope decision.
#[must_use]
pub fn word_units(chars: &[char]) -> Vec<(usize, usize)> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut units = Vec::new();
    let mut start = None;
    for (i, &c) in chars.iter().enumerate() {
        match (is_word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                units.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        units.push((s, chars.len()));
    }
    units
}

/// Delete the unit holding `cursor` — or the next one, when the cursor sits
/// between units — together with the separator that follows it, so the
/// surrounding text closes up. The separator before the unit is taken instead
/// when nothing follows (the last unit, or a line break `keep_lines` protects).
/// `keep_lines` bars the separator from crossing a newline, so deleting a word
/// or a sentence never joins two lines; line-based units (paragraphs, sections)
/// pass `false` and swallow the blank lines between them. `units` are sorted,
/// non-overlapping `(start, end)` char ranges. Returns the rewritten text and
/// the cursor at the hole left behind, or `None` when there is no unit.
fn delete_unit_at(
    text: &str,
    cursor: usize,
    units: &[(usize, usize)],
    keep_lines: bool,
) -> Option<(String, usize)> {
    let i = units
        .iter()
        .position(|&(s, e)| cursor >= s && cursor <= e)
        .or_else(|| units.iter().position(|&(s, _)| s > cursor))
        .unwrap_or(units.len().saturating_sub(1));
    let &(start, end) = units.get(i)?;
    let chars: Vec<char> = text.chars().collect();
    let separator = |c: char| c.is_whitespace() && !(keep_lines && c == '\n');
    let mut from = start;
    let mut to = end;
    if let Some(&(next, _)) = units.get(i + 1) {
        to = scan_fwd(&chars, to, next, separator);
    }
    if to == end {
        let prev_end = if i == 0 { 0 } else { units[i - 1].1 };
        from = scan_back(&chars, from, prev_end, separator);
    }
    if from == start && to == end {
        // A lone unit: take whatever whitespace trails it.
        to = scan_fwd(&chars, to, chars.len(), separator);
    }
    let mut out: String = chars[..from].iter().collect();
    out.extend(chars[to..].iter());
    Some((out, from))
}

/// Delete the character at char offset `cursor` (Emacs `C-d`), leaving the
/// cursor where it was. `None` at the end of the buffer, where there is nothing
/// to delete.
#[must_use]
pub fn delete_char_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if cursor >= chars.len() {
        return None;
    }
    let mut out: String = chars[..cursor].iter().collect();
    out.extend(chars[cursor + 1..].iter());
    Some((out, cursor))
}

/// Delete the word at the cursor (or the next one, when the cursor is between
/// words) along with the spacing after it, staying on the line. `None` when the
/// text holds no word.
#[must_use]
pub fn delete_word_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = word_units(&chars);
    delete_unit_at(text, cursor, &units, true)
}

/// Delete the sentence at the cursor along with the spacing after it, staying on
/// the line. Sentences are split as in the Go → Sentence navigation
/// ([`sentence_starts`]). `None` when the text holds no sentence.
#[must_use]
pub fn delete_sentence_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = sentence_units(text, &chars);
    delete_unit_at(text, cursor, &units, true)
}

/// Delete the paragraph at the cursor (a run of non-blank lines) along with the
/// blank lines that separate it from the next one. `None` when the text holds no
/// paragraph.
#[must_use]
pub fn delete_paragraph_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = paragraph_units(&chars);
    delete_unit_at(text, cursor, &units, false)
}

/// Delete the section at the cursor (lines delimited by two or more blank lines)
/// along with the break that separates it from the next one. `None` when the
/// text holds no section.
#[must_use]
pub fn delete_section_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let units = section_units(&chars);
    delete_unit_at(text, cursor, &units, false)
}

/// Line leaders a wrapped chunk may repeat on every line (comment and quote
/// markers). Longest first, so `///` wins over `//`. Bullet markers are handled
/// separately (see [`bullet_len`]) because each bullet is its own chunk.
const WRAP_MARKERS: &[&str] = &["///", "//", "#", "--", ";;", ";", ">"];

/// Length in chars of the list bullet starting `line` (after its indentation) —
/// `-`, `*`, `+`, `1.`, `1)` — including the whitespace after it, or `None` when
/// the line does not start a list item.
fn bullet_len(line: &str) -> Option<usize> {
    let body = line.trim_start();
    let marker = if body.starts_with(['-', '*', '+']) {
        1
    } else {
        let digits = body.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || !matches!(body.chars().nth(digits), Some('.' | ')')) {
            return None;
        }
        digits + 1
    };
    let spaces = body.chars().skip(marker).take_while(|c| *c == ' ').count();
    if spaces == 0 {
        return None;
    }
    Some(marker + spaces)
}

/// The prefix repeated on every wrapped line of a chunk, plus the marker it was
/// built from (stripped from each line's words). Falls back to the first line's
/// indentation when the lines share no marker.
fn fill_prefix(lines: &[&str]) -> (String, Option<&'static str>) {
    let first = lines[0];
    let indent: String = first.chars().take_while(|c| c.is_whitespace()).collect();
    let rest = &first[indent.len()..];
    for marker in WRAP_MARKERS {
        if let Some(after) = rest.strip_prefix(marker)
            && lines.iter().all(|l| l.trim_start().starts_with(marker))
        {
            let spaces: String = after.chars().take_while(|c| *c == ' ').collect();
            return (format!("{indent}{marker}{spaces}"), Some(marker));
        }
    }
    (indent, None)
}

/// Greedily fill `lines` (one chunk: no blank lines, one list item at most) into
/// lines of at most `width` chars, repeating the chunk's prefix. A word longer
/// than the width still gets its own line rather than being split.
fn wrap_chunk(lines: &[&str], width: usize) -> Vec<String> {
    let bullet = bullet_len(lines[0]);
    let (prefix, marker) = match bullet {
        Some(_) => (String::new(), None),
        None => fill_prefix(lines),
    };
    let mut words: Vec<&str> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut body = line.trim_start();
        if let Some(m) = marker {
            body = body.strip_prefix(m).unwrap_or(body);
        }
        if i == 0
            && let Some(len) = bullet
        {
            body = &body[body
                .char_indices()
                .nth(len)
                .map_or(body.len(), |(byte, _)| byte)..];
        }
        words.extend(body.split_whitespace());
    }
    if words.is_empty() {
        return lines.iter().map(|l| (*l).to_string()).collect();
    }
    // A list item keeps its bullet on the first line and hangs the rest under it.
    let indent: String = lines[0].chars().take_while(|c| c.is_whitespace()).collect();
    let (first_prefix, cont_prefix) = match bullet {
        Some(len) => {
            let head: String = lines[0].trim_start().chars().take(len).collect();
            let hang = " ".repeat(indent.chars().count() + len);
            (format!("{indent}{head}"), hang)
        }
        None => (prefix.clone(), prefix),
    };
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in words {
        let lead = if out.is_empty() {
            &first_prefix
        } else {
            &cont_prefix
        };
        let room = lead.chars().count() + cur.chars().count() + 1 + word.chars().count() <= width;
        if cur.is_empty() {
            cur.push_str(word);
        } else if room {
            cur.push(' ');
            cur.push_str(word);
        } else {
            out.push(format!("{lead}{cur}"));
            cur = word.to_string();
        }
    }
    let lead = if out.is_empty() {
        &first_prefix
    } else {
        &cont_prefix
    };
    out.push(format!("{lead}{cur}"));
    out
}

/// Hard-wrap (fill) `text` to at most `width` chars per line. Blank lines and
/// list items separate chunks, and each chunk is refilled on its own: its words
/// are re-flowed greedily, keeping the chunk's indentation, any comment/quote
/// marker shared by every line, and a hanging indent under a list bullet.
/// Widths count chars, not terminal columns.
#[must_use]
pub fn wrap(text: &str, width: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut chunk: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let blank = line.trim().is_empty();
        if (blank || bullet_len(line).is_some()) && !chunk.is_empty() {
            out.extend(wrap_chunk(&chunk, width));
            chunk.clear();
        }
        if blank {
            out.push(line.to_string());
        } else {
            chunk.push(line);
        }
    }
    if !chunk.is_empty() {
        out.extend(wrap_chunk(&chunk, width));
    }
    out.join("\n")
}

/// Hard-wrap the paragraph around the cursor (the run of non-blank lines holding
/// it) to `width` chars, leaving the cursor at the end of the rewritten
/// paragraph. `None` when the cursor is not in a paragraph or the paragraph is
/// already wrapped.
#[must_use]
pub fn wrap_paragraph_at(text: &str, cursor: usize, width: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let rows = line_ranges(&chars);
    let units = line_group_units(&chars, &rows, |row| range_is_blank(&chars, rows[row]));
    let &(start, end) = units
        .iter()
        .find(|&&(s, e)| cursor >= s && cursor <= e)
        .or_else(|| units.iter().find(|&&(s, _)| s > cursor))?;
    let filled = wrap(&chars[start..end].iter().collect::<String>(), width);
    if filled == chars[start..end].iter().collect::<String>() {
        return None;
    }
    let mut out: String = chars[..start].iter().collect();
    out.push_str(&filled);
    out.extend(chars[end..].iter());
    Some((out, start + filled.chars().count()))
}

/// Opposite-value pairs for [`smart_toggle_at`]. Word pairs are matched
/// whole-word and case-preserved; symbol pairs are matched literally.
const TOGGLE_WORDS: &[(&str, &str)] = &[
    ("true", "false"),
    ("yes", "no"),
    ("on", "off"),
    ("enable", "disable"),
    ("enabled", "disabled"),
    ("left", "right"),
    ("up", "down"),
    ("min", "max"),
    ("and", "or"),
];
/// Symbol pairs that `smart_toggle_at` flips in either direction (`&&` <-> `||`, `==` <-> `!=`, ...).
///
/// Entries are tried in order and two-character operators come before their
/// one-character prefixes, so `<=` is matched as `<=` rather than as `<`.
const TOGGLE_SYMBOLS: &[(&str, &str)] = &[
    ("&&", "||"),
    ("==", "!="),
    ("<=", ">="),
    ("<", ">"),
    ("++", "--"),
];

/// Toggle the boolean-ish token at char offset `cursor` to its opposite: word
/// pairs (`true`/`false`, `yes`/`no`, …) matched as whole words with case
/// preserved, or symbol pairs (`&&`/`||`, `==`/`!=`, …) at/around the cursor.
/// Returns the rewritten text and the cursor's new offset, or `None` if nothing
/// togglable is under the cursor.
#[must_use]
pub fn smart_toggle_at(text: &str, cursor: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    // Word pairs: find the identifier span covering the cursor (or just before it).
    let s = scan_back(&chars, cursor.min(n), 0, is_word);
    let e = scan_fwd(&chars, s, n, is_word);
    if s < e {
        let word: String = chars[s..e].iter().collect();
        let lower = word.to_ascii_lowercase();
        for (a, b) in TOGGLE_WORDS {
            let to = if lower == *a {
                Some(*b)
            } else if lower == *b {
                Some(*a)
            } else {
                None
            };
            if let Some(to) = to {
                let replacement = match_case(&word, to);
                let mut out: String = chars[..s].iter().collect();
                out.push_str(&replacement);
                out.extend(chars[e..].iter());
                return Some((out, s));
            }
        }
    }

    // Symbol pairs: try each starting at, or one char before, the cursor.
    for (a, b) in TOGGLE_SYMBOLS {
        for start in [cursor, cursor.saturating_sub(1)] {
            for (from, to) in [(*a, *b), (*b, *a)] {
                let flen = from.chars().count();
                if start + flen <= n
                    && chars[start..start + flen].iter().collect::<String>() == from
                {
                    let mut out: String = chars[..start].iter().collect();
                    out.push_str(to);
                    out.extend(chars[start + flen..].iter());
                    return Some((out, start));
                }
            }
        }
    }
    None
}

/// Recase `replacement` to match `sample`: all-upper, Titlecase, else lowercase.
fn match_case(sample: &str, replacement: &str) -> String {
    if sample
        .chars()
        .all(|c| c.is_uppercase() || !c.is_alphabetic())
        && sample.chars().any(char::is_uppercase)
    {
        replacement.to_ascii_uppercase()
    } else if sample.chars().next().is_some_and(char::is_uppercase) {
        let mut c = replacement.chars();
        c.next()
            .map_or_default(|f| f.to_ascii_uppercase().to_string() + c.as_str())
    } else {
        replacement.to_string()
    }
}

/// The 0-based char column of `tag` in `line` when it appears as a whole word
/// (bounded by non-word characters), or `None`. Used by the TODO/FIXME finder.
#[must_use]
pub fn tag_column(line: &str, tag: &str) -> Option<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    for (col, (byte_idx, _)) in line.char_indices().enumerate() {
        if line[byte_idx..].starts_with(tag) {
            let before_ok = line[..byte_idx]
                .chars()
                .next_back()
                .is_none_or(|c| !is_word(c));
            let after_ok = line[byte_idx + tag.len()..]
                .chars()
                .next()
                .is_none_or(|c| !is_word(c));
            if before_ok && after_ok {
                return Some(col);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Highlight Word's search as it was before T851, on a copy of the
    /// whole text as chars: char ranges of the first `cap` whole-word
    /// occurrences.
    fn old_word_marks(text: &str, word: &str, cap: usize) -> Vec<(usize, usize)> {
        let chars: Vec<char> = text.chars().collect();
        let wlen = word.chars().count();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut marks = Vec::new();
        let mut i = 0;
        while i + wlen <= chars.len() {
            if chars[i..i + wlen].iter().copied().eq(word.chars())
                && (i == 0 || !is_word(chars[i - 1]))
                && !chars.get(i + wlen).copied().is_some_and(is_word)
            {
                marks.push((i, i + wlen));
                i += wlen;
                if marks.len() >= cap {
                    break;
                }
            } else {
                i += 1;
            }
        }
        marks
    }

    /// [`whole_word_matches`] over `text` cut into chunks at the char
    /// offsets `cuts`, as char ranges.
    fn chunked_word_marks(
        text: &str,
        cuts: &[usize],
        word: &str,
        cap: usize,
    ) -> Vec<(usize, usize)> {
        let bytes_at: Vec<usize> = text
            .char_indices()
            .map(|(b, _)| b)
            .chain([text.len()])
            .collect();
        let mut points: Vec<usize> = cuts.iter().map(|&c| bytes_at[c % bytes_at.len()]).collect();
        points.extend([0, text.len()]);
        points.sort_unstable();
        points.dedup();
        let chunks: Vec<&str> = points.windows(2).map(|w| &text[w[0]..w[1]]).collect();
        let to_char = |b: usize| bytes_at.iter().position(|&x| x == b).unwrap();
        whole_word_matches(chunks, word, cap)
            .into_iter()
            .map(|(s, e)| (to_char(s), to_char(e)))
            .collect()
    }

    #[test]
    fn whole_word_matches_agree_with_the_old_char_scan_on_a_table() {
        for (text, word) in [
            ("foo bar foo foobar foo", "foo"),
            ("", "a"),
            ("a", "a"),
            ("aaa aa a", "aa"),
            ("ab ab_ab ab", "ab"),
            ("日本 日本語 日本", "日本"),
            ("é é_é é", "é"),
        ] {
            let n = text.chars().count();
            for cut in 0..=n {
                for cap in [1, 2, 500] {
                    assert_eq!(
                        chunked_word_marks(text, &[cut, cut + 1, cut + 3], word, cap),
                        old_word_marks(text, word, cap),
                        "{word:?} in {text:?} cut at {cut}, cap {cap}"
                    );
                }
            }
        }
    }

    #[test]
    fn whole_word_matches_find_nothing_for_an_empty_word_or_cap() {
        assert_eq!(whole_word_matches(["x y"], "", 5), Vec::new());
        assert_eq!(whole_word_matches(["x y"], "x", 0), Vec::new());
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]
        #[test]
        fn whole_word_matches_agree_with_the_old_char_scan(
            chars in proptest::collection::vec(
                proptest::sample::select(vec!['a', 'a', 'b', '_', 'é', '日', ' ', '\n', '.', '1']),
                0..80,
            ),
            word in proptest::sample::select(vec!["a", "ab", "aa", "é", "a_é", "日a", "ba1"]),
            cuts in proptest::collection::vec(0usize..100, 0..12),
            cap in 1usize..6,
        ) {
            let text: String = chars.into_iter().collect();
            prop_assert_eq!(
                chunked_word_marks(&text, &cuts, word, cap),
                old_word_marks(&text, word, cap)
            );
        }
    }

    #[test]
    fn bump_number_increments_and_decrements() {
        // Cursor before the digits: increments in place, cursor at the number start.
        let (out, pos) = bump_number_at("x = 41;", 0, 1).unwrap();
        assert_eq!(out, "x = 42;");
        assert_eq!(pos, 4);
        // Decrement, cursor sitting on a digit.
        assert_eq!(bump_number_at("v9", 1, -1).unwrap().0, "v8");
        // Negative numbers: the leading '-' is part of the token.
        assert_eq!(bump_number_at("-1", 0, -1).unwrap().0, "-2");
        // No digit on the cursor's line → None.
        assert!(bump_number_at("no digits here", 0, 1).is_none());
        // A digit only on a later line is not reached from this line.
        assert!(bump_number_at("abc\n5", 0, 1).is_none());
    }

    #[test]
    fn transpose_chars_swaps_around_the_cursor() {
        // Cursor between 'a' and 'b' (offset 1): swap → "ba", cursor advances to 2.
        assert_eq!(transpose_chars_at("ab", 1), Some(("ba".to_string(), 2)));
        // At end of buffer: swap the last two.
        assert_eq!(transpose_chars_at("abc", 3), Some(("acb".to_string(), 3)));
        // No pair at the very start.
        assert!(transpose_chars_at("ab", 0).is_none());
        // Never across a newline.
        assert!(transpose_chars_at("a\nb", 1).is_none());
    }

    #[test]
    fn transpose_words_swaps_neighboring_words() {
        assert_eq!(transpose_words_at("foo bar", 5).unwrap().0, "bar foo");
        // Punctuation separator is preserved.
        assert_eq!(
            transpose_words_at("alpha, beta", 8).unwrap().0,
            "beta, alpha"
        );
        // Only one word → nothing to do.
        assert!(transpose_words_at("solo", 0).is_none());
    }

    #[test]
    fn sentence_starts_splits_on_terminators() {
        // Two sentences, then one after a newline; abbreviations without a
        // following space do not split.
        let text = "One. Two! Three?\nFour";
        assert_eq!(sentence_starts(text), vec![0, 5, 10, 17]);
        assert_eq!(sentence_starts("pi is 3.14 today"), vec![0]);
    }

    #[test]
    fn transpose_lines_swaps_with_the_line_above() {
        assert_eq!(transpose_lines_at("a\nb\nc", 2).unwrap().0, "b\na\nc");
        // Cursor past the last line: the last two swap.
        assert_eq!(transpose_lines_at("a\nb\n", 4).unwrap().0, "b\na\n");
        // Nothing above the first line.
        assert!(transpose_lines_at("a\nb", 0).is_none());
        assert!(transpose_lines_at("solo", 2).is_none());
    }

    #[test]
    fn transpose_sentences_swaps_around_the_cursor() {
        let (out, pos) = transpose_sentences_at("One. Two. Three.", 5).unwrap();
        assert_eq!(out, "Two. One. Three.");
        assert_eq!(pos, 9, "cursor lands after the swapped pair");
        // The separator (here a newline) stays where it was.
        assert_eq!(
            transpose_sentences_at("One.\nTwo.", 5).unwrap().0,
            "Two.\nOne."
        );
        assert!(transpose_sentences_at("Only one.", 0).is_none());
    }

    #[test]
    fn transpose_paragraphs_swaps_blank_line_delimited_blocks() {
        let text = "a1\na2\n\nb1\nb2\n";
        assert_eq!(
            transpose_paragraphs_at(text, 6).unwrap().0,
            "b1\nb2\n\na1\na2\n"
        );
        // Inside the first paragraph there is nothing to swap with.
        assert!(transpose_paragraphs_at(text, 0).is_none());
    }

    #[test]
    fn transpose_sections_swaps_across_double_blank_lines() {
        // A single blank line stays inside a section; two or more break it.
        let text = "a\n\nb\n\n\nc\n";
        assert_eq!(transpose_sections_at(text, 9).unwrap().0, "c\n\n\na\n\nb\n");
        assert!(transpose_sections_at("a\n\nb\n", 0).is_none());
    }

    #[test]
    fn delete_char_removes_the_character_at_the_cursor() {
        let (out, pos) = delete_char_at("abc", 1).unwrap();
        assert_eq!(out, "ac");
        assert_eq!(pos, 1, "cursor stays put");
        // A newline is just another character.
        assert_eq!(delete_char_at("a\nb", 1).unwrap().0, "ab");
        // Nothing to delete at the end of the buffer.
        assert!(delete_char_at("abc", 3).is_none());
        assert!(delete_char_at("", 0).is_none());
    }

    #[test]
    fn delete_word_removes_the_word_and_its_spacing() {
        let (out, pos) = delete_word_at("one two three", 4).unwrap();
        assert_eq!(out, "one three");
        assert_eq!(pos, 4, "cursor lands where the word was");
        // Between words: the next one goes.
        assert_eq!(delete_word_at("one two", 3).unwrap().0, "two");
        // The last word takes the space before it, never the newline after it.
        assert_eq!(delete_word_at("one two\nthree", 5).unwrap().0, "one\nthree");
        assert!(delete_word_at("   ", 0).is_none());
    }

    #[test]
    fn delete_sentence_removes_the_sentence_at_the_cursor() {
        assert_eq!(
            delete_sentence_at("One. Two. Three.", 5).unwrap().0,
            "One. Three."
        );
        // A sentence on its own line leaves the line break alone.
        assert_eq!(
            delete_sentence_at("One. Two.\nThree.", 5).unwrap().0,
            "One.\nThree."
        );
        assert_eq!(delete_sentence_at("Only one.", 0).unwrap().0, "");
        assert!(delete_sentence_at("", 0).is_none());
    }

    #[test]
    fn delete_paragraph_removes_the_block_and_its_blank_lines() {
        let text = "a1\na2\n\nb1\nb2\n";
        assert_eq!(delete_paragraph_at(text, 0).unwrap().0, "b1\nb2\n");
        // The last paragraph takes the blank lines before it.
        assert_eq!(delete_paragraph_at(text, 8).unwrap().0, "a1\na2\n");
        assert!(delete_paragraph_at("\n\n", 0).is_none());
    }

    #[test]
    fn delete_section_removes_the_double_blank_delimited_block() {
        // A single blank line stays inside a section; two or more break it.
        let text = "a\n\nb\n\n\nc\n";
        assert_eq!(delete_section_at(text, 0).unwrap().0, "c\n");
        assert_eq!(delete_section_at(text, 9).unwrap().0, "a\n\nb\n");
    }

    #[test]
    fn wrap_fills_paragraphs_and_keeps_blank_lines() {
        assert_eq!(wrap("one two three four", 9), "one two\nthree\nfour");
        // Blank lines separate chunks and are preserved verbatim.
        assert_eq!(wrap("a b c\n\nd e f\n", 3), "a b\nc\n\nd e\nf\n");
        // A word longer than the width still gets a line of its own.
        assert_eq!(wrap("aaaaaa b", 3), "aaaaaa\nb");
    }

    #[test]
    fn wrap_keeps_indentation_markers_and_bullets() {
        // The first line's indentation is repeated on every wrapped line.
        assert_eq!(wrap("    one two three", 10), "    one\n    two\n    three");
        // A comment marker shared by every line is kept as the fill prefix.
        assert_eq!(wrap("// one two\n// three", 9), "// one\n// two\n// three");
        // Each list item is its own chunk, with a hanging indent.
        assert_eq!(wrap("- one two\n- three", 7), "- one\n  two\n- three");
    }

    #[test]
    fn wrap_paragraph_at_rewrites_only_the_cursor_paragraph() {
        let text = "one two three\n\nkeep me\n";
        let (out, pos) = wrap_paragraph_at(text, 0, 7).unwrap();
        assert_eq!(out, "one two\nthree\n\nkeep me\n");
        assert_eq!(pos, 13);
        // Already wrapped → nothing to do.
        assert!(wrap_paragraph_at(&out, 0, 7).is_none());
        // No paragraph after the cursor.
        assert!(wrap_paragraph_at("", 0, 40).is_none());
    }

    #[test]
    fn smart_toggle_flips_words_and_symbols() {
        // Word pair, case preserved.
        assert_eq!(
            smart_toggle_at("let ok = true;", 9).unwrap().0,
            "let ok = false;"
        );
        assert_eq!(smart_toggle_at("v = FALSE", 4).unwrap().0, "v = TRUE");
        assert_eq!(smart_toggle_at("Yes", 0).unwrap().0, "No");
        // Symbol pair at the cursor.
        assert_eq!(smart_toggle_at("a && b", 2).unwrap().0, "a || b");
        assert_eq!(smart_toggle_at("x == y", 2).unwrap().0, "x != y");
        // Whole-word only: "online" is not "on".
        assert!(smart_toggle_at("online", 0).is_none());
        // Nothing togglable.
        assert!(smart_toggle_at("hello", 0).is_none());
    }

    #[test]
    fn tag_column_matches_whole_words_only() {
        assert_eq!(tag_column("// TODO: fix", "TODO"), Some(3));
        assert_eq!(
            tag_column("let todos = 1;", "TODO"),
            None,
            "identifier is not a tag"
        );
        assert_eq!(tag_column("no tags here", "TODO"), None);
    }

    #[test]
    fn line_ending_conversions_round_trip() {
        assert_eq!(to_lf("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(to_crlf("a\nb\n"), "a\r\nb\r\n");
        // Mixed input normalizes cleanly (no doubled \r).
        assert_eq!(to_crlf("a\r\nb\n"), "a\r\nb\r\n");
    }

    #[test]
    fn squeeze_collapses_runs_of_blanks() {
        assert_eq!(squeeze_blank_lines("a\n\n\n\nb\n"), "a\n\nb\n");
        // A single blank line is kept; whitespace-only counts as blank.
        assert_eq!(squeeze_blank_lines("a\n\nb"), "a\n\nb");
        assert_eq!(squeeze_blank_lines("a\n \n\t\nb"), "a\n \nb");
    }

    #[test]
    fn rot13_is_its_own_inverse() {
        assert_eq!(rot13("Hello, World!"), "Uryyb, Jbeyq!");
        assert_eq!(rot13(&rot13("Hello, World!")), "Hello, World!");
    }

    // ---- property-based ("fuzz") tests ------------------------------------

    use proptest::prelude::*;

    proptest! {
        // Cap shrinking: a failing `.*` input can take proptest over the 20s
        // cargo-mutants test timeout to shrink, which turns a caught mutant
        // into a timeout. Two seconds still shrinks a real failure well.
        #![proptest_config(ProptestConfig {
            max_shrink_time: 2000,
            ..ProptestConfig::default()
        })]

        // Arbitrary text (including multibyte) and an ARBITRARY cursor — the
        // cursor is a caller-supplied integer, so out-of-range values must be
        // clamped, never panic on indexing or a non-char-boundary slice.
        #[test]
        fn cursor_ops_never_panic(text in ".*", cursor in 0usize..5000, delta in -4i64..4) {
            let _ = bump_number_at(&text, cursor, delta);
            let _ = transpose_chars_at(&text, cursor);
            let _ = transpose_words_at(&text, cursor);
            let _ = transpose_lines_at(&text, cursor);
            let _ = transpose_sentences_at(&text, cursor);
            let _ = transpose_paragraphs_at(&text, cursor);
            let _ = transpose_sections_at(&text, cursor);
            let _ = delete_char_at(&text, cursor);
            let _ = delete_word_at(&text, cursor);
            let _ = delete_sentence_at(&text, cursor);
            let _ = delete_paragraph_at(&text, cursor);
            let _ = delete_section_at(&text, cursor);
            let _ = smart_toggle_at(&text, cursor);
            let _ = wrap(&text, 0);
            let _ = wrap(&text, 40);
            let _ = wrap_paragraph_at(&text, cursor, 40);
            let _ = to_lf(&text);
            let _ = to_crlf(&text);
            let _ = squeeze_blank_lines(&text);
            let _ = rot13(&text);
            let _ = tag_column(&text, "TODO");
            let _ = tag_column(&text, &text); // tag == whole line edge case
        }

        // Any cursor a cursor-op returns must land within the returned text.
        #[test]
        fn returned_cursor_stays_in_bounds(text in ".*", cursor in 0usize..2000) {
            let ops = [
                bump_number_at(&text, cursor, 1),
                transpose_chars_at(&text, cursor),
                transpose_words_at(&text, cursor),
                transpose_lines_at(&text, cursor),
                transpose_sentences_at(&text, cursor),
                transpose_paragraphs_at(&text, cursor),
                transpose_sections_at(&text, cursor),
                delete_char_at(&text, cursor),
                delete_word_at(&text, cursor),
                delete_sentence_at(&text, cursor),
                delete_paragraph_at(&text, cursor),
                delete_section_at(&text, cursor),
                smart_toggle_at(&text, cursor),
                wrap_paragraph_at(&text, cursor, 40),
            ];
            for (out, pos) in ops.into_iter().flatten() {
                prop_assert!(
                    pos <= out.chars().count(),
                    "returned cursor {pos} past end {}",
                    out.chars().count()
                );
            }
        }
    }

    // The tests below each kill a mutant `cargo mutants` found surviving
    // (.github/workflows/mutants.yml); the comment names the condition.

    #[test]
    fn bump_number_from_the_middle_and_the_start_of_the_buffer() {
        // The cursor mid-number: the token grows left, and the cursor moves to
        // the number's start.
        assert_eq!(
            bump_number_at("x 123", 3, 1),
            Some(("x 124".to_string(), 2))
        );
        // A number at offset 0: nothing to the left to look at.
        assert_eq!(bump_number_at("5", 0, 1), Some(("6".to_string(), 0)));
    }

    #[test]
    fn transpose_chars_at_line_ends_and_edges() {
        // At the end of the buffer the last two chars swap.
        assert_eq!(
            transpose_chars_at("abcde", 5),
            Some(("abced".to_string(), 5))
        );
        // A cursor past the end has no pair.
        assert_eq!(transpose_chars_at("ab", 3), None);
        // At a line start the pair would cross the newline before it.
        assert_eq!(transpose_chars_at("ab\ncd", 3), None);
        // On an empty line the pair would cross the newline after it.
        assert_eq!(transpose_chars_at("ab\n\ncd", 3), None);
    }

    #[test]
    fn transpose_words_from_the_space_between_them() {
        assert_eq!(
            transpose_words_at("foo bar baz", 3),
            Some(("bar foo baz".to_string(), 7))
        );
    }

    #[test]
    fn sentence_starts_skip_lead_space_closing_quotes_and_a_trailing_space() {
        assert_eq!(sentence_starts("  Hi. Yo."), [2, 6]);
        assert_eq!(sentence_starts("He said \"Hi.\" Then."), [0, 14]);
        assert_eq!(sentence_starts("Hi. "), [0]);
    }

    #[test]
    fn line_ranges_keep_the_last_line_without_a_newline() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(line_ranges(&chars("a\nb")), [(0, 1), (2, 3)]);
        assert_eq!(line_ranges(&chars("a\n")), [(0, 1)]);
        assert_eq!(line_ranges(&chars("")), [(0, 0)]);
    }

    #[test]
    fn transpose_sentences_from_the_space_between_them() {
        // Between the first and second sentence: those two swap, not the last two.
        assert_eq!(
            transpose_sentences_at("A.  B.  C.", 3),
            Some(("B.  A.  C.".to_string(), 6))
        );
    }

    #[test]
    fn transpose_sections_with_blank_first_and_last_lines() {
        assert_eq!(
            transpose_sections_at("A\n\n\nB\n\n", 4),
            Some(("B\n\n\nA\n\n".to_string(), 5))
        );
        assert_eq!(
            transpose_sections_at("\nA\n\n\nB", 5),
            Some(("\nB\n\n\nA".to_string(), 6))
        );
    }

    #[test]
    fn delete_from_between_units_and_a_lone_unit() {
        // Between two sentences: the next one goes, with the space after it.
        assert_eq!(
            delete_sentence_at("A.  B.  C.", 3),
            Some(("A.  C.".to_string(), 4))
        );
        // The only sentence takes its trailing space with it.
        assert_eq!(delete_sentence_at("Hi.  ", 0), Some((String::new(), 0)));
        // The blank lines go, but the next paragraph keeps its indentation.
        assert_eq!(
            delete_paragraph_at("A\n\n  B", 0),
            Some(("  B".to_string(), 0))
        );
    }

    #[test]
    fn wrap_hangs_a_numbered_item_and_joins_a_digit_led_line() {
        assert_eq!(wrap("1. aaa bbb ccc", 10), "1. aaa bbb\n   ccc");
        // "12x" is not a list number, so the line joins the one above.
        assert_eq!(wrap("aa\n12x bb", 80), "aa 12x bb");
    }

    #[test]
    fn wrap_paragraph_at_picks_the_paragraph_at_or_after_the_cursor() {
        let text = "aaa bbb\n\nccc ddd";
        let wrapped = "aaa bbb\n\nccc\nddd";
        // In the second paragraph.
        assert_eq!(
            wrap_paragraph_at(text, 10, 3).map(|r| r.0).as_deref(),
            Some(wrapped)
        );
        // On the blank line between them: the next paragraph.
        assert_eq!(
            wrap_paragraph_at(text, 8, 3).map(|r| r.0).as_deref(),
            Some(wrapped)
        );
    }

    #[test]
    fn smart_toggle_mid_word_and_a_symbol_past_offset_one() {
        assert_eq!(
            smart_toggle_at("x = true", 6),
            Some(("x = false".to_string(), 4))
        );
        assert_eq!(
            smart_toggle_at("ab && c", 3),
            Some(("ab || c".to_string(), 3))
        );
        // A symbol further in than its own length.
        assert_eq!(
            smart_toggle_at("x = a && b", 6),
            Some(("x = a || b".to_string(), 6))
        );
    }

    #[test]
    fn sentence_starts_count_a_lone_mark_as_a_sentence() {
        assert_eq!(sentence_starts("a. . b"), vec![0, 3, 5]);
        assert_eq!(sentence_starts(". b"), vec![0, 2]);
    }

    #[test]
    fn tag_column_needs_word_bounds_on_both_sides() {
        assert_eq!(tag_column("MY_TODO", "TODO"), None);
        assert_eq!(tag_column("TODOS", "TODO"), None);
        assert_eq!(tag_column("a TODO: x", "TODO"), Some(2));
    }

    // ---- T830: the streaming sentence scan against the pre-T830 one -------

    /// `sentence_starts` as it was before T830 (a decoded `Vec<char>` of
    /// the whole text), kept as the oracle the streaming scan must match.
    fn sentence_starts_oracle(text: &str) -> Vec<usize> {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let mut starts = Vec::new();
        let first = scan_fwd(&chars, 0, n, char::is_whitespace);
        if first < n {
            starts.push(first);
        }
        let mut next = first;
        for i in first..n {
            if i < next || !matches!(chars[i], '.' | '!' | '?') {
                continue;
            }
            let j = scan_fwd(&chars, i + 1, n, |c| {
                matches!(c, '.' | '!' | '?' | '"' | '\'' | ')' | ']' | '}')
            });
            if j < n && chars[j].is_whitespace() {
                let j = scan_fwd(&chars, j, n, char::is_whitespace);
                if j < n {
                    starts.push(j);
                }
                next = j;
            }
        }
        starts.dedup();
        starts
    }

    /// Every offset of `text` (and one past its end): the whole-text scan,
    /// the from-offset scan and the before-offset scan agree with the oracle.
    fn sentence_scans_agree(text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let starts = sentence_starts_oracle(text);
        assert_eq!(sentence_starts(text), starts, "sentence_starts({text:?})");
        for at in 0..=chars.len() + 1 {
            let at_or_end = at.min(chars.len());
            let before = chars[..at_or_end].iter().rev().copied();
            let from = chars[at_or_end..].iter().copied();
            assert_eq!(
                sentence_start_from(before.clone(), from, at_or_end),
                starts.iter().copied().find(|&s| s >= at_or_end),
                "sentence_start_from({text:?}, {at_or_end})"
            );
            assert_eq!(
                sentence_start_before(before, at_or_end),
                starts.iter().copied().rev().find(|&s| s < at_or_end),
                "sentence_start_before({text:?}, {at_or_end})"
            );
        }
    }

    #[test]
    fn sentence_scans_match_the_whole_text_oracle_on_a_table() {
        for text in [
            "",
            " ",
            "a",
            "One. Two!  Three? Four",
            "pi is 3.14 today",
            "  Hi. Yo.",
            "He said \"Hi.\" Then.",
            "Hi. ",
            "a. . b",
            ". b",
            "...",
            ".) x",
            "a.) ) b. c",
            "x)\" y",
            "Wait... what?! Yes.\n\nNew paragraph.\tTab.",
            "  \n  lead. trail  ",
            "e.g. this. 日本. 😀! ok",
        ] {
            sentence_scans_agree(text);
        }
        // Preserve trailing newline when squeezing all-blank input, and marker-only wrap.
        assert_eq!(squeeze_blank_lines("\n\n"), "\n");
        assert_eq!(wrap("//\n//  ", 40), "//\n//  ");
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            max_shrink_time: 2000,
            ..ProptestConfig::default()
        })]

        /// T830: over generated text weighted towards sentence marks,
        /// closers and whitespace, the streaming scans give exactly the
        /// pre-T830 starts.
        #[test]
        fn sentence_scans_match_the_whole_text_oracle(
            chars in proptest::collection::vec(
                proptest::sample::select(vec![
                    'a', 'Z', ' ', ' ', '\t', '\n', '.', '.', '!', '?', '"', '\'', ')', ']',
                    '}', '(', ',', '\u{a0}', '\u{2028}', '日', '😀',
                ]),
                0..40,
            )
        ) {
            let text: String = chars.into_iter().collect();
            sentence_scans_agree(&text);
        }
    }
}

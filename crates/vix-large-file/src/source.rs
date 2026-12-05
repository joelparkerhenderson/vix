//! [`Source`]: an open file of a fixed length, navigated line by line through
//! bounded chunk reads.
//!
//! All navigation (`forward`, `back`, `lines_from`, ...) works on **byte
//! offsets of line starts** and never reads more than [`CHUNK`] bytes at a
//! time, so cost is proportional to the lines moved, not the file size. A
//! trailing `\n` ends the last line rather than starting an empty one; an
//! empty file is one empty line. Used by `LineIndex` (`index.rs`) and `Viewer`
//! (`viewer.rs`); spec: `crates/vix-large-file/spec/index.md`.

use std::fs::File;
use std::io;
use std::path::Path;

use crate::read::read_full;

/// How many bytes one navigation read covers (64 KiB: big enough to amortize
/// syscalls, small enough that a one-line move stays cheap).
const CHUNK: usize = 64 * 1024;

/// One line of the file: `start..end` in bytes, `end` excluding the `\n`
/// (a `\r` before it, from a CRLF ending, is left in and trimmed for display).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSpan {
    /// Byte offset of the line's first byte.
    pub start: u64,
    /// Byte offset just past the line's last byte, before its `\n`.
    pub end: u64,
}

/// A regular file opened for positioned reads. Its length is taken once at
/// open: bytes appended later are not shown, and reads past a truncation come
/// back short rather than failing.
#[derive(Debug)]
pub struct Source {
    file: File,
    len: u64,
}

/// The virtual-line cap (`COPY_LIMIT + CHUNK` ≈ 16 MiB + 64 KiB): a real line
/// `[r, e)` longer than this is split at every multiple of the cap in
/// `[r + cap, e)`, so no navigation scans more than about twice the cap for one
/// line and a multi-gigabyte minified or CR-only file cannot freeze the UI.
///
/// The breaks sit on absolute multiples of the cap (not offsets from `r`), so
/// whether `g` is a virtual start is decided by the `cap` bytes below it
/// alone (no `\n` in `[g - cap, g]`, and `g < len`): walking forward,
/// walking back and [`Source::line_start_containing`] at any offset all agree
/// without finding the real line start. Every virtual line but a line's last
/// is at least the cap long, which strictly exceeds [`crate::COPY_LIMIT`], so
/// copying it still reports `CopyTooLarge`.
const MAX_LINE_SCAN_BYTES: u64 = crate::viewer::COPY_LIMIT + CHUNK as u64;

/// The first virtual-break candidate after the line start `start`: the
/// smallest multiple of `cap` at or after `start + cap`.
fn next_virtual(start: u64, cap: u64) -> u64 {
    start.div_ceil(cap).saturating_add(1).saturating_mul(cap)
}

/// The largest multiple of `cap` strictly below `x` (0 when none is above 0).
fn last_multiple_below(x: u64, cap: u64) -> u64 {
    if x == 0 { 0 } else { (x - 1) / cap * cap }
}

impl Source {
    /// Open `path`, refusing anything that is not a regular file (a FIFO or
    /// device would block or never end).
    ///
    /// # Errors
    ///
    /// The open or metadata error, or `InvalidInput` for a non-regular file.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        Ok(Self {
            file,
            len: meta.len(),
        })
    }

    /// The file's length in bytes, as of open.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether the file was empty at open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Another handle on the same open file, for a background reader: reads
    /// are positioned, so sharing the file shares no cursor.
    pub(crate) fn handle(&self) -> io::Result<File> {
        self.file.try_clone()
    }

    #[cfg(test)]
    pub(crate) fn from_raw_for_test(file: File, len: u64) -> Self {
        Self { file, len }
    }

    /// Up to `max` bytes from `offset`, clamped to the file's length.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn read(&self, offset: u64, max: u64) -> io::Result<Vec<u8>> {
        let end = offset.saturating_add(max).min(self.len);
        let n = usize::try_from(end.saturating_sub(offset)).unwrap_or(usize::MAX);
        let mut buf = vec![0; n];
        let got = read_full(&self.file, &mut buf, offset)?;
        buf.truncate(got);
        Ok(buf)
    }

    /// Read the chunk `[begin, end)` into `buf` (reused across calls).
    fn chunk<'a>(&self, buf: &'a mut Vec<u8>, begin: u64, end: u64) -> io::Result<&'a [u8]> {
        let n = usize::try_from(end - begin).unwrap_or(CHUNK);
        buf.resize(n, 0);
        let got = read_full(&self.file, buf, begin)?;
        Ok(&buf[..got])
    }

    /// Start of the line holding byte `pos` (clamped to the length): one past
    /// the last `\n` before `pos`, or 0 — or, inside a line longer than the
    /// virtual-line cap (16 MiB + 64 KiB), the virtual line start at or
    /// before `pos` (see the crate spec, "Very long lines"). Reads at most about twice the cap.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn line_start_containing(&self, pos: u64) -> io::Result<u64> {
        self.line_start_containing_capped(pos, MAX_LINE_SCAN_BYTES)
    }

    /// [`Self::line_start_containing`] with an explicit virtual-line cap.
    fn line_start_containing_capped(&self, pos: u64, cap: u64) -> io::Result<u64> {
        let clamped = pos.min(self.len);
        self.start_before(clamped.saturating_add(1), 1, cap)
    }

    /// Start of the last line (0 for an empty file). A trailing `\n` ends the
    /// last line rather than starting an empty one.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn last_line_start(&self) -> io::Result<u64> {
        if self.len == 0 {
            return Ok(0);
        }
        self.line_start_containing(self.len - 1)
    }

    /// The start of the line `n` lines after the one starting at `start`, or
    /// `None` when fewer than `n` lines follow it.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn forward_exact(&self, start: u64, n: u64) -> io::Result<Option<u64>> {
        let (moved, at) = self.forward_count(start, n, MAX_LINE_SCAN_BYTES)?;
        Ok((moved == n).then_some(at))
    }

    /// The start of the line `n` lines after `start`, stopping at the last line.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn forward(&self, start: u64, n: u64) -> io::Result<u64> {
        Ok(self.forward_count(start, n, MAX_LINE_SCAN_BYTES)?.1)
    }

    /// Like [`Self::forward_exact`] but counting only real (`\n`-ended) lines,
    /// never virtual ones: how [`crate::LineIndex`] numbers lines, since its
    /// checkpoints and [`Self::count_newlines`] count newlines. Unbounded on a
    /// newline-less file, which only the index's background thread walks.
    pub(crate) fn forward_newlines_exact(&self, start: u64, n: u64) -> io::Result<Option<u64>> {
        let (moved, at) = self.forward_count(start, n, u64::MAX)?;
        Ok((moved == n).then_some(at))
    }

    /// Step up to `n` lines forward from `start`: how many it moved and where.
    fn forward_count(&self, start: u64, n: u64, cap: u64) -> io::Result<(u64, u64)> {
        let mut at = start;
        let mut moved = 0;
        if n == 0 {
            return Ok((moved, at));
        }
        self.walk_forward(start, cap, |_, next| match next {
            Some(s) => {
                at = s;
                moved += 1;
                moved < n
            }
            None => false,
        })?;
        Ok((moved, at))
    }

    /// Walk the lines from the one starting at `start`, calling
    /// `visit(end, next)` for each: `end` is where the line ends (its `\n`, a
    /// virtual break, or the end of the file) and `next` the start of the line
    /// after it (`None` for the last line). Stops when `visit` returns false.
    ///
    /// The virtual line starts of a real line `[r, e)` are the multiples of
    /// `cap` in `[r + cap, e)` (see [`MAX_LINE_SCAN_BYTES`]); `start` must be a
    /// line start, which makes `next_virtual(start)` the first one after it.
    fn walk_forward(
        &self,
        start: u64,
        cap: u64,
        mut visit: impl FnMut(u64, Option<u64>) -> bool,
    ) -> io::Result<()> {
        // `start == len` is past a trailing newline (no line there), except in
        // an empty file where the single empty line starts at 0 == len.
        if start > self.len || (start == self.len && self.len > 0) {
            return Ok(());
        }
        let mut next_break = next_virtual(start, cap);
        let mut pos = start;
        let mut buf = Vec::new();
        while pos < self.len {
            let end = pos.saturating_add(CHUNK as u64).min(self.len);
            let bytes = self.chunk(&mut buf, pos, end)?;
            if bytes.is_empty() {
                break;
            }
            let scanned_end = pos + bytes.len() as u64;
            for nl in memchr::memchr_iter(b'\n', bytes).map(|i| pos + i as u64) {
                // Virtual breaks strictly before the `\n` (one at it would
                // start an empty line).
                while next_break < nl {
                    if !visit(next_break, Some(next_break)) {
                        return Ok(());
                    }
                    next_break = next_virtual(next_break, cap);
                }
                let next = nl + 1;
                if next >= self.len {
                    visit(nl, None);
                    return Ok(());
                }
                if !visit(nl, Some(next)) {
                    return Ok(());
                }
                next_break = next_virtual(next, cap);
            }
            // Breaks in the newline-free tail of this chunk: the byte at each
            // was read and is not a `\n`.
            while next_break < scanned_end {
                if !visit(next_break, Some(next_break)) {
                    return Ok(());
                }
                next_break = next_virtual(next_break, cap);
            }
            pos = scanned_end;
        }
        visit(pos, None);
        Ok(())
    }

    /// The start of the line `n` lines before the one starting at `start`,
    /// stopping at the first line.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn back(&self, start: u64, n: u64) -> io::Result<u64> {
        self.back_capped(start, n, MAX_LINE_SCAN_BYTES)
    }

    /// [`Self::back`] with an explicit virtual-line cap.
    fn back_capped(&self, start: u64, n: u64, cap: u64) -> io::Result<u64> {
        if n == 0 || start == 0 {
            return Ok(start);
        }
        self.start_before(start.min(self.len), n, cap)
    }

    /// The `n`th line start (`n >= 1`) counting back from, and strictly
    /// before, `limit`; 0 when fewer than `n` are.
    ///
    /// Line starts are 0, one past each `\n`, and the virtual starts: a
    /// multiple `g` of `cap` with `0 < g < len` is one when no `\n` lies in
    /// `[g - cap, g]` — exactly the ones [`Self::walk_forward`] emits. Each is
    /// confirmed after scanning at most `cap` bytes below it, so finding `n`
    /// starts reads at most about `(n + 1) * cap` bytes.
    fn start_before(&self, limit: u64, n: u64, cap: u64) -> io::Result<u64> {
        let top = limit.min(self.len);
        let mut remaining = n;
        // The largest unconfirmed virtual-start candidate (0: none): below the
        // lowest `\n` found so far, and below `top` (so below `len`).
        let mut cand = last_multiple_below(top, cap);
        let mut end = top;
        let mut buf = Vec::new();
        while end > 0 {
            let begin = end.saturating_sub(CHUNK as u64);
            let bytes = self.chunk(&mut buf, begin, end)?;
            for nl in memchr::memrchr_iter(b'\n', bytes).map(|i| begin + i as u64) {
                // Candidates with `cap` newline-free bytes below them.
                while cand > 0 && cand >= nl.saturating_add(1).saturating_add(cap) {
                    remaining -= 1;
                    if remaining == 0 {
                        return Ok(cand);
                    }
                    cand -= cap;
                }
                if nl + 1 < limit {
                    remaining -= 1;
                    if remaining == 0 {
                        return Ok(nl + 1);
                    }
                }
                cand = last_multiple_below(nl, cap);
            }
            while cand > 0 && cand >= begin.saturating_add(cap) {
                remaining -= 1;
                if remaining == 0 {
                    return Ok(cand);
                }
                cand -= cap;
            }
            end = begin;
        }
        Ok(0)
    }

    /// Up to `n` lines starting with the one at `start`. An empty file has one
    /// empty line. A line longer than the virtual-line cap (16 MiB + 64 KiB)
    /// comes back as several (see the crate spec, "Very long lines").
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn lines_from(&self, start: u64, n: usize) -> io::Result<Vec<LineSpan>> {
        self.lines_from_capped(start, n, MAX_LINE_SCAN_BYTES)
    }

    /// [`Self::lines_from`] with an explicit virtual-line cap.
    fn lines_from_capped(&self, start: u64, n: usize, cap: u64) -> io::Result<Vec<LineSpan>> {
        let mut spans = Vec::with_capacity(n.min(4096));
        if n == 0 {
            return Ok(spans);
        }
        let mut line_start = start;
        self.walk_forward(start, cap, |end, next| {
            spans.push(LineSpan {
                start: line_start,
                end,
            });
            match next {
                Some(s) => {
                    line_start = s;
                    spans.len() < n
                }
                None => false,
            }
        })?;
        Ok(spans)
    }

    /// How many `\n` bytes lie in `[from, to)`.
    ///
    /// # Errors
    ///
    /// The underlying read error.
    pub fn count_newlines(&self, from: u64, to: u64) -> io::Result<u64> {
        let to = to.min(self.len);
        let mut pos = from;
        let mut count = 0;
        let mut buf = Vec::new();
        while pos < to {
            let end = pos.saturating_add(CHUNK as u64).min(to);
            let bytes = self.chunk(&mut buf, pos, end)?;
            if bytes.is_empty() {
                break;
            }
            count += memchr::memchr_iter(b'\n', bytes).count() as u64;
            pos += bytes.len() as u64;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{random_text, temp_file};
    use proptest::prelude::*;

    fn naive_starts(bytes: &[u8]) -> Vec<u64> {
        let mut starts = vec![0];
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' && i + 1 < bytes.len() {
                starts.push(i as u64 + 1);
            }
        }
        starts
    }

    /// Every line start, real and virtual, per the rule documented on
    /// [`MAX_LINE_SCAN_BYTES`]: for each real line `[r, e)`, `r` and then the
    /// multiples of `cap` in `[r + cap, e)`.
    fn naive_capped_starts(bytes: &[u8], cap: u64) -> Vec<u64> {
        let len = bytes.len() as u64;
        let mut starts = Vec::new();
        let mut r = 0u64;
        loop {
            let e = bytes[usize::try_from(r).unwrap()..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(len, |i| r + i as u64);
            starts.push(r);
            let mut g = (r + cap).div_ceil(cap) * cap;
            while g < e {
                starts.push(g);
                g += cap;
            }
            if e + 1 >= len {
                break;
            }
            r = e + 1;
        }
        starts
    }

    /// Check every navigation against `naive_capped_starts` for one file.
    fn check_capped(bytes: &[u8], cap: u64, pick: usize, n: u64, probe: u64) {
        let path = temp_file(bytes);
        let src = Source::open(&path).unwrap();
        let starts = naive_capped_starts(bytes, cap);
        let len = bytes.len() as u64;

        // `lines_from` returns exactly these starts, with matching ends.
        let spans = src.lines_from_capped(0, usize::MAX, cap).unwrap();
        let from_spans: Vec<u64> = spans.iter().map(|s| s.start).collect();
        assert_eq!(from_spans, starts, "lines_from");
        for (k, s) in spans.iter().enumerate() {
            let next = starts.get(k + 1).copied().unwrap_or(len);
            assert!(
                s.end == next || s.end + 1 == next,
                "span {s:?} vs next {next}"
            );
            if s.end + 1 == next {
                assert_eq!(bytes[usize::try_from(s.end).unwrap()], b'\n', "{s:?}");
            } else if s.end < len {
                assert_ne!(bytes[usize::try_from(s.end).unwrap()], b'\n', "{s:?}");
            }
        }

        // Stepping one line forward or back from (a sample of) the starts
        // lands on the neighbouring start.
        let every = (starts.len() / 300).max(1);
        for (i, &s) in starts.iter().enumerate().step_by(every) {
            let fwd = src.forward_count(s, 1, cap).unwrap();
            match starts.get(i + 1) {
                Some(&next) => assert_eq!(fwd, (1, next), "forward from {s}"),
                None => assert_eq!(fwd, (0, s), "forward from the last line"),
            }
            let prev = starts[i.saturating_sub(1)];
            assert_eq!(src.back_capped(s, 1, cap).unwrap(), prev, "back from {s}");
        }

        // Multi-line moves from an arbitrary start.
        let i = pick % starts.len();
        let step = usize::try_from(n).unwrap();
        assert_eq!(
            src.forward_count(starts[i], n, cap).unwrap().1,
            starts[(i + step).min(starts.len() - 1)]
        );
        assert_eq!(
            src.back_capped(starts[i], n, cap).unwrap(),
            starts[i.saturating_sub(step)]
        );

        // `line_start_containing` at any offset is the greatest start at or
        // before it.
        let containing = |pos: u64| {
            let clamped = pos.min(len);
            if len > 0 && clamped == len && bytes[bytes.len() - 1] == b'\n' {
                return len;
            }
            *starts.iter().rev().find(|&&s| s <= clamped).unwrap()
        };
        let mut probes: Vec<u64> = starts
            .iter()
            .step_by(every)
            .flat_map(|&s| [s, s.saturating_sub(1), s + 1, s + cap / 2])
            .collect();
        probes.extend([probe % (len + 2), len, len.saturating_sub(1)]);
        for pos in probes {
            assert_eq!(
                src.line_start_containing_capped(pos, cap).unwrap(),
                containing(pos),
                "line_start_containing({pos})"
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn virtual_lines_agree_across_navigation() {
        // Lines shorter than, equal to, one past, and many times the cap; a
        // `\n` exactly on a multiple of the cap; a line ending at the file's
        // end with and without a trailing `\n`.
        let cap = 8;
        let cases: [&[u8]; 9] = [
            b"",
            b"abc",
            b"0123456789abcdefghij",
            b"0123456\n0123456789abcdefghijkl\nxy\n",
            b"01234567\n",
            b"0123456789abcdef\n",
            b"012345678901234\n0123456789012345678901234567",
            b"\n\n0123456789abcdefghijklmnopqrstuvwxyz\n\n",
            b"abcdefghijklmnop",
        ];
        for bytes in cases {
            for pick in 0..6 {
                check_capped(bytes, cap, pick, 2, pick as u64 * 5);
            }
        }
    }

    #[test]
    fn a_newline_on_a_break_point_makes_no_empty_line() {
        // The `\n` sits at 16, a multiple of the cap: the line is 0..8, 8..16.
        let path = temp_file(b"0123456789abcdef\nz");
        let src = Source::open(&path).unwrap();
        assert_eq!(
            src.lines_from_capped(0, 9, 8).unwrap(),
            vec![
                LineSpan { start: 0, end: 8 },
                LineSpan { start: 8, end: 16 },
                LineSpan { start: 17, end: 18 },
            ]
        );
        assert_eq!(src.line_start_containing_capped(16, 8).unwrap(), 8);
        assert_eq!(src.back_capped(17, 1, 8).unwrap(), 8);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn index_line_walks_ignore_virtual_lines() {
        let path = temp_file(b"0123456789abcdefghij\nx\ny");
        let src = Source::open(&path).unwrap();
        assert_eq!(src.forward_newlines_exact(0, 1).unwrap(), Some(21));
        assert_eq!(src.forward_newlines_exact(0, 2).unwrap(), Some(23));
        assert_eq!(src.forward_newlines_exact(0, 3).unwrap(), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn navigates_lines() {
        let text = b"alpha\nbeta\r\ngamma\n\ndelta";
        let path = temp_file(text);
        let src = Source::open(&path).unwrap();
        let starts = naive_starts(text);
        assert_eq!(starts, vec![0, 6, 12, 18, 19]);
        assert_eq!(src.forward(0, 2).unwrap(), 12);
        assert_eq!(src.forward(0, 99).unwrap(), 19);
        assert_eq!(src.forward_exact(0, 5).unwrap(), None);
        assert_eq!(src.forward_exact(0, 4).unwrap(), Some(19));
        assert_eq!(src.back(19, 2).unwrap(), 12);
        assert_eq!(src.back(19, 99).unwrap(), 0);
        assert_eq!(src.line_start_containing(14).unwrap(), 12);
        assert_eq!(src.line_start_containing(12).unwrap(), 12);
        assert_eq!(src.last_line_start().unwrap(), 19);
        let spans = src.lines_from(6, 10).unwrap();
        assert_eq!(
            spans,
            vec![
                LineSpan { start: 6, end: 11 },
                LineSpan { start: 12, end: 17 },
                LineSpan { start: 18, end: 18 },
                LineSpan { start: 19, end: 24 },
            ]
        );
        assert_eq!(src.count_newlines(0, 24).unwrap(), 4);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn trailing_newline_ends_the_last_line() {
        let path = temp_file(b"one\ntwo\n");
        let src = Source::open(&path).unwrap();
        assert_eq!(src.last_line_start().unwrap(), 4);
        assert_eq!(src.forward(0, 5).unwrap(), 4);
        assert_eq!(
            src.lines_from(4, 5).unwrap(),
            vec![LineSpan { start: 4, end: 7 }]
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn empty_file_has_one_empty_line() {
        let path = temp_file(b"");
        let src = Source::open(&path).unwrap();
        assert!(src.is_empty());
        assert_eq!(
            src.lines_from(0, 3).unwrap(),
            vec![LineSpan { start: 0, end: 0 }]
        );
        assert_eq!(src.last_line_start().unwrap(), 0);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn refuses_a_directory() {
        assert!(Source::open(&std::env::temp_dir()).is_err());
    }

    #[test]
    fn truncated_file_and_boundary_scans() {
        let path = temp_file(b"alpha\nbeta\ngamma\n");
        let src = Source::open(&path).unwrap();
        assert_eq!(src.lines_from(0, 0).unwrap(), Vec::new());
        assert_eq!(src.lines_from(src.len(), 2).unwrap(), Vec::new());

        // Truncate after open: chunk reads come back empty.
        std::fs::write(&path, b"").unwrap();
        assert_eq!(src.forward(0, 3).unwrap(), 0);
        assert_eq!(
            src.lines_from(0, 2).unwrap(),
            vec![LineSpan { start: 0, end: 0 }]
        );
        assert_eq!(src.count_newlines(0, src.len()).unwrap(), 0);
        std::fs::remove_file(path).unwrap();

        // Exact `MAX_LINE_SCAN_BYTES` file with no newlines exercises virtual line cap at EOF.
        let cap_len = usize::try_from(MAX_LINE_SCAN_BYTES).unwrap();
        let big = vec![b'x'; cap_len];
        let big_path = temp_file(&big);
        let big_src = Source::open(&big_path).unwrap();
        assert_eq!(big_src.forward(0, 1).unwrap(), 0);
        let spans = big_src.lines_from(0, 2).unwrap();
        assert_eq!(
            spans,
            vec![LineSpan {
                start: 0,
                end: MAX_LINE_SCAN_BYTES
            }]
        );
        std::fs::remove_file(big_path).unwrap();
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn navigation_matches_a_naive_scan(
            len in 0usize..300_000,
            seed in any::<u64>(),
            density in 1u64..400,
            pick in 0usize..10_000,
            n in 0u64..400,
        ) {
            let bytes = random_text(len, seed, density);
            let path = temp_file(&bytes);
            let src = Source::open(&path).unwrap();
            let starts = naive_starts(&bytes);
            let i = pick % starts.len();
            let at = starts[i];
            let fwd = starts[(i + usize::try_from(n).unwrap()).min(starts.len() - 1)];
            prop_assert_eq!(src.forward(at, n).unwrap(), fwd);
            let back = starts[i.saturating_sub(usize::try_from(n).unwrap())];
            prop_assert_eq!(src.back(at, n).unwrap(), back);
            prop_assert_eq!(src.last_line_start().unwrap(), *starts.last().unwrap());
            let spans = src.lines_from(at, 3).unwrap();
            for (k, s) in spans.iter().enumerate() {
                prop_assert_eq!(s.start, starts[i + k]);
            }
            std::fs::remove_file(path).unwrap();
        }

        #[test]
        fn virtual_lines_match_a_naive_scan(
            len in 0usize..200_000,
            seed in any::<u64>(),
            density in 1u64..40_000,
            cap in 1u64..70_000,
            pick in 0usize..10_000,
            n in 0u64..50,
            probe in any::<u64>(),
        ) {
            let bytes = random_text(len, seed, density);
            check_capped(&bytes, cap, pick, n, probe);
        }
    }
}

# Large File Viewer

The Large File Viewer: a read-only, chunked view of multi-gigabyte files with a
lazy line index (T733). It shows a file too big to load into a text buffer —
a multi-gigabyte log, dump, or data export — a screen at a time, without ever
reading the whole file into memory: the answer to "open this 4 GiB log" where
an editor buffer (capped at 1 GiB, T571) would refuse, or take seconds and
gigabytes.

## Opening

- **File → Open in Large File Viewer…** (`file.open_large`, also in the
  command palette) asks for a path, seeded with the active buffer's file.
- Opening a file above the `large_file_mb` setting (`editor_behavior.large_file_mb` in code) asks first (T571); that
  confirmation now also offers **v** — view it read-only in the Large File
  Viewer — beside **y** (load it into a buffer anyway) and **n**.
- Opening a file above 500 MiB asks the same question with a memory warning
  added, whatever `large_file_mb` is, `0` included (T830).
- A file above 1 GiB, the ceiling no buffer may hold, opens read-only in the
  Large File Viewer straight away, with a message saying so (T830; before, it
  was first refused outright, then asked about). On a remote workspace it is
  refused with a message, as the viewer reads local files only.
- An arrow-key preview (the explorer) never asks or opens the viewer; it only
  reports the file as too large.

### Size thresholds (T830)

The decision is the pure `Thresholds::plan(size, ask)` (`size` module), so
it is tested without large files; `ask` is `large_file_mb` in bytes, `0` for
none. Sizes are binary (a MiB is 1,048,576 bytes), as for `large_file_mb`.

| Constant | Value | Above it, opening a file… |
| --- | --- | --- |
| (`large_file_mb`, a setting) | 50 MiB by default; `0` none | asks first (`OpenPlan::Ask`) |
| `WARN_BYTES` | 500 MiB (524,288,000 bytes) | asks first, with a memory warning (`OpenPlan::Warn`) |
| `VIEWER_BYTES` | 1 GiB (1,073,741,824 bytes), equal to `vix_fileops::HARD_MAX_TEXT_BYTES` | opens in the viewer without asking (`OpenPlan::Viewer`) |

Otherwise it loads (`OpenPlan::Load`). The editor's own read limit is
`Thresholds::load_limit(ask)`, the smaller of `ask` and `WARN_BYTES`, so the
guarded read refuses every file the plan does not simply load and the host
asks or degrades from there. The thresholds are not settings: the warning
is about memory the machine has, not a preference, and the viewer threshold
is where a buffer can no longer hold the file at all. Vim, which has no such
limits, loads anything it can allocate; Vix keeps `large_file_mb` as the
user's own, lower limit.
- Only regular files open (a FIFO or device is refused: it could block or
  never end).

The viewer reads **local files only**. It opens the path with `std::fs`, not
through `vix-authority` (T710), so on a remote workspace the action and the
confirmation offers are refused with a message. A ranged read on the
`Authority` trait (with an `SshAuthority` implementation over `dd`/`tail -c`)
is the natural follow-on; it was left out while T717 reworks
`vix-authority`.

## Reading without loading

- **Positioned reads.** `Source` reads fixed-size chunks at an offset —
  `pread` (`std::os::unix::fs::FileExt::read_at`) on Unix, `seek_read`
  (`std::os::windows::fs::FileExt`) on Windows. Both are safe std APIs, so
  there is no memory map and no `unsafe`. The view opens the file once; the
  index thread and each search read that same open file through a duplicated
  handle (T967). Reads are positioned, so no cursor is shared, and a path
  replaced underneath (log rotation) cannot make a search hit from one file
  be drawn on another. A file rewritten in place is still read as it now is.
- The file's length is taken once at open. Bytes appended later are not
  shown; a file truncated underneath reads short rather than failing.
- **Rendering reads only what is drawn**: the visible lines, and of each only
  the bytes that fit the width (up to 4 bytes per column).

## The line index

`LineIndex` scans the file once, on a background thread, in 1 MiB chunks
(`memchr` for the newlines). It keeps only the byte offset of every 1,024th
line (`DEFAULT_STRIDE`): about 330 KB of checkpoints for a 4 GiB file of
100-byte lines. It also marks, after each 1 MiB chunk, the offset reached and
the newlines before it (T968). Going to line *N*, and naming the cursor's
line in the status line, count from the nearer of the checkpoint and the
mark: never more than about a chunk, even in a file that is one huge line,
where a stride of lines could be the whole file. The view does not wait for the index: the first screen,
paging, goto-percent, goto-byte, goto-end, and search all work immediately;
only a goto-line past the indexed part waits, and is applied as soon as the
index reaches it (the status line says so). The status line shows the
cursor's line number once the index has passed it, and the total once done.

A trailing newline ends the last line rather than starting an empty one; an
empty file has one line. If a read error stops the index, the status line
says line numbers are unavailable; everything else keeps working.

## Lines as displayed

- Invalid UTF-8 shows as U+FFFD (decoded lossily per visible window).
- A CRLF ending's `\r` is not shown.
- Tabs and other control characters show as one `·` column each.
- A long line is cut to the view's width, with `›` marking more to the
  right. **←/→** scroll horizontally by 8 bytes (a `‹` marks hidden text to
  the left); after a scroll, a window never starts mid-character. **0**
  scrolls back to the left edge.
- A dimmed gutter shows each line's starting byte offset.

### Very long lines

A line longer than the virtual-line cap (`COPY_LIMIT` + 64 KiB, about
16 MiB) is shown, navigated, and copied as several **virtual lines**, so no
key ever scans more than about twice the cap — a multi-gigabyte minified or
`\r`-only file with no `\n` cannot freeze the view.

- The breaks sit on absolute byte offsets: a real line `[r, e)` is split at
  every multiple of the cap in `[r + cap, e)`. A break never falls on the
  `\n` itself, so there is no empty virtual line.
- Because whether offset `g` starts a virtual line depends only on the cap
  bytes below it (no `\n` in `[g - cap, g]`, and `g` before the end of the
  file), every navigation agrees on the same starts: stepping forward
  (`forward`, `forward_exact`, `lines_from`), stepping back (`back`), and
  `line_start_containing` at any offset (goto-percent, goto-byte, search
  hits), without finding where the real line began.
- Every virtual line but a real line's last is at least the cap long, more
  than `COPY_LIMIT`, so copying one is refused as too large.
- Line **numbers** count real lines only: the line index counts `\n`s, a
  goto-line lands on a real line's start, and each virtual line shows the
  number of the real line it is part of.

## Keys

| Key | Does |
| --- | --- |
| ↑ ↓ / `k` `j` | Move the cursor line |
| PgUp / PgDn | Page |
| Home / `g`, End / `G` | First line, last line (no index needed) |
| ← → / `h` `l`, `0` | Scroll horizontally; back to the left edge |
| `:` or Ctrl+G | Go to: `1234` a line, `50%` or `12.5%` a percentage, `@1024` or `0x400` a byte offset (`_` and `,` separators allowed) |
| `/`, `?` | Search forward, backward |
| `n`, `N` | Repeat the search the same way, the other way |
| `m` or Space | Start or end a line selection; Shift+↑/↓ extend one |
| `y`, `c`, Ctrl+C | Copy the selected lines (or the cursor's line) |
| Esc | Cancel a running search, else clear the selection, else close |
| `q` | Close |

The title names the file by its workspace-relative path (absolute outside
the workspace), as do the size-limit confirmation and the Messages line
when a file over 1 GiB opens in the viewer; the key hint wraps between
groups on a narrow terminal.

## Search

A search streams through the file on a background thread from the cursor's
line (a newly typed query: forward from its start, backward from its end; a
repeat with `n` / `N`: from just past the last match on that line, T967), reading 1 MiB windows that overlap by the needle's length so
a match across a window edge is found. The status line shows its progress;
**Esc** cancels it. It is a plain substring search with smart case: a needle
with no uppercase letter matches ASCII letters of either case. It does not
wrap around. A match moves the cursor to its line, scrolls it into view
horizontally, and is highlighted.

## Copy

Copy puts the selected lines — from the first's start through the last's
newline — on the clipboard, decoded lossily. A selection larger than 16 MiB
(`COPY_LIMIT`) is refused with a message rather than read into memory.

## Not done

- **Editing.** The viewer is read-only by design; editing a multi-gigabyte
  file is out of scope.
- **Remote files** (see Opening).
- Regular-expression search, search wrap-around, and a match count.
- Following a growing file (`tail -f`).
- Mouse scrolling and clicking in the viewer.
- Character-width-aware columns: horizontal scroll counts bytes, and wide
  (CJK) characters take two cells while counting as one.

## As implemented in Vix

`vix-large-file` holds the logic, host-agnostic and terminal-free:
`Source` (positioned chunk reads and line navigation), `LineIndex` and the
pure `scan_chunk`, `Search` and the pure `find`, and `Viewer` (cursor, scroll,
selection, goto, notices) whose `handle_key` returns an `Outcome`
(`Consumed`/`Close`/`Copy`). The App shell (`tui/src/app/large_file.rs`)
opens it, routes keys, puts copies on the clipboard, and polls it each tick
(ticking every 50 ms while it indexes or searches);
`tui/src/ui/large_file.rs` draws it over the editor region.

### Public API

| Module | Items |
| --- | --- |
| `source` | `Source` (`open`, `len`, `is_empty`, `read`, `line_start_containing`, `last_line_start`, `forward`, `forward_exact`, `back`, `lines_from`, `count_newlines`) and `LineSpan` (one line's byte range, CR kept) |
| `index` | `LineIndex` (`build`, `build_with`, `wait`, `scanned`, `percent`, `is_done`, `failed`, `total_lines`, `checkpoints`, `stride`, `line_start`, `line_of`), `Lookup`, the pure `scan_chunk`, `DEFAULT_STRIDE` (1,024) |
| `search` | `Search` (`start`, `percent`, `needle_len`, `direction`, `cancel`, `poll`, `wait`), `Direction`, `Found` (incl. `Cancelled`), the pure `find` |
| `size` | `Thresholds` (`warn`, `viewer`, `load_limit`, `plan`), `OpenPlan` (`Load`, `Ask`, `Warn`, `Viewer`), `WARN_BYTES` (500 MiB), `VIEWER_BYTES` (1 GiB) |
| `viewer` | `Viewer` (`open`, `path`, `index`, `index_mut`, `cursor`, `top`, `input`, `notice`, `busy`, `status`, `view`, `goto`, `search`, `handle_key`), `Outcome`, `InputKind`, `Notice` (translated by the host), `Target` and `parse_target` (line, percent, byte offset), `ViewLine`, `Status`, `COPY_LIMIT` |

Measured numbers (time to first screen, goto-end, full index, search, peak
memory) and how to reproduce them (`scripts/bench-large-file`) are in
[`docs/performance`](../../../docs/performance/index.md#large-file-viewer-t733).

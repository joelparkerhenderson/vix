# Find and Replace

Interactive query-replace: step through matches one at a time.

**Status:** Shipped — in-buffer `Ctrl+F` find with the Replace field revealed by
`Ctrl+R` or `Tab`, `Find Next` / `Find Previous` (`Ctrl+G` / `Ctrl+Shift+G`, also
`F3` / `Shift+F3` while the box is open), `Find Selection` (`Alt+N` / `Alt+P`),
the Case / Whole Word / Regex toggles (`Alt+C` / `Alt+W` / `Alt+R`), capture
groups and `\n` / `\t` / `\r` / `\\` escapes in the replacement, Replace All,
interactive **query-replace** (`Ctrl+Alt+R`, step through with `y` / `n` / `!` /
`q`), workspace-wide search & replace, and **Find In Workspace → Dock** with
click-to-jump results.

All find-and-replace capability lives **inside the Find box** — there is no
separate "Find & Replace" menu item. You open the box with `Ctrl+F`, reveal the
Replace field, set the toggles, and drive everything from a single replacement up
to Replace All and interactive query-replace from there (or from the matching
command-palette entries).

## Keyboard shortcuts

| Shortcut                  | Action                                                |
| ------------------------- | ---------------------------------------------------- |
| Ctrl+F                    | Open the Find box (search the current buffer)        |
| Ctrl+R                    | Open the Find box in replace mode (Replace revealed) |
| Ctrl+Alt+R                | Interactive query-replace (`y` / `n` / `!` / `q`)    |
| Ctrl+G / F3               | Find next match (repeats the last search)            |
| Ctrl+Shift+G / Shift+F3   | Find previous match                                  |
| Alt+N                     | Find next occurrence of the selection / word         |
| Alt+P                     | Find previous occurrence of the selection / word     |
| Alt+C / Alt+W / Alt+R     | Toggle Case Sensitive / Whole Word / Regex (in box)  |
| Tab                       | Switch between the Find and Replace fields            |
| Enter                     | Find next (Find field) or Replace All (Replace field)|
| Alt+Enter                 | Replace All (from either field)                       |
| Esc                       | Close the Find box                                    |

`Ctrl+G` / `F3` and their `Shift` variants are also on the **Edit → Find** menu
along with **Find Selection** (`Alt+N`) and the find dialog's scope option
(`Alt+I`), which widens the same search to files or the workspace dock.

## Opening Find

`Ctrl+F` (Edit → Find → Find…) opens the Find box for the active buffer. As you
type in the Find field the next match is **previewed live** — the cursor moves to
and selects the next match, and every match in the buffer is highlighted. As you
step through matches the status line reports the **current position and total**,
e.g. `Match 3 of 12`, or `no matches`.

The Find box keeps state for the duration it is open: the search pattern, the
replacement text, which field has focus, and the three toggles. Press `Esc` to
close it; it **remembers the last completed search** so `Find Next` / `Find
Previous` keep working afterward.

## Sticky highlights

By default the in-buffer match highlights are **sticky**: they stay visible after
the Find box closes (controlled by the `sticky_search_highlight` setting, default
`true`; set it `false` to clear highlights on close). **Toggle Search Highlights**
(Edit → Find, or the command palette) clears the highlights when shown, or
re-applies the last search when hidden; **Reset Search** / **Unhighlight Search**
clears them outright.

## Revealing Replace

`Ctrl+R` (Edit → Find → Find & Replace) opens the box already in **replace mode**,
which shows a Replace field below the Find field. From an already-open find box you
reveal and reach the Replace field by pressing **`Tab`** (or by **clicking** its
row). `Tab` toggles focus back and forth between the two fields; in find-only mode
`Tab` does nothing because there is no Replace field.

With focus on the **Find** field, `Enter` runs Find Next. With focus on the
**Replace** field, `Enter` runs **Replace All**; `Alt+Enter` runs Replace All from
either field. Replace All (`tui/src/app.rs::replace_all`) rewrites every match
in the buffer in one pass, skips modifying the buffer when the output equals
the input (preserving `dirty`, `preview`, and undo history, tested by
`find::replace_all_preserves_clean_state_on_noop_and_respects_read_only`), and
reports the count (e.g. `Replaced 7`). Opening Find on a read-only tab and
switching to Replace with `Alt+H` refuses Replace All, Replace Once, and Query
Replace with `status.read_only_blocked`.

## Clickable buttons

The find box renders clickable buttons (in addition to the keyboard shortcuts):

- A toggle-button row under the Find field for **Case**, **Word**, and **Regex** —
  clicking one flips that option (highlighted when on), the same as `Alt+C` /
  `Alt+W` / `Alt+R`.
- In replace mode, a button row under the Replace field with **Once** (replace the
  next match at/after the cursor, then highlight the following one), **Ask** (start
  the interactive query-replace), and **All** (Replace All).

## Find Next / Find Previous

`Ctrl+G` (`F3`) finds the next match and `Ctrl+Shift+G` (`Shift+F3`) the previous.
Each repeats the last completed search and **wraps around** the ends of the buffer
— the first match after the last, the last match before the first. They work
whether or not the box is open: while the box is open they use its current query,
and once it has closed they replay the remembered pattern. With nothing searched
yet they fall back to the selection, behaving like **Find Selection**.

## Find Selection

`Alt+N` / `Alt+P` (Edit → Find → Find Selection) jump to the next / previous
occurrence of the current selection **without opening the Find box**. With no
selection they use the word (symbol) under the cursor. The text is matched
literally (regex-escaped). This also seeds the remembered search, so a following
`Ctrl+G` continues from it.

## Toggles: Case, Whole Word, Regex

Inside the box, `Alt+C`, `Alt+W`, and `Alt+R` toggle the three match modes.
Toggling re-runs the search immediately (except during interactive query-replace,
which keeps the cursor put).

| Toggle         | Effect                                                     |
| -------------- | --------------------------------------------------------- |
| Case Sensitive | Match exact case (default: case-insensitive)              |
| Whole Word     | Match complete words only (wraps the pattern in `\b…\b`)  |
| Regex          | Treat the query as a regular expression                   |

The effective pattern is built from the query and the toggles: a non-regex query
is regex-escaped, Whole Word adds word boundaries, and case-insensitive search
prepends the `(?i)` flag. An empty query yields no pattern. An invalid regex shows
a "bad regex" message in the box rather than searching.

## Regex and capture groups

With Regex on, the query is a full regular expression and the **replacement string
supports capture groups**: `$1`, `$2`, … or `${name}` for named groups. For
example, finding `(\w+): (\w+)` and replacing with `$2: $1` swaps the two words
around the colon.

The replacement also interprets the escape sequences `\n` (newline), `\t` (tab),
`\r` (carriage return), and `\\` (literal backslash), so you can insert line breaks
or indentation. In plain-text (non-regex) mode the replacement is inserted
literally — `$1` and `\n` are taken verbatim, with no group expansion or escaping.

## Interactive query-replace

`Ctrl+Alt+R` (palette: **Query Replace**) starts an interactive, step-through
replacement. Type the query and replacement in the box, then press `Enter` to
begin. The box closes and Vix highlights the first match at or after the cursor and
prompts: `Query replace — y replace  n skip  ! rest  q quit`.

| Key            | Decision                                          |
| -------------- | ------------------------------------------------- |
| `y` / `Y` / Space | Replace this match, advance to the next        |
| `n` / `N` / Delete | Skip this match, advance to the next          |
| `!`            | Replace this and **all remaining** matches        |
| `q` / `Q` / Esc / Enter | Quit                                     |

Replacements honor the Regex toggle (capture groups and escapes expand exactly as
in Replace All). When a zero-width match (`$`, `^`, `\b`, `z*`) is encountered
(`tui/src/app.rs::qr_apply`), a match at the original end of the buffer is
consumed once on both `n` (skip) and `y`/`!` (replace), while elsewhere the
search advances past one original character (`find::query_replace_zero_width_matches_do_not_repeat_or_loop`).
When the matches run out, the status line reports how many were replaced (e.g.
`Query replace: replaced 5`); if there were none to begin with it reports
`Query replace: no matches`.

## Ex substitute (`:s` / `:%s`)

In the Vi, Spacemacs and Helix keymaps the `:` command line takes a bounded,
**literal** subset of Vim's `:substitute` (T841). Anything outside the subset
is refused with a translated status message **before the buffer is touched**:
no edit, no dirty flag, no undo step.

```text
[range]s{delim}{pattern}[{delim}{replacement}[{delim}[flags]]]
```

| Part | Accepted | Refused |
| ---- | -------- | ------- |
| Range | none (the cursor's line), `%` (every line) | any other (`1,5`, `.`, `'a,'b`, …): `status.ex_sub_range` |
| Name | `s` or any longer prefix of `substitute` (`su`, `sub`, …, `substitute`) | |
| Delimiter | any character except a letter, digit, blank, `\`, `"` or `\|` (Vim's rule), e.g. `/`, `#`, `,` | those: `status.ex_sub_delimiter` |
| Pattern | literal text; `\{delim}` and `\/` for the delimiter, `\\`, and `\.` `\*` `\[` `\]` `\~` `\^` `\$` for those characters; `^` not first and `$` not last are literal, as in Vim | an empty pattern (Vim's "last search"): `status.ex_sub_empty`; unescaped `.` `*` `[` `~`, a leading `^`, a trailing `$`, and every other backslash sequence (`\(`, `\<`, `\|`, `\v`, `\n`, …): `status.ex_sub_pattern` |
| Replacement | literal text; `&` is the matched text, `\&` `\~` `\\` `\{delim}` are literal, `\r` splits the line, `\t` is a tab; missing means empty (delete) | `~` (previous replacement) and every other backslash sequence (`\1`, `\u`, …): `status.ex_sub_replacement` |
| Flags | `g` (every match on a line; a repeated `g` toggles, as in Vim), `c` (confirm), trailing blanks | anything else, counts included: `status.ex_sub_flag` |

The command line drops leading blanks and colons, as Vim does, but not
trailing blanks (T847): in an unterminated `:s/a/b  ` they are part of the
replacement. Every other Ex command ignores trailing blanks (`:w `, `:q `).

Matching is case-sensitive and non-overlapping, line by line: without `g` only
the first match on each covered line is replaced. No match reports
`status.ex_sub_not_found`; a read-only buffer reports
`status.read_only_blocked`.

**One undo step.** Without `c`, every replacement is computed first and the
buffer is rewritten once (`Editor::set_content`), so a `:%s` with any number of
matches undoes in one step. The cursor goes to the first non-blank of the last
changed line and the status reads `status.ex_sub_done` (count and lines).

**Confirm (`c`).** The command reuses the interactive query-replace bar
(`QueryReplace`, `y` / `n` / `!` / `q` as above): the matches are planned up
front, the current one is highlighted, and each decision only records or skips
it. The buffer is **not** edited while asking (decision: Vim shows each
replacement as it is made; deferring keeps the whole command one undo step and
the planned offsets exact). When the matches run out, or on `q` / `Esc`, the
accepted ones are written as one undo step; quitting at the first match leaves
the buffer unchanged, and quitting later keeps the substitutions accepted so
far, as Vim does.

The parser and planner are pure (`vix_find_panel::substitute`: `parse`, `plan`,
`apply`); `tui/src/app/ex_substitute.rs` applies them to the active buffer.
Property tests (`crates/vix-find-panel/tests/substitute_props.rs`, T831)
check that `parse` never panics, that any pattern and replacement escaped as
the table above says parse back unchanged, that `plan`'s ranges are
ascending, non-overlapping, inside the text and each hold the pattern, and
that `apply(plan)` over arbitrary Unicode text equals a per-line
`str::replace` (only the first match per line without `g`).

## Find In Workspace → Dock

**Find → In: Workspace** (the find dialog's scope option, `Alt+I`; action id
`search.workspace_dock`, also on the
command palette as **Search in Workspace → Dock**) searches across every file
under the workspace root and lists the hits in the **bottom dock**.

It prompts for a term. While typing, `Alt+C` toggles case-sensitivity and `Alt+R`
toggles regex; the default is a case-insensitive literal search. On `Enter` it
builds the file index, scans each file's current text (open buffers are searched in
their possibly-unsaved state), and pushes one line per match into the dock in
`relpath:line:col: text` form, with a header `$ search "term"` and a trailing
`[N matches in M files]` summary. Matches are capped at 5,000.

Each result line in the dock is **click-to-jump**: clicking it opens the file and
moves the cursor to that line and column. See `crates/vix-bottom-dock/spec/index.md` for
the dock itself.

The dock and the workspace search panel both locate a match by its 1-based
Unicode scalar column in the full source line. Leading whitespace and combining
marks count toward the column. Clipping the preview or rendering a wide glyph
leaves the destination unchanged.

## Workspace-wide search & replace

A panel-based variant (`Ctrl+Shift+F`, or palette **Search in Workspace** /
**Search and Replace in Workspace**) searches incrementally across every file under
the workspace root, listing results as `path:line: text`; `↑` / `↓` navigate and
`Enter` opens a match. In the replace variant, `Tab` reaches the replacement field
and `Alt+Enter` (or `Enter` from the replace field) computes the replacement across
the workspace via the same `replace_all` engine and opens a **preview/confirm
overlay** listing each affected file with its match count (`relpath (n)`). Nothing
is written until the user confirms with `y`/`Enter`; `n`/`Esc` cancels (`↑`/`↓`
scroll the file list). On confirm the planned text is written and open buffers are
synced. Files over 2 MB and binary files are skipped, and results are capped.

### Scope and display cap (T864, PQ-04)

The panel's hit list is a **presentation** limit: it stops at 5,000 rows.
Replace All's **scope** is separate and complete: every file in the workspace
file index that the panel's path filter allows and whose current text (an
unsaved, read-only, or image buffer's, otherwise the file on disk — matching
`tui/src/app/replace_plan_job.rs::PlanSource` during both candidate discovery
and apply) matches the pattern as a whole string, found by a scan of its own
(`tui/src/app/replace_plan_job.rs` and `tui/src/app/remote_search.rs::replace_scan_snapshot`;
a remote workspace reads every file, since its search tool stops after 50,000
lines). The same size (2 MB), encoding, binary, ignore and path-filter rules as
the search apply. The preview lists every file with its own count and the title
gives the total, so
two files of 5,001 matching lines each preview as 10,002 replacements in 2
files even though the panel shows 5,000 hits.

When the file list itself is incomplete (the index is still being built in
the background, or was cut short at its 150,000-file cap), the preview says
so on a warning line and `y`/Enter refuse with that message: `!` applies to
the listed files only, a deliberate choice of partial scope (`!` as in Vim's
"force" commands). `!` also applies an ordinary preview.

### Bound to the previewed version (T864, PQ-01)

Each planned target records a fingerprint of the exact text its rewrite was
computed from. On confirm, the text the rewrite would replace is read again —
the dirty buffer for a file open with unsaved edits, otherwise the file
through the authority — and the target is written only while it still holds
that text. The plan is made from the same source, so a clean tab the file has
moved on from is planned from the file, not from its stale buffer (T970) (`App::apply_reviewed`, shared with Structural Replace in Workspace
and the editable search results; since T923 each review is an
[`EditPlan`](../../crates/vix-edit-plan/spec/index.md), applied by the App's
one apply path for every multi-file edit):

- **Changed since the preview** (edited on disk, or a dirty buffer edited
  again): skipped with a warning naming it. After the other targets are
  applied, the changed ones are planned again from their current text and a
  refreshed preview opens for just those, so the user reviews what will now
  be written (`y` applies, `n`/Esc leaves them alone).
- **Deleted since the preview**: reported and never recreated.
- **Read-only tab**: refused, as before (T653). So is a file this user may
  not write: the write is by rename, which would replace it anyway (T970).
- **Unreadable**: reported as that, not as changed, and not offered again
  (T970).
- **Dirty buffer**: changed in memory only, left dirty (T653).

The status line and Messages report what was actually replaced: the sum of
the per-file counts of the targets written, and how many files, not the
preview's totals. A content fingerprint rather than a modification time is
used because a rewrite within the clock's resolution, or one that keeps the
size, must still count as a change.

**Path filters** narrow the file set by regex against each file's workspace-relative
path: **Include path** (only matching paths are searched) and **Exclude path**
(matching paths are skipped). `Tab` cycles Find → (Replace) → Include path →
Exclude path. Empty filters impose no constraint, and an invalid (half-typed) regex
is treated as empty rather than hiding every file — for example Include `\.rs$`
limits to Rust files and Exclude `(^|/)target/` skips the build directory. See
`crates/vix-find-panel/spec/index.md`.

### Responsiveness (T869, PQ-08)

Typing in the panel never waits for a scan. A keystroke that changes the
result set (the query, a path filter, an `Alt` option) only **requests** a
search: `App::request_workspace_search` takes a snapshot of what the scan
reads (the file index, the workspace folders, the authority, and the text of
every open buffer that has a path) and hands it to a worker thread, and the
key handler returns (about 0.2 ms with 10,000 files). The worker runs the
same scan as before (`App::scan_index`, batched and memoized, T830; one
remote `rg`/`grep` on a remote authority, T715) and posts the hits it has
found, in index order, the first at once and then at most every 50 ms,
followed by the `N matches in M files` summary; the event loop installs them
on its next tick (`App::poll_workspace_search`).

- **Generations.** Every request takes a new generation and replaces the job
  before it; dropping a job cancels its scan (workers stop taking files, a
  remote tool is killed). An event tagged with any other generation is
  discarded, so a slow scan for an older query never overwrites a newer
  one's hits.
- **Display while searching.** The status line reads *Searching…*; the
  previous hits stay listed until the new generation's first hits arrive
  (then they are replaced, and later hits appended), so typing does not
  flash an empty list. A search that finds nothing clears them when it
  completes. The selection is kept in range as hits arrive.
- **Close.** `Esc` (and `Alt+I` continuing in the dock) drops the job, so
  the scan stops and nothing lands after the panel closed.
- **Unsaved buffers.** The scan reads open buffers as they were at the
  keystroke that requested it; an edit made while it runs is searched by the
  next request, never half-read by this one.
- **Actions that need the full list.** `Enter` on a hit and `Alt+E` (results as
  a buffer) first wait for the search in flight, so they act on the hits of the
  pattern as typed — the choice closest to Vim, where a command acts on what
  was typed, never on a stale list.
- **Planning a replace (T972).** A replace reads its files itself, so it does
  not depend on the hits. A local workspace of at most 500 indexed files is
  planned on the spot (after waiting for the search, as above). A larger or
  remote one is planned on a worker thread, for Replace in Files and for
  Structural Replace in Workspace (`tui/src/app/replace_plan_job.rs`): the
  status line reads *Planning replacement…*, `Esc` cancels, and every other
  key is ignored, so a key typed ahead cannot confirm a preview that has not
  appeared. The preview opens when the reads finish. After a replace is
  applied, such a workspace is searched again in the background too, and the
  panel's status then shows the new search (the Messages panel keeps the
  replaced count).
- **Unchanged.** Result order, the 5,000-hit cap, the file count, the path
  filter, the 2-character minimum and the skipped files are the same as the
  one-thread search, which still runs on the spot for a one-off refresh (after
  a replace is applied to a small local workspace) or when no thread can be
  started.

`tui/tests/authority_search.rs` proves the property with a delayed fake
authority whose reads wait until the test releases them: with a scan held
pending, a new query and `Esc` are both processed, and a stale generation
and a later buffer edit never reach the hits. Latency is measured by
`cargo bench --bench search_and_palette -- workspace_search` (key-to-return,
first result and completion separately) and
`tui/examples/workspace_search_latency.rs` (cold and warm percentiles);
numbers in `docs/performance`, § Workspace search latency.

## As implemented in Vix

The **`vix-find-panel`** crate owns both the box's **state** and the
**search/replace engine**, all pure functions over `&str` with **character**
offsets; the app renders the box, owns the buffer, and applies the returned text.

- `SearchBar` holds the `query`, `replace`, focused `field`, `scope`, `status`,
  and a `flags: Flags` bitset (T149) covering the replace/interactive mode
  toggles and the case-sensitive / smart-case / whole-word / regex match
  toggles — `flags.contains(Flags::REPLACING)` etc. rather than individual
  bool fields. `SearchBar::pattern` builds the effective regex (escaping,
  `\b…\b`, `(?i)`); `toggle_field` and `active_field_mut` drive `Tab` / typing;
  `Field` is one of `Query`, `Replace`, `IncludePath`, `ExcludePath`.
- Engine functions: `matches` (all `(start, end)` char ranges), `next_match` (first
  match at/after an offset), `replace_all` (returns new text + count), `replace_one`
  (single match at an offset, returns resume offset), and `unescape` (`\n` `\t` `\r`
  `\\` in a replacement template). `PathFilter::new` / `allows` implement the
  workspace include/exclude filters. `vix-workspace-search::WorkspaceSearch`
  is the same shape for the workspace-wide panel, also converted to a `Flags`
  bitset in T149.
- `Decision` and `QueryReplace` (the interactive query-replace session state)
  live directly in `tui/src/app.rs` — folded there from a former standalone
  `vix-query` crate in T151, whose sole consumer was always the App shell and
  which had no logic of its own to test in isolation.
- In `tui/src/app.rs`: `start_search` opens the box; `find_step` and `find_with`
  implement Find Next / Previous with wrap-around and highlight marks;
  `find_selection` implements Find Selection; `replace_all` does in-buffer Replace
  All; `begin_query_replace`, `qr_key`, and `qr_apply` run interactive query-replace
  (`Decision::Replace` / `Skip` / `ReplaceRest` / `Quit`); `search_workspace_to_dock`
  feeds the bottom dock; `workspace_replace_all` does the workspace-wide rewrite.
- Actions and bindings: `edit.find` (`Ctrl+F`), `edit.find_next` (`Ctrl+G`),
  `edit.find_prev` (`Ctrl+Shift+G`), `edit.query_replace` (`Ctrl+Alt+R`),
  `search.next_selection` / `search.prev_selection` (`Alt+N` / `Alt+P`), and
  `search.workspace_dock`. The Edit → Find submenu is defined by `EDIT_FIND` in
  `crates/vix-menu/src/lib.rs`. The `search` field and `crate::search` re-export (`Field`,
  `SearchBar`) connect the app to `vix-find-panel`.

## Acceptance tests (T813)

The [App acceptance tests](../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-2**: a workspace search hit in a file already open with unsaved edits lands in that tab at the match: `acceptance_search_hit_lands_in_the_open_unsaved_tab`.

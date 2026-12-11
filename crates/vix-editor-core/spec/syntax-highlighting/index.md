# Syntax highlighting

Highlighting is Tree-sitter. A grammar parses the buffer into a tree; a `.scm`
**query** maps captures in that tree to theme token names; the renderer paints
the resulting `(start, end, token)` ranges. Grammars are feature-gated (`lang-*`,
with `syntax-common` on by default and `syntax-all` for everything), and the
queries are embedded from the repo-root `langs/<lang>/highlights.scm` with
`rust-embed`.

## Injections

A query capture named `injection.content.<lang>` marks a region to highlight
with *another* language — code blocks in Markdown, `<script>` in HTML. Each
injected language gets its own parser and its own compiled query, built when the
buffer is created and reused for every highlight pass. An injection language
that is not compiled into the binary is skipped silently: the TUI owns the
screen, so nothing may write to stderr.

**A long injected region is parsed in a window (T977).** The injected parser
starts from nothing on every highlight pass, so its cost is the length of the
region. That is small for a code block or a paragraph, but a Markdown paragraph
of thousands of lines (a file with no blank line) is one `inline` region, and
parsing all of it took about 440 ms a frame for 46 KB. A region of 16 KiB or
more is therefore parsed only around the rows being highlighted: the wanted
byte range plus 1 KiB on each side, widened to whole lines and kept inside the
region (`code::injection_window`). The same file then draws in about 13 ms. A
shorter region is parsed whole, as before. The cost: a construct that opens
before the window and closes inside it (a code span or emphasis running over
more than a dozen lines) may be styled differently near the window's edge,
which is off screen.

## Compiled queries are cached

**A compiled query is built once per (language, query source) and shared for the
life of the process** — `code::QUERY_CACHE`, a thread-local map holding
`Rc<Query>`.

Compiling a `.scm` query is expensive: tens of milliseconds for a large grammar.
It used to happen inside every `Code::new`, which meant every file opened, every
*preview tab the explorer scans past with an arrow key*, and every split paid it
— plus once more for each injected language. Caching took opening a 200-line
Rust file from **26 ms to 0.6 ms**, and a 5,000-line file from 41 ms to 15 ms
(`cargo bench --bench editor_ops -- editor/open`).

Two properties make the cache safe:

- A compiled query is **immutable** once built, so sharing one between buffers
  cannot leak state between them.
- The key includes the query **source**, not just the language name, so a custom
  highlight override (a theme supplying its own `.scm`) never collides with the
  bundled query.

It is thread-local rather than global because `Code` is single-threaded by
construction — its injection parsers are `Rc<RefCell<Parser>>` — which keeps the
cache lock-free. Background *parsing* (buffers over 50 KB reparse on a worker
thread) moves trees, not queries, so it is unaffected.

## Highlight results are cached per range, at most 256 (T830)

`Editor::highlight_interval` memoizes the spans of each `(start, end)` byte
range it is asked for, so a frame that redraws the same viewport does not run
Tree-sitter again. Without soft wrap the renderer asks for one range per frame
(the visible rows); with soft wrap, one per visual row. An edit or a theme
change clears the cache.

The cache holds at most **`HIGHLIGHT_CACHE_ENTRIES` (256)** ranges per editor.
Storing a new range when it is full evicts the one read or stored least
recently, so the ranges the current screen uses stay, while scrolling through a
long file without editing no longer keeps one entry per scroll position (2,000
positions held 2,000 entries before). 256 is more rows than any real screen
shows, so soft wrap never evicts a range the same frame needs. An evicted range
asked for again is recomputed from the current tree, so it gives the same spans
as before. The eviction scans the entries once, only on a miss, which already
runs a query.

## Reparsing

Edits reparse incrementally: the tree is told what changed (`InputEdit`) and
Tree-sitter reuses the untouched subtrees. Buffers at or above
`ASYNC_PARSE_THRESHOLD` (50 KB) reparse on a background thread and install the
result when it arrives, with stale results rejected by an edit generation
counter, so typing in a large file never blocks on a parse. A newer edit
cancels the parse in flight; the worker then resets its parser before the
next request (T859). Tree-sitter otherwise resumes a cancelled parse on the
next call, so the next snapshot was parsed as the continuation of the old
one: its tree could hold the old text's nodes, and the half-finished state
grew by about 0.13 MiB per superseded keystroke at 7 MiB of Rust.

## The initial parse is async too (T121)

Opening a buffer at or above `ASYNC_PARSE_THRESHOLD` no longer blocks
`Code::new` on a synchronous whole-buffer `Parser::parse` — it requests the
same background-worker parse a post-edit reparse already used, and returns
immediately with `tree: None`. Every tree-dependent method already handled a
missing tree gracefully (returns no highlights/ranges rather than panicking),
so a freshly opened large file is simply unhighlighted — plain text — until
the host's next `poll_parse` call installs the result, typically one or two
frames later. This closed the actual gap plan T006/T121 found: opening a
100 MB file (`editor/open`, `2,500,000` lines) took **5.05 s** because the
*parse* was synchronous and unconditional, not because highlighting itself
was slow — highlight-query execution was already lazy and viewport-scoped
(`Code::highlight_interval`, called only by the render path, only for the
visible rows' byte range, via a range-scoped `QueryCursor`); nothing about
that layer needed to change.

Two correctness details this reuses/preserves rather than reinvents:

- **Generation-zero requests are real requests.** `Code::new` bumps
  `edit_gen` to `1` before requesting the initial async parse — mirroring
  what `edit_tree` already does before *its* `request_async_parse` call —
  because a freshly created `ParseWorker`'s own `installed` counter also
  starts at `0`; without the bump, `parse_pending`'s `requested > installed`
  check couldn't tell "generation 0 requested, not yet installed" apart from
  "nothing requested yet", and would read `0 > 0` = false while a real parse
  was genuinely in flight.
- **An edit made before the initial parse lands is not lost.** `insert`/
  `remove` gate on `self.parser.is_some()` (a grammar applies at all), not
  `self.tree.is_some()` (a tree exists yet) — the latter can be `None`
  during this window even though a grammar applies. `edit_tree` itself
  tolerates a `None` tree (there's nothing to call `.edit()` on, so it
  skips that step) but still bumps the generation and requests a fresh
  parse of the *current*, post-edit content either way. Without this, an
  edit made during the async-initial-parse window would go untracked: the
  in-flight parse (of the pre-edit text) would still match the unchanged
  generation and get installed as if it reflected the buffer's real content.

## Very large files: Tree-sitter off above 8 MiB (T830)

**A buffer larger than `SYNTAX_MAX_BYTES` (8 MiB, `vix_editor_core::code`)
when it is created gets no Tree-sitter parser**, even when its language has a
grammar: no parse tree, no worker thread, so no syntax highlighting,
textobjects, structural selection or comment/string ranges, and editing it is
plain-text editing. `Code::syntax_off_for_size` / `Editor::syntax_off_for_size`
report it, and opening such a file sets the status line to
`status.opened_syntax_off` ("Opened *path*; syntax highlighting is off for
files over 8 MiB") instead of `status.opened`. A file at or under the limit is
unchanged. Org's line-based highlighter has no tree and stays on.

The reason is memory, not latency. Everything that could block was already
off the UI thread (the initial and post-edit parses run on the worker, edits
reparse incrementally with `Tree::edit` and the old tree, and highlighting
queries only the visible rows), but the tree costs about 42 bytes of resident
memory per byte of text and the first parse about 140 ms per MiB: 64 MiB of
Rust held 2.7 GiB and took 10 s to color (`docs/performance`, § Tree-sitter on
very large files).

The size is checked once, when the buffer is built (the file is opened): a
buffer edited past 8 MiB keeps its tree, and one
edited below it stays plain until it is opened again. Vim has no size limit
but stops syntax highlighting for a window whose highlighting takes longer
than `'redrawtime'` (2 s) until `CTRL-L`; a fixed byte limit gives the same
outcome without first spending the time, and the same result every run.

See [`crates/vix-editor-core/spec/index.md`](../index.md) for the action catalog
and [`spec/test/index.md`](../../../../spec/test/index.md) for how the benchmark
that found the query cost is run.

## Traps

- An injected parser starts from nothing on every highlight pass, so a
  region's cost is its whole length each frame. Anything that can make one
  region huge needs the window in `code::injection_window` (T977).
- A buffer over `ASYNC_PARSE_THRESHOLD` (50,000 bytes) has no tree right
  after `Code::new`; a test that highlights a larger text at once gets no
  spans and must stay under it or wait for the parse (T977).

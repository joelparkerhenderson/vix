# Actions

The fully-custom terminal code-editor widget (owns the Tree-sitter grammars).
Vix's editor and host expose a flat catalog of named **actions** — the verbs a
key binding, menu item, or command-palette entry can invoke. Each action has
three spellings of one name:

- **kebab-case** — the canonical id used in `spec/<kebab>/index.md` and in
  documentation.
- **snake_case** — the Rust method on [`editor_core::Editor`] (see
  `crates/vix-editor-core/src/named.rs`) and the id accepted by `App::run_named_action`.
- **PascalCase** — the conceptual `Action` name.

The source of truth is [`actions.tsv`](actions.tsv): one row per action, three
columns (kebab / snake / Pascal).

## Dispatch

The host routes a snake_case id through `App::run_named_action(id)`:

- **Editing / motion** actions call the matching `Editor` method on the active
  tab (e.g. `cursor_up`, `select_word_left`, `duplicate_line`).
- **App- or mode-level** actions (tabs, splits, files, search, navigation)
  delegate to the existing dotted `run_action` ids (e.g. `vsplit` →
  `view.split_vertical`).
- **Not-yet-wired** actions (macros, shell/command/overwrite modes, suspend,
  autocomplete) are accepted and report a `status.action_todo` message rather
  than failing, so every catalog id is a no-surprise call.

Every action has a smoke test in `tui/tests/integration/catalog.rs`
(`catalog_<snake>()`), and its own page under `spec/<kebab>/index.md`.

## Large buffers (T749)

The buffer is a rope; nothing on a per-frame path copies or scans all of it.
`Code::get_content` (a full `String` copy) allocates once at the exact size
instead of growing by doubling. `Editor::max_line_width` (asked on every frame
to decide whether a horizontal scrollbar is needed) is cached on the buffer's
`revision` and computed by `Code::max_line_chars`, a scan of the rope's chunks
in place that skips counting any line no longer in bytes than the longest so
far (~20 ms per edit on a 100 MB file; an idle frame costs nothing). `Code::
from_rope` / `Editor::from_rope` build a buffer from a rope the host already
has. `code::full_text_scans()` counts this thread's whole-buffer passes
(`get_content`, `max_line_chars`) so tests can assert an idle frame makes
none.

`Code::changed_since(revision)` (T858) says which characters changed since an
earlier revision, as one range in the current text (`None` once the change is
more than 256 edits old, or for a revision the buffer never had): the text
before it is the old text and the text after it the old text shifted. It keeps
the position and length of the last 256 changes only, never their text, so a
cache keyed on `revision` can keep what it knew about the lines an edit did
not touch. `Editor::max_line_width` uses it: after an edit it measures only
the changed lines (split at `\n`, as `max_line_chars` splits them), and as
every other line is no wider than the widest one it remembered, the width
stays exact with no whole-buffer pass, however long since the last one.
Only when the edit narrowed that widest line itself, or the changed lines
are over 1 MiB, does it fall back to the rule above: a buffer of 4 MiB or
more reuses the old width while typing and rescans once 250 ms have passed;
a smaller one rescans at once. `Code::rope` hands out the rope itself for read-only walks; cloning it
is an O(1) structural share, which is how the Vi motions and operators read
the buffer without copying it (T843, `crates/vix-modal/spec/index.md` §
Design: motions).

## Grapheme segmentation across rope chunks

`code::RopeGraphemes` walks a `RopeSlice` one grapheme cluster at a time
without copying the text. A cluster that runs off the end of a rope chunk is
decided on a window (the cluster's text so far and the next chunk, as one
string starting at the cluster), never on a chunk that begins exactly where
the segmenter now is: `unicode-segmentation`'s `GraphemeCursor` then asks for
pre-context while already holding a running count of regional indicators and
adds the two, which split a flag in two when a chunk boundary fell between its
halves. The pre-context chunk handed back is cut to end exactly at the offset
the segmenter asks for. The test sweeps flags, ZWJ emoji, combining marks and
Indic conjuncts over many padding offsets so every alignment with a chunk
boundary is hit, and checks the result against the `String` segmentation.

## Mark layers under soft wrap

Soft wrap draws the same mark layers as the no-wrap view: highlight marks,
passive word-occurrence marks (reversed and dim), spell marks (red underline)
and LSP diagnostic marks (an underline in the severity color), each painted
per grapheme of every visual row, so a mark that crosses a wrap boundary
continues on the next row. **Inlay hints are the exception:** they insert
text into a line and so change the widths the wrap layout, the caret, scrolling
and mouse hit-testing are computed from; they are drawn only in the no-wrap
view (and, as there, only when the view is not horizontally scrolled). Hints
under soft wrap would need `visual_rows` to count their widths first.

## Code lens rows (T726)

`Editor::set_code_lenses(Vec<(line, label)>)` gives a line a **virtual row
above it** holding its lens titles (same-line labels joined with ` | `),
drawn dimmed in the inlay-hint style, indented to the line's own
indentation, with a blank gutter. A lens row is not buffer text: the cursor,
selections, line numbers, edits and every char offset are unchanged. Only
the line-to-screen-row mapping grows by one row per visible lensed line,
and it lives in one place (`lens.rs`'s `view_rows`/`rows_to_text` for the
no-wrap view, `wrap.rs`'s `visual_rows` for soft wrap), shared by every
render layer, `focus` (scrolls until the cursor's text row is inside the
view), `get_visible_cursor` and `cursor_from_mouse` (a click on a lens row
lands at the start of the line it annotates). A folded-away line shows no
lens; a lens past the buffer's end (stale after an edit) is skipped.
`Editor::text_screen_row(line, area)` gives hosts the same mapping to
anchor overlays. `clear_code_lenses`, `has_code_lenses` and `code_lens_at`
complete the API.

## Gutter signs (T753)

One cell per line, just right of the line numbers (column 0 when they are
hidden), holds one sign. Several features feed it; the editor draws the
highest-priority one, in both the no-wrap view and soft wrap (on a line's
first visual row only):

1. `▶` — the debugger's stopped line (`set_debug_line`);
2. `●` — a breakpoint (`set_breakpoints`);
3. `◆` / `◇` — an open / resolved comment thread
   (`set_comment_marks(Vec<(line, CommentMark)>)`, drawn without color: an
   open thread at full intensity, a resolved one in the line-number style,
   so it reads in a monochrome theme). One mark per line, an open thread
   winning; `comment_marks`, `comment_mark(line)` and `clear_comment_marks`
   complete the API;
4. `▎` — the diff or coverage bar (`set_gutter_marks`; the host shows git
   diff, coverage or a comparison there, one at a time). `set_gutter_signs`
   gives each marked line its own glyph instead of the bar, so the kinds
   differ in shape and not only in color (`spec/accessibility`): the host
   draws `+` / `~` / `_` for added / modified / deleted lines and `▎` / `~`
   / `!` for covered / partly covered / uncovered ones. `gutter_glyph(line)`
   reads it back; `set_gutter_marks` and `clear_gutter_marks` forget the
   glyphs.

Each render also records the screen cell the primary caret was painted at
(`drawn_caret()`, `None` when it is out of view or no cursor style is set),
in the soft-wrap and unwrapped layouts alike; the host puts the terminal's
own cursor there so a screen reader follows it.

A thread outranks the bar because someone put it on that line on purpose,
while the bar is ambient; every other changed line still shows its bar.
Until T753 the soft-wrap renderer drew only the bar, so a breakpoint or the
stopped line was missing there; both renderers now share
`draw_gutter_sign`.

## Forward delete

`delete` (the catalog's `delete` action) is `multi_delete(true)`, so it
behaves the same with one caret or several, in one undo step:

- A caret with a pending selection deletes the whole selection, single- or
  multi-line, forward or backward.
- A caret with no selection deletes exactly the one `char` at the caret —
  the unit cursor motion steps — so a multi-byte or wide (CJK) character
  goes whole, and a combining mark counts as a character of its own.
- In leading indentation it deletes one space or tab, never an indent unit
  (only backspace removes a whole indent). At the end of a line it joins the
  next line (a CRLF line loses its `\r` first); at the end of the buffer it
  is a no-op, never a backspace.
- Undo restores the text and the cursor from before the delete.

## New line

`insert_newline` (Enter) opens a line that keeps the current line's leading
whitespace up to the cursor exactly as written, tabs or spaces, whatever the
configured indent unit is: a tab-indented line (Go, a Makefile) keeps its tab
when the unit is four spaces. A buffer of unknown language gets no indent.

## Multiple carets (T622)

`multicursor.rs` keeps a primary caret (`cursor` + `selection`) and zero or
more extra carets. Carets keep their **add order**: the primary is always
the newest caret and the extras are oldest first. Moves and edits never
reorder them (two carets landing on one spot merge, the earlier one
winning), so "the newest caret" means the same thing before and after an
edit.

- **Adding.** `add_next_occurrence` (`spawn_multi_cursor`, Ctrl+D) selects
  the next occurrence of the selection (or the word at the cursor);
  `add_caret_above`/`add_caret_below` (`spawn_multi_cursor_up`/`_down`) add
  a bare caret one line from the newest caret, so repeating keeps going;
  `add_caret_at` is Alt+click; `column_select` grows a rectangle whose
  columns come from its oldest caret, so a short line in the middle doesn't
  narrow the lines after it. Every new caret becomes primary.
- **Skipping and removing.** `skip_occurrence(forward)`
  (`skip_multi_cursor`, `skip_multi_cursor_back`) moves the newest caret's
  selection on to the next (or previous) occurrence, wrapping around the
  buffer and passing over ranges another caret already holds.
  `remove_last_caret` (`remove_multi_cursor`) drops the newest caret and
  promotes the one before it; `clear_carets` (`remove_all_multi_cursors`)
  drops all the extras.
- **Selections.** `split_selection_into_lines`
  (`edit.split_selection_into_lines`, Helix/Kakoune `Alt-s`; also the
  catalog's `spawn_multi_cursor_select`) turns each selection into one per
  line it covers, without newlines; empty pieces (a blank line, or the
  column-0 end of a selection that stops after a newline) are dropped.
  `select_matches_in_selection(find)` (`edit.select_regex_in_selection`,
  Kakoune/Helix `s`) replaces the carets with one selection per match of
  `find` inside the selections, or in the whole buffer when nothing is
  selected; `find` returns byte ranges (what a regex reports) and the
  widget converts them to characters, so the widget needs no regex
  dependency. The App prompts for the pattern. Both put the primary on the
  last piece, and leave the carets alone when there is nothing to do.
- **Motions.** `multi_move(CaretMove, shift)` moves every caret: `Left`,
  `Right`, `Up`, `Down`, `WordLeft`, `WordRight`, `LineStart`, `LineEnd`,
  `TextStart` (first non-blank), `Home` (smart Home: first non-blank, or
  column 0 when already there) and `BufferStart`/`BufferEnd` (which merge
  the carets). With `shift` each caret extends its own selection. The named
  motions (`cursor_*`, `select_*`, `word_*`, `select_word_*`,
  `start_of_line`, `end_of_line`, `start_of_text[_toggle]`, `select_to_*`)
  route through it whenever extra carets exist, as do the keys (arrows,
  Ctrl+←/→, Home, End) and the App's Home/End/line-start/line-end. Page,
  half-page, paragraph and Go-menu jumps move the primary only.
- **Edits.** Typing, Enter, Backspace and Delete apply at every caret in one
  undo transaction (`multi_insert`, `multi_delete`). Copy with several
  carets copies every selection joined with newlines, in buffer order; Cut
  does the same and removes them; a paste (the clipboard or a bracketed
  terminal paste) with exactly one line per caret (ignoring one trailing
  newline) puts one line at each caret in buffer order, and otherwise puts
  the whole text at every caret (`multi_paste`, no re-indenting).
- **Per-caret edits.** For keymaps that compute one edit per selection
  (Helix), `caret_anchors` lists every caret as `(anchor, cursor)` (the
  primary first, then the extras in add order; a primary whose cursor is
  inside its selection, as Select All leaves it, reads as `(start, end)`),
  `set_caret_anchors` and `map_carets` install new ones, and
  `edit_selections(&[SelectionEdit])` replaces one range per caret with
  its own text, leaving each caret on a chosen part of what it inserted,
  as one undo step. Ranges are in the text before the edit; they are
  applied in buffer order with a running offset, and a range that starts
  inside one already applied, or repeats it exactly, merges into it.
  `indent_carets(outdent)` indents (or, with `outdent`, removes one indent from) every line any caret
  touches once, keeping each caret on its text. `multi_insert` and the
  paste are built on `edit_selections`.
- **Undo.** A multi-caret edit is one undo step. The history records only
  the primary caret, so Undo and Redo collapse the carets into it, at its
  position before (Undo) or after (Redo) the edit.
- **Cowork and LSP.** Every multi-caret edit goes through the rope's
  `insert`/`remove`, so the edit log carries one splice per caret in order
  and a peer's replay reproduces the buffer; `apply_remote_edits` keeps each
  extra caret on its character. LSP sync diffs whole texts (T615), so a
  multi-caret edit needs nothing special there.
- **Single-caret features.** Completion (T612) and snippets (T613) stay
  single-caret: with extra carets the completion popup closes and no
  request is made, an arriving completion list is ignored, accepting a
  completion first drops the extra carets, and Tab after a snippet prefix
  is the plain Tab key. Auto-pairing and overwrite mode are also skipped
  with extra carets.

## Sub-specs

- [Syntax highlighting](syntax-highlighting/index.md) — Tree-sitter grammars,
  injections, the compiled-query cache, and incremental/background reparsing.
- [Textobjects](textobjects/index.md) — function/class/parameter ranges and
  next/previous motions from bundled `textobjects.scm` queries (T616).

## Catalog

| kebab-case | snake_case | PascalCase |
| --- | --- | --- |
| `cursor-up` | `cursor_up` | `CursorUp` |
| `cursor-down` | `cursor_down` | `CursorDown` |
| `cursor-page-up` | `cursor_page_up` | `CursorPageUp` |
| `cursor-page-down` | `cursor_page_down` | `CursorPageDown` |
| `cursor-left` | `cursor_left` | `CursorLeft` |
| `cursor-right` | `cursor_right` | `CursorRight` |
| `cursor-start` | `cursor_start` | `CursorStart` |
| `cursor-end` | `cursor_end` | `CursorEnd` |
| `cursor-to-view-top` | `cursor_to_view_top` | `CursorToViewTop` |
| `cursor-to-view-center` | `cursor_to_view_center` | `CursorToViewCenter` |
| `cursor-to-view-bottom` | `cursor_to_view_bottom` | `CursorToViewBottom` |
| `select-to-start` | `select_to_start` | `SelectToStart` |
| `select-to-end` | `select_to_end` | `SelectToEnd` |
| `select-up` | `select_up` | `SelectUp` |
| `select-down` | `select_down` | `SelectDown` |
| `select-left` | `select_left` | `SelectLeft` |
| `select-right` | `select_right` | `SelectRight` |
| `word-right` | `word_right` | `WordRight` |
| `word-left` | `word_left` | `WordLeft` |
| `sub-word-right` | `sub_word_right` | `SubWordRight` |
| `sub-word-left` | `sub_word_left` | `SubWordLeft` |
| `select-word-right` | `select_word_right` | `SelectWordRight` |
| `select-word-left` | `select_word_left` | `SelectWordLeft` |
| `select-sub-word-right` | `select_sub_word_right` | `SelectSubWordRight` |
| `select-sub-word-left` | `select_sub_word_left` | `SelectSubWordLeft` |
| `delete-word-right` | `delete_word_right` | `DeleteWordRight` |
| `delete-word-left` | `delete_word_left` | `DeleteWordLeft` |
| `delete-sub-word-right` | `delete_sub_word_right` | `DeleteSubWordRight` |
| `delete-sub-word-left` | `delete_sub_word_left` | `DeleteSubWordLeft` |
| `select-line` | `select_line` | `SelectLine` |
| `select-to-start-of-line` | `select_to_start_of_line` | `SelectToStartOfLine` |
| `select-to-start-of-text` | `select_to_start_of_text` | `SelectToStartOfText` |
| `select-to-start-of-text-toggle` | `select_to_start_of_text_toggle` | `SelectToStartOfTextToggle` |
| `select-to-end-of-line` | `select_to_end_of_line` | `SelectToEndOfLine` |
| `paragraph-previous` | `paragraph_previous` | `ParagraphPrevious` |
| `paragraph-next` | `paragraph_next` | `ParagraphNext` |
| `select-to-paragraph-previous` | `select_to_paragraph_previous` | `SelectToParagraphPrevious` |
| `select-to-paragraph-next` | `select_to_paragraph_next` | `SelectToParagraphNext` |
| `insert-newline` | `insert_newline` | `InsertNewline` |
| `backspace` | `backspace` | `Backspace` |
| `delete` | `delete` | `Delete` |
| `insert-tab` | `insert_tab` | `InsertTab` |
| `save` | `save` | `Save` |
| `save-all` | `save_all` | `SaveAll` |
| `save-as` | `save_as` | `SaveAs` |
| `find` | `find` | `Find` |
| `find-literal` | `find_literal` | `FindLiteral` |
| `find-next` | `find_next` | `FindNext` |
| `find-previous` | `find_previous` | `FindPrevious` |
| `diff-next` | `diff_next` | `DiffNext` |
| `diff-previous` | `diff_previous` | `DiffPrevious` |
| `center` | `center` | `Center` |
| `undo` | `undo` | `Undo` |
| `redo` | `redo` | `Redo` |
| `copy` | `copy` | `Copy` |
| `copy-line` | `copy_line` | `CopyLine` |
| `cut` | `cut` | `Cut` |
| `cut-line` | `cut_line` | `CutLine` |
| `cut-to-line-end` | `cut_to_line_end` | `CutToLineEnd` |
| `select-word` | `select_word` | `SelectWord` |
| `duplicate` | `duplicate` | `Duplicate` |
| `duplicate-line` | `duplicate_line` | `DuplicateLine` |
| `delete-line` | `delete_line` | `DeleteLine` |
| `move-lines-up` | `move_lines_up` | `MoveLinesUp` |
| `move-lines-down` | `move_lines_down` | `MoveLinesDown` |
| `join-lines` | `join_lines` | `JoinLines` |
| `sort-lines` | `sort_lines` | `SortLines` |
| `sort-unique` | `sort_unique` | `SortUnique` |
| `reverse-lines` | `reverse_lines` | `ReverseLines` |
| `remove-duplicate-lines` | `remove_duplicate_lines` | `RemoveDuplicateLines` |
| `trim-trailing-whitespace` | `trim_trailing_whitespace` | `TrimTrailingWhitespace` |
| `indent-selection` | `indent_selection` | `IndentSelection` |
| `outdent-selection` | `outdent_selection` | `OutdentSelection` |
| `autocomplete` | `autocomplete` | `Autocomplete` |
| `cycle-autocomplete-back` | `cycle_autocomplete_back` | `CycleAutocompleteBack` |
| `outdent-line` | `outdent_line` | `OutdentLine` |
| `indent-line` | `indent_line` | `IndentLine` |
| `paste` | `paste` | `Paste` |
| `paste-primary` | `paste_primary` | `PastePrimary` |
| `select-all` | `select_all` | `SelectAll` |
| `open-file` | `open_file` | `OpenFile` |
| `start` | `start` | `Start` |
| `end` | `end` | `End` |
| `page-up` | `page_up` | `PageUp` |
| `page-down` | `page_down` | `PageDown` |
| `select-page-up` | `select_page_up` | `SelectPageUp` |
| `select-page-down` | `select_page_down` | `SelectPageDown` |
| `half-page-up` | `half_page_up` | `HalfPageUp` |
| `half-page-down` | `half_page_down` | `HalfPageDown` |
| `start-of-text` | `start_of_text` | `StartOfText` |
| `start-of-text-toggle` | `start_of_text_toggle` | `StartOfTextToggle` |
| `start-of-line` | `start_of_line` | `StartOfLine` |
| `end-of-line` | `end_of_line` | `EndOfLine` |
| `toggle-help` | `toggle_help` | `ToggleHelp` |
| `toggle-key-menu` | `toggle_key_menu` | `ToggleKeyMenu` |
| `toggle-diff-gutter` | `toggle_diff_gutter` | `ToggleDiffGutter` |
| `toggle-ruler` | `toggle_ruler` | `ToggleRuler` |
| `toggle-highlight-search` | `toggle_highlight_search` | `ToggleHighlightSearch` |
| `unhighlight-search` | `unhighlight_search` | `UnhighlightSearch` |
| `reset-search` | `reset_search` | `ResetSearch` |
| `clear-status` | `clear_status` | `ClearStatus` |
| `shell-mode` | `shell_mode` | `ShellMode` |
| `command-mode` | `command_mode` | `CommandMode` |
| `toggle-overwrite-mode` | `toggle_overwrite_mode` | `ToggleOverwriteMode` |
| `escape` | `escape` | `Escape` |
| `quit` | `quit` | `Quit` |
| `quit-all` | `quit_all` | `QuitAll` |
| `force-quit` | `force_quit` | `ForceQuit` |
| `add-tab` | `add_tab` | `AddTab` |
| `previous-tab` | `previous_tab` | `PreviousTab` |
| `next-tab` | `next_tab` | `NextTab` |
| `first-tab` | `first_tab` | `FirstTab` |
| `last-tab` | `last_tab` | `LastTab` |
| `next-split` | `next_split` | `NextSplit` |
| `previous-split` | `previous_split` | `PreviousSplit` |
| `first-split` | `first_split` | `FirstSplit` |
| `last-split` | `last_split` | `LastSplit` |
| `unsplit` | `unsplit` | `Unsplit` |
| `vsplit` | `vsplit` | `VSplit` |
| `hsplit` | `hsplit` | `HSplit` |
| `suspend` | `suspend` | `Suspend` |
| `scroll-up` | `scroll_up` | `ScrollUp` |
| `scroll-down` | `scroll_down` | `ScrollDown` |
| `spawn-multi-cursor` | `spawn_multi_cursor` | `SpawnMultiCursor` |
| `spawn-multi-cursor-up` | `spawn_multi_cursor_up` | `SpawnMultiCursorUp` |
| `spawn-multi-cursor-down` | `spawn_multi_cursor_down` | `SpawnMultiCursorDown` |
| `spawn-multi-cursor-select` | `spawn_multi_cursor_select` | `SpawnMultiCursorSelect` |
| `remove-multi-cursor` | `remove_multi_cursor` | `RemoveMultiCursor` |
| `remove-all-multi-cursors` | `remove_all_multi_cursors` | `RemoveAllMultiCursors` |
| `skip-multi-cursor` | `skip_multi_cursor` | `SkipMultiCursor` |
| `skip-multi-cursor-back` | `skip_multi_cursor_back` | `SkipMultiCursorBack` |
| `jump-to-matching-brace` | `jump_to_matching_brace` | `JumpToMatchingBrace` |
| `jump-line` | `jump_line` | `JumpLine` |
| `deselect` | `deselect` | `Deselect` |
| `clear-info` | `clear_info` | `ClearInfo` |
| `none` | `none` | `None` |

## Filler rows (T671)

`set_filler_rows(vec![(line, count)])` makes the unwrapped view draw `count`
blank hatched rows just before real line `line` (`line` equal to the line count
puts them after the last line); `clear_filler_rows`, `filler_rows`,
`filler_before(line)` and `display_row(line)` (a line's row within the view,
counting fillers and skipping folded lines) complete the API. Fillers are not
text: no caret, selection, syntax, mark or indent guide is ever drawn on one
(`view_rows` yields a `ViewRow::Filler` for each, which the layers skip), `cursor_from_mouse` maps a
click on one to the next real line, and `focus` scrolls until the caret's
display row fits. Soft wrap ignores them. Used by side-by-side Compare Files
(`crates/vix-diff-view/spec/index.md`).

## Fold and Unfold (T658)

Besides `toggle_fold` (fold or unfold the range starting at a line) and
`fold_all`/`unfold_all`, `Editor::fold(line)` folds the innermost open foldable
range that contains `line`, and `Editor::unfold(line)` removes the innermost
active fold that starts at or contains it. Neither ever toggles, so repeating
**View → Fold** folds outward one level at a time and repeating **View →
Unfold** opens inward. The cursor needn't be on a range's first line. The App
exposes them as `editor.fold` / `editor.unfold`; with nothing to change the
status bar says there is no fold.

A foldable line's first visual row shows its marker — `▸` folded, `▾` open —
in the gutter column just before the text, and a folded line ends with `...`;
both look the same with soft wrap on or off (continuation rows of a wrapped
line carry no marker).

## Collapsed folds and Move Line (T580)

Move Line Up/Down treats a collapsed fold as one block: the moved block is the cursor line plus its hidden body, and it swaps with the adjacent visible line plus *its* hidden body. A fold is never split or moved into, and other collapsed folds inside the swapped region keep their shape.

## Drag past the edge (T581)

A left-drag keeps extending the selection when the pointer leaves the text area: a pointer at or past the top or bottom edge scrolls one line and extends to the edge row; one left of the text clamps to the first column. The app keeps routing the drag to the editor wherever the pointer is, and calls `Editor::autoscroll_tick` from the main loop (polling every 50 ms while a drag is active), because terminals report drag only on motion.

## Shared buffers (Cowork, T692/T693)

`remote.rs` is the editor side of Cowork (`spec/cowork`), with no network
code. `start_edit_log`/`take_edit_log` report every local content change as a
`Splice` (`offset`, `delete`, `insert`, in characters); `apply_remote_edits`
replays another participant's splices without an undo step or a log entry,
keeping the cursor, selection and extra carets on their characters (an
insertion exactly at the cursor leaves it before the new text);
`set_remote_carets` hands the renderer other participants' carets and
selections, drawn as a colored cell and a tinted range. While the log is on
(`is_edit_logging`), the editor's own Undo and Redo do nothing, because remote
edits leave its history's offsets stale; the App routes undo through the
collaboration layer's per-participant stack instead.

## Undo tree inspection (T638)

`History` (`history.rs`) is a tree, and hosts can now read and walk it, not
just cycle branches with `switch_branch`:

- `History::nodes()` returns one `UndoNode` per live state, in creation
  order: `seq` (the state's stable id, its arena index; the root is `0`),
  `parent`, `children` (in creation order) and `timestamp` (Unix seconds
  when the state was recorded; `0` when unknown — a history persisted before
  T638 deserializes with no times). `History::current()` is the current
  state's `seq`; `History::path_to(seq)` is the root-to-`seq` path.
- `Editor::goto_undo_state(seq)` moves the buffer to any live state: it
  undoes up to the common ancestor, then redoes down the target's branch
  (pointing each node's active redo branch along the way), so the text and
  the history's current state always move together. It returns `false` and
  changes nothing for an unknown `seq`, or while the edit log is on
  (`is_edit_logging`, a shared Cowork buffer) — the same reason Undo and
  Redo do nothing there.
- `History` is `Clone`, so a host that previews states can snapshot it and
  put it back (`Code::set_history`) after returning to the starting state,
  leaving every branch's active-redo pointer as it was.

The timestamp is a `serde(default)` field, so undo files written by
`vix-undo-store` before T638 still load.

`History::squash_since(seq)` (T837) folds every state after `seq` on the
path to the current state into one, keeping the first state's
`state_before` and the last one's `state_after`, so one undo reverts them
all: the Vi keymap uses it to make a change (`ciw` and the text typed
after it) one undo step. It changes nothing and returns `false` when `seq`
is not an ancestor of the current state, fewer than two states follow it,
or a folded state other than the last has another branch (folding would
lose it). `Code::squash_history_since` wraps it and is refused while the
edit log is on, as Undo is.

### History cap (`max_items`)

`History::new(max_items)` bounds the number of live states (`0` means
unlimited; `Code` uses 1000). When a `push` takes the count past the cap,
pruning first drops the oldest **off-path leaves** (states not on the
root-to-current path), one at a time, so side branches go before any
state the current text depends on. Once only the root-to-current path is
left, the history is strictly linear and pruning drops the **oldest state
after the root**: `0 -> oldest -> next` becomes `0 -> next`, in O(1), so
linear editing stays bounded in memory. Consequences:

- The root (`seq` `0`) is never removed, but after such a prune it stands
  for the text the dropped state produced, not the buffer's original
  text; it takes over the dropped state's `timestamp`. Undo stops there:
  edits older than the cap can no longer be undone. Every remaining
  state's batch still replays exactly along the path from the root, so
  undo/redo, `path_to` and `goto_undo_state` keep working, and `seq`s
  stay stable (pruned ones become gaps).
- The cap is still soft where the path itself is short: the current state
  and the state right after the root (when it is the current one) are
  never dropped, so a cap below 2 cannot shrink the path further.
- Persistent undo (`vix-undo-store`) saves the history with a hash of the
  *current* text, and the cap's caches (live count, linear flag) are not
  serialized: they are recomputed on the first prune after loading, so a
  restored history keeps its cap and undoes back to its rebased root.
- Pruned slots stay tombstones and are never reused, so a long session's
  arena holds many. The leaf search for a branchy prune starts at a floor
  below which every slot is a tombstone (not serialized either; it is
  recomputed on the next prune), so its cost does not grow with every
  state the session has ever pruned. `crates/vix-editor-core/benches/core_ops.rs`
  (`core/history_push`) times `push` at the cap.
- A buffer's modified flag is the host's own (`vix-editor`'s `Tab::dirty`,
  cleared on save or reload), not derived from the history, so moving the
  root does not change it.

Property tests (`crates/vix-editor-core/tests/undo_props.rs`, T831) drive `Code` with arbitrary
batches of Unicode inserts and removes: undoing everything visits every
committed state in reverse and ends on the original text, redoing
everything visits them forward and ends on the final text, a branch made
after undoing a few steps still undoes to the original, and squashing the states
after any point skips exactly the folded intermediate states — every other
undo and redo step lands on the same text as without the squash.

Buffer property tests (`crates/vix-editor-core/tests/buffer_props.rs`, T831)
check `Code` against a naive `String` model over text with one- to
four-byte characters and `\n` line breaks: inserts and removes land where
the model says (with the same character, byte and line counts); `char_to_byte`,
`byte_to_char`, `char_to_line`, `byte_to_line`, `line_to_char`, `line_len`,
`point` and `offset` agree with counting by hand and round-trip; character
and byte slices return the model's text; inserting text and removing it again
(or removing a range and inserting what it held) restores the buffer; the edit
log replayed with `apply_remote` on the original text rebuilds the edited
text; outside the range `changed_since` reports, the text is the old prefix
and suffix; and `Editor::edit_selections` with non-overlapping edits gives the
same text whatever order the edits are given in (carets that land on the same
spot merge), and one undo restores the original.

## End-of-line virtual text (T614)

The widget can draw **virtual text** after a line's content: text that is shown
but is not in the buffer, so it is never edited, saved, selected or copied. It is
the shared primitive behind inline diagnostics (T614), and the one inline values
(T617) and color swatches (T620) build on.

- A host sets one list of `EolText { line, text, color }` per
  `VirtualTextLayer` with `Editor::set_eol_texts(layer, texts)`; an empty list
  (or `clear_eol_texts(layer)`) removes the layer. Layers are independent, so
  one producer never clobbers another's text. `VirtualTextLayer` is
  `#[non_exhaustive]`: a new producer adds a variant. The layers today are
  `Diagnostics` (LSP, T614), `TaskProblems` (problems matched in task
  output, T632; `crates/vix-tasks/spec/index.md`) and `DebugValues` (the
  debugger's inline variable values on the stopped line, T617;
  `crates/vix-dap/spec/index.md`) and `ColorSwatches` (a `■` in each
  document color's own color, T621; `crates/vix-lsp/spec/index.md`).
- Each text is drawn two columns after the line's last glyph (after any inline
  hints, the inline-blame note, or a folded line's `...`), **dimmed**, in its
  `color` when one is given. Several texts on one line are drawn in layer order,
  two columns apart. Only the text's first line is drawn.
- Text that does not fit is **truncated at the view's right edge**, by display
  width, ending in `…`. Nothing is drawn when not even the gap fits.
- Without soft wrap the text follows the line even when the view is
  horizontally scrolled. With soft wrap it is drawn on the line's last visual
  row.

Implemented in `crates/vix-editor-core/src/virtual_text.rs` (`VirtualTextLayer`, `EolText`,
`Editor::set_eol_texts` / `clear_eol_texts` / `eol_texts`, `draw_eol_texts`), called from
`draw_eol_note` in `crates/vix-editor-core/src/render.rs` and the soft-wrap
`render_visual_row` in `crates/vix-editor-core/src/wrap.rs`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The whole crate denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` outside tests. Every module reads through `get`, `get_mut`, iterators and small `checked_*` helpers (`sub_or`, `add_or`, `mul_or`; `add_u16`/`sub_u16` for screen columns; a `plus`/`minus` trait in `render`). **Declared (EDITOR-F1):** a coordinate past the top of its type is off-screen or past the text and a difference below zero is zero; movement and scrolling stop at the first and last line, column and row; a revision or generation counter that reached the top of `u64` restarts at 0; an unreadable theme entry has no style; a word or line lookup with no match is empty.

`Editor::set_cursor_line(line)` moves the cursor to the start of the 0-based `line` and returns `true`; a line the buffer does not have returns `false` and changes nothing (it used to move to the last line).

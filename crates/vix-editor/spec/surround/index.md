# Surround

Editor actions `edit.surround.paren` / `bracket` / `brace` / `angle` / `double_quote` / `single_quote` / `backtick`.

Wrap the active selection in a bracket or quote pair; repeating the same action on the wrapped text removes the pair (a toggle). With no selection, the empty pair is inserted and the cursor placed between the halves. A wrapped selection leaves a bare cursor after its new text.

From **Edit -> Surround** or the command palette. Dispatched by `App::surround`, which calls the shared `App::toggle_wrap` / `crate::affix` helper.

## Several selections

With several cursors or selections (Select All Occurrences, Split Selection into Lines, Add Cursor Above/Below), Surround acts on every one of them (T943), each on its own: a selection is wrapped, or unwrapped when it already starts and ends with the pair, and a bare cursor gets the empty pair with the cursor between the halves. The edits are one undo step. They go through `Editor::edit_selections`, which applies them in buffer order with a running offset, so each later cursor, on the same line or a later one, moves by the pairs inserted before it; each cursor ends after its own new text, or between the halves of its empty pair.

The other wrap actions share `App::toggle_wrap` and so behave the same with several cursors: the Org inline markers (`tools.insert.marker.*`), Org emphasis (`org.emphasis.*`) and the Org block wraps (`tools.insert.block.*`). Vix has no change-surround or delete-surround action; repeating a surround on a selection that holds the pair removes it.

Tested by `surround_wraps_every_selection_on_one_line_and_across_lines`, `surround_unwraps_every_selection_and_pairs_every_bare_caret` and `inline_markers_share_surround_and_wrap_every_selection` in `tui/tests/integration/editing.rs`.

See `spec/index/index.md` for the project overview and `crates/vix-editor-core/spec/index.md` for the full action catalog.

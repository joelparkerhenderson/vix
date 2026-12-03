# Conflict Tool

Parse Git merge-conflict markers, resolve the conflict under the cursor,
and list every conflict in a buffer for the Conflict overlay. Module
`conflict_tool`.

- menu "Git"
  - menuitem "Resolve Conflict at Cursor: Ours"
  - menuitem "Resolve Conflict at Cursor: Theirs"
  - menuitem "Resolve Conflict at Cursor: Both"
  - menuitem "Next Conflict"
  - menuitem "List Conflicts…"
  - menuitem "Merge Editor…"

A conflict block looks like:
```text
<<<<<<< HEAD
our lines
=======
their lines
>>>>>>> other-branch
```
[`find`] locates the block containing a given line; the host then replaces
that line range with the chosen side (ours / theirs / both) via
[`Resolution`]. This is the pre-existing per-cursor flow (`git.
conflict_ours`/`theirs`/`both` plus `git.conflict_next` to jump linearly);
it has no overview of how many conflicts remain or where they are.

## Conflict overlay (T556)

[`find_all`] walks the whole buffer once, collecting every conflict block
in source order (`find`'s own single-block scan, generalized). [`List`]
wraps that in the same shape every other list-and-jump panel in this
codebase uses (`vix-outline-panel`'s `Outline`, most directly) — a
`Vec<Conflict>` plus `selected`/`scroll`, built on the shared
`vix-list-state` navigation helpers (`up`/`down`/`page_up`/`page_down`/
`select_index`/`ensure_visible`), so the overlay's key handling is
mechanical, not bespoke.

**Git → List Conflicts…** (`git.conflict_list`) opens the overlay over
the active buffer. Each row previews both sides (their first line,
truncated to fit). `Enter` jumps the cursor to the selected conflict and
closes the overlay (mirroring `git.conflict_next`'s single-conflict jump,
but any-row instead of only "the next one"). A resolve key (`o`/`t`/`b`
for ours/theirs/both, matching the per-cursor actions' own letters)
resolves the highlighted conflict **without leaving the overlay** —
after any resolve, the host re-runs [`find_all`] against the buffer's
new content (a resolved block's line range no longer exists, so the
list can't just be patched in place) and clamps `selected` to the new,
shorter list. `Esc` closes without acting.

Workspace-wide (every conflicted file across the whole `git status`
output, not just the active buffer) is a deliberate non-goal for this
overlay — a natural follow-on, sized separately if wanted, not folded in
here to keep this change reviewable.

## Merge editor (T937)

**Git → Merge Editor…** (`git.merge_editor`, also in the command palette)
resolves a conflicted file in three panes, as IntelliJ's and VS Code's merge
editors do: **theirs** (the incoming side) on the left, the **result** in the
middle, **yours** (the current side, `HEAD`) on the right, and the **base**
(the common ancestor) between theirs and the result on demand. No key is
bound by default in any keymap: IntelliJ and VS Code bind none either.

It opens on the active file when git lists it as conflicted (`U`) or it
holds conflict markers, else on the first conflicted file of `git status`.
A file whose open buffer has unsaved edits is refused (save or revert it
first), since saving the merge replaces the buffer.

- **Where the versions come from.** The index's conflict stages
  (`vix_git::conflict_stages`: stage 1 the base, 2 yours, 3 theirs). When
  git has none (the file holds markers but is not in an unresolved merge),
  [`merge::from_markers`] reads the marker blocks as conflicts with an
  empty base, and the base pane is not offered.
- **The merge.** [`merge::merge3`] diffs the base against each side by line
  (`similar`, Myers) and groups the hunks of both sides whose base ranges
  overlap or touch, as git does. A group only one side changed, or both
  changed the same way, is a non-conflicting change; anything else is a
  conflict. The lines between groups are stable.
- **Decisions.** Each change (conflicting or not) takes one decision:
  accept the left pane (theirs), the right pane (yours), both (yours first,
  as `git.conflict_both`), or ignore both (keep the base). **Apply
  non-conflicting changes** takes the changed side of every
  non-conflicting change still without a decision, and leaves decisions
  already taken alone. Until then a non-conflicting change shows the base in
  the result, as IntelliJ's does; an undecided conflict shows (and saves)
  git-style markers, `<<<<<<< yours` / `=======` / `>>>>>>> theirs`.
- **Saving.** The result replaces the file's buffer (the file is opened if
  it was not) and goes through the normal **File → Save**. When every change
  has a decision and the saved text has no conflict marker, the file is
  marked resolved with `git add` and the editor closes; otherwise the
  editor stays open and the status line counts the changes left. Closing
  without saving changes nothing.
- **Accessibility.** A change line carries a gutter mark, `!` an undecided
  conflict, `~` a pending non-conflicting change, `✓` decided, so no state
  rests on color; the highlighted change is in reversed video. Each pane
  scrolls so the highlighted change is a third of the way down.

| Key | Effect |
| --- | --- |
| `n` / `↓` / `F7` | Next change |
| `p` / `↑` / `Shift+F7` | Previous change |
| `t` / `←` | Accept theirs (left) |
| `o` / `→` | Accept yours (right) |
| `b` | Accept both, yours first |
| `i` | Ignore both: keep the base |
| `u` | Undo the highlighted change's decision |
| `a` | Apply every non-conflicting change |
| `v` | Show or hide the base pane |
| `s` / `Ctrl+S` | Save (and mark resolved when nothing is left) |
| `Esc` / `q` | Close without saving |

Not built: editing the result pane in place (save, then edit the file),
whole-line or word-level choices inside a change, and a list of every
conflicted file of the merge (the editor takes one file at a time; reopen it
for the next).

Code: `crates/vix-conflict-tool/src/merge.rs` (`merge::merge3`,
`merge::from_markers`, `merge::MergeEditor`), `crates/vix-git/src/lib.rs::conflict_stages`,
`tui/src/app/git_merge.rs` (`App::open_merge_editor`, `App::git_merge_key`,
`App::git_merge_save`) and `tui/src/ui/choosers.rs::draw_git_merge`. Tests:
the module's unit tests (`merge::tests::one_sided_and_conflicting_changes_are_told_apart`,
`merge::tests::accepting_each_side_both_and_base_builds_the_result`),
`conflict_stages::a_conflicted_merge_has_base_yours_and_theirs_stages`
(a real merge in a scratch repository), and
`git::merge_editor_resolves_a_real_conflicted_merge_and_stages_it`,
`git::merge_editor_keys_move_decide_undo_and_close`,
`git::merge_editor_reads_markers_when_git_has_no_stages` (the App on a
real conflicted merge).

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Conflict markers are found with an iterator (`skip` and `find`) and the conflict block is read with `get` and `checked_add`, so no indexing or slicing remains; `None` (no complete block) is the answer if a line number did not fit. The refresh uses a subtraction with a declared fallback.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `CONFLICT-F1` | `len - 1` on an empty conflict list | entry `0` | With no conflicts there is nothing to select, and entry 0 is the neutral position. |
| `MERGE-F1` | a merge range that does not map onto the texts (`merge3`) | the whole file as one conflict | Cannot happen for ranges the diff produced; if it did, showing both whole versions loses nothing. |
| `MERGE-F2` | the applied-change count passing `usize::MAX` | the count stays at the maximum | The count is only reported. |

# Edit plan (vix-edit-plan)

One plan for every multi-file edit: files, ranges, new text, fingerprints,
creates, renames and deletes, applied through a host target. Built for T923,
after IntelliJ's declarative edits in
[`spec/lessons/intellij`](../../../spec/lessons/intellij/index.md).
An edit is described as data first and carried out second, so the same
description can be previewed, tested, checked against the files it was
planned from, or handed to another process.

## The plan

An `EditPlan` is an ordered list of `FileOp`s:

- **Edit** a file: its path, a `Change`, and the `Fingerprint` of the text
  the change was planned from (`None` when the planner could not read the
  file). A `Change` is either the **whole new text** or **ranges** with their
  new text, the ranges' columns counted in an `Encoding` (UTF-8, UTF-16 or
  UTF-32 code units, as a language server negotiates them).
- **Create** a file with its text (skipped when a file is already there,
  unless the operation says to overwrite).
- **Rename** a file (skipped when the source is gone, or the target exists
  and the operation does not say to overwrite).
- **Delete** a file, optionally bound to a fingerprint.

Every public type is `#[non_exhaustive]` and built through constructors
(`FileOp::edit`, `FileOp::create`, `FileOp::rename`, `FileOp::delete`,
`RangeEdit::new`, `Position::new`), so new kinds of operation can be added
without a breaking release.

**Fingerprint.** A 64-bit FNV-1a hash of the text's UTF-8 bytes: the same
text gives the same value in every process and on every platform, and
`Fingerprint::value` / `Fingerprint::from_value` store and restore it. A
content hash rather than a modification time, so a rewrite within the
clock's resolution, or one that keeps the size, is still noticed.

**Ranges.** `Change::apply` resolves each range against the text it is given:
a line past the end means the end of the text, a column past a line's end
means the end of that line, before its `\n` or `\r\n`, a column inside a
character means the character after it, a range given end-first is put in
order, and the edits apply from the last to the first so earlier positions
stay valid. Edits that start at one position read in their order in the
array, and a replacement there never consumes an insertion (T960).

## Applying a plan

`apply(plan, target)` carries the operations out in order against a
`Target`, the host: it says what text a path holds now (`Current`: the
text, missing, open read-only, or unreadable with a reason) and performs the
write, create, rename or delete. The crate does no I/O itself. Per
operation it returns one `FileOutcome`:

- **Written** (to the file), **Buffered** (to an open buffer only),
  **Unchanged** (the change left the text as it was, so nothing was written),
  **Created**, **Renamed** or **Deleted**;
- **Skipped** with a `Skip`: **Changed** (the text is not the text the
  fingerprint was taken of), **Missing**, **ReadOnly**, **Unreadable**,
  **Exists** (a create or rename would replace a file), or **Failed** (the
  write itself failed, with the reason).

A skipped operation changes nothing; the others still apply. Nothing is rolled
back automatically.

## Who builds plans

The App shell's one apply path is `tui/src/app/edit_plan.rs::App::apply_plan`,
which writes through the workspace authority (`vix_authority::current()`) or
into open buffers. Each source builds a plan and keeps its own policy for open
buffers (`PlanMode`), as it had before the plan type existed:

| Source | Builder | Change | Open buffers |
| --- | --- | --- | --- |
| Replace in Files, Structural Replace in Workspace, editable search results | `tui/src/app/replace_guard.rs::ReplaceReview::edit_plan` | whole text | read-only tab refused; dirty tab changed in its buffer only; otherwise written in the file's encoding and a clean tab refreshed ([`spec/find-and-replace`](../../../spec/find-and-replace/index.md), [`vix-workspace-search`](../../vix-workspace-search/spec/index.md)) |
| Language-server workspace edits (rename, code action, `workspace/applyEdit`, AT-6) | `tui/src/app/workspace_edit.rs::App::lsp_edit_plan` | ranges | open tab changed in its buffer and left unsaved; closed file rewritten; each change recorded for Revert Last Multi-File Edit ([`vix-lsp`](../../vix-lsp/spec/index.md) "Workspace edits") |
| A coding agent's `fs/write_text_file` | `tui/src/app/ai.rs::App::agent_edit_plan` | whole text | only the agent's target tab, as one edit, after the user accepts the hunks of its review; never the disk ([`vix-acp`](../../vix-acp/spec/index.md)) |

Creates, renames and deletes are part of the type and of `apply`, and the
App's target performs them through the authority; no source builds them yet
(language-server resource operations in `documentChanges` are not parsed).

## Tests

- `tests::an_edit_planned_from_older_text_is_skipped_and_the_rest_apply`,
  `tests::missing_read_only_unreadable_unchanged_and_failed_edits_are_reported`,
  `tests::creates_renames_and_deletes_keep_existing_files_unless_told`,
  `tests::ranges_resolve_in_the_negotiated_encoding`,
  `tests::fingerprints_are_stable_fnv1a` and two property tests, against an
  in-memory target.
- In the App, one plan built by each of the five sources and applied after its
  file (or, for an agent, its buffer) changed is skipped and the newer text
  kept: `tui/src/app/edit_plan/tests.rs`
  (`replace_in_files_plan_skips_a_changed_file`,
  `structural_replace_plan_skips_a_changed_file`,
  `editable_results_plan_skips_a_changed_file`,
  `language_server_plan_skips_a_changed_file`,
  `agent_plan_skips_a_changed_buffer`). The existing tests of each source
  (T653, T819, T864, AT-6, the ACP write tests) pass unchanged.

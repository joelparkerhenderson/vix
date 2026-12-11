# Plan: Org improvements from Org Mode Zero

**Status:** proposed (2026-12-11). Advice, not a spec: each step becomes a
requirement only through its task in [`tasks.md`](tasks.md) and the spec that
task changes. Evidence is in [`index.md`](index.md).

## Goal

Make Vix's Org support *correct* before making it *wider*: an Org user who
opens their existing files in Vix should see the same results Org gives for
the things they do every day (TODO states, logging, repeaters, dates, the
agenda, refile, capture), with no byte they did not touch changed, and
without fighting an Emacs that has the same folder open.

## Assessment

Vix already has more Org *surface* than Org Mode Zero: clocking, column view,
table formulas, archive, Babel, roam and contacts. What it lacks is *depth*
in the core daily loop, and a way to prove it:

1. **No external oracle.** Every Org test states Vix's own idea of Org.
   Nothing would catch a difference from Org that the author did not know.
2. **Whole-buffer rewrites.** Each Org command replaces the whole buffer.
   That is O(file) per keystroke-sized command, makes each undo step a copy
   of the file, and puts at risk anything keyed to positions (folds,
   bookmarks, diagnostics, other carets) as well as line-ending and BOM
   fidelity.
3. **Daily-loop gaps.** Fixed TODO keywords, no state-change logging, no
   repeaters, an agenda without warning periods or spans, single-file
   refile, no narrowing, no `#+STARTUP`.
4. **Sharing a folder with Emacs** is unguarded for cross-file writes.

The order below fixes the method first (honest table, splices, goldens), then
uses the goldens to add depth, then adds the safety and the comfort features.

## Phases

### Phase 1: the ground (T1007, T1008, T1009)

- **T1007, parity table.** One page section, area by area, Yes / Partial / No
  against Org 9.7, each Yes citing its tests. Cheap; it frames every later
  task and tells users the truth today.
- **T1008, splices.** `vix-org` functions return edits (byte or char ranges
  plus replacement text) instead of a new `String`; one host helper applies
  them as one undo step. This is the riskiest refactor and touches every Org
  command, so it goes before new commands are added on the old model.
- **T1009, goldens.** An opt-in recorder drives a pinned `emacs -Q --batch`
  over Vix-written cases; a gate test replays them through `vix-org`; a
  checked `KNOWN_DIFFS` list per area. Shares its harness with Run RX's
  T996 (editing-command oracles) so there is one recorder, not two.

### Phase 2: depth, checked by goldens (T1010, T1011, T1012)

- **T1010, TODO keywords and logging**, then **T1011, repeaters** (they
  depend on the keyword sets and on logging), then **T1012, agenda dates**
  (which needs repeaters to expand). Each lands with its golden cases.

### Phase 3: safety and structure (T1013, T1014, T1015)

- **T1013, coexist with Emacs**: `.#` locks and the hash check on every
  Org write that reaches a file on disk (agenda edits, archive, capture,
  refile). **T1014, cross-file refile** builds on it. **T1015, narrowing,
  `#+STARTUP` and remembered folds**, which also needs T1008 so folds
  survive edits.

### Phase 4: comfort (T1016, T1017, T1018, T1019)

- **T1016, capture** drafts, undo and `vix capture` from the shell.
- **T1017, writing stats and word goals.**
- **T1018, the Org index cache** with a budget, measured first: do it only
  if the measurement shows the agenda is slow on a large folder.
- **T1019, a board view**: ask the maintainer first; it is the only new
  surface in this plan.

## Order and parallelism

```text
T1007 ─┐
T1008 ─┼─> T1010 ─> T1011 ─> T1012
T1009 ─┘                 \
T1013 ─> T1014            T1018 (measure first)
T1008 ─> T1015
T1013 ─> T1016
T1017, T1019 (decision) independent
```

T1007, T1008, T1009 and T1013 can run as parallel worktree agents. T1008
touches `tui/src/app/org.rs` throughout, so nothing else that edits that file
should run beside it.

## What this plan does not do

- No Typst, DOCX or EPUB export, no motion layer, no global hotkey, no theme
  bundles (see [What Vix should not copy](index.md#what-vix-should-not-copy)).
- No new Org areas (habits, custom agenda commands, footnote editing) until
  T1009–T1012 are done; they become tasks only after the parity table shows
  where they rank.

## How we will know it worked

- The parity table has no "Partial" row in the daily loop (outline, TODO,
  logging, repeaters, dates, agenda, refile, capture).
- At least 300 Emacs-generated cases pass, with every difference listed and
  reasoned.
- A property test shows no Org command changes a byte outside the range it
  reports, for LF and CRLF files with and without a BOM.
- A user can keep Emacs open on the same folder and Vix never overwrites a
  locked or changed file.

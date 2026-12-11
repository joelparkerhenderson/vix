# Tasks: Org improvements from Org Mode Zero (Run OMZ)

Source: [`index.md`](index.md), a read-only study of ezjones/org-mode-zero at
`ce8c770`; strategy in [`plan.md`](plan.md). Ideas only: copy no Org Mode
Zero code, test, golden file or Emacs Lisp (GPL-3.0-or-later). IDs start at
T1007 because T1002–T1006 are already taken. The canonical queue is the repository-root
[`tasks.md`](../../../tasks.md); copy this run there when it is scheduled.

Order: T1007, T1008, T1009 and T1013 first (parallel); then T1010, T1011,
T1012; then T1014 and T1015; then T1016–T1018; T1019 needs the maintainer.

- [ ] **T1007 — An honest Org parity table.** Org Mode Zero publishes, area
  by area, Yes / Partial / No / Planned against Org in Emacs, with what is
  missing. Acceptance: [`crates/vix-org/spec`](../../../crates/vix-org/spec/index.md)
  gains a "Compared with Org" section with one row per area (outline and
  folding, cycling and narrowing, TODO keywords and logging, repeaters,
  priorities and tags, lists and checkboxes, tables and formulas, timestamps
  and dates, agenda, capture, refile, archive, links and IDs, properties and
  drawers, clocking, column view, Babel, export, search and sparse trees,
  roam), each marked Yes, Partial or No against Org 9.7 with what is missing
  in one line; each Yes and Partial cites the tests that cover it (checked by
  T920's spec-names-tests check); the user docs link to it; rows change in
  the same commit as the code that changes them.

- [ ] **T1008 — Org edits as splices, not whole-buffer rewrites.** Every Org
  command in `tui/src/app/org.rs` (17 `set_content` call sites) and
  `tui/src/app/roam.rs` (3) replaces the whole buffer. Acceptance: `vix-org`
  (and `vix-org-table`, `vix-org-capture`, `vix-roam` where they edit a
  buffer) returns a list of non-overlapping edits (range plus replacement)
  instead of a new `String`; one host helper applies a list as one undo step
  through `vix-editor-core`, mapping the cursor, selection, extra carets,
  folds and bookmarks through the edits; `set_content` no longer appears in
  the Org and roam hosts; a proptest over generated Org text (LF and CRLF,
  with and without a BOM) applies each command and checks that no byte
  outside the reported ranges changed and that an inserted newline matches
  the file's line ending; a test on a 3.5 MB generated Org file shows a
  TODO cycle near the end copies no more than the edited line (count bytes
  inserted and removed, not time); the vix-org spec states the rule.

- [ ] **T1009 — Emacs-generated Org goldens with a checked differences
  list.** Org Mode Zero runs 600 cases through Emacs 30.2 and lists each
  deliberate difference. Acceptance: an opt-in recorder (not in
  `scripts/check`; shared with Run RX's T996 so there is one harness) runs
  `emacs -Q --batch -l org` at a pinned version with `HOME` in a temp
  folder, `TZ=UTC`, `LC_ALL=C` and `current-time` fixed, over cases Vix
  writes fresh as `<name>.before.org` + `<name>.cmd` (command, heading or
  position, arguments, the Org variables it relies on), and writes
  `<name>.after.org`, with the Emacs and Org versions in a pin file; cases
  live under `crates/vix-org/tests/golden/<area>/`; a gate test replays each
  through `vix-org` without Emacs; a `KNOWN_DIFFS` list per area, each entry
  with a reason, fails when it names no case or when the case now matches;
  first cases cover what Vix already has: promote/demote, move subtree,
  new heading, checkbox and statistics cookies, priority up/down,
  schedule/deadline/timestamp insert, archive subtree, set tags, set
  property, table align and field motion (at least 120 cases); the vix-org
  spec documents how to add a case.

- [ ] **T1010 — TODO keyword sets and state-change logging.** Vix cycles none
  → `TODO` → `DONE` → none with a fixed list. Acceptance: keyword sets come
  from a setting (`org_todo_keywords`, Org's syntax: `TODO NEXT | DONE
  CANCELLED`, `(t!)`/`(w@/!)` markers) and from `#+TODO:`, `#+SEQ_TODO:`
  and `#+TYP_TODO:` lines in the file, the file winning; `C-c C-t` cycles
  within the set, `S-Left`/`S-Right` too, `C-S-Left`/`C-S-Right` change set;
  fast selection by key letter when a set defines them; entering a done
  state writes `CLOSED:` when `org_log_done` (or `#+STARTUP: logdone`) says
  so; `!` logs a timestamped state line and `@` prompts for a note, into
  `:LOGBOOK:` when `org_log_into_drawer` is on; the agenda, column view and
  statistics cookies use the same sets (`columns::todo_keywords` goes away);
  at least 40 T1009 goldens; spec and the Emacs-chords table updated; all
  new strings in every locale.

- [ ] **T1011 — Repeating tasks.** Marking a task with a `+1w`, `++1m` or
  `.+1d` repeater done in Org shifts its `SCHEDULED`/`DEADLINE` dates,
  resets the keyword to the set's first state, sets `LAST_REPEAT` and logs
  the state change; Vix leaves it `DONE`. Acceptance: `vix-org` implements
  the three repeater kinds (by count from the old date, catching up past
  today, and from today) for day, week, month and year units, with times and
  ranges kept, plus a warning or delay cookie beside the repeater
  (`<… +1w -2d>`); `org_log_repeat` and `#+STARTUP: nologrepeat` honoured;
  at least 50 T1009 goldens including month ends and leap days; dates are
  computed with `jiff` and checked arithmetic; spec updated.

- [ ] **T1012 — Agenda dates as Org computes them.** Acceptance: the agenda
  shows a deadline from `org_deadline_warning_days` (default 14) before it,
  or from its own `-Nd` cookie, with "In N d." / "N d. ago"; a past
  `SCHEDULED` item stays on today with "Sched. Nx:" until done; repeaters
  expand to every occurrence in the span; a done item is hidden by default;
  the view has a span (day, week, month) changed by `d`/`w`/`m`, moved by
  `f`/`b` and reset by `.`, as in Org; habits are out of scope; at least 25
  T1009-style goldens produced from `org-agenda-list` output on fixed dates;
  spec's Agenda views section updated; the menu item's `which-key` hints list
  the span keys by action name (T994's rule).

- [ ] **T1013 — Coexist with Emacs on one folder.** Org Mode Zero honours
  Emacs `.#name` locks and hash-checks files before every write. Acceptance:
  saving a buffer whose file has a live `.#name` lock beside it (a symlink
  or file naming the owning user, host and process id) asks first (*Save anyway* / cancel); Vix
  never creates or removes such a lock; every Org write that reaches a file
  that is not the active buffer (agenda `t`, archive to `<file>_archive`,
  capture to `file:`/`file+headline:`/`file+datetree:`/`id:`, cross-file
  refile from T1014) goes through the open buffer when the file is open, and
  otherwise through `vix-authority` with a hash check, refusing with a
  message when the file is locked or changed since it was read; tests plant
  a lock and a concurrent change for each path; spec rows in
  [`crates/vix-org/spec`](../../../crates/vix-org/spec/index.md) and the
  editor's save section.

- [ ] **T1014 — Cross-file refile.** Acceptance: `org.refile` targets are the
  headlines of the agenda file set (restriction lock and `org_agenda_files`
  rules) plus the current buffer, shown with their outline path and file;
  `org_refile_max_level` limits the depth; a refile across files writes the
  subtree into the target first and removes it from the source only after
  that succeeds, so a failure leaves it in both, never in neither; each
  buffer gets one undo step; refused under T1013's lock and conflict rules;
  `C-u C-c C-w` jumps to a target instead of moving; T1009 goldens for the
  in-file cases; spec updated.

- [ ] **T1015 — Narrow to subtree, `#+STARTUP`, remembered folds.**
  Acceptance: `org.narrow_subtree` (`C-x n s`) shows only the subtree at
  point and `org.widen` (`C-x n w`) restores; edits, search and motion stay
  inside the narrowed range; the status bar shows "Narrowed"; opening an Org
  file applies `#+STARTUP: overview | content | showall | showeverything`
  and folds drawers by default; fold state is remembered per file in the
  session store, keyed by a content hash, and wins over `#+STARTUP` when the
  hash matches; needs T1008 so folds survive Org edits; keymap and menu
  entries in every keymap family that has an Org layer; spec updated.

- [ ] **T1016 — Capture that cannot lose text, and capture from the shell.**
  Acceptance: an open capture prompt or review buffer is saved as a draft in
  the session store on every change and offered back after a crash or a
  quit; the confirmation message after filing offers *Undo capture*, which
  removes exactly the filed text (one undo step in the target); a
  `vix capture [-t <key>] [text…]` command files through the template
  without starting the UI (reading the text from stdin when none is given),
  through T1013's checks, and prints where it filed or why it refused; exit
  codes documented; the user docs show binding it to a desktop shortcut;
  spec in [`crates/vix-org-capture/spec`](../../../crates/vix-org-capture/spec/index.md).

- [ ] **T1017 — Writing stats with word goals.** Acceptance: the File
  Information panel (or a new Org section of it) shows words, characters
  and reading time for the file, the heading at point and the selection,
  counting prose only (headline text yes; keywords, drawers, planning lines,
  comments, tables and source blocks no; a link counts as its description);
  `#+WORD_GOAL:` in the file and a `WORD_GOAL` property on a heading show
  progress ("366 of 600 words"); counts update incrementally, not by
  rescanning the file per keystroke; screen-reader mode reads them as text;
  tests for each excluded element; strings in every locale.

- [ ] **T1018 — A cached Org index with a budget (measure first).**
  Acceptance: first measure building each agenda view on a generated folder
  of 500 Org files and 20 MB (`scripts/bench-large-file` or a new scenario)
  and record the figure in [`docs/performance`](../../../docs/performance/index.md);
  if the day agenda takes more than 200 ms, add an index cached by path,
  size, modified time and content hash, refreshed off the UI thread and
  shared by the agenda, refile targets, `id:` lookup and roam; budgets in
  `scripts/bench-budgets.json` with the T886 noise rules; if it is under the
  bar, close the task with the figure.

- [ ] **T1019 — A board view by TODO state (maintainer decision).** Org Mode
  Zero's user asked for Kanban columns by TODO state. Acceptance: present the
  maintainer a one-page sketch (columns from the keyword set of T1010 over
  the agenda scope, cards are headlines, moving a card is `org.cycle_todo`
  with logging); if approved, build it as a view like the agenda with tests
  and spec; otherwise record the decision in
  [`crates/vix-org/spec`](../../../crates/vix-org/spec/index.md).

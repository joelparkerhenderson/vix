# Git integration

Vix integrates with git by **shelling out to the user's `git` CLI** (so
credential helpers, SSH agents, and hooks behave exactly as on the command line)
and computing in-editor diff gutters in-process. The logic lives in the internal
`git` crate; the host caches git state and renders it.

**Status:** Phases 1–2 shipped — read-only awareness, a stage/unstage/commit
changes panel, branch switching, and push/pull/fetch. Conflicts are resolved by the
conflict tool: per block, from a list, or in the three-pane merge editor
(T937, [conflict tool spec](../../../vix-conflict-tool/spec/index.md)).

## Awareness (read-only)

- **Status bar** shows the current branch (with a `\u{2022}` dirty dot when the
  working tree has changes). **Clicking it opens the Git Changes panel.**
- **File explorer** shows a colored one-letter badge on changed tracked files:
  `M` (modified, yellow), `A` (added, green), `?` (untracked, green), `D`
  (deleted, red), `R` (renamed, cyan), `U` (conflicted, magenta).
- **Editor diff gutter** draws a colored bar in the line-number gutter for each
  line that differs from its committed (HEAD) version — green added, yellow
  modified, red deleted. Computed by diffing the buffer against its cached HEAD
  blob (`vix_git::diff_marks`, via the `similar` crate). Drawn in both the
  non-wrapped and soft-wrap views (in soft-wrap, the bar appears on a changed
  line's first visual row).

The cached git state (repo?, branch, changed files, HEAD blobs) refreshes at
startup, after each save, and after git actions.

## Changes panel (Git → Changes…, or the command palette)

A modal list of changed files, each showing a staged checkbox and its change
letter:

- `↑`/`↓` — move the selection.
- `Space` — toggle the selected file staged/unstaged; `s` stage, `u` unstage.
- `c` — commit: prompts for a message and runs `git commit` (only when something
  is staged). The prompt is **multi-line**: `Alt+Enter` inserts a newline, plain
  `Enter` submits, so subject + body messages are supported.
- `Enter` — open the selected file's changes against HEAD as a unified diff
  (the diff view, `vix-diff-view`). An open buffer's unsaved edits are
  included; a file that isn't in HEAD diffs against nothing (T657).
- `d` — discard the selected file's **unstaged** changes after a yes/no
  confirm (`vix_git::discard`, `git restore --worktree`); staged changes stay.
  An untracked file is refused, never deleted. Clean open buffers of the file
  reload from disk.
- `r` — refresh the status.
- `Esc` — close.

A left click on a row toggles its staged state.

## Diff against HEAD / the index (actions `git.diff_head`, `git.diff_index`)

**Git → Diff with HEAD** and **Git → Diff with Staged** (also in the
command palette) open the active file's unified diff against its committed or
its staged version, using the buffer's text so unsaved edits show (T657). An
identical file reports so in the status bar instead of opening an empty view.

## Gutter base (Git → Change Gutter Base…, action `git.gutter_base`, setting `git_gutter_base`)

The editor diff gutter compares the buffer against a configurable **base**
(T664), the `git_gutter_base` setting:

| Value | Compares against | Use |
| ----- | ---------------- | --- |
| `head` (default) | the last commit | everything not yet committed |
| `index` | the staged version | a staged hunk stops being marked (resolves T657's staged-hunk marking, ttt #951) |
| `disk` | the file as saved | exactly the unsaved edits |
| `branch:<name>` | the tip of that branch | an agent's or feature's whole change as you scroll |

An unrecognized value (or `branch:` with no name) means `head`. **Change
Gutter Base…** (also in the command palette) opens a list chooser — `head`,
`index`, `disk` and one `branch:<name>` row per local branch, the current base
preselected — and applies the choice for the session. A file absent from the
base (new, or not on that branch) compares against empty, so every line reads
as added. The base is part of the gutter cache key
`(path, buffer revision, base)`, so changing it recomputes at once; non-HEAD
base text is cached per path and dropped on every git refresh (save, commit,
checkout). The marks stay line-level (`vix_git::diff_marks`); the word-level
diff lives in the diff views, not the gutter. Stage Hunk, Unstage Hunk and hunk
navigation always work against HEAD/the index regardless of the gutter base.
Implemented by `vix_git::GutterBase` / `vix_git::rev_blob` and
`App::gutter_base_text` / `App::set_gutter_base`; the chooser reuses
`BranchChooser` with `gutter: true`.

## Blame (Git → Blame Line, action `git.blame`)

Annotates the **cursor's current line** with its `git blame` attribution in the
status bar: `L<line>: <short-hash> <author>, <YYYY-MM-DD> · <commit summary>`.
Lines not yet committed report `L<line>: not committed yet`.

### Inline blame (Git → Toggle Inline Blame, action `git.blame_inline`)

When enabled (the `inline_blame` setting, off by default), the cursor's line shows
its blame as a dimmed end-of-line annotation (`<author>, <date> · <summary>`),
updated as the cursor moves between lines. Implemented as an end-of-line note
channel on the editor (`Editor::set_eol_note`, non-wrapped view) refreshed by
`App::refresh_inline_blame`, which re-blames only when the cursor changes line
(cached in `blame_cache`). Uncommitted lines show "Not committed yet".

Blame runs `git blame --line-porcelain -L <n>,<n>` for the single line, invoked
from the file's own directory so git resolves the repository itself (robust to
symlinked workspace roots such as macOS `/var` → `/private/var`). The porcelain
output is parsed by `vix_git::parse_blame_porcelain` into a `BlameLine`
(`hash`, `author`, `date`, `summary`); the authored date is rendered in the
author's own time zone via a dependency-free epoch→civil-date conversion.

When the buffer has unsaved edits, both blames pass its text on stdin with
`--contents -`, so `<n>` is the line the user sees and edited lines report
"not committed yet" rather than another line's commit (T657).

## Branches and remotes (Git menu / command palette)

- **Switch Branch…** lists local branches in a chooser; `Enter` checks out the
  highlighted branch (`git switch`), then refreshes the cached state and the
  explorer, and reloads every **clean** open buffer from disk (dirty buffers are
  left untouched) via `Editor::reload_clean_from_disk`, reporting the count.
- **Pull / Push / Fetch** run `git pull` / `git push` / `git fetch` through the
  async Run Command pipeline, streaming output to the bottom dock; the cached git
  state refreshes when the command finishes.

## Roadmap

- Inline blame in the soft-wrap renderer (currently the non-wrapped view only).

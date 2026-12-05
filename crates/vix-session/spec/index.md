# Session restore

Per-workspace editor session, persisted with `confy`. Vix remembers what you
had open per workspace. When you relaunch in the same directory **with no file
given on the command line**, it reopens the previous session: the open files,
the focused tab, and each tab's cursor position.

Switching the project, workspace file, git worktree or remote first asks about
every unsaved tab; see the tabs spec, "Asking before every tab closes"
([`vix-editor`](../../vix-editor/spec/tabs/index.md)).

## Behavior

- **Save** — on exit (`App::on_exit`), Vix captures the current session and
  writes it to the per-workspace store. Untitled buffers, image tabs and PDF tabs are
  skipped; only saved files are recorded. So are files matching an
  `ephemeral_paths` glob (default `**/.git/**`, T662), so `COMMIT_EDITMSG` and
  rebase todo lists never reopen at a stale cursor.
- **Restore** — on startup, when no file argument is passed, `App::restore_session`
  loads the session for the current workspace root and reopens it. The fresh
  app's blank untitled buffer gives way to the first real file reopened (as
  any first file opened does, `vix-editor`'s spec). A
  status line reports how many files were restored. Files that no longer exist on
  disk are silently skipped.
- **Only what opened counts** (T965): a file that is gone, refused, or only
  asking first (over the size limit) has no tab, is not counted, and its saved
  cursor goes to no other file. The focused file is matched by path: if it did
  not open, the next saved file that did takes the focus, else the one before.
- **A workspace switch** restores the new workspace's session after dropping
  the old project's task commands and breakpoints (T964).
- Passing a file on the command line (`vix path…`) opens those files instead and
  does **not** restore the session.

## Storage

The session lives next to the [configuration](../../../docs/configuration/index.md) in the
`confy` config directory as a separate `session.toml` file, so it can be cleared
without touching preferences. It records one entry per workspace root, most
recently used first, capped at 50 workspaces. The workspace key is the
canonicalized root path, so symlinked paths map to one entry.

Schema (`vix::session`):

```toml
[[workspaces]]
root = "/home/you/project"
files = ["/home/you/project/src/main.rs", "/home/you/project/README.md"]
active = 0
cursors = [128, 0]
scrolls = [40, 0]

[workspaces.split]
focused = 0
# A binary tree of panes; leaves index into `files`.
[workspaces.split.tree.Split]
dir = "vertical"
ratio = 50
first.Leaf = 0
second.Leaf = 1
```

`acp_agent` and `acp_session` (both optional strings, T635) hold the last Agent
Client Protocol agent command started in the workspace and its session id, so
**AI → Resume Agent** works after a restart; see
[`vix-acp`](../../vix-acp/spec/index.md). Saving the workspace never forgets
them.

`scrolls` (the first visible line per file) and `split` (the pane-tree layout) are
optional — older session files without them still load (`#[serde(default)]`). The
split is restored only when every file reopened cleanly, so the recorded leaf
indices still line up with the tab order.

## Setting

`restore_session` (default `true`) in `config.toml` turns the feature off. With
it disabled, Vix always starts with a single empty buffer unless files are given
on the command line.

## Read-only loading (T731)

`Session::load` goes through `confy`, which creates a default `session.toml`
when none exists. `Session::load_existing` (and `load_existing_from` for an
explicit file) parses the file directly and never creates or writes one; a
missing or unreadable file is an empty session. The read-only `vix --mcp`
server ([`spec/mcp-server`](../../../spec/mcp-server/index.md)) uses it to
list the files Vix last had open in a workspace.

## Release notes seen (T826)

The top-level key `last_seen_version` (a string, e.g. `"3.0.0"`) records the
Vix version whose **Help → What's New** notes were last shown (see
`crates/vix-welcome-panel/spec/index.md`, § What's New). It is not a field of
`Session`, whose fields are fixed by the published 3.x API, but a key beside
them (`LAST_SEEN_VERSION_KEY`): `Session::last_seen_version` /
`last_seen_version_from(path)` read it without ever creating the file,
`Session::record_seen_version` / `record_seen_version_to(path, version)`
write it while keeping every saved workspace, and `Session::save` /
`save_to` keep the key the file already holds. A file without it (any file
written before T826, or by an older Vix that dropped it on save) reads as
`None`, which shows What's New once.

## Project task-runner state

`WorkspaceSession` also carries the private, per-user half of the `project.*`
action family's two-tier persistence (see `crates/vix-tasks/spec/index.md`
for the full picture; the shareable half is the host's `.vix/project.toml`,
outside this crate): six `project_cmd_*` fields (a resolved/edited lifecycle
command cache, one per slot: configure/compile/test/install/package/run), six
`project_history_*` fields (that slot's command run history, most-recent
last), and `project_last_command` (the most recently run project command of
any kind, for "repeat last task"). These are plain fields — not a
`vix_tasks` struct — so this crate stays a dependency-free leaf; the host
(`tui/src/app.rs`) converts at the call site. `App` loads them lazily, only once a
`project.*` action is first used in a run, and never overwrites them on exit
without having loaded them first, so a run that never touches project features
cannot silently wipe previously saved project state. A workspace switch
forgets them in memory, so the next use loads the new workspace's own and
nothing is saved under another project's key (T964).

## Script trust (T132)

`WorkspaceSession::scripts_trusted: Option<bool>` records whether this
workspace's project scripts (`.vix/scripts/*.rhai`, see
`crates/vix-script/spec/index.md`'s "Script discovery") are trusted to
load: `None` (not yet asked) is the safe default an older `session.toml`
loads as too. `Session::set_scripts_trusted(root, trusted)` is the only
way to change it — deliberately not `Session::set_workspace`, which also
bumps `visits` (a script-trust decision isn't a workspace "open") and
would otherwise require the caller to round-trip every other field on
that workspace's session just to flip this one.

`Session::set_workspace` (a captured session) carries `scripts_trusted` and
`remote_trusted` forward from the entry it replaces when the new one leaves
them unset, so saving a session on exit never forgets a trust decision
(fixed 2026-10-30, T714: it used to reset `scripts_trusted`).

## Jupyter evaluation trust (T734f)

`WorkspaceSession::jupyter_trusted: Option<bool>` records the answer "always
in this workspace" to the confirmation before an Org `src` block runs in a
Jupyter kernel (`spec/jupyter`): `Some(true)` runs this workspace's blocks
without asking and lets its own kernelspecs (`.venv`) be used; `None` (the
default, and what an older file loads as) keeps asking.
`Session::set_jupyter_trusted(root, trusted)` sets it like
`set_scripts_trusted` (a minimal entry for a new root, nothing else
touched), and `Session::set_workspace` carries it forward like the other
trust decisions.

## Remote workspaces (T713, T714)

A remote workspace's key (`root`) is its canonical `ssh://` name, so its
session, project state and trust are per host and path and never collide with
a local folder of the same path. `WorkspaceSession::remote_trusted:
Option<bool>` is that workspace's trust decision (`None` = not yet asked,
which an older file loads as); `Session::set_remote_trusted(root, trusted)`
changes only it. `Session::recent_remotes` lists the remote names opened
most recently first (at most `MAX_RECENT_REMOTES`, 10, no duplicates;
`Session::push_recent_remote`) for **File → Open Remote…**. Names never carry
a password: `ssh://` names hold only user, host, port and path.

## Debugger breakpoints (T617)

`WorkspaceSession::breakpoints` (`BreakpointRecord`: `path`, 1-based `line`,
and the optional `condition`, `hit_condition`, `log_message`) and
`function_breakpoints` (`FunctionBreakpointRecord`: `name`, optional
`condition`) hold the workspace's debugger breakpoints, so they survive a
restart. The host writes them from its breakpoint table when it saves the
session on exit and reads them back at startup, whether or not files were
given on the command line (see `crates/vix-dap/spec`). A workspace switch
drops the old workspace's line and function breakpoints and reads the new
one's (T964). An older file loads with
none (`#[serde(default)]`). Data and instruction breakpoints are tied to one
running program and are not saved.

## Bookmarks (T936)

The top-level key `bookmarks` (`BOOKMARKS_KEY`) is an array of tables, one
per bookmark of every workspace: the workspace key `root` (as
`WorkspaceSession::root`), the absolute `path`, the 1-based `line` and
`col`, and the optional `mnemonic` (`"0"`–`"9"` or `"A"`–`"Z"`, see
[Navigation](../../../spec/navigation/index.md#bookmarks)). Like
`last_seen_version` it is not a field of `Session` or `WorkspaceSession`,
whose fields are fixed by the published 3.x API, but a key beside them:
`Session::bookmarks(root)` / `bookmarks_from(path, root)` read one
workspace's (`BookmarkRecord`, `#[non_exhaustive]`, built with
`BookmarkRecord::new`) in the order they were saved, without ever creating
the file; `Session::record_bookmarks(root, marks)` /
`record_bookmarks_to(path, root, marks)` replace that workspace's and keep
everything else. `Session::save` / `save_to` and `record_seen_version` keep
the key the file already holds. When bookmarks are recorded, those of a
workspace the file no longer keeps a session for (one dropped past the most
recent 50) are dropped, so the file does not grow without bound; the
recorded workspace's own are always kept. A file without the key (any file
written before T936) reads as no bookmarks.

The host saves the bookmarks after the session (`App::save_session`) and
reads them back at startup and on a workspace switch
(`App::restore_bookmarks`); a run that never read them back and made none
leaves the saved ones alone. Tests:
`tests::bookmarks_round_trip_per_workspace_and_survive_other_writes` and
`tests::the_user_file_version_and_bookmarks_round_trip_in_the_isolated_config_dir`
in `crates/vix-session/src/lib.rs`, and
`tui/src/app/bookmarks/tests.rs::bookmarks_and_mnemonics_survive_a_session_save_and_restart`.

Jumping to a bookmark whose file no longer opens reports the failure and moves
no cursor (T965). The same holds for every other "open, then go to a line"
command, through `App::open_target`.

## Changelists (T941)

The top-level key `changelists` (`CHANGELISTS_KEY`) is an array of tables,
one per changelist of every workspace: the workspace key `root`, the list's
`name` (empty for the default list), its workspace-relative `files` and the
`shelved` files its last shelve stashed (see the
[git panel spec](../../vix-git/spec/git-panel/index.md#changelists-t941)).
Like `bookmarks` it is a key beside `Session`'s fields:
`Session::changelists(root)` / `changelists_from(path, root)` read one
workspace's (`ChangelistRecord`, `#[non_exhaustive]`, built with
`ChangelistRecord::new`) without ever creating the file;
`Session::record_changelists(root, lists)` / `record_changelists_to(path,
root, lists)` replace that workspace's and keep everything else, dropping
the lists of a workspace the file no longer keeps a session for. A default
list with no files and nothing shelved is not written. `Session::save`,
`record_seen_version` and `record_bookmarks` keep the key. A file without
it (any file written before T941) reads as no changelists.

The host writes the lists each time they change and reads them back when the
changes panel or a changelist action first needs them in a workspace
(`App::ensure_changelists`). Tests:
`tests::changelists_round_trip_per_workspace_and_survive_other_writes` in
`crates/vix-session/src/lib.rs` and
`tui/src/app/changelists/tests.rs::changelists_group_the_panel_move_files_and_survive_a_restart`.

## Roadmap

- Per-workspace "reopen last session" command for the disabled-by-default case.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-4**: after a crash, the restored session reopens every tab and offers the dirty file's backup: `acceptance_restart_restores_tabs_and_offers_unsaved_work`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Visit counts and ages use `checked_*`; the one product that remains is bounded by construction and carries an `RCA-EXC-2` expectation. A workspace whose age cannot be computed (a stored `last_visit` too far from `now` for `i64`) has no score and ranks after every workspace that does, as unknown rather than as oldest.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `SES-F1` | The visit count is at the top of `u32` | the current count | A visit count stops at its type's maximum; ranking only compares counts. This is a counter bound, not an input. |

# Git

Git integration: status/diff/staging via the git CLI.

Two layers:

- **Pure logic** (unit-tested, no I/O): [`parse_status`] turns
`git status --porcelain` output into [`FileStatus`] rows, [`cleanup_targets`]
sorts those rows into the fully and partly staged files a cleanup before
commit may rewrite or must skip (T938, [git panel](git-panel/index.md#cleanup-before-commit-t938)), and [`diff_marks`]
computes per-line editor-gutter [`LineMark`]s between a base text (HEAD by
default; the index, the saved file or a branch via [`GutterBase`] and the
`git_gutter_base` setting, T664 -- see
[git-integration](git-integration/index.md)) and the current buffer (via the
`similar` crate). The App marks only file tabs: images, PDFs and read-only
tabs named by a title rather than a path (a review, an HL7 reply, test
output) get no change gutter, where every line read as added.
- **Runners** (shell out to the `git` CLI): [`is_repo`], [`branch`],
[`status`], [`head_blob`], and the staging/commit helpers. Using the user's
own `git` means credential helpers, SSH agents, and hooks all behave exactly
as on the command line. [`staged_diff`] (T125) is one of these: it feeds
`git diff --staged` to the host's AI commit-message generator (the Git
panel's `g` key) — see `docs/menus/index.md`'s AI menu section. With
`ai = "off"` (T730) `g` warns that AI is off and runs neither `git diff` nor
the assistant.
[`run`] (T637) is the generic one: any argument list, run through the same
`PATH`-resolved `git` binary, stdout on success or a [`GitError`]. Its one
caller outside this crate is the Rhai plugin installer
(`crates/vix-script/spec/index.md`, "Plugins"), which needs
`clone`/`fetch`/`checkout`/`rev-parse` and has no dedicated runner for them.
Runners that feed git their input on stdin (`stage_content`, `apply_patch`,
`hash-object`) wait for git when the write meets a closed pipe and report
git's own failure (`GitError::Failed`): git may exit before reading, outside
a repository or on a bad argument. Only a broken pipe from a git that still
exits 0, or any other write error, is `GitError::Io`.
- **History** (T207): [`log`]/[`file_log`] (parsed by the pure, unit-tested
[`parse_log`]) list commits into a [`LogPanel`]; [`show_commit`]/
[`show_file_at`]/[`resolve_short_sha`] read a commit's diff or a file's
content at a revision. See [git-history](git-history/index.md).
- **Conflict stages** (T937): [`conflict_stages`] reads the three versions
  the index keeps for a file a merge left conflicted (`git show :1:path`,
  `:2:`, `:3:`: base, yours, theirs) into a [`ConflictStages`], each `None`
  when git has no such stage, and is `None` itself when neither side has
  one (the file is not in an unresolved merge). It feeds the merge editor
  (`crates/vix-conflict-tool/spec/index.md`, "Merge editor"); test
  `conflict_stages::a_conflicted_merge_has_base_yours_and_theirs_stages`.
- **Review** (T665): [`review_revision`] (T820) gives the object ids a range
  stands for now (`git rev-parse`, ids only, joined by spaces), which a
  review's comments record. [`review_diff`] gives the unified diff of a revision
range for **Git → Review Range…**; the multi-file model, comments and export
are in the `vix-review` crate (see
[its spec](../../vix-review/spec/index.md)).
- **Changelists** (T941): [`Changelists`] groups changed files into named
  lists (pure); [`commit_blockers`] names the staged files a list's commit
  would carry from another list, [`shelf_message`] gives the locale-independent stash message a list is
  shelved under, [`find_shelf`] finds the stash a list was
  shelved as, and the runners [`stage_paths`] and [`stash_push_paths`] stage
  or stash exactly a list's files; see the
  [git panel spec](git-panel/index.md#changelists-t941).
- **Stash and worktrees** (T634): [`parse_stash_list`]/
[`parse_worktree_list`] and their runners; see the section below.
- **Code owners** (T800i): [`CodeOwners`] parses a `CODEOWNERS` file and
names the owners of a path; see the section below.
- **Interactive rebase and cherry-pick** (T633): [`parse_todo`]/
[`serialize_todo`]/[`check_todo`]/[`plan`] and the [`RebaseTodo`] overlay
state (pure), with runners to start, continue and abort a rebase and to
cherry-pick a commit; see the section below.

## Stash list and worktrees (T634)

| Action                | Menu                         | Behavior |
| --------------------- | ---------------------------- | -------- |
| `git.stash_list`      | Git → Stash List…            | A chooser over `git stash list`: `Enter` shows the stash's diff (`git stash show -p`) in a read-only tab titled `stash@{N}`, the same as Browse Log; `a` applies it (`git stash apply`, kept); `p` pops it; `d`/`Delete` drops it after a confirmation |
| `git.worktree_add`    | Git → Worktree → Add…        | Prompt for a folder (relative to the workspace root, or absolute) and `git worktree add <path>`: a new branch named after the folder, from `HEAD` |
| `git.worktree_list`   | Git → Worktree → List…       | A chooser over `git worktree list --porcelain`, the current worktree highlighted and marked; `Enter` switches the workspace to it, `d` removes one after a confirmation, `a` adds one |
| `git.worktree_remove` | Git → Worktree → Remove…     | The same chooser, where `Enter` removes the highlighted worktree after a confirmation |

- **Pure parsers.** [`parse_stash_list`] reads the default `%gd: %gs` lines
  into [`StashEntry`] rows (index + message), skipping anything that isn't a
  `stash@{N}` line. [`parse_worktree_list`] reads the porcelain records into
  [`Worktree`]s: path, `HEAD`, a [`Checkout`] (branch without `refs/heads/`,
  detached, or bare), and the `locked`/`prunable` marks; unknown attribute
  lines are ignored so a newer git can't break it.
- **Runners.** [`stash_list`], [`stash_apply`], [`stash_pop_at`],
  [`stash_drop`], [`stash_show`] name a stash only as `stash@{N}` built from
  its index, so no typed text reaches git. [`worktree_list`],
  [`worktree_add`], [`worktree_remove`] refuse an empty, option-shaped
  (`-…`) or control-character path with `GitError::InvalidArgument` before
  starting git. Nothing passes `--force`: git itself refuses to remove a
  worktree with changes or untracked files, and that refusal is shown.
- **Destructive actions confirm first.** Dropping a stash and removing a
  worktree go through a yes/no `Confirm` (`ConfirmKind::GitStashDrop`,
  `GitWorktreeRemove`); the chooser closes under the question and comes back
  after it, either answer. The main worktree (the first record) and the one
  holding the workspace can't be removed from the chooser.
- **Switching reuses the project switch.** `Enter` on another worktree calls
  the same `App::switch_workspace` as **Project → Switch…**: it saves the
  current workspace's session, re-roots the explorer, LSP and git state, and
  restores the worktree's own saved session, so each worktree keeps its own
  open tabs. A bare or missing (`prunable`) worktree can't be opened.
- **Remote workspaces.** Every runner goes through `git_command`, so under a
  remote authority the stash and worktree commands run on the remote host,
  and the worktree paths git prints are that host's paths, which is what the
  authority opens on a switch.

Code: `crates/vix-git/src/stash.rs`, `crates/vix-git/src/worktree.rs`; the
choosers in `tui/src/app/git_stash_worktree.rs` and
`tui/src/ui/choosers.rs` (`draw_stash_chooser`, `draw_worktree_chooser`).
Tests: the parsers' unit tests, `crates/vix-git/tests/stash_worktree.rs`
(the runners against a temporary repository), and
`tui/tests/integration/git.rs` (the choosers end to end).

## Interactive rebase and cherry-pick (T633)

| Action                   | Menu                                  | Behavior |
| ------------------------ | ------------------------------------- | -------- |
| `git.rebase_interactive` | Git → Rebase → Interactive Rebase…    | Prompt for a base (a branch, tag, or commit such as `HEAD~3`), then open the todo overlay over the commits after it, oldest first; `Enter` runs `git rebase -i` with the edited list |
| `git.rebase_continue`    | Git → Rebase → Continue Rebase        | `git rebase --continue` after an `edit` stop or a resolved conflict |
| `git.rebase_abort`       | Git → Rebase → Abort Rebase           | `git rebase --abort`: the branch goes back where it was |
| `git.cherry_pick`        | Git → Rebase → Cherry-Pick…           | Prompt for a branch (or any revision), then list its commits that `HEAD` lacks in the Browse Log panel; `c` cherry-picks the highlighted one, `Enter` shows its diff |

The todo overlay's keys:

| Key              | Effect                                                         |
| ---------------- | -------------------------------------------------------------- |
| `↑` / `↓`        | Move the highlight                                             |
| `Alt+↑` / `Alt+↓` | Move the highlighted commit one row earlier / later           |
| `p`              | `pick`: keep the commit                                        |
| `r`              | `reword`: prompt for a new message (one line, replacing the whole message; prefilled with the subject); an empty answer keeps the commit's own message |
| `e`              | `edit`: stop after the commit so it can be amended             |
| `s`              | `squash`: meld into the commit above, keeping both messages    |
| `f`              | `fixup`: meld into the commit above, dropping this message     |
| `d`              | `drop`: leave the commit out (shown dimmed)                    |
| `Enter`          | Run the rebase                                                 |
| `Esc`            | Close without rebasing                                         |

- **No editor ever opens.** [`rebase_interactive`] runs `git rebase -i
  <base>` with `GIT_SEQUENCE_EDITOR` set to `printf '%s' "$VIX_REBASE_TODO"
  >`, which writes the prepared list over git's own, and `GIT_EDITOR=true`,
  which accepts the combined message git proposes for a `squash`. The list
  travels in the `VIX_REBASE_TODO` environment variable rather than a
  temporary file, so a remote host gets it too. This is the same trick as
  **Branch → Edit Description…**'s throwaway `GIT_EDITOR`. Every variable
  is set on the spawned git process alone (through `ProcessSpec::env`),
  never on Vix's own environment, which `unsafe_code = "forbid"` rules out
  anyway.
- **A typed reword message is never parsed by a shell.** [`plan`] turns a
  `reword` that has a message into `pick <sha>` followed by
  `exec git commit --amend --allow-empty -m "$VIX_REWORD_<n>"`, the message
  in that environment variable. A `reword` without a message stays a
  `reword`, which `GIT_EDITOR=true` leaves unchanged.
- **The list is Vix's, not git's.** [`rebase_commits`] resolves the base
  (`rev-parse --verify <base>^{commit}`, after refusing an empty or
  option-shaped one) and lists `<base>..HEAD` oldest first without merges,
  each a `pick`; that list replaces whatever git would have written, so
  `rebase.autoSquash` or `rebase.updateRefs` don't apply here.
- **Checked before git runs.** [`check_todo`] refuses a list whose first
  kept commit is a `squash` or `fixup` (git would stop with "cannot squash
  without a previous commit"); the overlay stays open with a status message.
- **Pure todo format.** [`parse_todo`] reads git's format: long or one-letter
  command words, `#` comments and blank lines skipped, and any other command
  (`exec`, `break`, `label`, `update-ref`, `fixup -C`, …) kept verbatim as
  [`TodoItem::Other`]; [`serialize_todo`] writes it back, so the two round-trip.
- **Stops.** An `edit`, or a conflict, leaves the rebase stopped
  ([`rebase_in_progress`]: git's `rebase-merge` or `rebase-apply` directory
  exists). The status bar says to use **Continue Rebase** or **Abort
  Rebase**; while one is stopped **Interactive Rebase…** won't start another.
  [`rebase_continue`] also runs with `GIT_EDITOR=true`.
- **Cherry-pick.** [`cherry_pick_candidates`] lists `HEAD..<rev>` (at most
  200), shown in the Browse Log panel with [`LogScope::Pick`];
  [`cherry_pick`] runs `git cherry-pick --end-of-options <sha>`. A conflict
  is git's error, shown in the message drawer.
- **Signing.** Rebasing, continuing and cherry-picking all write commits, so
  each first makes the same terminal-pinentry check as a commit (T570, below).
- After every run the git state and unmodified open buffers are refreshed.

Code: `crates/vix-git/src/rebase.rs`; the overlay and actions in
`tui/src/app/git_rebase.rs`, drawn by `draw_git_rebase` in
`tui/src/ui/choosers.rs`. Tests: the unit tests in `rebase.rs` (the todo
round trip, the plan, reordering), `crates/vix-git/tests/rebase.rs` (squash,
reorder/fixup/reword/drop, edit with continue and abort, and cherry-pick
against a temporary repository), and `tui/tests/integration/git.rs` (the
overlay and the cherry-pick list end to end).

## Sub-specs

- [diff-next](diff-next/index.md)
- [diff-previous](diff-previous/index.md)
- [git-history](git-history/index.md)
- [git-integration](git-integration/index.md)
- [git-panel](git-panel/index.md)
- [stage-hunk](stage-hunk/index.md)
- [toggle-diff-gutter](toggle-diff-gutter/index.md)
- [unstage-hunk](unstage-hunk/index.md)
- [word-diff](word-diff/index.md)

## Gutter diff budget (T574)

`diff_marks` runs on the UI thread ([inventory of blocking work](../../../spec/test/index.md#blocking-work-on-the-input-thread-t922)). It returns no marks when either side
exceeds 50,000 lines, and gives Myers a 40 ms deadline, after which the
diff degrades to a coarser (still valid) result rather than stalling a frame.

## Cargo features

- `process` (default on): the runners that start `git`. Off, the crate is only its data
  types and pure parsers (`parse_status`, `diff_marks`, `hunks`, `LogPanel`, …) and never
  starts a process. The root `git` feature enables it (`spec/cargo-features`, T595).

## Signing under a terminal pinentry (T570)

`pinentry_wants_tty(gpg_agent_conf)` reports whether the last `pinentry-program` line names
a curses or tty pinentry; `commit_signing_needs_tty(dir)` combines that with
`commit.gpgsign=true` (and a non-SSH `gpg.format`) for the user's `gpg-agent.conf`. Such a
pinentry opens `/dev/tty` itself, so under Vix's raw-mode screen it draws over the UI and
steals keystrokes. The host calls it before `git commit` and `git commit --amend`, and shows
`msg.git_signing_needs_tty` instead of running the commit.

## Gutter diff budget (T574)

`diff_marks` skips buffers over 50,000 lines and puts a 40 ms deadline on Myers. The
`tui/benches/gutter_diff.rs` Criterion bench keeps this honest: its `rewritten` rows (a few dozen
repeated lines in scrambled order, Myers' worst case) should stay near the deadline as the line
count grows, and `over_the_line_cap` should cost only the line count.


## Paths when Vix starts in a repository subdirectory (T650)

Every runner that takes a file path takes it **relative to `dir`** (the
workspace root), which may be a subdirectory of the working tree. Git reads
`HEAD:<path>` / `:<path>` blob names and `update-index --cacheinfo` paths from
the repository top level, and `git status --porcelain` prints top-level paths,
so the crate resolves `git rev-parse --show-cdup --show-prefix` once per
directory (cached; only successes are cached), runs each path-taking command
with the top level as its working directory, and joins the prefix onto the
path (resolving `.`/`..` lexically). [`status`] converts its rows back, so a
[`FileStatus`] path is relative to `dir` too, `../`-prefixed for a changed file
outside it; those rows round-trip through [`stage`]/[`unstage`]. A path that
can't be mapped (absolute, or climbing above the top level) is passed to git
unchanged from `dir`, so git reports its own error.

The top level is `dir` joined with `--show-cdup` (`sub/../`), not git's
absolute `--show-toplevel` (T715): that is the path as the machine running
git spells it, which under a remote or fake authority need not be one of the
authority's paths. Changing into `dir/sub/../` resolves `..` physically (a
local `chdir`, the SSH authority's `cd -P`), so it is the same directory,
symlinks included.

## Where git runs (T710, T715)

Every runner builds its `git` with `git_command`, through
`vix_authority::current().command(…)`: under the SSH authority git runs on
the remote host, in the remote working directory, and every path in its
output is a remote path relative to `dir`. Nothing here reads the
repository's files directly (the one local file read, `gpg-agent.conf`, is
the user's own signing setup). `tui/tests/authority_search.rs` runs
`status` and `head_blob` under a `FakeAuthority` and asserts the `git`
`command` call; `tui/tests/authority_ssh.rs` runs status over a fake `ssh`.

## No optional locks for read-only runs (T800b)

Every runner whose subcommand only reads (`READ_ONLY_SUBCOMMANDS`:
`status`, `diff`, `log`, `blame`, `show`, `rev-parse`, `ls-files`,
`rev-list`, `cat-file`, `ls-tree`, `for-each-ref`, `merge-base`,
`grep`, `describe`) runs with `GIT_OPTIONAL_LOCKS=0`, the environment
form of `git --no-optional-locks`, set on that one process through its
`ProcessSpec` (so a remote authority sets it where git runs). Without it,
`git status` takes `index.lock` to save refreshed stat data, and the
user's own `git add` or `git commit` beside Vix failed on that lock 25
times in 300 on the monorepo fixture ([`spec/git-monorepos`](../../../spec/git-monorepos/index.md)),
none with it, at the same speed. The subcommand is the first argument that
is not a global option (`git_subcommand` skips `--no-pager` and the values
of `-C` and `-c`). Every other subcommand (`add`, `commit`, `checkout`,
`update-index`, `stash`, `worktree`, `config`, …) may write and keeps
git's default; `stash list` and `worktree list` count as writers because
their subcommand does. `vix-git-graph` does the same for its `log` and
`for-each-ref` runs.

**The untracked cache is then saved only by the user's own git commands.**
With `core.untrackedCache=true`, git writes the cache into the index
only when it holds the index lock, so a status that never takes the lock
never saves it: on the fixture a status that only ever ran without locks
took 365 ms, against 142 ms once the cache was written. Any git command
the user runs that writes the index (`git status` on the command line,
`git add`, `git commit`, `git update-index --untracked-cache`) saves it,
and Vix's later runs read it. Vix never writes it itself and never changes
the user's git configuration.

Tests: `only_read_only_specs_skip_optional_locks` (the variable reaches
every read-only `ProcessSpec` and no writing one, whatever global options
come first), `every_runner_subcommand_is_classified` (each subcommand this
crate names is read-only or a listed writer), and
`status_never_makes_a_concurrent_git_add_fail` in
`crates/vix-git/tests/runners_r3.rs`: the lock-contention loop, `status`
over and over beside 150 `git add` runs, none failing (17 of 150 failed
with the variable removed).

## The racily clean index of a fresh clone (T933)

A status without optional locks also never saves what it learned about the
files. In a fresh clone most files are no older than the index itself (by
the second, git's rule when it is built without nanosecond timestamps, as on
macOS), so git cannot trust their stat data and hashes every one of them on
every status: on a 7,450-file repository about 1 s of CPU and an 84 MiB
peak per launch, forever, until the user runs a plain `git status`.

So the first status, `is_dirty` or `status_in` for a repository in a
session (`refresh_index_once`, keyed by its top level) first refreshes such
an index, once, whatever the outcome:

1. **Only locally, only when worth it.** Nothing happens under a remote
   authority, in split-index mode (`rev-parse --shared-index-path`), when
   `index.lock` exists, or when fewer than `REFRESH_MIN_RACY_ENTRIES`
   (1,000) entries and `REFRESH_MIN_RACY_BYTES` (16 MiB) of files are
   racily clean (`racy_entries`, from `git ls-files --debug`: an entry
   whose recorded mtime second is not older than the index's; about 10 ms
   on this repository). Below that, hashing costs a status milliseconds.
2. **Hash without the lock.** The index is copied beside itself with its
   modification time kept (a newer copy would hide the racy entries from
   git, which would then write their stat data unchecked; the refresh stops
   if the time cannot be kept), and
   `GIT_INDEX_FILE=<copy> git update-index -q --refresh --force-write-index`
   hashes them there and smudges whatever it cannot vouch for. The user's
   index and its lock are not touched while git works.
3. **Install the way git does.** `index.lock` is created exclusively (an
   existing lock means a git command is writing: give up), the refreshed
   copy is written into it with the index's permissions, the index is
   compared byte for byte with the copy that was refreshed (a difference
   means the user's git wrote meanwhile: give up, theirs wins), and the lock
   is renamed over the index. Every other way out removes our lock.

Why not `git update-index --refresh` on the index itself, or one status with
optional locks: either holds `index.lock` for the whole hash (about a second
at launch on the large repository), and a `git add` the user starts then
fails. Here the lock is held only to write and compare one file, once per
repository per session, and only for an index that needs it; a lock failure
is silent and never retried. The guarantee of T800b stands:
`status_never_makes_a_concurrent_git_add_fail` still sees 0 of 150 fail.

Measured on fresh `git clone --no-hardlinks` clones of this repository
(2,663 files, all of them racily clean; load about 20): each status as Vix
runs it took 0.28 s wall, 0.28 s CPU (user 0.17, sys 0.11) and a 25 MiB peak
before; the one refresh took 0.26 s wall and 0.26 s CPU; every status after
took 0.04 s wall, 0.04 s CPU and a 10 MiB peak.

Tests: `crates/vix-git/tests/index_refresh.rs`:
`a_racy_clean_index_is_written_once_per_session` (a racy scratch repository
of 1,024 files: the first status writes the index, no entry stays racy,
nothing is left beside it, later runs never write again),
`a_file_changed_behind_matching_stat_data_is_still_reported` (same size,
same mtime, ctime ignored: the refresh must hash, not copy stat data; it
fails if the copy gets a new time), `a_held_index_lock_is_left_alone_and_status_still_works`,
`a_small_racy_index_is_not_worth_a_lock`, `outside_a_repository_there_is_no_index`;
unit tests `index_refresh::tests` for the count and for `install` (an
unchanged index replaced, a changed one kept, a held lock left alone). Code:
`crates/vix-git/src/index_refresh.rs::refresh_racy_index`.

## Literal pathspecs (T651)

Every runner sets `GIT_LITERAL_PATHSPECS=1`, so a path is always a file name
and never a glob: staging `app/[id]/p` (a Next.js-style route folder) no longer
also stages `app/i/p`. No caller relies on pathspec magic; one that ever needs
it opts back in with `:(glob)`.

## Repository config cannot run code

A repository's own `.git/config` is untrusted input: opening a folder must
not run a program it names. Every runner except `git config` itself (so
`git config --get core.fsmonitor` still reads the real value, T800h) passes
`-c core.fsmonitor=false -c protocol.ext.allow=never -c protocol.fd.allow=never`,
and `diff`, `log` and `show` get `--no-ext-diff` right after the
subcommand (`with_no_ext_diff`). `diff.external` is not overridden with
`-c diff.external=`: git then runs an empty command and every diff fails.
Tests: `git_spec`'s argument checks and `a_repo_configured_external_diff_never_runs`
(a repository whose `diff.external` would leave a marker file: `diff`,
`log -p` and `show` all work and the marker never appears).

## When git state is read (T830, T800a)

The App keeps a snapshot of the workspace's git state: whether it is a
repository, the branch, and `git status --porcelain` (`App::refresh_git`,
three `git` runs). At startup that snapshot is taken **in the background**:
`App::start` calls `App::start_git_refresh`, which runs the same three
commands on a worker thread through the same authority slot, and
`App::poll_git_refresh` (from `App::tick`, ticking every 50 ms while it runs)
installs it. Until it lands the App shows "not a repository" (no branch, no
gutter), which renders correctly. When it lands the status-bar branch fills
in and the gutter caches are cleared, so the next frame computes the change
gutter of a tracked file.

**After a save, a rename or a finished command (T800a)** the snapshot is
read in the background too: those call `App::request_git_refresh`, which
only marks a refresh as wanted. The next `App::poll_git_refresh` starts one
when none is in flight, so a burst of requests in one frame (**Save All**, an
LSP rename that writes several files) costs one run. A request made while a
run is in flight waits for it, and another run starts after it lands: the
running one may have read the tree before the change that asked. While a
refresh is wanted or running, `App::git_refresh_busy` is true and the loop
ticks every 50 ms. Measured on the 100,000-file fixture of
[`spec/git-monorepos`](../../../spec/git-monorepos/index.md) with
`tui/examples/monorepo_probe.rs`: a save used to return after the whole
404 ms refresh, and now returns within a frame (numbers in that spec).

The change gutter stays right meanwhile. A request drops the cached texts of
the non-HEAD bases (the saved file, the index, a branch) at once, so a gutter
against `disk` sees the save straight away; the cached HEAD blobs are
dropped when the new snapshot lands, as after every refresh, so after a
commit made outside a git action (a terminal command, the user's own shell)
the gutter compares with the new HEAD from the frame the snapshot lands.

Everything that needs git state at once still reads it synchronously, and
that read supersedes a background one in flight, whose older answer is
dropped, and satisfies a wanted one: opening the Git panel, any git action
(a commit through Vix is one, so its gutter is never stale), and switching
the workspace (**Project → Switch…**, a worktree: the old repository's state must not
show for the new root, and Vim's own `:cd` has no background step either).
A snapshot taken for a workspace root the App has since left is dropped too.
`App::wait_for_git_refresh` blocks until nothing is wanted or in flight, for
tests, benches and the probe. Without the `git` capability
`start_git_refresh` and `request_git_refresh` do nothing.

Implemented in `tui/src/app/git_refresh.rs` (`GitSnapshot`, the job, polling)
and `tui/src/app/git.rs` (`GitSnapshot::take`, `App::apply_git_snapshot`).

### The file-system monitor hint (T800h)

Vix runs the user's `git`, so `core.fsmonitor` and `core.untrackedCache`
already speed up its status when they are set (on the
[T800 fixture](../../../spec/git-monorepos/index.md) 359 ms → 38 ms), but
Vix never sets them: they change the user's configuration and start a daemon.
Instead, when the whole-repository `git status` of a snapshot (background or
synchronous, `GitSnapshot::take`) takes longer than **200 ms**
(`SLOW_GIT_STATUS`) and `git config --get core.fsmonitor` finds no value,
the Messages dock gets one *advice* message (`msg.git_fsmonitor_hint`)
saying how long it took and naming `git config core.fsmonitor true` and
`git config core.untrackedCache true`.

- **Once per repository per session.** The key is the repository's
  `git rev-parse --show-toplevel`, so a second workspace in the same
  repository is not hinted again and another repository is. The set is not
  persisted: a new session hints again while the setting is still off.
- **Any value counts as set**, `false` and a hook path included: an explicit
  setting is the user's choice and is never second-guessed.
- **Only reads.** The check is one `git config --get` (and one `rev-parse`
  when it finds nothing) on the thread that ran the status, and only after a
  slow one; a fast status costs nothing extra. The configuration is never
  written.
- Scoped statuses (T800d, the Git panel's filter) are not timed: they are
  the fast path already.

The threshold is an App field (`git_slow_status`) so tests force the slow
path. Tests in `tui/src/app/git_refresh.rs`:
`a_slow_status_without_fsmonitor_hints_once_per_repository` (one hint after
repeated synchronous and background refreshes, another for a second
repository, the configuration unchanged),
`a_slow_status_with_fsmonitor_set_posts_no_hint` and
`a_fast_status_posts_no_hint`.
## Inline blame (T800e)

With `inline_blame` on (**Git → Toggle Inline Blame**, off by default) the
cursor's line shows its last commit, dimmed, after the line's text: author,
date and summary, or *uncommitted* for a line with unsaved or uncommitted
changes. Blaming one line (`git blame --line-porcelain -L n,n`, with
`--contents -` for an unsaved buffer) costs 18–101 ms on the 1,000-commit
fixture of [`spec/git-monorepos`](../../../spec/git-monorepos/index.md) and
more with longer history, so it **never runs on the UI thread**
(`tui/src/app/inline_blame.rs`):

- `App::refresh_inline_blame` (from `App::tick`) only notes where the
  cursor is: the file, the buffer's edit revision and the line. A move to
  another line, or an edit, clears the note at once.
- Once the cursor has **rested on one spot for 150 ms**, a worker thread runs
  `git rev-parse --verify -q HEAD` and the blame. A held `j` (a key every
  30–50 ms) therefore starts no blame at all; only the line it stops on is
  blamed. While a blame is owed or running, `App::inline_blame_busy` is true
  and the loop ticks every 50 ms, so the note appears 150–200 ms after the
  rest plus the blame's own time.
- **One blame runs at a time.** An answer for a spot the cursor has since
  left is **not shown**, only cached; the spot the cursor is on now is
  blamed after it.
- Answers are **cached per (file, `HEAD` revision, buffer edit revision,
  line)**, so returning to a line shows its note at once without running git.
  The `HEAD` part is the commit the last answer ran against. The cache is
  dropped when a git refresh lands (`App::apply_git_snapshot`: after a save,
  a rename, a finished command, any git action, so a commit or a checkout
  made in Vix or its terminal), when inline blame is turned off, and when it
  passes 4,096 entries. A commit made in another program with no file of the
  buffer changing shows the old note on lines already visited until the next
  refresh, the same staleness as the change gutter's cached `HEAD` blobs.
- Turning inline blame off clears the note and abandons a blame in flight
  (its worker's answer is discarded).

`App::wait_for_inline_blame` runs an owed blame without the rest and blocks
until it is shown, for tests and probes. Measured with
`monorepo_probe --blame FILE` (200 presses of `j` at a 30 ms key repeat
on the fixture's 1,017-line `renamed.rs`, the key and the tick after it): a
key took 113–116 ms p50 (p90 127–157 ms) before, and under 0.1 ms p50
(max 0.5 ms) after; the note for the line it stopped on appears about
320 ms after the last key (numbers in `spec/git-monorepos`).

## Partial clones (T800f)

In a partial clone (`git clone --filter=blob:none`) the blobs of past
revisions are not on disk, and git fetches each from the promisor remote
the first time a command needs it. **Git → Blame Line** (`git blame` steps
back through history one blob at a time, each a separate `git fetch`),
**File History** (`git log --follow` compares contents to find renames),
the commit diff Enter opens from the Git log, File History or the commit
graph (`git show`), and **Open File at Revision…** (`git show rev:path`)
can therefore wait on the network: blaming an old line of a 301-commit file
made 297 fetches and took 44 s from a remote on the same disk (numbers in
[`spec/git-monorepos`](../../../spec/git-monorepos/index.md#partial-clone-t800f)).

- **Which repositories.** `vix_git::is_partial_clone(dir)` reads
  `git config --get-regexp` for a true `remote.<name>.promisor` or an
  `extensions.partialClone` (`vix_git::parse_partial_clone`, pure). The App
  asks once per directory the command runs in and remembers the answer
  (`tui/src/app/git_fetch.rs`).
- **Partial clone: on a worker.** The action returns at once with the status
  *Fetching from the partial clone's remote…*, and the loop ticks every
  50 ms (`App::git_fetch_busy`) until `App::poll_git_fetch` (from
  `App::tick`) installs the answer exactly as the synchronous path would:
  the blame in the status line, the File History panel, the read-only diff
  or revision tab (closing the log or graph it came from), or the same
  error. The *Fetching…* status is cleared when the answer lands.
- **One at a time.** A newer request replaces the one in flight; the older
  one's answer is dropped (its `git` still finishes, and what it fetched
  stays in the clone).
- **Full clone: unchanged.** Nothing is fetched, so the commands run
  synchronously as before.
- Inline blame (T800e) already runs on a worker; in a partial clone its
  first answer for an old line takes as long as the fetches do.

`App::wait_for_git_fetch` blocks until the answer is installed, for tests
and probes. Tests in `tui/src/app/git_fetch_tests.rs`: the full-clone path
stays synchronous; blame, File History and its diff, Open File at Revision
and a graph diff land from a worker in a repository marked partial; a newer
request replaces an older one; and a real `--filter=blob:none` clone of a
local filtering remote is detected and blamed from a worker.

## Path scopes (T800d)

In a monorepo a whole-repository `git status`, `git grep` or `git log` pays
for every subproject; limited to the one being worked on it pays for that one
(on the [T800 fixture](../../../spec/git-monorepos/index.md) status 359 ms →
23 ms, `git grep` 1.86 s → 59 ms). [`PathScope`] names what a command covers:

| Scope | Pathspec | Status rows it keeps |
| ----- | -------- | -------------------- |
| `Repository` (default) | none | every row, `../` ones included |
| `Workspace` | `-- .` | rows inside the workspace root (no `../` row) |
| `Dir("services/p20")` | `-- services/p20` | rows equal to the directory or below it, whole path components only (`services/p2` does not hold `services/p20`) |

- **Pure.** [`PathScope::pathspec`] gives the text after `--` (relative to the
  workspace root, where Vix runs git; a directory starting with `:` gets a
  `./` so git never reads it as pathspec magic) and [`PathScope::contains`]
  tests a status row as [`status`] gives it (root-relative, `../` outside,
  T650). [`merge_scoped_status`] replaces the rows inside a scope with a scoped
  run's rows, where the first replaced row was, and keeps every other row.
- **Runners.** [`status_in`] runs `git status --porcelain -- <pathspec>` and
  makes the paths root-relative as [`status`] does; [`workspace_prefix`] is
  the root's `--show-prefix` (non-empty when the workspace was opened below
  the top level, the case `Workspace` exists for).
- **In the App.** The Git menu has **In Subproject ▸** (**Status**,
  **Changes…**, **Log**, **Grep…**: `git.status_subproject`,
  `git.changes_subproject`, `git.log_subproject`, `git.grep_subproject`) and
  **In Workspace Folder ▸** (**Status**, **Changes…**: `git.status_workspace`,
  `git.changes_workspace`), each with a palette entry. The subproject is the
  active file's nearest one, the same lookup as **Project → Subproject**
  (`crates/vix-tasks/spec`, Subprojects); without one each says
  `status.project_no_subproject` and runs nothing. Status, Log and Grep stream
  `git --no-pager status|log -- <dir>` and `git --no-pager grep -n -e
  <pattern> -- <dir>` into the bottom dock; **Grep…**'s prompt names the
  directory, and the scope is used by that one search only. **In Workspace
  Folder** is offered whatever the root; at the top level it lists what the
  unscoped command lists.
- **The Changes panel keeps the whole repository by default** (T800 decision,
  as Vim's fugitive `:Git` status): **Git → Changes…** always opens unscoped.
  The scoped entries open it filtered, re-reading only their scope
  ([`status_in`] merged into the cached status, so the rest of the status the
  explorer and the status bar use is kept); see
  [git-panel](git-panel/index.md) for `f`. A background refresh in flight is
  dropped and asked for again, so rows outside the scope catch up off the UI
  thread.

Code: `crates/vix-git/src/scope.rs`, `tui/src/app/git.rs`
(`open_git_panel_scoped`, `refresh_git_panel`, `git_panel_rows`). Tests: the
unit tests in `scope.rs` and `tui/src/app/git/scope_tests.rs` (a two-subproject
repository, a workspace opened at a subdirectory, a sparse checkout whose
out-of-cone files never read as deleted).

## Code owners (T800i)

**Git → Code Owners** (`git.code_owners`, with a palette entry) says on the
status line who owns the active file, and the **Tools → File Information**
panel gains a *Code owners* row, both from the repository's `CODEOWNERS`
file. The parser and matcher are pure ([`CodeOwners`]); the host reads the
file through the workspace's authority, so it works on a remote workspace.

- **Which file.** The first of [`CODEOWNERS_LOCATIONS`] that exists below
  the repository's top level: `.github/CODEOWNERS`, `CODEOWNERS`,
  `docs/CODEOWNERS` (GitHub's order, first found wins), then
  `.gitlab/CODEOWNERS` (GitLab's extra location, tried last; T800i
  decision). [`codeowners_location`] picks it; [`repo_toplevel`] is the
  top level, and the active file's path is the workspace root's
  [`workspace_prefix`] plus its root-relative path, so a workspace opened
  below the top level matches the same rules. Without the `git` capability,
  or outside a working tree, the workspace root stands for the top level. A
  file over [`MAX_CODEOWNERS_BYTES`] (3 MiB, GitHub's limit), binary or
  unreadable is not parsed; the action reports it.
- **Lines.** Blank lines and `#` comments are skipped, and so is the rest of a
  line from a token that starts with `#`. A line is a pattern and its
  owners (`@user`, `@org/team`, an email address), whitespace-separated; a
  backslash escapes a space or a `#` in a pattern. Skipped as unusable: a
  `!` negation (neither forge supports one) and a pattern with no path in it
  (`/`). A rule with no owners gives the files **no owner** (GitHub).
- **Patterns** are gitignore-style, case-sensitive, matched against the
  `/`-separated path from the top level: a leading `/` or a `/` in the
  middle anchors the pattern there, otherwise it matches at any depth
  (`apps/`, `*.js`, `logo.png`); a trailing `/` names a directory; a
  pattern that matches a directory owns everything below it; `*` and `?`
  stay inside one component, `**` is any number of whole components (none
  included), and `**` inside a component is one `*`. The one exception,
  documented by GitHub: a pattern whose last component is a bare `*` owns
  only the files directly in its directory (`/docs/*` owns a file in `docs/`,
  not one in a folder below it). Character classes (`[a-z]`) are not supported (GitHub does
  not support them either): `[` at the start of a line begins a section, and
  elsewhere it is a literal character. Matching runs a small automaton over
  path components and linear wildcard matching inside one, so no pattern
  makes it exponential.
- **Last match wins.** For the rules before any section header, the last one
  that matches gives the owners ([`CodeOwners::owners_of`]).
- **GitLab sections.** `[Name]`, `^[Name]` (optional) and `[Name][2]`
  (approvals) headers, with default owners after them, start a section
  ([`OwnerSection`]); headers whose names differ only in case are one
  section. Each section picks its own last match, so a file can have owners
  from several sections; a section rule with no owners takes the section's
  defaults. A header whose bracket does not close, or with an empty name, is
  skipped. Each [`OwnerMatch`] carries the section, the winning pattern, its
  owners and its line.
- **Shown as** the owners of each group joined with `; `, a section as
  `[Name] @a @b`, no owner as *none* (`code_owners_row` in
  [`vix-file-information-panel`](../../vix-file-information-panel/spec/index.md)).
  The status line adds the file and the rules' lines:
  `services/p2/src/main.rs: @p2-team; [Security] @security (.github/CODEOWNERS,
  line 3, 6)`. When no rule names the file it says so
  (`status.code_owners_unowned`); without a `CODEOWNERS` file it lists where
  it looked (`status.code_owners_no_file`) and the panel has no such row.

Code: `crates/vix-git/src/codeowners.rs`, `tui/src/app/code_owners.rs`.
Tests: the unit tests in `codeowners.rs`, the `codeowners` fuzz target
(`fuzz/fuzz_targets/codeowners.rs`: total on any text and path; every rule
and section on a real line; at most one match per group, each naming a rule),
and `code_owners_name_the_nested_owner_of_the_active_file` in
`tui/tests/integration/git.rs` (a nested match, `.github/` over the root
file, a GitLab section, a workspace opened below the top level).

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Status, gutter and blame parsing use `chars`, `get`, `checked_*` and `skip` instead of slicing and casts. **Changed:** a blame entry whose `author-time` or `author-tz` is malformed (a zone that is not a sign and four digits with minutes below 60) is no longer read as time 0 or offset 0: the entry is `None`, as for any other unreadable entry. **Declared (GIT-F1):** outside a repository, or when git fails, the branch list is empty; a rebase todo line with no action word or hash is kept as an `Other` line; moving a rebase commit past either end does nothing. Diff run ends carry an `RCA-EXC-2` proof.

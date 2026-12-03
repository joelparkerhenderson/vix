# Git monorepos

**Status:** research done (T800, 2026-11-28); the fixes are tasks T800a–T800i
in [`tasks.md`](../../tasks.md), each to land with its own before-and-after
numbers measured on the fixture below. Owning specs of the code read:
[`crates/vix-git/spec`](../../crates/vix-git/spec/index.md),
[`crates/vix-tasks/spec`](../../crates/vix-tasks/spec/index.md) (Subprojects),
[`crates/vix-palette/spec`](../../crates/vix-palette/spec/index.md) (File index),
[`crates/vix-workspace-search/spec`](../../crates/vix-workspace-search/spec/index.md),
[`crates/vix-lsp/spec`](../../crates/vix-lsp/spec/index.md).

## Question

What is slow or wrong when Vix opens a large git monorepo (100,000 files,
many subprojects, a sparse checkout, a partial clone, `core.fsmonitor`)?
This page records what was measured, ranks it, and names the task for each
confirmed finding. Nothing in the editor changed in T800 itself, except a
measuring example, `tui/examples/monorepo_probe.rs`.

## Fixture

A generated repository, so every follow-up can measure the same tree:

- 100,001 tracked files: 40 subprojects `services/pNN` (even, with a
  `Cargo.toml`) and `packages/pNN` (odd, with a `package.json`), each 2,499
  small `.rs` files four directories deep, plus `.github/CODEOWNERS`.
- 1,001 commits: one import, then 1,000 commits that each append to one file
  and to one "hot" file, which is renamed at commit 500 (so `--follow` and
  blame have a rename to cross).
- One modified tracked file and one untracked file, so `git status` has rows.

```python
# python3 -I files.py ROOT, then git init, git add -A, and the history loop below
import os, sys
root = sys.argv[1]
for s in range(40):
    kind = "services" if s % 2 == 0 else "packages"
    r = f"{root}/{kind}/p{s:02d}"
    os.makedirs(r, exist_ok=True)
    if kind == "services":
        open(f"{r}/Cargo.toml","w").write(f'[package]\nname = "p{s:02d}"\nversion = "0.1.0"\n')
    else:
        open(f"{r}/package.json","w").write(f'{{"name": "p{s:02d}", "scripts": {{"test": "true"}}}}\n')
    for i in range(2499):
        d = f"{r}/src/m{i // 100:02d}/d{(i // 10) % 10}"
        os.makedirs(d, exist_ok=True)
        open(f"{d}/f{i:04d}.rs","w").write((f"// file {i} of p{s:02d}\n" + "fn f() -> u32 {\n    %d\n}\n" % i) * 4)
os.makedirs(f"{root}/.github", exist_ok=True)
open(f"{root}/.github/CODEOWNERS","w").write("* @org/core\nservices/ @org/backend\npackages/ @org/frontend\n")
```

The history loop: for `n` in 0..999, append a line to file
`(n*13) % 2499` of subproject `(n*7) % 40` and to
the hot file, `f0000.rs` in `services/p00`'s `src/m00/d0` (`git mv` to `renamed.rs` at `n = 500`),
`git add` both, commit. Building it takes about four minutes.

**Machine:** Apple silicon, 16 cores, macOS 27.2, APFS, git 2.56.1, warm
file cache. **Method:** `hyperfine` (3 warm-up runs, mean of 15) on the
exact commands Vix runs; a `±` below 5 % is left out.

## What Vix runs, and when

| Path | Commands | When | Thread |
| ---- | -------- | ---- | ------ |
| `App::refresh_git` | `rev-parse --is-inside-work-tree`, `rev-parse --abbrev-ref HEAD`, `status --porcelain` (and `rev-parse --show-cdup --show-prefix` once per directory) | opening the Git panel, any git action, switching the workspace; before T800a also after **every save**, a rename and every finished terminal command | **UI** |
| `App::start_git_refresh` (T830, T800a) | the same | startup; since T800a also after a save, a rename and a finished command (`App::request_git_refresh`, coalesced) | worker |
| `App::refresh_inline_blame` (T800e) | `rev-parse --verify -q HEAD`, `blame --line-porcelain -L n,n` | when `inline_blame` is on (off by default): before T800e every cursor move to another line; since T800e once the cursor has rested 150 ms on a line not already cached | before T800e **UI**, now worker |
| `git.file_history` | `log --follow -n 200 -- path` | on demand | UI; since T800f a worker in a partial clone |
| `git.blame` | `blame --line-porcelain -L n,n` | on demand | UI; since T800f a worker in a partial clone |
| `git.open_at_revision`, a commit's diff from the log or graph | `show rev:path`, `show sha [-- path]` | on demand | UI; since T800f a worker in a partial clone |
| File index (T845) | `ignore` walk, single-threaded, first 5,000 files at once, the rest in the background, capped at 150,000 | Quick Open, Search in Workspace, **Project → Subproject** | UI, then worker |
| Search in Workspace (T869) | reads every indexed file | each keystroke | worker |

## Measurements

### `git status` (100,001 files)

| Command | Time |
| ------- | ---: |
| `git status --porcelain` (as Vix runs it) | 359 ms |
| `git --no-optional-locks status --porcelain` | 359 ms |
| `git status --porcelain -uno` | 127 ms |
| `git status --porcelain -- services/p20` (one subproject) | 23 ms |
| `git rev-parse --is-inside-work-tree` | 4.8 ms |
| `core.untrackedCache=true`, cache written to the index | 142 ms |
| the same, but only ever run with `--no-optional-locks` (cache never written) | 365 ms |
| `core.fsmonitor=true` (built-in daemon) and the untracked cache | 38 ms ± 9 |
| the same with `--no-optional-locks` | 35 ms ± 11 |
| `core.fsmonitor=true`, `-uno` | 26 ms |
| sparse checkout, cone `services/p00` + `packages/p01` (5,001 files present) | 18.6 ms |

The whole `refresh_git` sequence (four commands) costs **404 ms** with git's
defaults, **160 ms** with the untracked cache, and **43 ms** when the status
is limited to one subproject. That is the pause after each save.

### Index lock contention

A loop running `git status` 60 times (touching a tracked file each time, as
editing does) beside 300 `git add` runs in the same repository:

| Background status | `git add` that failed on `index.lock` |
| ----------------- | -----------------------------------: |
| `git status` (as Vix runs it) | 25 of 300 (8 %) |
| `git --no-optional-locks status` | 0 of 300 |

### Walking and searching (proxies)

`rg` uses the same `ignore` walker and rules as Vix's file index, so it
stands in for the index walk and the full-scan search. `-j1` matches Vix's
single-threaded walk.

| Command | Whole tree | One subproject | Ratio |
| ------- | ---------: | -------------: | ----: |
| `rg --files -j1` (file index walk) | 306 ms | 9.1 ms | 34× |
| `rg --files` (16 threads) | 155 ms | 10 ms | 16× |
| `rg -j1 -F -l qzxv` (search, no hits: every file read) | 2.22 s | — | — |
| `rg -F -l qzxv` (16 threads) | 1.88 s | 55 ms | 34× |
| `git grep -n -e qzxv` (**Git → Grep**) | 1.86 s | 59 ms | 32× |

The first 5,000 files of a single-threaded walk hold **2 of the 40**
subproject manifests (`packages/p19`, `packages/p21`).

### History and blame (1,001 commits)

| Command | Time |
| ------- | ---: |
| `git log -n 200` (**Git → Log**) | 13 ms |
| `git log --follow -n 200 -- renamed.rs` (touched by every commit) | 51 ms |
| `git log --follow -n 200 -- f1000.rs` (touched once) | 64 ms |
| `git blame -L 5,5 -- renamed.rs` | 101 ms |
| `git blame -L 5,5 -- f1000.rs` | 40 ms |
| the same two after `git commit-graph write --changed-paths` | 99 ms, 18 ms |

These grow with history, not with the tree; a real monorepo has far more
than 1,000 commits.

**Held `j` with inline blame on (T800e).** `monorepo_probe --blame FILE 200`
opens the fixture's hot file, `renamed.rs` in `services/p00`'s `src/m00/d0`
(1,017 lines, one commit per line) under the Vi keymap with `inline_blame` on and presses
`j` 200 times at a 30 ms key repeat, timing each key and the tick after it
(what the next key waits for); two or three runs each:

| | p50 | p90 | max |
| - | --: | --: | --: |
| before (blame on the UI thread, every line) | 113–116 ms | 127–157 ms | 234–298 ms |
| after (worker, 150 ms rest) | < 0.1 ms | < 0.1 ms | 0.5 ms |

Before, a key took longer than the key repeat, so the cursor fell behind the
held key. After, no blame starts while the key is held; the note for the
line the cursor stops on appears about 320 ms after the last key (150 ms
rest, up to one 50 ms tick, about 110 ms of blame; 537 ms on a first run).

### Partial clone (T800f)

T800 could not configure a filtering `upload-pack`; T800f did, locally. A
smaller generated repository (2,001 files under `src/`, 301 commits, each
appending to one file and to a "hot" file renamed from `hot.rs` to
`renamed.rs`, both in the fixture's top `src` folder, at commit 150), with `uploadpack.allowFilter true`, cloned
with `git clone --filter=blob:none file://…`: the clone holds only `HEAD`'s
blobs, 600 older ones missing. Each command ran once on a fresh copy of the
clone with `GIT_TRACE2_PERF` set, counting the `git fetch` children git
starts for missing objects (`child_start … fetch`):

| Command (as Vix runs it) | Lazy fetches | Time, local remote |
| ------------------------ | -----------: | -----------------: |
| `blame -L 5,5 -- renamed.rs` (a line from the first commits) | 297 | 43.9 s |
| `blame -L 290,290 -- renamed.rs` (a recent line) | 12 | 1.1 s |
| `blame -L 3,3 -- f13.rs` (touched once) | 1 | 76 ms |
| `log --follow -n 200 -- renamed.rs` | 1 (152 blobs in one batch) | 139 ms |
| `log --follow -n 200 -- f13.rs` (no rename to find) | 0 | 23 ms |
| `log -n 200 -- renamed.rs` (no `--follow`) | 0 | 33 ms |
| `show HEAD~200:src/hot.rs` (**Open File at Revision…**) | 1 | 64 ms |
| `show <sha> -- src/hot.rs` (a File History diff) | 1 | 70 ms |
| `show <sha>` (a Git → Log or graph diff) | 1 | 82 ms |

**Blame fetches one blob per step back through history**, each a separate
`git fetch` (a new process and a new connection), so an old line of a
long-lived file costs hundreds of round trips: 44 s against a remote on the
same disk, minutes against a real one. `log --follow` and `show` batch
what they need into one fetch, one round trip each, but a round trip to a
real remote (connection, TLS, authentication) is 100 ms to seconds, all of
it on the UI thread before T800f. Every one of these therefore runs on a
worker in a partial clone (finding 6). Through the real App
(`monorepo_probe --fetch FILE LINE REVISION COMMAND`, bench profile, fresh
copy each time):

| Action | Before (UI thread) | After: the action returns | After: the answer is shown | Lazy fetches |
| ------ | -----------------: | ------------------------: | -------------------------: | -----------: |
| **Blame Line**, line 5 of `renamed.rs` | 43.9 s | 14.9 ms | 30.4 s | 297 |
| **Blame Line**, line 290 | 1.1 s | 13.6 ms | 0.8–1.4 s | 12 |
| **File History** of `renamed.rs` | 139 ms | 12.5–14.0 ms | 125–133 ms | 1 |
| **Open File at Revision…** `HEAD~100` (the Enter) | 64 ms | 6.7 ms | 125 ms | 1 |

What remains on the UI thread is two short `git` runs (both in the
[inventory of blocking work](../test/index.md#blocking-work-on-the-input-thread-t922)): the
`rev-parse --is-inside-work-tree` every git action makes, and once per
directory the `git config --get-regexp` that tells a partial clone
(`remote.<name>.promisor`, `extensions.partialClone`). Single runs
under other load reached 107–158 ms. The *Fetching from the partial clone's
remote…* status shows meanwhile. A full clone fetches nothing, so there the
commands still run where they did.

### Not measured

- **The real code paths.** `tui/examples/monorepo_probe.rs` times
  `App::refresh_git`, the complete file index, a no-hit workspace search
  and **Project → Subproject** straight after opening a file, through the
  real `App`:
  `cargo run --profile bench --example monorepo_probe -p vix-tui -- DIR [samples] [FILE]`.
  It was built but not run in T800 (the sandbox refused to run it on the
  fixture); each follow-up runs it for its before and after.

### After T800a and T800b

`monorepo_probe` on the fixture (bench profile, 10 samples, p50 / p90 in
ms), saving `f1000.rs` of `services/p20` unchanged:

| Row | Before T800a | After |
| --- | -----------: | ----: |
| `refresh_git` (still synchronous for git actions) | 425 / 556 | 428 / 585 |
| a save returns (what the next key waits for) | 436 / 565 | **10.2 / 12.6** |
| a save until the new git state is installed (ticking as the loop does) | 436 / 565 | 603 / 622 |

A save now returns within one frame; the branch, the Git panel's rows and
the gutter catch up in the background. The status itself is no cheaper
(T800d and `core.fsmonitor` are the ways to make it so), and the
background path takes longer to land than the synchronous one took, the
loop's 50 ms tick and the work beside it included. Both runs carry T800b's
`GIT_OPTIONAL_LOCKS=0`. The lock-contention loop, rebuilt as
`status_never_makes_a_concurrent_git_add_fail` in
`crates/vix-git/tests/runners_r3.rs` (a 200-file repository, Vix's
`status` beside 150 `git add` runs), reports no failures; with the variable
removed 17 of 150 failed.

### After T800d

Each whole-tree command now has a subproject scope beside it, and the exact
commands it runs are the ones measured above: **Git → In Subproject →
Status** runs `git status -- services/p20` (23 ms against 359 ms), **Grep…**
`git grep -n -e … -- services/p20` (59 ms against 1.86 s), **Log** `git log --
services/p20`, and **Project → Subproject → Search in Subproject…** sets
Search in Workspace's include filter to `^services/p20/`, so only that
subproject's files are read (the `rg` proxy: 55 ms against 1.88 s). The Git
panel opened on a subproject re-reads only that subproject's status. A
workspace opened at a subdirectory gets the same saving for its status from
**Git → In Workspace Folder** (`-- .`). `monorepo_probe` with a FILE now also
times **Git → Changes…** against **In Subproject → Changes…** and a no-hit
**Search in Subproject…**; those rows were not run on the fixture in T800d
(the sandbox it was built in refused to create the fixture repository), so
the next run of the probe records them here.

## Findings, ranked

1. **Every save blocks the UI on a whole-repository `git status`
   (T800a, fixed: the save returns in 10 ms, the refresh runs on a worker).** `refresh_git` is synchronous after a save, a rename and every
   finished command: 404 ms with git's defaults, 160 ms with the untracked
   cache, about 50 ms with `core.fsmonitor` (its status alone is 38 ms). Only startup uses the background
   refresh. Saving in a monorepo freezes typing for a third of a second.
2. **Vix's `git status` makes the user's own git commands fail (T800b,
   fixed: read-only runs carry `GIT_OPTIONAL_LOCKS=0`).** It
   takes git's optional `index.lock` to write refreshed stat data back; a
   concurrent `git add` failed 8 % of the time. `--no-optional-locks` (or
   `GIT_OPTIONAL_LOCKS=0`) removed every failure at no cost in time. Caveat,
   measured: with the untracked cache on, a status that never takes the lock
   never saves the cache (365 ms instead of 142 ms), so the read-only runs
   should skip the lock and the cache still needs a writer; git's own
   commands and `git update-index --untracked-cache` are one.
3. **Project → Subproject answers wrongly right after a file opens (T800c).**
   The nearest subproject is looked up in the file index, which holds the
   first 5,000 files until the background walk finishes, and never more than
   150,000. In the fixture that is 2 of 40 manifests, so a file in
   `services/p20` reports *no subproject* (and a nested one can resolve to its
   parent) until the walk completes, and forever past the cap. Walking up
   from the file's own directory to the nearest manifest is a few `stat`s
   and needs no index. *Done (T800c):* the lookup walks up through the
   authority, and Find File walks the subproject itself while the index is
   incomplete; the probe now prints the subproject Find File chose (it sets
   no status on success, which made a found subproject read as an empty
   status line).
4. **Search, Git → Grep, the Git panel and Git → Log are workspace-wide
   (T800d, fixed: each has a subproject scope beside it, and the status a
   workspace-folder scope).** Limiting them to the active file's subproject is 32–34× faster
   on the fixture (search 1.88 s → 55 ms, `git grep` 1.86 s → 59 ms, status
   359 ms → 23 ms). Only **Find File** has a subproject scope today
   (`project.subproject.find_file`). A workspace opened at a subdirectory of
   the repository still runs a whole-repository status and lists the other
   subprojects' changes as `../` rows (T650, by design); scoping it with a
   `-- .` pathspec is the same 16× saving.
5. **Inline blame blocks the UI on every line change (T800e, fixed: it
   runs on a worker after the cursor rests 150 ms, an answer for a line the
   cursor has left is only cached, and answers are cached per file, `HEAD`,
   buffer revision and line).** 18–101 ms per cursor move on 1,000 commits,
   more with longer history, and a network round trip per line in a partial
   clone. Off by default, so ranked below the save path. Held `j`, below:
   about 115 ms per key before, under 0.1 ms after.
6. **Partial clones (T800f, fixed: in a partial clone these run on a
   worker with a *Fetching…* status).** Blame, File History (`--follow`),
   a commit's diff and **Open File at Revision** fetch missing blobs from the
   promisor remote on demand. Blaming an old line made 297 separate fetches
   (44 s from a local remote); the others make one each. Measured above
   (*Partial clone*); the behavior is in the
   [`vix-git` spec](../../crates/vix-git/spec/index.md#partial-clones-t800f).
7. **Subproject manifests are not watched for the language servers
   (T800g).** `workspace/didChangeWatchedFiles` is sent for the
   workspace-root `Cargo.toml`, `package.json`, `go.mod` and the rest, not
   for the same files in subprojects, so editing the `Cargo.toml` of `services/p20` in
   a terminal is not reported to a server that registered a watcher for it.
   *Done (T800g):* the watched-files poll also stats those manifests in the
   open files' subprojects (walked up, as T800c) and in every directory the
   file index holds one in (at most 256), where a registered watcher covers
   them, so the edit reaches the server even when the recursive scan's
   10,000-entry budget runs out first.
8. **No hint when a large repository has no file-system monitor (T800h).**
   Vix runs the user's `git`, so it already honors `core.untrackedCache`,
   `core.fsmonitor` and `feature.manyFiles` when they are set; with them the
   status above drops from 359 ms to 38 ms. Vix should not set them itself
   (they change the user's configuration and start a daemon), but can say
   once when a status takes long and they are off. *Done (T800h):* a
   whole-repository status over 200 ms with `core.fsmonitor` unset posts
   one Messages-dock hint per repository naming both `git config` commands
   ([`vix-git` spec](../../crates/vix-git/spec/index.md#the-file-system-monitor-hint-t800h)).
9. **Who owns the open file (T800i).** Nothing reads `CODEOWNERS`. It is a
   feature, not a defect: the owners of the active file (GitHub's
   `CODEOWNERS`, `.github/CODEOWNERS`, `docs/CODEOWNERS`; GitLab's sections),
   last matching pattern wins. **Done:** **Git → Code Owners** and the
   file-information panel's *Code owners* row
   ([`vix-git` spec](../../crates/vix-git/spec/index.md#code-owners-t800i)).

## Checked and fine

- **Sparse checkout: out-of-cone paths do not look deleted.** With a cone of
  two subprojects, 95,000 index entries carry the skip-worktree bit, `git
  status` lists none of them, and the file index walks the 5,002 files on
  disk. Vix never compares the index with the disk itself (its one
  `ls-files` call reads a file mode). A file left behind outside the cone
  because it was modified stays listed as modified, which is right. T800c's
  and T800d's tests should cover a sparse checkout so this stays true.
- **LSP multi-root.** No longer deferred: T123f sends every workspace folder
  in `initialize` and `workspace/didChangeWorkspaceFolders`. One server per
  language serves the whole workspace; servers that need a project root
  below it are T800g's concern, not a missing feature.
- **Startup.** The first git refresh already runs on a worker (T830) and the
  file index fills in the background (T845); Git → Log (`-n 200`) costs
  13 ms whatever the repository size.

## Decisions

- **The Git panel keeps listing the whole repository by default** (T650's
  `../` rows stay): Vim's fugitive `:Git` status shows the whole
  repository whatever the current directory. T800d adds a subproject scope
  beside it rather than changing the default.
- **Vix does not change the user's git configuration.** It runs `git` as
  the command line would; speed-ups that need `core.fsmonitor` or the
  untracked cache are the user's to turn on (T800h only hints).

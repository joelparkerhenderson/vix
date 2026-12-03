# git_panel

**Status:** Shipped — the Git Panel is the **Git → Changes…** panel (see
`git-integration.md`). Open it from the **Git** menu, the command palette
("Git: Changes"), or by **clicking the branch indicator in the status bar**.

The Git Panel shows the state of your working tree and Git's staging area.

In the panel you can see the state of your workspace at a glance: the active branch
(shown in the panel title and the status bar), which files have changed, and the
current staging state of each file (a `[✓]` checkbox plus the M/A/?/D/R/U change
letter). Stage/unstage with `Space`/`s`/`u`, open a file's diff with `Enter`, discard its
unstaged changes with `d` (after a confirm), commit with `c`, refresh with `r`.

## Filter (T800d)

The panel lists the **whole repository** by default, wherever the workspace
root sits in it (a workspace opened at a subdirectory shows the rest as `../`
rows, T650), as Vim's fugitive `:Git` does. `f` cycles a filter over the rows
already read: the whole repository → the **workspace folder** (only when the
root is below the repository's top level; rows without `../`) → the active
file's **subproject** (when it has one) → the whole repository. The title names
a narrowed panel (`— services/p20/`, `— workspace folder`), `↑`/`↓`, Space,
`s`, `u`, `Enter`, `d` and a click act on the listed rows, and `r` and a
stage re-read only the filter's part of the tree (`git status -- <pathspec>`).
**Git → In Subproject → Changes…** and **Git → In Workspace Folder →
Changes…** open the panel already filtered; **Git → Changes…** always opens it
unfiltered. `c` still commits everything staged, as `git commit` does.

Vix re-reads `git status` on open, after each save, and after every git action,
so changes you make on the command line are reflected (press `r` to refresh on
demand).


## Smart commit (T577)

When nothing is staged but the working tree has changes, `c` consults the `smart_commit` setting: `"ask"` (default) shows a yes/no confirm that runs `git add -A` and then opens the commit prompt; `"always"` stages everything without asking; `"never"` keeps the old "nothing staged" refusal. A clean tree always refuses.

## Cleanup before commit (T938)

With `cleanup_on_commit = true` (off by default; a settings bundle cannot turn
it on), the commit prompt's Enter first cleans up the staged files, as the
"before commit" checks of IntelliJ's commit dialog do, then commits:

1. `vix_git::cleanup_targets` sorts `git status` into the **fully staged**
   files (added, modified or renamed, nothing unstaged) and the **partly
   staged** ones. A partly staged file is skipped whole and listed in a
   Messages warning, because cleaning it would stage its unstaged hunks too.
   A file whose tab has unsaved edits is skipped the same way. Deleted and
   conflicted files are left alone.
2. Each fully staged file gets Code Cleanup's whitespace pass
   (`vix_textops::cleanup`: trailing whitespace, blank lines at the end, the
   final newline) and, when `prettier_languages` lists its language and the
   workspace is trusted, Prettier, on disk. A file that changed is written and
   staged again (`git add`); a clean tab showing it is reloaded.
3. A file open in a clean tab whose language server is configured then gets
   that server's organize imports (`source.organizeImports`, the first action
   with an edit) and, unless Prettier formatted it, its formatting, one file
   at a time; the tab is written and staged again when they changed it. A step
   with no answer in 3 seconds is skipped (a formatter with nothing to change
   sends no edits), and a second commit while this runs is refused. Files not
   open in a tab get no language-server step.
4. Messages lists the files the cleanup changed (or says nothing changed) and
   the skipped ones; then the commit runs as before.

A file that cannot be written or staged is reported, and the commit still
runs with what was staged. Code: `tui/src/app/commit_cleanup.rs`
(`App::begin_commit_cleanup`, `App::poll_commit_cleanup`), called from
`App::git_commit` in `tui/src/app/git.rs`. Tests:
`tui/src/app/commit_cleanup/tests.rs::cleanup_on_commit_cleans_and_restages_fully_staged_files_and_skips_partly_staged_ones`,
`tui/src/app/commit_cleanup/tests.rs::organize_imports_then_formatting_land_before_the_commit`,
`tui/src/app/commit_cleanup/tests.rs::a_server_that_does_not_answer_is_skipped_and_a_late_reply_changes_nothing`,
`tui/src/app/commit_cleanup/tests.rs::a_file_with_unsaved_edits_is_skipped_and_its_clean_open_tab_is_reloaded`,
`crates/vix-git/src/lib.rs::cleanup_targets_skip_partly_staged_deleted_and_unstaged_files`.

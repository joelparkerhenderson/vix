# git_panel

**Status:** Shipped — the Git Panel is the **Git → Changes…** panel (see
`git-integration.md`). Open it from the **Git** menu, the command palette
("Git: Changes"), or by **clicking the branch indicator in the status bar**.

The Git Panel shows the state of your working tree and Git's staging area.

In the panel you can see the state of your workspace at a glance: the active branch
(shown in the panel title and the status bar), which files have changed, and the
current staging state of each file (a `[✓]` checkbox plus the M/A/?/D/R/U change
letter). Stage/unstage with `Space`/`s`/`u`, open a file's diff with `Enter`, discard its
unstaged changes with `d` (after a confirm), commit with `c`, refresh with `r`,
move the selected file to another changelist with `m` and make a new changelist
with `n` (see [Changelists](#changelists-t941)).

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

## Changelists (T941)

As in `IntelliJ`, changed files can be grouped into named **changelists**, so
one working tree holds several unrelated changes and each can be committed or
put aside on its own. Every changed file no named list claims is in the
**default list**, shown as "Changes". **Git → Changelists** and the command
palette hold the actions:

| Action                     | Menu                                  | Behavior |
| -------------------------- | ------------------------------------- | -------- |
| `git.changelist_new`       | Git → Changelists → New Changelist…   | Ask for a name and make an empty list (`n` in the panel). A name is one line of at most 100 characters and must be new. |
| `git.changelist_move`      | Git → Changelists → Move to Changelist… | Move the panel's selected file (or, with the panel closed, the active tab's file) to the list chosen in a chooser, or to a new one through its last row, "New Changelist…" (`m` in the panel). |
| `git.changelist_commit`    | Git → Changelists → Commit Changelist… | Choose a list; stage exactly its changed files (`git add -A -- <files>`) and open the commit prompt filled in with the list's name. Refused, with a message naming them, while a file of another list is staged: `git commit` would carry it and mix the lists. A file of the list that is partly staged is staged whole. |
| `git.changelist_shelve`    | Git → Changelists → Shelve Changelist… | Choose a list; `git stash push --include-untracked -m <shelf message> -- <its changed files>` (see below) stashes only those files (new ones too) and leaves every other change in place. The files are remembered on the list's shelf. |
| `git.changelist_unshelve`  | Git → Changelists → Unshelve Changelist… | Choose among the lists that have a stash carrying their shelf message; the most recent one is popped (`git stash pop stash@{N}`) and its files go back into that list. |
| `git.changelist_delete`    | Git → Changelists → Delete Changelist… | Choose a named list; its files go back to the default list. Nothing on disk changes. A list with shelved files is refused until it is unshelved, so a shelf never loses its list. |

- **Grouped panel.** With only the default list, the panel is unchanged. Once a
  named list exists, each list (the default first, then the named ones in the
  order they were made, empty ones too) gets a header line `name (n)` with
  its count of listed files and `shelved: n` when it has a shelf, and its
  files follow it. Selection, keys and clicks act on file rows; a click on a
  header does nothing. A list's chooser preselects the list of the panel's
  selected file.
- **Per workspace, not in git.** The lists are saved beside the session in
  `session.toml` (`vix_session::Session::record_changelists`, see the
  [session spec](../../../vix-session/spec/index.md#changelists-t941)) every time they
  change, and read back when the panel or a changelist action first needs
  them in a workspace. Nothing is written into the repository.
- **Shelves are named stashes.** A shelf is an ordinary stash whose message
  is fixed by the list's stored name, never by the UI language:
  `vix changelist: <name>` for a named list and `vix changelist (default)`
  for the default one (`vix_git::shelf_message`), so **Git → Stash List…**
  shows it too (`On main: vix changelist: feature`) and a shelf made in one
  locale is unshelved in any other; the translated "Changes" appears only on
  screen. `vix_git::find_shelf` finds the most recent stash whose message
  after `On <branch>: ` is that form. Popping it from the stash list instead
  also works; the files then come back to the default list.
- **After a commit** (from a changelist or not), files that are no longer
  changed leave their lists (`Changelists::retain_changed`).

Code: `crates/vix-git/src/changelist.rs` (`Changelists`, `commit_blockers`,
`find_shelf`, `shelf_message`, `shelf_name`, `stage_paths`, `stash_push_paths`) and
`tui/src/app/changelists.rs` (`App::run_changelist_action`,
`App::changelist_chosen`), with the grouped rows in `App::git_panel_lines`
(`tui/src/app.rs`) and `draw_git_panel` (`tui/src/ui/choosers.rs`). Tests in
scratch repositories:
`tui/src/app/changelists/tests.rs::changelists_group_the_panel_move_files_and_survive_a_restart`,
`tui/src/app/changelists/tests.rs::committing_a_changelist_stages_only_its_files_and_refuses_a_mixed_index`,
`tui/src/app/changelists/tests.rs::shelving_a_changelist_stashes_only_its_files_and_unshelving_restores_them`,
`tui/src/app/changelists/tests.rs::changelist_actions_outside_a_repository_say_so`,
and the model's unit tests in `crates/vix-git/src/changelist.rs`.

Untested: a renamed file in a list; it is shelved and staged by its new path only.
Not built: an active changelist that new changes go to (they always land in
the default list), a list comment or description, and moving single hunks
between lists.

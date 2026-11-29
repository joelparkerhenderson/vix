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

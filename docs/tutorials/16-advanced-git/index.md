# Tutorial 16: Advanced Git

[Tutorial 4](../04-the-git-workflow/index.md) covered the everyday loop:
staging, committing, blame and branches. This one rewrites and combines
history: review a branch with line comments, squash a fixup commit away,
cherry-pick a commit from another branch, resolve a conflict in the
three-pane merge editor, and work on two branches at once with worktrees.

Every step uses a menu item, written as its menu path and action id, as in
**Git → Stash** (`git.stash`). Each is also in the command palette: press `C-p` (`tools.palette`), type `>` and
part of the name, for example `>interactive rebase`. None of these has a
default key. Vix runs your own `git` for all of it, so your hooks and
settings apply.

## Set up a practice repository

Everything below rewrites history, so do it in a throwaway repository:

```sh
cd "$(mktemp -d)" && mkdir practice && cd practice
git init -b main
printf 'one\ntwo\nthree\n' > notes.txt
git add notes.txt && git commit -m "Add notes"
git switch -c feature
echo four >> notes.txt && git commit -am "Add four"
echo five >> notes.txt && git commit -am "Add five"
echo six >> notes.txt && git commit -am "WIP"
vix .
```

The `feature` branch now has three commits on top of `main`. The last one,
`WIP`, is the kind of commit nobody wants to read in the history. The worktrees
made below go beside `practice`, inside the same temporary directory.

## Review the branch

Before you change a branch, read it the way a reviewer would.

1. Choose **Git → Review Range…** (`git.review`), type `main..feature` and
   press **Enter**. A read-only tab titled `review main..feature` opens:

   ```text
   Review main..feature: 1 files, 3 changed lines, 0 comments

   === notes.txt
   @@ -1,3 +1,6 @@
    one
    two
    three
   +four
   +five
   +six
   ```

   Each file has a `===` heading and its hunks as git prints them.
   **Git → Next Review Hunk** (`git.review_next`) and
   **Git → Previous Review Hunk** (`git.review_prev`) move between hunks.
2. Put the cursor on the `+six` line, choose
   **Git → Comment on Review Line…** (`git.review_comment`), type
   `Squash into Add five` and press **Enter**. The comment appears under the
   line as `>> Squash into Add five`, and the title line now counts one
   comment.
3. Choose **Git → Export Review Comments** (`git.review_export`). Vix writes
   the comments to `.vix/review/` in the workspace, as Markdown and JSON,
   in files named after the range. The Markdown is ready to paste into a
   pull request or an agent prompt:

   ````markdown
   # Review of `main..feature`

   Revision: `<feature commit> ^<main commit>`

   ## `notes.txt`

   - **Line 6**: Squash into Add five
     ```diff
     +four
     +five
     +six
     ```
   ````

4. Press **v** in the review, or choose **Git → Review Two-Pane View**
   (`git.review_toggle_view`), for the old text on the left and the new on
   the right. Press **v** again to go back.

Comments are saved with the workspace and come back when you review the
same range again. When the branch moves on, a comment follows its line; one
whose line changed is listed as outdated at the top. `.vix/` is an ordinary
directory in your working tree, so the status bar's dirty dot shows it as
untracked. Add it to `.gitignore` if you don't want to commit reviews.

The review can also change the working tree: **Git → Stage Review Hunk**
(`git.review_stage_hunk`) stages the hunk under the cursor, and
**Git → Stage Review Lines** (`git.review_stage_lines`) stages only the
selected lines of one hunk. That works when the reviewed diff still matches
the working tree, as in a review of `HEAD`. See
[Branch Review](../../branch-review/index.md).

## Squash the fixup commit

1. Choose **Git → Rebase → Interactive Rebase…** (`git.rebase_interactive`),
   type `main` as the base and press **Enter**. The commits after `main`
   are listed oldest first, each marked `pick`:

   ```text
   pick    bafbb09  Add four
   pick    5dee711  Add five
   pick    cc16191  WIP
   p pick  r reword  e edit  s squash  f fixup  d drop  Alt+↑↓ move  Enter run  Esc cancel
   ```

   Your hashes will differ.
2. Press **↓** twice, to `WIP`, and press **f**. The row now says `fixup`:
   the commit will be melded into the one above it, and its message dropped.
3. Press **Enter**. The status line says *Rebase finished*, and `git log`
   shows two commits on the branch, with `Add five` now adding the `six`
   line too.

The other keys work the same way: **r** asks for a new one-line message,
**s** melds the commit like **f** but keeps both messages, **d** drops it,
and **Alt+↑**/**Alt+↓** move it. No editor opens for git's todo list: Vix
hands git the list you made. The tree must be clean, and the first commit
cannot be a squash or fixup.

A rebase stops at an `edit` commit, or when a commit does not apply. Change
or resolve the files, stage them, and choose
**Git → Rebase → Continue Rebase** (`git.rebase_continue`);
**Git → Rebase → Abort Rebase** (`git.rebase_abort`) puts the branch back
where it was. See [Interactive Rebase](../../interactive-rebase/index.md).

## Cherry-pick a commit from another branch

Make a branch with a commit you want, without leaving Vix's branch. In
a shell in the same repository:

```sh
git branch other main
git worktree add ../other other
(cd ../other && echo extra > extra.txt && git add extra.txt && git commit -m "Add extra")
git worktree remove ../other
```

1. Choose **Git → Rebase → Cherry-Pick…** (`git.cherry_pick`), type `other`
   and press **Enter**. The list shows the commits on `other` that your
   branch lacks: here only `Add extra`.
2. **Enter** shows a commit's diff. Press **c** on `Add extra`. The status
   line says *Cherry-picked* and the commit's hash, and `extra.txt` is in
   the explorer.

If the commit conflicts, git's message appears in the Messages dock;
resolve the conflict as in the next section and commit.

## Resolve a conflict in the merge editor

Make two branches change the same line:

```sh
git branch clash main
git worktree add ../clash clash
(cd ../clash && sed -i.bak 's/two/TWO/' notes.txt && git commit -am "Shout two")
git worktree remove --force ../clash
sed -i.bak 's/two/deux/' notes.txt && rm notes.txt.bak && git commit -am "Deux"
git merge clash
```

The merge stops with a conflict in `notes.txt`. (In Vix,
**Git → Branch → Merge…** (`git.merge_branch`) runs the same `git merge`
on a branch you pick.)

1. Choose **Git → Merge Editor…** (`git.merge_editor`). Three panes open:
   **Theirs** (the branch coming in) on the left, the **Result** in the
   middle and **Yours** (your branch) on the right. The title counts what is
   left: `conflicts left 1, pending 1`.

   Each changed line has a mark: `!` a conflict to decide, `~` a change
   only one side made that is not applied yet, `✓` decided.
2. Press **a** to apply every change that does not conflict. Here that is
   your `four`, `five` and `six` lines, which `clash` never touched.
3. The cursor is on the conflict (`TWO` against `deux`). Press **t** to
   take theirs, **o** to take yours, or **b** to take both, yours first.
   Press **b**: the title now says `conflicts left 0, pending 0`.
4. Press **s**. Vix writes the Result to the file and, since nothing is
   left undecided, stages it (`git add`): the status line says *Resolved
   notes.txt and staged it*.
5. Open **Git → Changes…** (`git.changes`) and press **c** to commit the merge.

**n** and **p** move between changes, **u** undoes a decision, **i** keeps
the common ancestor's text, and **v** shows the ancestor in a fourth pane.
Saving with a conflict still undecided writes it back with conflict
markers. For a conflict in the buffer itself, without the three panes, see
[Hunk Staging and Merge Conflicts](../../git-hunks-and-conflicts/index.md#resolving-one-conflict-at-a-time).

## Work on two branches at once

A worktree is a second checkout of the same repository in its own folder.

1. Choose **Git → Worktree → Add…** (`git.worktree_add`), type
   `../hotfix` and press **Enter**. git creates the folder and a new branch
   named after it, `hotfix`, at your current commit.
2. Choose **Git → Worktree → List…** (`git.worktree_list`). Each row shows a
   folder and its branch. **Enter** on `hotfix` switches the workspace there.
   Vix saves this workspace's session (its open files) first, and each
   worktree keeps its own.
3. Switch back the same way. **Git → Worktree → Remove…**
   (`git.worktree_remove`) removes one; git refuses while it has uncommitted
   changes, and you cannot remove the one you have open.

## Put work aside and look at it later

1. Change `notes.txt` without committing, then choose **Git → Stash**
   (`git.stash`).
2. Choose **Git → Stash List…** (`git.stash_list`). `stash@{0}` is the newest.
   **Enter** shows its diff, **r** opens it as a review (comments and all),
   **a** applies it and keeps it, **p** pops it, **d** drops it after a
   question.

## Look back at a file's history

- **Git → Log → File History** (`git.file_history`) lists the commits that
  touched the active file, following renames. **Enter** shows one commit's
  change to it.
- **Git → Log → Open File at Revision…** (`git.open_at_revision`) opens the
  file as it was at a branch, tag or commit, read-only.
- **Git → Log → Graph…** (`git.graph`) draws the branch graph; see
  [Git Graph](../../git-graph/index.md).
- **Git → Toggle Inline Blame** (`git.blame_inline`) shows the author, date
  and summary of the cursor's line at its end, as you move.
- **Git → Change Gutter Base…** (`git.gutter_base`) makes the change gutter
  compare with the index, the saved file or another branch instead of the
  last commit. See [Change Gutter Base](../../gutter-base/index.md).

## Clean up

Quit Vix. The repository and the `hotfix` worktree are both in the
temporary directory, so from `practice` remove the whole of it:

```sh
tmp=$(dirname "$PWD")
cd / && rm -rf "$tmp"
```

## Where to go next

- [Git Panel](../../git-panel/index.md): every Git action and panel key.
- [Branch Review](../../branch-review/index.md): outdated comments, line
  staging and the two-pane view in full.
- [Hunk Staging and Merge Conflicts](../../git-hunks-and-conflicts/index.md).
- `crates/vix-git/spec/index.md` and `crates/vix-review/spec/index.md`: the
  specifications.

**Previous:** [Tutorial 15 — Large Files and Logs](../15-large-files-and-logs/index.md)  
**Next:** [Tutorial 17 — Custom Themes](../17-custom-themes/index.md)

---

Vix™ and Vix IDE™ are trademarks.

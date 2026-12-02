# Native agents: isolated Git worktrees (T867)

Part of the [native coding agents](index.md) specification. Code: `tui/src/app/native_agents/worktree.rs`; the binding is stored by `crates/vix-ai-agents/src/conversation.rs` ([storage](storage.md)).

## Behavior

With both `ai-agents` and `git`, a trusted local Git workspace also offers
a new worktree conversation for either provider, when the workspace folder
is held by the committed `HEAD` (`git cat-file -t HEAD:./` is a tree): a
repository without a commit, or an untracked or ignored folder, has no
counterpart to start in and offers none. Selecting one reserves a
conversation. Sending its first prompt saves it, then creates a linked
checkout on its own `vix-agent-<UUID>` branch from the workspace's
committed HEAD (`git worktree add -b <branch> -- <path> HEAD`, into a
folder Vix has just created exclusively). The working folder for a
workspace opened below the repository root is the corresponding subfolder.
The picker and panel identify the worktree. Opening the picker creates
nothing. Existing conversations use their original folder.

A conversation that has never run a turn (no message and no provider
session) may create its checkout on any later attempt, also after being
reopened, as long as nothing exists at its path: a first attempt that Git
refused does not strand it. When the checkout already exists (Git
succeeded but the provider did not start), it is verified instead. Once a
turn has run, a missing checkout is never recreated. If Git refuses to
create it, the empty folder Vix claimed is removed; partial files never are.
In the chooser, a saved worktree conversation shows its branch after its
title (only the branch while it has none). Vix refuses worktree conversations while any variable that redirects Git
to another repository, index, object store or ref namespace is set
(`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR`,
`GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
`GIT_NAMESPACE`), as when it was started as an editor from a Git hook. A
checkout path inside the repository is refused. Git runs on the UI thread,
like Vix's other Git commands, so creating a checkout of a large
repository pauses the editor until it is done (listed, with its measured
time, in the [inventory of blocking work](../test/index.md#blocking-work-on-the-input-thread-t922)).

The checkout lives alongside the private transcript and survives closing Vix.
Its path and branch are derived from the conversation ID. Before each turn,
Vix verifies the registered worktree, repository, branch and working folder.
An unavailable worktree or a build without Git can still show the saved
transcript. Sending fails there and never falls back to the original folder.
The user controls review, merge and removal through ordinary Git operations.


## Rules

- The checkout path and the `vix-agent-<UUID>` branch come from the
  conversation ID, never from user or provider text.
- A conversation that has run a turn never gets a new checkout; a missing or
  changed one makes the turn fail.
- Every turn, first prompt, typed prompt, queued [follow-up](follow-ups.md)
  or [handoff](handoffs.md), runs in the same verified checkout. A handoff
  never passes the source's checkout to the receiver.

## Tests

`tui/src/app/native_agents/worktree.rs`:
`creates_then_reuses_the_checkout_of_the_open_subfolder_through_symlinks`
(macOS `/var` and `/private/var`, reuse, detached and removed checkouts),
`nothing_is_created_for_a_folder_no_commit_holds` and
`a_checkout_inside_the_repository_a_refused_branch_and_a_planted_folder_fail`.
App tests in `tui/src/app/native_agents.rs`:
`isolated_providers_resume_in_distinct_checkouts_of_the_open_subfolder`
(both providers; a handoff between the two checkouts, then a queued
follow-up that runs in the receiver's checkout only),
`worktree_rows_need_a_committed_folder_and_a_failed_first_turn_can_retry`
and `a_build_without_git_can_read_an_isolated_chat_but_cannot_start_its_provider`.
Store: `a_worktree_conversation_keeps_its_checkout_binding_across_a_restart`.
The headless BUI test (`gui/vix-bui/src/headless.rs`) selects a worktree
conversation through real window events.

## Open items

- Git runs on the UI thread, so creating the checkout of a large repository
  pauses the editor ([inventory](../test/index.md#blocking-work-on-the-input-thread-t922)).
- Vix never removes a checkout or its branch.

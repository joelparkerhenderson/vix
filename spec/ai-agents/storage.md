# Native agents: storage

Part of the [native coding agents](index.md) specification. Code: `crates/vix-ai-agents/src/conversation.rs`. Pages beside it: [follow-ups](follow-ups.md), [handoffs](handoffs.md), [worktrees](worktrees.md).

## Behavior

Conversations live in owner-private files next to the session file:
`<session file>.agents/<UUID v5 of the canonical workspace>/<conversation UUID>.json`
(isolated conversations use `<UUID>.worktree.json`)
holding the provider, its resume ID and the visible messages (user prompts
and replies; approval payloads and tool lines are not stored), and a small
`<UUID>.meta` holding the provider and the title, so listing the chooser
reads no transcript (one without a meta file, from an earlier build, is read
whole). Files are written atomically with private permissions
(`vix_fileops::write_atomic_private`); on Unix the directories are created
0700 (the workspace directory is reset to 0700 if it was not) and lock
files 0600. A transcript that cannot be read or parsed is left out of the
chooser rather than failing it. Each open conversation holds an exclusive
`<UUID>.lock`, so two Vix processes cannot write the same conversation;
opening a locked one shows "This conversation is open in another Vix
window." A conversation closed before anything was saved removes its lock
file; a saved one keeps it (removing a lock another process may be about to
take would let two writers in). Opening a conversation shows its last 200
messages; all of them stay on disk. A resume ID belongs to
the provider that issued it: choosing the other provider starts a new
conversation. Context moves between conversations only through a reviewed
[handoff](handoffs.md), as text.


## Transcript format

A transcript is one JSON object:

| Field | Meaning |
| --- | --- |
| `provider` | `"Codex"` or `"Claude"` |
| `session` | the provider's resume ID, or `null` before the first turn reported one |
| `messages` | the visible history, oldest first: `{"User": "…"}` or `{"Reply": "…"}` |
| `follow_ups` | waiting prompts, in delivery order; absent in transcripts from before follow-ups |

`follow_ups` is written beside the public `Transcript` fields (a private
`Stored` wrapper flattens them), so readers that only want the visible
history, such as the handoff reader and an older Vix, ignore it. An older Vix
that saves such a conversation drops its queue. Blank prompts are dropped on
reading.

## Rules

- **One writer per conversation**, through the exclusive `<UUID>.lock`; a
  second window gets `io::ErrorKind::WouldBlock`, shown as "open in another
  Vix window".
- **Every save is one atomic, private write** of the whole transcript. A
  change to the queue and to the history (a follow-up promoted into a sent
  message) is in the same write. A failed write leaves the in-memory
  transcript and queue as they were before the call
  (`Conversation::enqueue`, `withdraw_next`, `record_next`).
- **Readers without the lock** (listing, handoff) see a whole old or a whole
  new file, never a torn one, because writes are renames.
- The `.meta` file is rewritten only when the provider or title changes.

## Tests

`crates/vix-ai-agents/src/conversation.rs`:
`two_conversations_survive_restart_with_exclusive_writers_and_separate_workspaces`,
`queued_prompts_are_private_to_the_conversation_and_survive_write_failures`,
`a_corrupt_transcript_is_skipped_and_an_old_one_without_meta_still_lists`,
`handoff_reads_one_workspace_snapshot_and_bounds_unicode_without_splitting_it`,
`the_title_comes_from_the_meta_file_not_the_transcript`,
`an_unsaved_conversation_leaves_no_lock_file_behind`,
`a_worktree_conversation_keeps_its_checkout_binding_across_a_restart` and
`the_store_and_its_locks_are_owner_only` (Unix). In the App,
`a_locked_conversation_is_refused_and_a_corrupt_one_skipped`.

## Open items

- Saves are synchronous on the UI thread: one per reply, per queued prompt
  and per recalled prompt. A transcript is rewritten whole, so a very long
  conversation makes each save slower
  ([inventory of blocking work](../test/index.md#blocking-work-on-the-input-thread-t922)).
- Nothing removes old conversations; the user deletes the files.

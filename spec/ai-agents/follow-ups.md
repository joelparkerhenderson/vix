# Native agents: queued follow-ups

Part of the [native coding agents](index.md) specification. Code: `tui/src/app/native_agents.rs` (`follow_up_key`, `ready_follow_up`, `start_turn`) and `Conversation::enqueue`, `withdraw_next` and `record_next` in `crates/vix-ai-agents/src/conversation.rs`.

## Behavior

During a running turn, **Enter** adds the draft to the end of the
conversation's queue and clears the composer. Empty drafts and drafts of
only whitespace are ignored. **Enter** also appends while the panel is idle
and the queue is not empty, so a new prompt never overtakes a waiting one.
A line above the composer shows the count, the first line of the next prompt
(at most 100 characters, sanitized) and whether delivery is paused.

| Key | Action |
| --- | --- |
| **Enter** | Queue the draft (turn running, or a queue waiting) |
| **Ctrl+P** | Pause or resume delivery (nothing with an empty queue) |
| **Ctrl+U** | With an empty composer, withdraw the oldest waiting prompt into it for editing or discarding; with a draft and a waiting queue, say *Clear the draft to recall a queued prompt.* and change nothing |

Approval requests and a handoff preview keep their own keys: while one is
shown, these keys do nothing and the queue line is hidden.

## Managing waiting prompts

**Ctrl+L** opens a list of the waiting prompts in delivery order and pauses
delivery. Use the arrows or page keys to select a prompt. **Alt+Up** and
**Alt+Down** (or **Ctrl+Up** and **Ctrl+Down**, which macOS keeps for
Mission Control and App Exposé) move it one place, **Delete** removes it, and **Enter**
withdraws it into an empty composer. Recall keeps the full original text.
A draft already in the composer prevents recall. **Esc** closes the list.
After leaving the list, use **Ctrl+P** to resume any remaining prompts.
An approval arriving during review takes precedence. The list returns
after the decision. A paste into the list has no effect.

## Delivery

Each successful turn releases at most one follow-up, once the previous
process has retired (`ready_follow_up`: not paused, queue not empty, no
turn running or stopping, no handoff preview). Before starting it Vix checks
again that the workspace is trusted and local, the AI setting is on and the
panel still belongs to the open workspace; a failed check closes the panel
with the queue kept on disk. The follow-up runs as a normal turn in the same
provider session and the same [checkout](worktrees.md). A draft in the
composer stays there.

## Pausing and failure

- A stop (double **Esc**), an interrupted or failed turn, a provider that
  exits mid-turn, and a launch failure pause a waiting queue.
- Reopening a conversation that has waiting prompts opens it paused, also
  after a crash or quitting Vix. **Ctrl+P** resumes.
- Opening the [handoff](handoffs.md) picker pauses a waiting queue; it stays
  paused after the picker or preview is cancelled.
- A launch failure (provider missing, worktree unavailable, Git refused)
  happens before the prompt is recorded: the prompt stays first in line.
- Once the provider has started, the prompt moves from the queue into history
  in one write (`record_next`). It is then never sent again automatically,
  whatever happens to the turn, so a provider that may already have acted on
  it never gets it twice.

## Storage

Waiting prompts are saved in the conversation's private transcript
(`follow_ups`) before the composer is cleared; a failed save leaves the draft
in the composer and the queue unchanged ([storage](storage.md)). They are
never part of a [handoff](handoffs.md).

## Tests

- Store: `queued_prompts_are_private_to_the_conversation_and_survive_write_failures`
  (blank prompts ignored, order, restart, write failures leave memory as it
  was, a handoff excludes waiting prompts).
- App, against the scripted provider:
  `follow_ups_resume_each_provider_in_order_and_preserve_the_draft` (both
  providers, pause, recall with a draft, delivery order, non-ASCII prompts),
  `a_failed_follow_up_stays_in_history_and_pauses_the_next_one`,
  `reopening_pauses_and_a_failed_launch_preserves_the_queue_head` (reopen,
  launch failure, recall, revoked trust),
  `a_handoff_picker_holds_the_queue_and_recall_needs_an_empty_draft`, the
  stop and failure tests (`esc_twice_interrupts_the_turn_and_keeps_the_draft`,
  `failed_interrupted_and_refused_turns_say_why`) and
  `isolated_providers_resume_in_distinct_checkouts_of_the_open_subfolder`.
- The queue picker test reorders and removes prompts, answers an approval
  during review, then checks the delivery order with a separate draft.
  Store tests cover duplicate prompts, invalid positions, reopening, and
  restoring the order when a write fails.
- The headless BUI test opens a saved queue, moves the second prompt to
  the front with window key events, and recalls it with **Ctrl+U**.

## Open items

- Editing a waiting prompt uses the composer. Submitting it again appends it.
- A queue runs only while its conversation's panel is open: closing the
  panel keeps the prompts but delivers none.

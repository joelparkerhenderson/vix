# Native agents: reviewed handoffs

Part of the [native coding agents](index.md) specification. Code: `tui/src/app/native_agents/handoff.rs` and `Store::handoff_sources`, `Store::handoff` in `crates/vix-ai-agents/src/conversation.rs`.

## Behavior

In an idle receiving conversation, **Ctrl+R** opens a chooser of the other
saved conversations in the same trusted local workspace (rows as in the
conversation chooser), including ones open in another window. The user may
first type instructions in the receiving draft. **Enter** on a source
previews the exact outbound prompt; **Esc** in the chooser cancels. With no
other saved conversation, or a source with no saved message, the status line
says *No saved conversation history to share*.

The preview replaces the transcript in the panel and hides the composer.
**↑**, **↓**, **Page Up** and **Page Down** scroll it; it opens at the top.
**Ctrl+Y** sends it once through the receiving conversation's normal turn and
approval path; **Esc** closes it and leaves the draft as it was. Every other
key and every paste is ignored while the chooser or the preview is open, so a
pasted newline or a repeated **Enter** cannot pick a source and send it.

The receiver can be the same provider or the other one: Claude Code can plan
and Codex implement, or either can review the other's work.

## The prompt

What is sent is exactly the preview text:

1. the receiving draft, sanitized, then a blank line (when there is a draft);
2. *Conversation excerpt from <provider>* (translated), and a line with
   `…` when earlier messages were left out;
3. for each of the source's last eight saved messages, oldest first, a blank
   line, the role label (`[you]` translated, or the source provider's name)
   and the message with every line quoted as `> `. A message longer than
   2,048 Unicode scalar values is cut there and ends with `…`.

The source's text is sanitized like the rest of the panel, and the preview
and the sent text then drop bidirectional overrides and isolates and the
characters that draw nothing yet reach the model: Unicode tag characters,
variation-selector supplements, zero-width space, direction marks, word
joiner and invisible operators, the byte-order mark, soft hyphen and
interlinear annotation characters. Zero-width joiner and non-joiner and the
common variation selectors (emoji) stay.

## Rules

- A handoff reads a snapshot of the source's saved transcript, without its
  lock. It never writes the source.
- It carries text only: no resume ID, approvals, tool payloads, files,
  checkout or queued follow-ups.
- Quoting each line means only Vix's own labels start a line with `[`, so a
  reply cannot forge a user message in the excerpt.
- Trust, the local workspace, the AI setting and the panel's workspace are
  checked when the chooser opens, when the preview is built and when
  **Ctrl+Y** sends.
- A failed send closes the preview and keeps the draft.
- Opening the chooser pauses a waiting [follow-up](follow-ups.md) queue.

## Tests

- Store: `handoff_reads_one_workspace_snapshot_and_bounds_unicode_without_splitting_it`
  (receiver excluded, saved text only, eight messages, Unicode-safe cut, no
  resume ID, another workspace's store cannot read it).
- `tui/src/app/native_agents/handoff.rs`:
  `message_bodies_are_quoted_so_they_cannot_forge_a_role_label` and
  `invisible_characters_never_reach_the_receiver`.
- App: `reviewed_handoff_reaches_only_the_receiver_in_both_directions` (both
  directions, paste and repeated Enter cannot send, Esc keeps the draft, the
  scripted provider receives exactly the preview text, no source token or
  control characters) and
  `a_handoff_picker_holds_the_queue_and_recall_needs_an_empty_draft`;
  `isolated_providers_resume_in_distinct_checkouts_of_the_open_subfolder`
  hands off between two worktree conversations.
- The headless BUI test opens the chooser and the preview with real window
  events and cancels it.

## Open items

- The excerpt is fixed at eight messages of 2,048 characters; there is no
  choice of messages and no summary.
- The receiving agent is not told that the excerpt is untrusted data; the
  user's review is the only safeguard against instructions in it.
- The source transcript is read whole on the UI thread
  ([inventory of blocking work](../test/index.md#blocking-work-on-the-input-thread-t922)).

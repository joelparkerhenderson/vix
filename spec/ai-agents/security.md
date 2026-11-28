# Native agents: security

Part of the [native coding agents](index.md) specification. The user-facing summary is the threat model's [native agents](../../docs/threat-model.md#native-codex-and-claude-code-conversations) section.

## Trust boundary

- Native conversations start only in a trusted local workspace with the AI
  setting on; a remote (SSH) workspace is not offered. These checks are
  repeated before every turn, including a queued follow-up and a handoff.
- The provider is the installed `codex` or `claude` with the user's own
  login, started with an argv (no shell) in the working folder. It can change
  files, run what its own rules allow and reach the network.
- Vix never loosens provider settings: no sandbox, approval policy or
  permission mode is sent ([providers](providers.md)).

## Approvals

Every approval request the provider asks is shown whole (sanitized labeled
lines, Codex diffs included) and answered only by an explicit key press:
**Ctrl+Y** allows that one request; **n**, **N** or **Esc** declines. Requests
that arrive together are queued; unknown requests are refused; a request from
another Codex thread cannot ask or end this turn. There is no "allow always".

## Text crossing between agents

A [handoff](handoffs.md) is the only path from one agent's output to another
agent's prompt. It is explicit (**Ctrl+R**, a source, **Ctrl+Y**), carries
visible text only, and sends exactly what the preview showed. A reply is
untrusted: it may hold instructions planted by a file the source agent read.
Vix therefore quotes every message line so a reply cannot pose as the user,
and drops control, bidirectional and invisible characters (Unicode tag
characters among them) from both the preview and the sent text, so nothing
reaches the receiver that the user could not see. Secrets the user typed
into the source conversation are sent if they are among the last eight
messages; the preview shows them. The source's resume ID never is.

## Stored data

Transcripts hold prompts, visible replies, waiting follow-ups and the
provider's resume ID, in owner-only files and directories with one writer
per conversation ([storage](storage.md)). Approval payloads and tool lines
are not stored.

## Processes

On Unix each provider leads its own process group, and stopping it kills the
group, so commands it started do not outlive it. Writes go through a writer
thread, so a provider that stops reading never blocks the UI. Its stderr is
kept only as an 8 KiB tail for error messages.

## Worktrees

Worktree conversations are refused while a variable redirects Git
(`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR`,
`GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
`GIT_NAMESPACE`), a checkout inside the repository is refused, and paths and
branches come only from the conversation ID ([worktrees](worktrees.md)).
Linked worktrees share history and refs with the repository.

## Tests

The tests named on each page; for the rules above in particular
`codex_thread_start_and_resume_leave_sandbox_and_approvals_to_the_user`,
`claude_argv_keeps_the_users_permission_mode`,
`a_foreign_codex_thread_cannot_request_approval_or_finish_our_turn`,
`concurrent_approvals_are_queued_and_a_cancelled_one_is_dropped`,
`the_prompt_and_draft_are_sanitized_on_screen`,
`reviewed_handoff_reaches_only_the_receiver_in_both_directions`,
`message_bodies_are_quoted_so_they_cannot_forge_a_role_label`,
`invisible_characters_never_reach_the_receiver`,
`the_store_and_its_locks_are_owner_only` and
`reopening_pauses_and_a_failed_launch_preserves_the_queue_head` (revoked
trust stops delivery).

## Open items

- The ACP display sanitizer used for every reply keeps Unicode format
  characters; only the handoff path drops the invisible ones.
- The receiving agent is not told that a handoff excerpt is untrusted.
- Provider permissions, not Vix, decide what a turn may do outside its
  working folder.

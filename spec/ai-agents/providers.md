# Native agents: providers, approvals and stopping

Part of the [native coding agents](index.md) specification. Code: `crates/vix-ai-agents/src/protocol` (no IO) and `tui/src/app/native_agents.rs` (processes, panel). Pages beside it: [storage](storage.md), [security](security.md).

## Protocols

Each prompt is one *turn*, run by a fresh child process started directly
(argv, no shell) in the conversation’s working folder, speaking newline-delimited JSON on
standard input and output.

| | Codex | Claude Code |
| --- | --- | --- |
| Program | `codex app-server` | `claude -p --input-format stream-json --output-format stream-json --verbose --permission-prompt-tool stdio` |
| Start | `initialize`, `initialized`, `thread/start` with only `cwd`, then `turn/start` | `initialize` control request, then one `user` message |
| Resume | `thread/resume` with `cwd` and the saved thread ID | `--resume <session id>` |
| Resume ID | `thread.id` from the start or resume reply | `session_id` of the `system`/`init` message |
| Text | `item/completed` with an `agentMessage` item | `assistant` text blocks |
| Tool line | `item/started` with a `commandExecution` item (its command) or a `fileChange` item (each path and diff) | `assistant` `tool_use` blocks (tool name) |
| Approval | `item/commandExecution/requestApproval`, `item/fileChange/requestApproval` (with the item's remembered changes); reply `accept` or `decline` | `can_use_tool` control request; reply `allow` with the unchanged input, or `deny` |
| Withdrawn request | — | `control_cancel_request`: the matching open or queued request is dropped |
| Questions | `item/tool/requestUserInput` answered `{"answers": {}}`, `mcpServer/elicitation/request` answered `{"action": "decline"}`; the panel notes the declined question | — |
| Stop | `turn/interrupt` with the thread and turn IDs | `interrupt` control request |
| End | `turn/completed`: `completed` is success, `interrupted` says the agent stopped the turn early, anything else is a failure showing `turn.error.message` | `result`: `success` without `is_error` is success; otherwise a failure showing `result`, else `errors`, else the subtype |

Rules that hold for both:

- **Only this turn's messages count.** A Codex notification or approval
  request for another thread is ignored or answered with an error; it cannot
  finish this turn or ask the user anything.
- **Unknown requests are refused**, with a protocol error, never ignored
  silently and never auto-approved.
- **One decision per request, in order.** A request that arrives while
  another is open is queued and shown, whole, once the earlier one is
  answered; nothing is ever answered without a key press, and no queued
  request is declined automatically. A request the provider withdraws is
  dropped from the queue unanswered.
- **Everything shown is sanitized** with the ACP display sanitizer (control
  and bidi characters), the same as ACP agent output.
- **Vix never loosens provider settings.** It sends no sandbox, approval
  policy or permission mode: Codex's own config (`sandbox_mode`,
  `approval_policy`) and Claude Code's own `defaultMode` and rules decide
  what runs and what asks. Vix shows the requests the provider chooses to
  ask and passes on the user's decision. Only Claude Code's permission
  prompts are routed to Vix (`--permission-prompt-tool stdio`).
- A provider that is not installed ends the turn with "*Provider* is not
  installed or not on PATH." One that fails or exits mid-turn ends it with
  its message, followed by the last 20 lines (of at most the last 8 KiB) of
  its stderr, sanitized. Lines that are not JSON, or longer than 16 MiB,
  are skipped. Nothing is retried. A write to a provider that stopped
  reading (a broken pipe) does not end the turn: what it still writes and
  its exit, with its stderr, do, so the outcome does not depend on which of
  the two the scheduler shows first. Other write errors end the turn.


## Approvals

Each request is shown as labeled lines (translated labels; a multi-line
value goes under its label with its real newlines):

- **Claude Code:** *Tool* (the tool name), then the well-known input keys
  — *Command* (`command`), *File* (`file_path`, `notebook_path`,
  `path`), *Replace* / *With* (`old_string` / `new_string`), *Content*
  (`content`) — then every other input key under its own name, objects and
  arrays as indented `key: value` lines with string values unescaped.
- **Codex:** *Command*, *Directory* (`cwd`), *Reason*, `grantRoot` when
  asked, and for a file change one *Change* per file: its path (and new
  path, for a move) and its diff, taken from the `item/started` item and
  later `item/fileChange/patchUpdated` notifications with the same
  `itemId`.

Everything is sanitized before display. The raw request stays available to
the host (`Approval::details`).


## Stopping

Stopping a turn (double Esc, closing the panel, a workspace or AI-setting
change, or quitting Vix) sends the provider's interrupt when a turn is
active (Codex `turn/interrupt` once its turn ID is known; Claude Code's
`interrupt` control request), closes the provider's stdin, and gives it
500 ms to exit before it is killed. From double Esc the wait does not block
the UI: the event loop reaps or kills the process when it exits or the time
is up. Closing the panel or quitting waits for what is left of the 500 ms.
A finished turn's process gets the same treatment without the interrupt.
On Unix each provider leads its own process group and the kill takes the
whole group, so the commands it started do not outlive it
(`AgentProcess::spawn_isolated`). Writes to the provider go through a
writer thread, so a provider that stops reading never blocks the UI.
Sending a new prompt while a stopped turn is still winding down kills it
at once.


## What the panel does with a turn

- One turn runs at a time. Enter on an idle panel with no waiting follow-up
  starts it; while it runs, Enter queues the draft
  ([follow-ups](follow-ups.md)).
- The prompt is saved as a user message only after the provider process has
  started and its `initialize` message was written, so a provider that is
  not installed leaves the draft in the composer and nothing in history.
- Each reply is sanitized, shown and saved as it arrives. Tool lines and
  approval payloads are shown, never saved.
- A finished turn's process is retired (end of input, 500 ms, then a kill)
  before the next follow-up may start.

## Tests

- `crates/vix-ai-agents/src/protocol/tests.rs`: every message shape in both
  directions, with no subprocess:
  `codex_thread_start_and_resume_leave_sandbox_and_approvals_to_the_user`,
  `claude_argv_keeps_the_users_permission_mode`,
  `a_foreign_codex_thread_cannot_request_approval_or_finish_our_turn`,
  `claude_unknown_requests_fail_and_a_decline_has_no_updated_input`,
  `claude_allow_returns_the_unchanged_input_and_a_cancel_names_the_request`,
  `claude_session_text_tools_and_results`, `claude_summaries_are_readable`,
  `codex_command_approval_shows_command_directory_and_reason`,
  `codex_file_changes_are_shown_and_attached_to_their_approval`,
  `codex_questions_are_declined_in_the_schemas_own_shape`,
  `codex_turn_outcomes` and `interrupts_name_the_running_turn`.
- `tui/src/app/native_agents.rs` drives the overlay against
  `crates/vix-ai-agents/tests/provider.py`, a scripted stand-in for both
  providers over real pipes that asserts the argv and thread parameters Vix
  sends: `native_codex_conversation_and_resume`,
  `native_claude_conversation_and_resume`,
  `concurrent_approvals_are_queued_and_a_cancelled_one_is_dropped`,
  `codex_file_changes_are_shown_with_their_approval`,
  `failed_interrupted_and_refused_turns_say_why`,
  `a_provider_exiting_mid_turn_reports_its_stderr_tail`,
  `a_provider_that_stopped_reading_reports_its_exit_not_a_broken_pipe`,
  `non_json_and_oversized_lines_are_skipped`, `a_missing_provider_is_named`,
  `esc_twice_interrupts_the_turn_and_keeps_the_draft` and
  `closing_during_a_turn_interrupts_it`. Waits sleep-poll with a 30 s
  deadline. No test runs the real `codex` or `claude` or reaches the
  network.
- `vix-acp` tests cover the bounded stderr tail, the isolated spawn killing a
  tool process with its agent, closing stdin, and a long line split into many
  chunks.

## Open items

- Protocol shapes are pinned to the provider versions the scripted stand-in
  imitates; a provider release that renames a message is caught only by the
  hand-made recording (`docs/demos/ai-agents.tape`) or by users.
- Spawning a provider and its first write happen on the UI thread (both are
  quick, [inventory](../test/index.md#blocking-work-on-the-input-thread-t922));
  the turn itself never blocks it.

# Native coding agents (Codex and Claude Code)

**Status:** specified and implemented 2026-11-27 (branch `ai-agents`,
merged with this spec). Opt-in build feature `ai-agents`; not in the
released binaries or `full`. Crate contract:
[`crates/vix-ai-agents`](../../crates/vix-ai-agents/spec/index.md). User
guide: [`docs/ai-agents`](../../docs/ai-agents/index.md). Design background:
[coding agents in Vix, Orbit and T3 Code](../comparisons/coding-agents.md).
Related: the ACP client ([`crates/vix-acp`](../../crates/vix-acp/spec/index.md)),
which keeps serving configured ACP agents through **AI → Start Agent**.

## Goal

Run a coding conversation with the **Codex** or **Claude Code** program
already installed on the machine, inside Vix, in the TUI and all seven GUI
front ends, with one Vix-drawn conversation UI. Each provider keeps its own
login, credentials, session history, sandbox and permission rules. Vix never
sees or stores an API key for them.

## User flow

1. **AI → Agent Conversations…** (`ai.agent_conversations`). The item is
   present only in an `ai-agents` build, and only while the AI runtime
   setting is on (`ai = "off"` hides it with the rest of the AI menu).
2. In a local workspace that is not trusted yet, the item opens the existing
   workspace trust dialog instead. Accepting records the normal trust
   decision; the user then opens the item again. Remote (SSH) workspaces are
   not offered.
3. The chooser lists **New conversation · Codex**, **New conversation ·
   Claude Code**, and the conversations started in this workspace, most
   recently updated first, each titled by its first prompt (one line).
   Opening the chooser, or a saved conversation, sends nothing.
4. The conversation panel shows the transcript. The user types a prompt and
   presses Enter. Replies, and one line per tool the provider starts, appear
   as they arrive.
5. When the provider asks permission for a tool (Claude Code
   `can_use_tool`; Codex command or file-change approval), the panel shows
   the request as readable labeled lines (see [approvals](providers.md#approvals)). Arrow keys
   scroll it. **Ctrl+Y** allows that one request; **n**, **N** (with or
   without Shift) or **Esc** declines it. There is no "allow always".
6. While a turn runs, the user can keep typing the next prompt and press
   **Enter** to queue it ([follow-ups](follow-ups.md)). The first **Esc**
   shows "Press Esc again to stop the agent" in the hint line and the
   status bar; a second **Esc**, with no other key in between, stops the
   turn (see [stopping](providers.md#stopping)) and keeps the panel and the
   draft open. Any other key disarms the first Esc. **Esc** with no turn running closes the panel. Reopening
   the conversation from the chooser continues it: the next turn resumes the
   provider session.
7. In an idle conversation, **Ctrl+R** picks another saved conversation of
   the workspace and previews the exact text it would send; **Ctrl+Y**
   sends it ([handoffs](handoffs.md)).

## Keys in the conversation panel

| Key | Action |
| --- | --- |
| **Enter** | Send the draft; queue it while a turn runs or prompts wait |
| **↑** **↓** **Page Up** **Page Down** | Scroll the transcript, an approval or a handoff preview |
| **Ctrl+Y** | Allow the approval shown, or send the handoff preview |
| **n**, **N**, **Esc** | Decline the approval shown |
| **Esc**, **Esc** | Stop the running turn (the first one only warns) |
| **Esc** | Close a handoff preview; with nothing running, close the panel |
| **Ctrl+P** | Pause or resume queued follow-ups |
| **Ctrl+L** | Review, reorder, withdraw or delete waiting follow-ups |
| **Ctrl+U** | Withdraw the next queued follow-up into an empty composer |
| **Ctrl+R** | Choose a conversation to hand off from (idle only) |
| **Ctrl+V** | Paste the clipboard into the draft |

These keys are the panel's own while it has focus; they shadow no editor
binding outside it, and none is an action id.

## Pages

| Page | What it settles |
| --- | --- |
| [Providers](providers.md) | The Codex app-server JSON-RPC and Claude Code stream-json protocols, approvals, stopping |
| [Storage](storage.md) | Transcripts, the `.meta` index, locks, permissions, the transcript format |
| [Worktrees](worktrees.md) | Conversations in their own Git worktree (T867) |
| [Follow-ups](follow-ups.md) | Queuing, pausing and resuming prompts |
| [Handoffs](handoffs.md) | Reviewed text handoffs between conversations and providers |
| [Security](security.md) | The trust boundary, what crosses between agents, stored data |

Each page describes the behavior as built, the rules that hold, the tests
that pin them and what is still open.

## Front ends

The conversation is an App overlay (`tui/src/app/native_agents.rs`), drawn
by the shared AI panel renderer, so the terminal and every GUI show the same
thing with the same keys. GUI crates enable `vix-tui/ai-agents` through
their own `ai-agents` feature.

## Testing

No test runs the real `codex` or `claude` or reaches the network: the
`tui` tests drive the overlay against
`crates/vix-ai-agents/tests/provider.py`, a scripted stand-in for both
providers over real pipes. Each page lists the tests for its part. The
headless BUI test (`gui/vix-bui/src/headless.rs`) runs a worktree
conversation, a handoff preview and a follow-up recall through real window
events. The home-page recording `docs/demos/ai-agents.gif`
(`docs/demos/ai-agents.tape`) is made by hand with the real installed
programs and the maintainer's own logins.

## Not in v1

- Automatically delegating work or sharing live provider state.
- Several conversations running at once, or a turn that outlives the panel.
- "Allow always" or remembered approvals (the provider's own settings do
  that).
- Remote (SSH) workspaces, checkpoints and rewind, usage and cost display.

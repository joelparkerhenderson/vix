# Language Server Protocol (LSP)

LSP client: process management and document sync over `vix_lsp_core`. Vix
speaks the Language Server Protocol to bring semantic features — **diagnostics**,
**hover**, **go-to-definition**, and **completion** — to any language you have a
server for.

## As implemented in Vix

**Status:** Shipped. The protocol core lives in the internal `lsp_core` crate
(JSON-RPC framing, message builders, response/diagnostic parsers, and char↔UTF-16
position maths — all pure and unit-tested). The host (`crates/vix-lsp/src/lib.rs`) owns the IO:
it launches a server per language, reads its framed stdout on a background thread
(an `mpsc` channel, like the run-command feature), writes requests to stdin, runs
the `initialize`/`initialized` handshake, and keeps each open document in sync with
`didChange` — one ranged change when the server negotiated incremental sync,
the whole text otherwise (T615, § Document sync). `App::poll_lsp` drains server messages once per event-loop
iteration.

Vix launches the servers you configure in `lsp_servers`, and, in a trusted
local workspace, the **built-in servers** below for languages your
`lsp_servers` does not cover.

## Built-in servers

`vix_lsp::defaults::BUILTINS` lists well-known servers: `rust-analyzer`
(`rs`), `gopls` (`go`), the first of `pyright-langserver --stdio`,
`basedpyright-langserver --stdio` and `pylsp` (`py`, `pyi`),
`typescript-language-server --stdio` (`ts`, `tsx`, `js`, `jsx`, `mjs`, `cjs`),
`clangd` (C and C++), `zls` (`zig`), `lua-language-server` (`lua`),
`bash-language-server start` (`sh`, `bash`), `taplo lsp stdio` (`toml`) and
`yaml-language-server --stdio` (`yaml`, `yml`). `defaults::available` adds
one per language whose extensions no `lsp_servers` entry handles, using its
first candidate on `PATH`, so your own entries always win.

**Alternatives, additions and install hints (T907).** A language's
candidates are its *alternatives*: the first one installed runs. The
`lsp_preferred` setting (a table of language id → program, such as
`python = "basedpyright-langserver"`) picks one instead: it runs when it is
installed, otherwise the first installed alternative does; a program that is
not one of that language's alternatives is ignored (`Builtin::choose`,
`Builtin::resolve_preferring`, `defaults::program_for_preferring`, which the
trust prompt uses to name the server).

`defaults::ADDITIONS` are servers that run *beside* a language's main server,
only in a project that uses them: `ruff server` beside the Python server when
the workspace root has `ruff.toml`, `.ruff.toml` or a `[tool.ruff]` (or
`[tool.ruff.…]`) table in `pyproject.toml`, and `biome lsp-proxy` beside the
TypeScript server when it has `biome.json` or `biome.jsonc`
(`Addition::used_in`). An addition is looked up with its language, does not
need the main server to be installed, and is dropped with the built-in when
one of your `lsp_servers` entries covers the language. Its name is the
language id, a colon and the tool (`python:ruff`, `typescript:biome`), so it
gets its own server, LSP Status row and log; a server whose name has a colon
is sent the part before it as its `languageId` (`document_language_id`),
which also lets your own `lsp_servers` run a second server for one language.

Every program the built-ins and additions name has an install command
(`defaults::install_hint`: `rustup component add rust-analyzer`,
`go install golang.org/x/tools/gopls@latest`, `npm install -g pyright`,
`pip install ruff`, …; `clangd`, `zls` and `lua-language-server` use
Homebrew, or `winget`/`scoop` on Windows). When a language's lookup finds
none of its alternatives installed (the preferred one, else the first, is
suggested), or the project uses an addition that is not installed, Messages
gets one warning per lookup with that command (`msg.lsp_builtin_missing`),
as the rustup-proxy message below does for a proxy without its component.
**LSP → Restart Server** looks the active file's languages up again
(`App::refresh_builtin_lsp_servers_for`), so a server installed after the
warning starts without reopening the workspace. Tests:
`defaults::tests::every_program_has_an_install_hint`,
`defaults::tests::a_preferred_alternative_runs_when_installed`,
`defaults::tests::additions_need_the_projects_own_configuration`, and, with
fake servers on a fake `PATH` probe (none is started),
`tui/tests/integration/lsp.rs::a_missing_builtin_server_says_how_to_install_it`,
`tui/tests/integration/lsp.rs::a_setting_picks_among_a_languages_alternatives`
and `tui/tests/integration/lsp.rs::additions_run_only_in_projects_that_use_them`.

A language server may run the project's own code or tools to analyze it
(rust-analyzer runs build scripts and proc macros, gopls runs `go list` and
the Go toolchain), so built-ins wait for **workspace trust**: they start only in a local workspace
whose trust decision is yes (`App::add_builtin_lsp_servers`, at start-up and
when the prompt is accepted; `Lsp::add_configs` adds them without restarting
running servers). Each language's built-in is looked up on `PATH` only when
the first file of that language opens (`App::add_builtin_lsp_server_for`,
from the file open and, for a file made active any other way, before each
language-server poll), once per language until the workspace or its trust
changes, found or not (`defaults::for_extension`, `Builtin::resolve`);
start-up looks up only the files already open, none for an empty
workspace or a `.txt`. Looking up all twelve programs at start-up took
about 100 ms with a 123-entry `PATH` in every trusted workspace (T830). So
View → LSP Status lists a built-in once a file of its language has opened. Opening a file a built-in would serve in a workspace with
no decision yet shows the trust prompt, naming the server
(`ui.workspace_trust_lsp_message`) in words true of every server ("may run
this project's own code or tools"), not one server's mechanisms; a no is
remembered. Deciding whether to ask (`defaults::program_for`) looks up on
`PATH` only the candidates of the built-ins for that file's extension, none
for a file no built-in serves (a `.log`, a `.txt`): each lookup stats
every `PATH` entry, and looking up all twelve programs on every file open
held up the first screen by about 90 ms with a 123-entry `PATH` (T830). Never in a remote
workspace, and only in an `App` that was started (`App::start` sets the
`PATH` probe), so tests and the desktop GUIs, which do not call `start`, get
none.

## Configuration

LSP is controlled by these settings (see `docs/configuration/index.md`):

- `lsp_enabled` (bool, default `true`) — master switch.
- `lsp_preferred` (table, default empty) — which built-in alternative runs
  for a language (T907, above).
- `lsp_servers` (list) — one entry per server, matched to files by extension:

```toml
[[lsp_servers]]
language_id = "rust"
extensions = ["rs"]
command = ["rust-analyzer"]

[[lsp_servers]]
language_id = "python"
extensions = ["py"]
command = ["pylsp"]
```

A server is spawned lazily the first time you open a file whose extension it
handles, and shut down (`shutdown` + `exit`) when Vix exits. More than one
entry can list the same extension (T123b) — e.g. a type-checker plus a
separate linter both configured for `.rs` — and both run against every
matching file at once; see "Closed since the audit" below for exactly
which features fan out across them and which don't.

## Features

This table was, until the T123 audit (below), badly stale — it listed 4
features when ~28 request/notification methods were already wired
end-to-end. Every method listed here is reachable from the UI (an action,
a keybinding, or an automatic trigger), not just present unused in
`vix-lsp-core`.

| Feature | How to use | Notes |
| ------- | ---------- | ----- |
| Diagnostics | automatic | Colored underlines (red error, yellow warning, cyan info, blue hint), separate channel from spellcheck. The message is also shown inline at the end of its line and in the status line when the cursor reaches it (T614, § Inline diagnostics). A server that offers `diagnosticProvider` is also asked per document (`textDocument/diagnostic`, T619, § Pull diagnostics), so a pull-only server (such as Roslyn) underlines too. Aggregated across every opened file into a workspace Problems panel (`lsp.diagnostics`), which also pulls a fresh `workspace/diagnostic` report on open (T123d) so it reflects a server's whole-project analysis, not just push (`textDocument/publishDiagnostics`) for files that happen to be open. A diagnostic's `relatedInformation` (T134) — secondary locations like "previous definition here" — appears as indented, separately navigable rows right after it. |
| Document colors and links | automatic; `lsp.open_link`, Ctrl+click, `lsp.edit_color` | `textDocument/documentColor` swatches, `textDocument/documentLink` links and `textDocument/colorPresentation` color rewriting (T621, § Document colors and links). |
| Progress | automatic | `$/progress` work-done reports (T123d, T732) are tracked per server and token: `begin` adds a task, `report` updates its message/percentage, `end` removes it. While any task is in flight the status bar shows the newest one (`Lsp::progress_line`, e.g. `"rust: Indexing: 3/10 crates (30%) +1"`) and clears it on `end`; `LspEvent::Progress` is still emitted for `begin`/`report`. |
| LSP Status | View → LSP Status… (`lsp.status`) | T732 — see "Server status (T732)" below. |
| Go to Definition / Declaration / Type Definition / Implementation | Tools → Language Server | Falls back to the heuristic cross-workspace search when no server handles the file. |
| Hover | Tools → Language Server → Hover | Tooltip with type/doc text for the symbol under the cursor; dismissed by the next keypress. Markdown code-fence lines (```` ```go ````) are dropped, keeping the code between them; plain text is shown as sent. |
| Completion | `Ctrl+Space`, or automatically while typing (T612) | A list anchored at the cursor; `↑`/`↓` move, `Enter`/`Tab` accept, `Esc` cancels. `completionItem/resolve` fills in fuller detail/documentation lazily, once an item is selected. See § Completion below for filtering, auto-trigger, and how an accepted item is applied. |
| Signature Help | `lsp.signature_help`, or automatically right after typing `(`/`,` inside a call | Popup with the active parameter highlighted. |
| Find References | `lsp.references` (Tools → Language Server) | Every reference across the workspace, not just the current file. |
| Rename | `lsp.rename` | Sends `textDocument/prepareRename` first (T134): a server-validated "not renameable here" shows a status message instead of opening a prompt that would only fail, and a server-supplied placeholder seeds the prompt when one is given. A server with no `prepareRename` support falls back to the pre-T134 behavior (host's own word-under-cursor guess) rather than erroring. Applies the resulting `workspace/applyEdit` across every affected file. |
| Code Actions | `lsp.code_action` | Quick-fixes and refactors offered at the cursor/selection; a command-only action executes via `workspace/executeCommand`. `p` previews the edit as a diff with the edit pending behind it; see "Workspace edits (T819)". The client declares `codeActionLiteralSupport` (every kind Vix lists) and `isPreferredSupport`, and the request's `context.diagnostics` are the overlapping diagnostics exactly as the server sent them (`Lsp::diagnostic_context`: `code`, `source`, `data`, `tags` kept), rebuilt from the parsed ones only when none were kept (T902: without the first, rust-analyzer offered no actions and clangd sent its fixes as commands only it can run; without the second, gopls matched no diagnostic and offered no fix). |
| Code Lens | automatic; `lsp.code_lens_run` runs the cursor line's lens, `lsp.code_lens` lists them all | T726. Drawn by the host as a dimmed virtual row above the line. `Lsp::refresh_code_lens` re-requests a file's lenses in the background (only from servers that advertise `codeLensProvider`; an error is silent) and the reply comes back as `LspEvent::CodeLensUpdate` naming the file, dropped if the document changed meanwhile. A lens sent without a command is resolved on demand with `Lsp::resolve_code_lens` (`codeLens/resolve`, when `resolveProvider` is set) as `LspEvent::CodeLensResolved`. The client declares `workspace.codeLens.refreshSupport`; a server's `workspace/codeLens/refresh` request is acknowledged and surfaced as `LspEvent::CodeLensRefresh`. `Lsp::executes_command` says whether a server advertised a command in `executeCommandProvider.commands`, so the host sends only those back as `workspace/executeCommand` and maps or refuses client-side ones (e.g. rust-analyzer's `runSingle`, and `debugSingle`, which builds the runnable and debugs its artifact, T821). |
| On-type formatting (T624) | typing a trigger character, with `format_on_type` on | `textDocument/onTypeFormatting` after a character the server lists in `documentOnTypeFormattingProvider` (`firstTriggerCharacter` plus `moreTriggerCharacter`; Enter counts as `\n`). See § On-type formatting. |
| Formatting / Range Formatting | `lsp.format`, and format-on-save | Whole-document when there's no selection, `textDocument/rangeFormatting` when there is. Unrelated to `vix-format-tool` (that's data-format normalization — JSON/YAML/TOML — not source-code style). |
| Document Symbols / Workspace Symbols | `lsp.document_symbols` / `lsp.workspace_symbols` | Hierarchical (nested `children`) document symbols. Distinct from `vix-outline-panel`'s own Tree-sitter-based outline — the two are independent sources, not merged. |
| Document Highlight | automatic, cursor-follow | Highlights every occurrence of the symbol under the cursor in the active file. |
| Inlay Hints | automatic; toggled by the `view.inlay_hints` action (View menu) | Inline type/parameter-name annotations. |
| Folding Ranges | automatic, on open | Feeds the editor's own code-folding. |
| Selection Range | expand/shrink selection | Walks the server's `parent` chain of enclosing ranges around the cursor. |
| Linked Editing Range | automatic | Ranges (e.g. an open/close tag pair) that should be edited together. |
| Call Hierarchy | `lsp.call_hierarchy` (callers), `lsp.call_hierarchy_outgoing` (callees) | `prepareCallHierarchy` + `callHierarchy/incomingCalls` / `outgoingCalls` (T620, § Call and type hierarchy). `Alt+D` in the result list flips the direction. |
| Type Hierarchy | `lsp.type_hierarchy_supertypes`, `lsp.type_hierarchy_subtypes` | `prepareTypeHierarchy` + `typeHierarchy/supertypes` / `subtypes` (T620). `Alt+D` in the result list flips the direction. |
| Semantic Tokens | automatic, re-requested on content change and on scrolling (T123a, T615) | `textDocument/semanticTokens/range` for the lines around the view when the server offers it, else `full/delta` or `full` (§ Semantic token requests), decoded against the `initialize`-time legend and merged into the syntax highlighting layer alongside (winning ties over) Tree-sitter highlighting — including for grammars with no Tree-sitter query at all, where this becomes the only highlighting source. Mapped onto the 4 syntax color slots every theme defines (`comment`/`keyword`/`number`/`string`); an unmapped token type is silently skipped rather than left unstyled-but-logged or erroring. Modifiers and additional theme slots are a possible follow-up, not done here. |

## Completion (T612)

**Parsing.** `parse_completion` returns a `CompletionList`: the items plus
`is_incomplete` (`CompletionList.isIncomplete`; a bare `CompletionItem[]`
is complete). Each `CompletionItem` keeps, besides `label`/`insert_text`/
`detail`/`data`: the `textEdit` range (`range`, or an `InsertReplaceEdit`'s
`insert` range), `additionalTextEdits` (`additional_edits` — e.g. the
auto-import line), `filterText`, `sortText`, `kind`, and
`commitCharacters`. The client advertises `insertReplaceSupport` and
`commitCharactersSupport` to match. The server's
`completionProvider.triggerCharacters` are read at `initialize` and kept
per server (`Lsp::is_completion_trigger`).

**Filtering as you type.** The popup keeps the server's full list and a
fuzzy-filtered, ranked view of it (`vix-palette`'s `fuzzy_score`), matched
against each item's `filterText` (else its label) using the text typed
between the popup's anchor (the start of the word at the cursor when the
list arrived) and the cursor. Ties and the empty query fall back to
`sortText` (else label) order. Typing an identifier character (letter,
digit, `_`) or Backspace keeps the popup open and re-filters it; when the
list was `isIncomplete`, each such edit re-requests completion
(`triggerKind` 3) and the reply replaces the full list. The popup closes
when the cursor leaves the word (moves before the anchor or off the line),
when nothing matches a complete list, or on any other key. Typing one of
the selected item's commit characters accepts it first, then inserts the
character.

**Accepting.** An item with a `textEdit` range replaces that range —
its end extended to the cursor, since the user may have typed past it while
the reply was in flight — with the item's text; one without replaces the
typed word prefix (the pre-T612 behavior, which the non-LSP Org-roam and
Org-contacts completers still use). The item's `additionalTextEdits` are
applied in the same step through the same `apply_edits_to_text` as rename
and formatting, as one undo step, and the cursor lands after the inserted
text (shifted by any additional edit before it).

**Auto-trigger.** With `lsp_auto_complete` on (the default), typing an
identifier character or one of the server's trigger characters while no
popup is open requests completion after a short debounce (100 ms), so a
burst of keystrokes sends one request; a trigger character is reported to
the server as `triggerKind` 2 with its `triggerCharacter`, an identifier
character as `triggerKind` 1. Silent when no server handles the file.
`Ctrl+Space` (`lsp.complete`) still requests immediately.

**Snippet completions (T613).** The client advertises
`completionItem.snippetSupport: true`, and each `CompletionItem` keeps its
`insertTextFormat` (`insert_text_format`; `is_snippet` for format 2). An
accepted snippet item goes through the same range replacement and
`additionalTextEdits` as above, but inserts its body as parsed by the
shared `vix-snippet-tool` tabstop engine (`parse_with_variables`, T802): the
tabstop markers are removed, choices insert their first option, and
variables resolve as in snippet files — `$TM_FILENAME`, `${CURRENT_YEAR}`,
`${TM_SELECTED_TEXT:default}`, the conditional forms and
`${NAME/regex/format/options}` transforms, with an unknown variable inserted
as a placeholder named after it (see the
[snippets spec](../../vix-snippets/spec/index.md#variables-t802)). A
tabstop session then starts over the inserted text — the same session the
snippet picker uses — so `$1`'s placeholder is selected, Tab moves to `$2`,
…, then `$0`, a further Tab (or Esc) ends it, and a nested placeholder
typed over is skipped. Accepting a snippet item while a session is
already running replaces that session. A plain-text item (format 1, or
none) is inserted verbatim, `$` and all.

**Multiple servers.** Each handling server's reply arrives as its own
`LspEvent::Completion` and replaces the popup's list (unchanged from
T123b); trigger characters are the union across every server handling the
file.


## On-type formatting (T624)

The client declares `textDocument.onTypeFormatting` and reads each server's
trigger characters from `initialize`
(`parse_on_type_formatting_triggers`: `firstTriggerCharacter` plus every
`moreTriggerCharacter`). With the `format_on_type` setting on (default off;
**View → Format on Type**, `view.format_on_type`), typing one of them in a
single-caret buffer syncs the document and sends
`textDocument/onTypeFormatting` (`Lsp::request_on_type_formatting`, with the
caret after the character, `ch` and the tab size). Only servers that listed
the character are asked, and Enter is sent as `\n`. The reply is a
`TextEdit[]` and travels the same path as formatting (T652): it is applied to
the tab it was requested for, or dropped as `Stale` if that document changed
or closed first. `Lsp::is_on_type_trigger` tells the host whether a typed
character is a trigger. Silent when no server handles the file.

## Pull diagnostics (T619)

Push (`textDocument/publishDiagnostics`) is not the only way a server reports
problems: LSP 3.17 servers that offer `capabilities.diagnosticProvider` can
wait to be asked, and some (Roslyn, for one) *only* answer when asked. Vix
asks each such server per document with `textDocument/diagnostic`:

| When | What is sent |
| ---- | ------------ |
| The server's `initialize` reply offers `diagnosticProvider` | a pull for every document already open on it (the `didOpen`s queued during startup) |
| `didOpen` on a ready server that offers it | a pull for that document |
| `didChange` | a pull 250 ms after the last change to that document (`PULL_DEBOUNCE`), so a burst of keystrokes sends one request; `Lsp::poll` sends it once due, and `Lsp::busy` stays true meanwhile so the event loop ticks fast enough |
| The server sends `workspace/diagnostic/refresh` | an acknowledgement (`null`), then a pull for every document open on that server |

Each pull carries the `resultId` of that server's last report for that
document as `previousResultId` (none the first time; forgotten on
`didClose` and on a restart). The reply is a
`DocumentDiagnosticReport` (`message::parse_document_diagnostic_report`):

- `kind: "full"` — its `items` replace that server's diagnostics for the file
  in the same per-(file, server) map push fills (T123b), and its `resultId`
  is kept for the next pull. An empty `items` clears them.
- `kind: "unchanged"` — the server's previous report still stands: the
  diagnostics are left as they are and only the `resultId` is updated.
- `relatedDocuments` — the same two kinds for other files (a header whose
  diagnostics changed because this file did), merged the same way.

A reply is dropped when the document changed or closed while the request was
out (its positions would describe other text); the pull that change scheduled
brings the current report. An error reply (`ServerCancelled`, an unsupported
method) is silent, like the other ambient requests. Push and pull can both
come from one server; whichever arrives last for a file wins, as with two
pushes. The client declares `workspace.diagnostics.refreshSupport: true`.
Nothing in the host changed: underlines, inline text and the Problems panel
already read the merged map every tick.

Tested by `message` unit tests (full, unchanged and related reports) and in
`tui/tests/lsp_smoke.rs` against a pull-only Python mock (no
`publishDiagnostics` at all): its report produces underlines in a live
`App`, a second pull carries the first `resultId`, an `unchanged` reply
keeps the diagnostics, and a refresh request re-pulls.

## Call and type hierarchy (T620)

| Action | Menu (Tools → Language Server) | Requests |
| ------ | ------------------------------ | -------- |
| `lsp.call_hierarchy` | Call Hierarchy (Callers) | `textDocument/prepareCallHierarchy`, then `callHierarchy/incomingCalls` |
| `lsp.call_hierarchy_outgoing` | Call Hierarchy (Callees) | `textDocument/prepareCallHierarchy`, then `callHierarchy/outgoingCalls` |
| `lsp.type_hierarchy_supertypes` | Type Hierarchy (Supertypes) | `textDocument/prepareTypeHierarchy`, then `typeHierarchy/supertypes` |
| `lsp.type_hierarchy_subtypes` | Type Hierarchy (Subtypes) | `textDocument/prepareTypeHierarchy`, then `typeHierarchy/subtypes` |

The prepare step fans out to every server handling the file (T123b). Each
server's first prepared item comes back as `LspEvent::CallHierarchyPrepared`
or `LspEvent::TypeHierarchyPrepared` carrying a `HierarchyItem`: the item's
raw JSON plus `server`, the language id of the server that produced it.
`Lsp::request_incoming_calls`, `request_outgoing_calls`, `request_supertypes`
and `request_subtypes` take that `HierarchyItem` and send the follow-up to
that server only, since the item is opaque to every other server (this closes
T123b's call-hierarchy limit). The reply is one `LspEvent::Hierarchy` with its
`HierarchyDirection` (`Incoming`, `Outgoing`, `Supertypes`, `Subtypes`) and
the locations, sent even when empty so the host can say there are none:

| Direction | Location of each result |
| --------- | ----------------------- |
| Incoming | the call site in the caller: its first `fromRanges` entry (else the caller's `selectionRange`, else `range`) |
| Outgoing | the callee itself: `to.uri` at `to.selectionRange` (else `range`); the `fromRanges` are call sites in the current function, which the user is already looking at |
| Supertypes / Subtypes | each `TypeHierarchyItem`'s `uri` at its `selectionRange` (else `range`) |

The host shows the results in the static result list the references use,
titled by direction (`ui.hierarchy_incoming`, `…_outgoing`,
`…_supertypes`, `…_subtypes`). It keeps the prepared item while that list is
open, so **`Alt+D`** flips the direction (callers ⇄ callees, supertypes ⇄
subtypes) by asking the same server again, without preparing anew. An empty
result shows `status.hierarchy_none` instead of an empty list.

The client declares `textDocument.callHierarchy` and
`textDocument.typeHierarchy`. Parsers: `message::first_hierarchy_item`,
`parse_incoming_calls`, `parse_outgoing_calls`, `parse_type_hierarchy_items`.
Host: `tui/src/app/hierarchy.rs`. Tested against a Python mock in
`tui/tests/lsp_smoke.rs` (all four directions, the toggle, and two servers
answering prepare with each follow-up reaching only its own server).

## Inline diagnostics (T614)

Diagnostics are readable where they are, not only in the Problems panel:

- **Inline.** The `inline_diagnostics` setting picks which lines show their
  diagnostic as dimmed end-of-line virtual text (the editor widget's
  `VirtualTextLayer::Diagnostics` layer), colored by severity like the underline:

  | Value | Lines that show their diagnostic |
  | ----- | -------------------------------- |
  | `"off"` | none |
  | `"cursor-line"` (default) | the cursor's line only |
  | `"all"` | every line that has one |

  Any other value behaves as `"cursor-line"`. A line shows one message: its most
  severe diagnostic (the first published, on a tie), first line only, truncated
  at the view's edge. A diagnostic belongs to the line its range starts on, the
  same line `goto` jumps to.
- **Status line.** When the cursor arrives on a line that has a diagnostic, the
  status line shows `Error: message` (or Warning / Info / Hint), whatever the
  setting. **Go → Next/Previous Issue** always shows the message of the
  diagnostic it lands on, even when the cursor was already on that line. When
  the cursor leaves the line, the message is cleared, unless something else has
  replaced it.

The selection rules are pure and unit-tested in `vix_lsp::inline`
(`InlineMode`, `inline_entries`, `diagnostic_on_line`); the host maps them to
the editor in `App::refresh_inline_diagnostics` and `App::show_cursor_diagnostic`
(`tui/src/app/inline_diagnostics.rs`).

## Inline (ghost-text) completion (T618)

A suggestion drawn dimmed after the cursor, accepted without opening a popup.
The `inline_completion` setting picks where suggestions come from:

| Value | Source |
| ----- | ------ |
| `"off"` (default) | none; nothing is requested and nothing is drawn |
| `"lsp"` | `textDocument/inlineCompletion` (LSP 3.18) from a server that advertises `inlineCompletionProvider`, such as copilot-language-server |
| `"ai"` | a fill-in-the-middle prompt (`vix_ai_core::fim`) sent through the configured AI provider; this sends the text around the cursor to that provider, so it is opt-in and obeys `ai = "off"` |

Any other value behaves as `"off"`.

- **When it asks.** After the buffer or cursor has been still for the idle
  debounce, with an editor focused, no completion popup, selection or extra
  carets, the document in sync with the server (LSP source), and only the
  rest of the line after the cursor blank. Merely opening a file or moving
  between tabs requests nothing; only a change after that does. The
  `inline_completion.trigger` action asks at once.
- **Staleness.** A suggestion records the buffer revision and cursor it was
  computed for. A reply for another revision or cursor, or one the server
  computed against an older document version, is dropped silently. Any edit
  or cursor move discards a visible suggestion. At most one request per
  source is in flight.
- **Drawing.** The first line of the suggestion is drawn dimmed after the
  cursor in `tui/src/ui/ghost.rs` (rendering stays in `tui/src/ui*`), cut at
  the view's edge, with `…` when more lines follow. Soft-wrapped views draw
  none (the suggestion can still be accepted).
- **Keys.** Tab accepts the whole suggestion, Ctrl+Right accepts one word
  (leading blanks plus a run of word characters, or a run of punctuation) and
  keeps the rest as a new suggestion, Esc dismisses. These are the actions
  `inline_completion.accept`, `inline_completion.accept_word` and
  `inline_completion.dismiss`; the keys run the same code. With no suggestion
  visible the keys behave as before.
- **Protocol.** The client declares `textDocument.inlineCompletion`. The
  request carries `context.triggerKind` 2 (automatic) or 1 (invoked); the
  reply is `InlineCompletionItem[]` or `{ items }`, whose `insertText` is a
  string or a snippet `StringValue` (tabstops are stripped to their
  placeholder text). Only the first item is used. A server that does not
  advertise the capability is never asked. Errors are silent.

The pure parts are unit-tested: reply parsing in `vix_lsp_core::inline_completion`,
the suggestion state and word splitting in `vix_lsp::ghost`, and the prompt
and reply clean-up in `vix_ai_core::fim`. The host is
`tui/src/app/ghost.rs`; `tui/tests/lsp_smoke.rs` drives a mock server end to
end and `tui/tests/integration/ghost.rs` the AI source with a fake command.

## Document colors and links (T621)

A server that offers `colorProvider` is asked for `textDocument/documentColor`,
and one that offers `documentLinkProvider` for `textDocument/documentLink`.
Both are ambient: a server without them is never asked, and an error reply is
silent.

- **When it asks.** When a file is first seen, after the buffer has been still
  for the debounce (500 ms) following an edit, and after a save. A reply
  computed against an older document version is dropped. A request that could
  not be sent yet (the server is still starting) is retried a bounded number
  of times.
- **Color swatches.** Each color is drawn as a `■` in the color itself on the
  `ColorSwatches` end-of-line virtual-text layer (T614,
  `crates/vix-editor-core/spec/index.md`). The swatch sits at the end of the
  color's line, one per color in source order, because the primitive draws
  after a line's content and never inside it. The `document_colors`
  setting (default on) turns the swatches off. The color's alpha is ignored:
  the swatch shows the opaque RGB.
- **Links.** Links with a `target` are kept per file. `lsp.open_link` (Tools →
  Language Server → Open Link) opens the link under the cursor, or, with the
  cursor on no link, the only link on the cursor's line when there is exactly
  one. Ctrl+click (Cmd+click on macOS terminals that report Super) on a link
  does the same. A `file:` target opens in the editor (a `#L12` or `#12`
  fragment jumps to that line); an `http(s):` or `mailto:` target is handed to
  the system opener (`open`, `xdg-open` or `cmd /c start`); any other scheme
  is refused with a message. A link with no `target` is dropped
  (`documentLink/resolve` is not used).
- **Editing a color.** `lsp.edit_color` (Tools → Language Server → Edit
  Color…) sends `textDocument/colorPresentation` for the color under the cursor
  (or the only color on its line) with the server's own unrounded red, green,
  blue and alpha, and the color's range. The reply opens the shared pick-one
  list (`ChoicePurpose::ColorPresentation`), one row per presentation label.
  Enter applies the row: its `textEdit`, or, when it has none, its label over
  the color's range, plus its `additionalTextEdits`, in one step through the
  same document-tied edit path as formatting, so a buffer edited since the
  request was sent drops the edit instead of corrupting text. No color at the
  cursor, no server that offers `colorProvider`, or an empty reply each say so
  in the status line. A server error is shown like any other request failure.
  Sending a color chosen in `vix-x11-color-picker` through this request is not
  done: the list shows the server's own formats of the color already there.
- **Protocol.** The client declares `textDocument.colorProvider` and
  `textDocument.documentLink`. Pure parsing lives in
  `vix_lsp_core::document_extras` (`parse_colors`, `parse_links`,
  `parse_color_presentations`, `color_presentation_params`, `target_kind`);
  the requests are `Lsp::refresh_document_extras` and
  `Lsp::request_color_presentation`, with replies as `LspEvent::DocumentColors`,
  `LspEvent::DocumentLinks` and `LspEvent::ColorPresentations`. The
  host is `tui/src/app/doc_links.rs`; `tui/tests/lsp_smoke.rs` drives a mock
  server end to end.

## File operations and watched files (T623)

Servers say which file operations they want in `initialize`
(`capabilities.workspace.fileOperations.{will,did}{Create,Rename,Delete}`,
each with optional glob filters whose `matches` is `file` or `folder`), and
which files they watch in `client/registerCapability`
(`workspace/didChangeWatchedFiles`). Both are honored per server; a server that
named nothing is sent nothing.

| Event | What Vix does |
|---|---|
| File → Rename (`file.rename`), an explorer cut-and-paste (move) of a file or folder, or a rename in the directory editor (`explorer.edit_directory`), of a path a server wants (`willRename`, file or folder per the filter) | sends `workspace/willRenameFiles` (only the matching paths, one request per server) and holds the operation; each server's returned `WorkspaceEdit` (import updates) is applied through the usual workspace-edit path ([`LspEvent::WillFileOperations`]); once every asked server has answered, or 3 seconds pass, the operation runs. A server error or empty reply never blocks it. |
| the directory editor creates a file or folder | the same hold with `workspace/willCreateFiles` |
| an explorer delete or trash, or a directory-editor delete, of a file or folder | the same hold with `workspace/willDeleteFiles`; whether each path is a folder is read before it goes away |
| any of these succeeded (and an explorer copy-and-paste, which creates) | servers whose `did*` filters match get `workspace/didRenameFiles`, `didCreateFiles` or `didDeleteFiles` (a move or copy per path; a directory-editor plan per operation, only for the steps that succeeded). A renamed open file is closed on the servers and its tab reopens under the new path. |
| `client/registerCapability` for `workspace/didChangeWatchedFiles` | the watchers (glob, optional `WatchKind`) are kept per registration id; `client/unregisterCapability` drops them. Other dynamic registrations are acknowledged and ignored. |
| a file changes on disk | the existing once-a-second external-change poll forwards `workspace/didChangeWatchedFiles` to servers whose watchers match: open files whose mtime moved, plus the workspace-root manifests `Cargo.toml`, `Cargo.lock`, `package.json`, `tsconfig.json`, `pyproject.toml`, `go.mod`, `go.sum` and `deno.json` (created, changed or deleted), whether or not they are open. **Subproject manifests (T800g):** the same eight names are stat'ed (through the workspace's authority, one batch) in each subproject directory Vix knows, where a registered watcher covers the path: the nearest subproject of every open file, walked up to the workspace root once per open file (T800c's lookup, so it does not wait for the file index), then every directory below the root the file index holds one of those manifests in, at most 256 directories in all. A newly seen manifest only records its baseline; a poll over a lost connection reports nothing. A server that registered no watchers is sent nothing. |
| a watcher glob names files nobody has open | **recursive watching.** While some server has watchers, Vix walks the workspace folders 3 seconds after the last walk finished, on a worker thread (T830: the walk and the comparison with the last one take 25–85 ms in a 1,000- to 10,000-file tree, which the event loop used to pay every 3 seconds; it now starts the walk and picks its changes up on a later once-a-second poll, `App::scan_watched_with`, matching with `Lsp::watch_matcher`). It looks for files a watcher glob covers (`vix_lsp_core::file_ops::scan_watched`: at most 10 000 directory entries, 16 levels deep, no symlinks, skipping `.git`, `.hg`, `.svn`, `target` and `node_modules`, remembering mtime and length of covered files only) and forwards the created, changed and deleted ones. The first scan only records the baseline; a walk cut short by its budget reports no deletions. Changes Vix made itself and already announced (file creates, deletes and renames through the operations above) are not reported again. There is no OS watcher (`notify` is not a dependency), so this is a poll with that latency; whether to add one (it would save the walk's CPU and lift the 10,000-entry budget, but brings a new dependency and does not reach a remote workspace) is left to the maintainer with the numbers in `docs/performance` (§ File watching and incremental rendering). |

Notes and limits:

- Only one operation is held at a time; one started while another waits goes
  ahead without waiting. Everything the host does on a held operation (the
  paste, the delete, the directory-editor plan) is parked and resumed, so
  nothing is half done while servers answer.
- Operations Vix does not perform through these paths are not announced:
  creating a file by saving an untitled buffer (Save As), the nested files
  inside a copied or moved folder (the folder itself is announced, once, with
  `matches: "folder"`), and anything done by the integrated terminal or an
  external program (the scan reports those to watchers, not as file
  operations).
- A folder operation produces no `didChangeWatchedFiles` of its own (the
  watchers here are file globs); the files below it appear, deleted or
  created, in the next scan.
- Pattern `RelativePattern` bases are ignored (the glob is matched against
  absolute and workspace-relative paths). A workspace folder given through a
  symlink (macOS's `/tmp` is `/private/tmp`) is matched by its real path
  too, since an open tab, and so File → Rename of it, carries the canonical
  path; otherwise a relative glob such as `src/**/*.rs` never matched there.
- Tests: `tui/tests/lsp_file_ops.rs` (protocol and scan, mock server over local
  pipes) and `tui/tests/integration/lsp_file_ops.rs` (explorer delete, move and
  copy through a real `App`); the mock is
  `tui/tests/fixtures/mock_lsp_file_ops.py`. The host is
  `tui/src/app/lsp_file_ops.rs`.

## Known gaps against LSP 3.17 (T123 audit, 2026-09-16)

A full method-by-method diff against LSP 3.17 (not just the features this
task's own suspect list named) found the real feature set is much larger
than the stale table above previously showed, and turned up gaps in three
different shapes — some already fixed as part of this audit, some real and
still open, and some the task suspected that turned out not to be gaps at
all:

**Not a gap** (task suspected, audit found already implemented):
document formatting / range formatting (above) — fully wired, unrelated to
`vix-format-tool`.

**Fixed as part of this audit** (small, safe, no new protocol surface):
- The `initialize` request's advertised `capabilities` didn't match reality
  — it claimed `"didSave": false` while `textDocument/didSave` is actually
  sent, and declared no support at all for most already-implemented
  features (rename, code actions, document/workspace symbols, signature
  help, references, code lens, inlay hints, folding/selection ranges,
  document highlight, linked editing, call hierarchy, `workspace/applyEdit`,
  `workspace/executeCommand`) — a spec-correct server could reasonably
  withhold behavior for capabilities a client never declared. Every one of
  those is now declared, matching what's actually requested/handled.
- A JSON-RPC `error` response (as opposed to a `result`) was silently
  dropped — a failed rename/code-action/format/… just appeared to do
  nothing, with no feedback. Now surfaced to the status line
  (`LspEvent::RequestFailed`, `status.lsp_request_failed`).
- Signature help existed but was manual-invoke-only; it now also
  auto-triggers right after typing `(`/`,` inside a call, matching every
  other editor's convention for the feature.

**Still open**: none — the T123 audit's whole list is closed (see below).

**Closed since the audit above**: `prepareRename` (§ Features, "Rename")
and `relatedInformation` (§ Features, "Diagnostics") — both T123e; **server
crash recovery** — T123c; **pull diagnostics / `$/progress`** — T123d;
**semantic tokens** (§ Features, "Semantic Tokens") — T123a;
**multiple servers per buffer** — T123b; and **multi-root workspace
propagation** — T123f. A file can now be handled by more
than one configured server at once (a common real-world setup: a
type-checker LSP + a separate linter LSP both watching the same
extension) — `configs_for` returns every matching config, not just the
first, and document sync (`didOpen`/`didChange`/`didClose`/`didSave`) and
every per-document read request (hover, definition family, references,
completion, document/workspace symbols, code actions, formatting, rename,
signature help, code lens, inlay hints, folding/selection ranges, document
highlight, linked editing, semantic tokens, call-hierarchy preparation)
fan out to all of them — each server's response arrives as its own event,
same as always, so two servers answering the same hover request simply
produce two `LspEvent::Hover`s in sequence rather than one merged one.
Diagnostics are the one case that needed real internal restructuring
rather than just fan-out: they're now tracked per (file, server) pair
internally so a second server publishing for a file no longer clobbers
the first's report — `diagnostics_for`/`all_diagnostics` merge across
servers at read time, same external shape as before (just `Diagnostic`
instead of `&Diagnostic`, since a flattened merge can't be borrowed).
**Deliberately not fanned out**, documented in each method's own doc
comment as a real, narrow limitation rather than silently applied:
`request_completion_resolve` and `execute_command` — each continues a
response one *specific* earlier-answering server gave (a completion
item's opaque resolve payload, a code action/lens's own command), and
nothing tracks *which* server that was once more than one is active for
the same file, so these two still target only the first matching
config. Correct whenever only one server handles a file (still the
common case); when more than one does *and* the feature in question is
one of these two, no worse than before T123b. Properly fixing this
would mean tagging completion items and code lenses with their
originating server through `LspEvent`, `CompletionItem`, and `CodeLens`
— a real follow-up, not attempted here. Call- and type-hierarchy items
used to share this limit; since T620 each one is a `HierarchyItem`
tagged with the server that prepared it, and the follow-up request goes
to that server only (§ Call and type hierarchy).
A crashed server (the reader thread detects the dead process via EOF) is
now respawned automatically, up to 3 consecutive attempts since it last
stayed up for 30 seconds (a genuine crash loop — a bad command, a real bug
— gets 3 tries then a `msg.lsp_server_crashed` message instead of
respawning forever; an isolated crash after a long healthy run gets its
own fresh budget). Every file that was open on the crashed server gets a
`didOpen` replayed with its *current* buffer content once the new process
is ready (`LspEvent::ServerRestarted`) — `Lsp` never holds buffer content
itself, only the host does, so this is a `Lsp`→host→`Lsp` round trip, not
something `Lsp` can do alone. Opening the Problems panel now also pulls a
fresh `workspace/diagnostic` report from every running server (§ Features,
"Diagnostics"), merged into the same map push already fills; and a
`$/progress` update (e.g. an initial index build) now shows as a one-line
status message (`"Indexing: 3/10 crates (30%)"`) instead of nothing. All
four were done as part of the T134 security/depth re-audit rather than
deferred.
`initialize` now sends every open workspace folder, not just one
`rootUri` — `workspaceFolders: [{uri, name}, ...]` (`rootUri` stays the
first folder, kept for servers predating LSP 3.6), and a server that
asks for it (`capabilities.workspace.workspaceFolders.
changeNotifications`) is sent `workspace/didChangeWorkspaceFolders`
whenever a folder is added after startup — see "Add folder to workspace".
Each running `Server` (one per `language_id`, unchanged by T123b) simply
receives the whole folder set rather than one root; there is deliberately
no "spawn a server per root" architecture — T123b's fan-out mechanism
already lets one server answer for every folder it's told about. There
is also no "remove folder from workspace" action in the app yet, so only
the `added` half of `didChangeWorkspaceFolders` has a caller; `Lsp`'s
notification builder supports `removed` too, for whenever that action
exists.

Every item T123's own audit found is now closed.

## Position encoding

LSP columns are code-unit offsets in the server's negotiated encoding (UTF-16 by
default; UTF-8/UTF-32 honored if the server reports `positionEncoding`). The host
converts between those and the editor's char offsets per line with
`vix_lsp::position`, so multi-byte and astral characters map correctly.

**Result lists (T795).** A row of the static results panel built from a
reply -- a document symbol, workspace symbol, reference (and so a call or
type hierarchy row, built the same way), diagnostic or a diagnostic's related
location -- keeps the protocol `(line, character)` it
came from and the encoding of the server that sent it: the server handling
the diagnostic's file for diagnostics and their related locations, and the
active file's server (the one asked) for references, hierarchies and symbols, even when a
location is in a file another server would handle. The row's own column is
only the raw protocol column plus one. Selecting the row opens its file and
converts the kept position against that buffer as it is then, an unsaved
buffer or a file opened only by the jump included, with the same conversion a
direct definition jump uses (`App::goto_lsp_position`). For `x` in `界💡x`,
a UTF-8, UTF-16 or UTF-32 server's `character` 7, 3 or 2 all land at editor
column 3; `tui/tests/integration/lsp.rs` checks every kind of row in all
three encodings, with an ASCII control row. The kept positions are checked
against the row they were built for, so a panel opened since by something
else (a TODO list, a text search) never borrows one.

## Document sync

Edits are detected with the editor's monotonic content revision: once per
event-loop tick the active document is compared to the last value synced, and a
`didChange` is sent only when it actually changed. The first sync of a file sends
`didOpen`; closing its tab sends `didClose`.

**Incremental sync (T615).** The server's `capabilities.textDocumentSync` (a
number, or `TextDocumentSyncOptions.change`) is read at `initialize`
(`vix_lsp_core::sync::SyncKind`). For a server that asked for `2`
(incremental), `Lsp` keeps the text it last sent that server for each open
document and sends one ranged change: the common prefix and suffix of the old
and new text are kept and the middle replaced (`vix_lsp_core::sync::diff`).
Every other server gets the full text (`1`; also `0` and an absent capability,
for which the full text is always safe), and so does a server whose
`initialize` has not been answered yet, since its encoding and sync kind are
still unknown. A text equal to the last one sent sends nothing and does not
bump the version.

The change is computed from two whole texts, not replayed from the editor's
edit history, so every way a buffer changes gives a correct change with no
extra hook: typing, several carets editing at once (one change spanning the
first to the last edit), undo and redo, formatting and workspace edits, a
reload from disk, and a Cowork peer's edits (`apply_remote_edits`, which bump
the revision but are deliberately absent from the editor's edit log). The edit
log (`start_edit_log`/`take_edit_log`) was not reused for this: it records only
local edits, it has a single consumer (the Cowork session drains it), and a tab
is synced only while active, so the log would have to buffer every edit made
to a background tab. Remote-authority workspaces need nothing special either:
the diff works on the buffer text, whatever machine the server runs on.

Positions in the change use the server's negotiated encoding (UTF-8, UTF-16 or
UTF-32), count every LSP line break (`\n`, `\r\n`, `\r`), and never fall
between the `\r` and `\n` of a CRLF pair; a diff that would start or end
inside a multi-byte character backs off to its boundary. A property test
(`vix-lsp-core`'s `sync` tests) applies generated edit sequences, including
an undo back to the start, and checks the server-side result equals the
buffer after every step in all three encodings; `tui/tests/lsp_smoke.rs`
checks the same end to end against a Python mock server that applies each
change itself, for typing, several carets, undo, redo and a remote edit, and
that a full-sync server still gets the whole text.

## Semantic token requests (T615)

The client advertises `semanticTokens.requests` `{ "full": { "delta": true },
"range": true }`, and reads the server's offer from
`semanticTokensProvider` at `initialize` (`message::parse_semantic_tokens_support`).
`Lsp::request_semantic_tokens(path, visible)` sends each server:

| Server offers | Request |
| ------------- | ------- |
| `range`, and the host passed the visible range | `semanticTokens/range` for that range |
| `full.delta`, and a full result with a `resultId` is stored for the document | `semanticTokens/full/delta` with `previousResultId` |
| otherwise | `semanticTokens/full` |

A full or delta reply with a `resultId` is kept as the base for the next delta
(only for a server that offers deltas). A delta reply's `edits` are applied to
that base (`message::apply_semantic_tokens_edits`, highest `start` first); one
that cannot be applied drops the base, so the next request is a full one. A
range reply is never kept as a base. Each request records the document version
it was made against, like the T652 edit-returning requests, and a reply for a
version the server no longer has is not shown (it is still kept as a delta
base, since the server's next delta is computed against it).

The host (`App::poll_semantic_tokens`, `tui/src/app/semantic_tokens.rs`) asks
once a server for the document is ready and has offered tokens
(`Lsp::semantic_tokens_ranged`), after the active document is synced. Switching
to a document, or reopening one after a server restart, asks at once; a change
to the same document waits 150 ms (`SEMANTIC_DEBOUNCE`) so a burst of
keystrokes sends one request. For a ranged server the request covers a window
of lines aligned to the view's height and reaching one view above and below
the visible lines (`token_window`); scrolling within the window sends nothing,
and scrolling out of it asks again after the same debounce. The reply replaces
the whole semantic-token layer, so lines outside the window lose their tokens
until they are scrolled to.

**Edit-returning replies are tied to their document (T652).** Formatting,
range formatting and linked-editing requests record the path, URI and the
document version each server had when the request was sent. Their replies do
not arrive as `LspEvent`s. `Lsp::poll` queues them as `EditReply { path, kind }`
values, and the host drains the queue with `Lsp::take_edit_replies()` right
after `poll`. A reply is delivered as `EditReplyKind::Edits` /
`EditReplyKind::LinkedRanges` only if that server still has the recorded
version. If the document changed or closed in the meantime, it comes back as
`EditReplyKind::Stale` instead. Both types are `#[non_exhaustive]`. (The old
`LspEvent::Edits` / `LspEvent::LinkedRanges` variants were removed in 2.0.)

The host applies `Edits` to the tab open on `path`, not to the active tab. It
also treats the reply as stale if that tab's buffer has changed since its
last sync, which catches a keystroke followed by a tab switch before the next
sync tick. A format-on-save writes the formatted tab back to its own file,
even when another tab is active by then. A stale reply cancels that re-save;
the plain save already wrote the file. Linked ranges are used only while
`path` is still the active tab. The host syncs the active document just
before sending these requests, so the version the reply is checked against
is the text the user sees. Rename, code-action and `workspace/applyEdit`
edits already name their files (`FileEdits`) and are applied by path, so a
tab switch cannot misroute them.

## Workspace edits (T819)

A multi-file edit (a rename, a code action's edit, a server's
`workspace/applyEdit`) is applied by path: a file open in a tab is edited in
its buffer, which is left unsaved (the edit lands on top of any unsaved work
already there); a closed file is read and rewritten on disk through the
workspace authority, decoded and re-encoded as the editor would: its
byte-order mark and encoding are kept, and the mark is not column 0 (T959). The App reports the real outcome:

- **Every file changed:** "Renamed in N files" as before.
- **Some files skipped:** a closed file that cannot be read (missing,
  permission) or written is skipped. The status line names the files that
  changed and the files skipped; the Messages panel gets one line per skipped
  file with the reason. Nothing is rolled back automatically.
- **Recovery:** LSP → Revert Last Multi-File Edit (`lsp.revert_workspace_edit`,
  `tui/src/app/workspace_edit.rs::revert_workspace_edit`)
  undoes the last multi-file edit that changed anything: each buffer gets back
  its text from just before the edit (so unsaved work that was there
  survives) and is unsaved exactly when that text differs from the file now,
  which it does if the edit was saved in between (T961); each closed file
  gets its old contents, including when that file was opened in a clean,
  writable tab after the edit while both disk and buffer still hold the
  post-edit text (the file is restored in its encoding and the tab updated
  cleanly). A file changed again or locked since the edit is left alone and named.

**Preview before applying.** `p` in the code-action chooser opens the
highlighted action's edit as a unified diff in a read-only tab and keeps the
edit pending behind it, with the text of every affected file as the diff
showed it. In that tab Enter applies the edit and Esc cancels it (also LSP →
Apply Previewed Edit / Cancel Previewed Edit, `lsp.apply_previewed_edit` /
`lsp.cancel_previewed_edit`, from anywhere). Applying first checks each
affected file (its open buffer, else the disk) against what was previewed; if
any changed, nothing is applied and the status line names the changed files,
so the user previews again. Either way the preview tab closes. A new preview
replaces a pending one.

The preview reads each file once, so the diff and that check are of the same
text. A file it cannot read is named in the diff, is never applied from the
preview, and counts as skipped (T962).

**Locked files.** A tab that is read-only (View → Read Only, or opened locked)
and a closed file matching `read_only_paths` are not changed: each is skipped
as read-only, so `applied` is false. A revert likewise leaves a file locked
since the edit (T963).

**A server's `workspace/applyEdit`.** The client no longer answers
`applied: true` as soon as the request arrives. `Lsp::poll` surfaces it as
`LspEvent::ApplyEditRequest { ticket, label, edits }`; the host applies the
edit and answers with `Lsp::answer_apply_edit(ticket, applied, reason)`:
`applied: true` only when no file was skipped, otherwise `applied: false` with
a `failureReason` naming each skipped file and its reason and, after
`; changed`, the files that did change (which the user can revert). A request
with no edits is still answered `applied: true` at once. Server edits are not
previewed, and `documentChanges` versions are not checked against the synced
document versions yet.

Positions in every one of these edits are in the server's negotiated position
encoding (see "Position encoding"), so an edit after a non-ASCII character
lands on the right character.

**One plan type (T923).** Every one of these edits is built as an
[`EditPlan`](../../vix-edit-plan/spec/index.md) (`App::lsp_edit_plan`): one
ranged change per file, in the negotiated encoding, bound to a fingerprint of
the text Vix has for that file when the plan is made, and applied by the App's
one apply path (`App::apply_plan`), which skips a file whose text changed
since. A previewed edit keeps its plan, so applying it acts on exactly what was
reviewed.

## Remote workspaces (T710, T716)

Servers start through the workspace authority (`vix_authority::current().command`),
so in a remote workspace they run on the remote machine, talking over the `ssh`
channel's stdio. Paths are the authority's own throughout: document, root and
workspace-folder URIs are `file://` URIs of the remote paths, and every path in a
reply (definition, references, call hierarchy, symbols, workspace edits,
diagnostics, code actions) is turned back into an authority path with
`uri_to_path` and opened or written through the authority. Under a non-local
authority (`Authority::is_local` is `false`):

- the server is looked up first with `vix_authority::can_run` (`which` on the
  remote side, or `is_file` for a configured path with a `/`); a missing one
  fails to spawn (`ServerError::SpawnFailed`) as it would locally, instead of
  an `ssh` that starts, reports "not found" and is treated as a crash;
- it starts in the first workspace folder (locally it inherits Vix's own
  working directory, as before);
- `initialize` sends `processId: null`: a server may watch the client's
  process id and exit when it is gone, and this machine's id means nothing on
  the remote one;
- diagnostic paths are keyed as reported, not canonicalized: canonicalizing
  is a round trip per published report and per `diagnostics_for` lookup
  (every frame), and the server reports the URIs it was sent, which come from
  tab paths the authority already canonicalized on open.

The App keeps language servers off in an untrusted remote workspace (T714,
`spec/remote-editing`). Tested in `tui/tests/authority_remote_tools.rs` with a
Python mock server under a `FakeAuthority` (whose paths exist only inside it)
and over a fake `ssh`.

## Restart and server log (T576)

Each server's stderr is captured on a reader thread into a per-language ring buffer of the last 2,000 lines, which survives restarts. `Lsp::server_log(path)` returns it under a `== language (command) ==` heading; **LSP → Show Server Log** opens it in a read-only tab. `Lsp::restart(path)` shuts the server(s) for `path` down, drops the diagnostics they published, resets the crash-respawn budget, spawns fresh ones and returns the files that were open on them; the host forgets their sync state so `didOpen` is replayed with current content on the next tick. **LSP → Restart Server** drives it.

A server whose command is a rustup proxy for a component the toolchain lacks
(`~/.cargo/bin/rust-analyzer` without `rustup component add rust-analyzer`)
exits at once and says so on stderr — `error: Unknown binary 'rust-analyzer'
in official toolchain …` (older rustup) or `error: 'rust-analyzer' is not
installed for the toolchain …` (newer). When a crash's captured stderr names
the server's own program that way, it is not respawned: it is marked failed
with `ServerError::NotInstalled(install)` and the host gets
`LspEvent::ServerNotInstalled { language_id, install }`, where `install` is
`rustup component add <name>`; the App shows that command in Messages
(`msg.lsp_server_not_installed`) instead of the generic "crashed repeatedly"
error. Every "server down" notice (not installed, crashed repeatedly,
dropped for a bad frame) is also put on the status line, whole: the
Messages dock is too narrow to show the install command. The stderr reader can lag the exit by a moment, so the check runs on
every crash and the first one may still be respawned once.

## Oversized or malformed frames (T848)

The reader thread runs `vix_lsp_core::frame::read_messages`. When a server
breaks the framing, above all a header declaring more than
`frame::MAX_FRAME_BYTES` (64 MiB; see the
[lsp-core spec](../../vix-lsp-core/spec/index.md#frame-size-limits-t848)),
the thread stops before buffering the body and reports it. `Lsp::poll` then
kills and reaps the server, marks it failed with
`ServerError::Framing(error)` and emits
`LspEvent::ServerDropped { language_id, error }`. It is not respawned (a
server that sent one such frame would send it again) and does not count
against the crash budget; **Restart Server** starts it again. The App shows
`msg.lsp_server_dropped` in Messages with the translated reason
(`msg.frame_too_large` with both sizes, or `msg.frame_invalid`), and the
LSP Status overlay shows the same reason as the last error.

## Server status (T732)

`Lsp::statuses()` returns one `ServerStatus` per configured language id, in
configuration order: the language id, the command line, the extensions, the
root (the first workspace folder), a `ServerState` (`NotStarted` — no
matching file opened yet; `Starting` — spawned, `initialize` pending;
`Running`; `Failed` — the command could not be spawned, or the crash-respawn
budget ran out), the capabilities advertised in the `initialize` result
(`vix_lsp_core::message::parse_capability_names`: every non-`false`, non-null
key of `capabilities`, a trailing `Provider` dropped, sorted), the number of
open documents, the in-flight progress lines, and the last `ServerError`
since the last restart (`SpawnFailed`, `Crashed`, `NotInstalled(install)`, `Framing(error)` (T848), or `Request(message)` for a
JSON-RPC error reply that was surfaced to the user). `Lsp::restart_language`
restarts one server by language id, exactly like `Lsp::restart` does for one
file's servers, and clears its error and failed state.

`Lsp::readiness(path)` (T924) says whether the first server handling a
file can answer in full yet: `Readiness::Starting` (configured but not
spawned, or `initialize` pending), `Busy` (running with a `$/progress`
task in flight, with that task's line), `Failed`, `Ready`, or `NoServer`.
The host shows it on surfaces that list a server's answers, such as
workspace symbols ([`vix-workspace-search`](../../vix-workspace-search/spec/index.md#readiness-t924)).

**View → LSP Status…** (`lsp.status`) is a live overlay over
`statuses()` (re-read every frame): one block per server — header with name
and state, then command, root, extensions, open files, progress,
capabilities (wrapped) and last error. ↑/↓ (or a click) highlight a server,
`r`/Enter restarts it, Esc/`q` closes.

Not done: per-server log viewing from the panel (the existing **Show Server
Log** is per active file), stopping a server without restarting it, and
showing more than the first workspace folder as the root.

## Cargo features

- `process` (default on): starting a server process. Off, `Lsp` can be built but every
  server fails to start. The root `lsp` feature enables it (`spec/cargo-features`, T595).

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-6**: a language server's multi-file edit opens as a diff tab, applies only what was previewed and reports the real outcome: `a_previewed_multi_file_edit_applies_what_was_reviewed_and_reports_the_outcome`.

## Real-server smoke (T902)

The mock servers above check the client's half of each exchange. The
language smoke checks the whole path against real servers: it drives the real
`App` (the same actions a user runs) against the demo workspace's apps
(`tui/examples/demo-workspace/{rust,py,go,c,ts}-app`) and checks what the
user would see, never just that a reply came.

- **Pinned tools.** `tui/tests/fixtures/language-tools.toml` pins one server
  per language (rust-analyzer, basedpyright or pyright, gopls, clangd,
  typescript-language-server) with the text its version command must print,
  the ways to start it (`~` and one `*` glob, so an editor extension's bundled
  copy counts) and an install hint. A server that is missing, or answers with
  another version, is skipped with a `SKIP` line saying why
  (`VIX_SMOKE_ANY_VERSION=1` runs another version for a trial); an empty
  version means not pinned yet.
- **Cases**, each from the fixture's `smoke.toml`: completion at a member (the
  expected labels in the list), hover (its text), go to definition in the
  project (the file, line and column the cursor lands on) and in a dependency
  (the end of the path: a standard-library file), references (the results
  panel's rows), a diagnostic's quick fix (the diagnostic on its line, the
  fix by title, the lines after it), rename across files (the prompt, then
  every renamed line in buffers and on disk) and formatting (a line the smoke
  garbles comes back as expected). The position cases sit after an emoji, and
  a last case repeats them with the editor's character column sent as the
  UTF-16 column: at least one must fail, or the fixture no longer checks the
  mapping.
- **Owned by people.** The expected results live beside each fixture and
  change only with the fixture, never to make a run pass; a new pin comes
  with the run that passed on it.
- **Running.** `scripts/language-smoke [--lsp] [LANGUAGE…]` runs the ignored
  tests `integration::lang_smoke::lsp::<language>` and prints one `PASS`,
  `FAIL` or `SKIP` line per case or part; it never runs in `scripts/check` or
  CI. `lang_smoke::the_pins_and_every_fixture_s_expectations_parse` (in the
  default run) checks the pins and every `smoke.toml` parse.
- **On the maintainer's machine (2026-12-03, macOS arm64):** Rust
  (rust-analyzer 0.3.3138), Go (gopls v0.17.1) and C (Apple clangd 21.0.0)
  pass every case. Python and TypeScript are skipped: no server is installed
  there, so their pins are empty and their `smoke.toml` holds only the
  server-independent cases (completion, definition, references, rename).
  The smoke found the two code-action faults fixed above; the regression test
  is `lsp::a_code_action_request_carries_the_servers_own_diagnostics`.

Code: `tui/tests/integration/lang_smoke.rs`, `scripts/language-smoke`. The run
and debug half is in [`crates/vix-dap/spec`](../../vix-dap/spec/index.md)
"Real-adapter smoke (T903)".

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Lookups use `get`, `get_mut`, `first` and `strip_suffix`; the diagnostic total and the progress count add with a declared `usize::MAX` ceiling. **Declared (LSP-F1):** a `will*Files` answer nobody is waiting for leaves the waiting count at 0; the progress line shows `+N` for the other tasks. Request ids, document versions, restart attempts and read lengths carry `RCA-EXC-2` proofs.

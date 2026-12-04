# IDE Parity Features

Eight features people miss when they move from Visual Studio or a JetBrains
IDE, built on parts Vix already had. [How Vix compares](#how-vix-compares)
at the end of this page lists every such feature with what Vix does about it,
from the ledger in [`spec/ide-parity`](../../spec/ide-parity/index.md).

## Local History

Every time you save, Vix™ keeps a timestamped copy of the file, independent of
git and of the undo tree. **File → Local History…** lists them, newest first,
with size and label.

| Key | What it does |
| --- | ------------ |
| Enter | Open a read-only diff from that snapshot to the file as it is now |
| `o` | Open the snapshot's text read-only |
| `r` | Restore the whole file from the snapshot (left unsaved, so you can undo) |
| `s` | Restore only the selected lines (or the cursor line) from the snapshot |
| Esc | Close |

**File → Label Local History Snapshot…** saves a snapshot of the buffer right
now under a name; a labelled snapshot is the last to be pruned. The
`local_history_keep` setting (default 50) is how many snapshots each file
keeps; `0` turns Local History off. Snapshots live under `<config>/history/`.

## Search Everywhere

**Go → Search Everywhere** is one box over files, commands, the open file's
symbols and workspace symbols. Type and the best of each kind appear, files
first. The usual prefixes still pick one kind: `>` commands, `@` symbols,
`@@` workspace symbols, `#` buffers, `:` a line number. The ordinary
**Ctrl+P** palette is unchanged.

## Refactor, Organize Imports, Code Cleanup

These need a language server for the file.

- **Tools → LSP → Refactor…** lists only the server's refactorings (extract,
  inline, move and so on). In the list, Enter applies one and `p` previews it
  as a diff first.
- **Tools → LSP → Organize Imports** asks the server to sort and prune
  imports and applies the result.
- **Edit → Code Cleanup** trims trailing whitespace, drops blank lines at the
  end of the file and ensures a final newline, then (with a server) organizes
  imports. It does not run the formatter; use **Format** for that.

## Run configurations

**Project → Run Configuration…** runs a named configuration from
`.vix/run.toml`, which you commit so a team shares it. **Project → Edit Run
Configurations** opens the file, creating a starter if it is missing.

```toml
[[config]]
name = "build"
command = "cargo build"

[[config]]
name = "api"
command = "cargo run -p api"
cwd = "services/api"        # relative to the project root
env = { PORT = "8080" }
before = ["build"]          # runs first and must succeed; a config or a task

[[config]]
name = "stack"
compound = ["api", "web"]   # started together
```

A configuration has either `command` or `compound`, never both. `before`
entries may also name a task from `tasks.toml`. Everything runs as one shell
line through the same pipeline as **Run Command**, so output streams to the
bottom dock and only one runs at a time. On Windows the members of a compound
run one after another.

A stage that fails stops the run: when a `before` step or a compound member
exits with an error, nothing that depends on it starts, the run ends with a
failure status, and the bottom dock names the member that failed (`vix: api
failed (7): …`). A `cwd` applies only to its own configuration.

## Peek Definition

**Tools → LSP → Peek Definition** shows the definition of the symbol under the
cursor in a popup of surrounding lines without leaving the file. Enter opens
the definition; Esc closes. With no language server it uses the same text
search as Go to Definition and peeks the first match.

## CodeLens

Code lenses appear as dimmed rows **above** the lines they belong to, for
example `Run | Debug` over a Rust test or `3 references` over a function.
They are not part of the file: the cursor, selections, line numbers and
saving all ignore them. They work with soft wrap and with folds (a folded-away
line shows no lens).

- **Where they come from.** The language server's lenses (requested when a
  file opens, again half a second after you stop typing, on save, and
  whenever the server asks for a refresh; lenses the server sends without a
  title are filled in only once they scroll into view). Without a server, or
  where the server put no lens on a test, Vix adds its own **Run test** lens
  above each test it recognizes (Rust, Python, Go, JavaScript/TypeScript,
  Ruby, Elixir, the same rules as **Project → Test at Point**).
- **Running one.** **Tools → LSP → Run Code Lens on Line**
  (`lsp.code_lens_run`) runs the lens above the cursor's line; when the line
  has several it opens a list to pick from. **Tools → LSP → Code Lens…**
  (`lsp.code_lens`) lists every lens in the file, starting at the cursor.
  A command the server advertises is sent back to it; rust-analyzer's
  **Run** runs its `cargo` command in the bottom dock, and **N references**
  opens the references list. Any other client-side command (for example
  rust-analyzer's **Debug**) reports "Unsupported code lens command".
- **Turning them off.** **View → Editor → Code Lens** (`view.code_lens`), or
  `code_lens = false` in the config file.

## Postfix completion

Type an expression, a dot and a template key, then press Tab: `ready.if`
becomes `if ready { … }` and `items.for` becomes a `for item in items` loop.
Templates exist for Rust, JavaScript and TypeScript, Python, Go and the
C family (`if`, `else`, `not`, `for`, `let`/`const`/`var`, `return`, and a few
per language such as `match`, `some`, `log`, `print`). The expression may be a
path, a call or an index (`self.items`, `foo(a, b)`, `xs[0]`).

## How Vix compares

Each feature people know from Visual Studio or a JetBrains IDE, with its
status in Vix: **covered** (it works, and a test proves it; the notes say
where Vix does less), **partial** (the notes say what is missing) or
**won't** (Vix will not build it, and the notes say why). The commands are
action ids: run them from the command palette or look up their keys in the
[action reference](../reference/actions.md).

<!-- ide-parity:start -->

Of 30 features, 23 are covered, 2 partly covered and 5 will not be built (generated from [the ledger](../../spec/ide-parity/index.md)).

| Feature | Status | Commands | Notes |
|---|---|---|---|
| **Local History** (JetBrains: automatic per-file snapshots independent of Git, label, revert a range) | covered | `file.local_history` `file.local_history_label` | T720. Snapshots are taken on save only; the diff is a unified one, and renamed files start a new history. |
| **Search Everywhere** (files, symbols, actions in one box) | covered | `nav.search_everywhere` | T721. No double-Shift key and no settings section; the kinds keep a fixed order instead of one ranking. |
| **Refactor: rename, extract, inline, move, change signature** | covered | `lsp.refactor` `lsp.rename` | T722. The refactorings are the language server's own; an action that is only a command cannot be applied and says so. |
| **Optimize imports, code cleanup, reformat on commit** | covered | `lsp.organize_imports` `edit.cleanup_code` `git.changes` | T723, T938. With `cleanup_on_commit` on, a commit from Git → Changes… (`c`) cleans up the fully staged files, formats them (Prettier, or the language server for a file open in a tab), organizes their imports and stages the result; partly staged files are skipped. Edit → Code Cleanup itself does not chain the formatter, and a file not open in a tab gets no language-server step. |
| **Run configurations** (named, shareable, compound, before-launch steps) | covered | `project.run_config` `project.run_config_edit` | T724. A compound's members share one output stream; there is no debug-launch kind of configuration. |
| **Debugger depth** (conditional and log breakpoints, watches, evaluate, data breakpoints) | covered | `run.edit_breakpoint` `run.watch` `run.data_breakpoint` `run.function_breakpoint` | T617. Data and instruction breakpoints need an adapter that supports them. |
| **TODO tool window** | covered | `tools.todo_tree` | T682. |
| **Structure view, breadcrumbs** | covered | `view.outline_dock` `view.breadcrumbs` |  |
| **Bookmarks with mnemonics, numbered** | covered | `bookmark.toggle` `bookmark.list` `bookmark.next` `bookmark.prev` `bookmark.toggle_mnemonic` `bookmark.goto_mnemonic` | T936. Digit and letter mnemonics, saved with the session; the IntelliJ keymaps bind IntelliJ's bookmark keys except `Ctrl+7` and macOS's `F3` ([upstream table](../../crates/vix-keymap-model/spec/upstream/index.md)). No bookmark descriptions, gutter marks or Bookmarks tool window. |
| **Call and type hierarchy** | covered | `lsp.call_hierarchy` `lsp.call_hierarchy_outgoing` `lsp.type_hierarchy_supertypes` `lsp.type_hierarchy_subtypes` | T620. |
| **Peek Definition** (Visual Studio), **Quick Definition** (JetBrains) | covered | `nav.peek_definition` | T725. A read-only popup of the first definition, without syntax colors. |
| **Inlay hints, Code Vision / CodeLens** | covered | `view.inlay_hints` `view.code_lens` `lsp.code_lens_run` `lsp.code_lens` | T726. A client-side lens command other than Run (rust-analyzer's Debug) is reported as unsupported. |
| **Postfix completion and live templates** | covered | `tools.snippets` | T727. Postfix templates expand on Tab; they are not offered in the completion popup, and there are no user-defined postfix templates. |
| **Changelists and Shelve** (JetBrains) | covered | `git.stash` `git.stash_list` `git.changelist_new` `git.changelist_move` `git.changelist_commit` `git.changelist_shelve` `git.changelist_unshelve` `git.changelist_delete` | T941. Named changelists group the changes panel and are saved per workspace in the session; a list commits alone (refused while another list's file is staged) and shelves as a stash named after it. No active changelist (new changes go to the default one), no per-hunk lists, and a shelf is a whole-file `git stash`, not a patch file. |
| **Interactive rebase, annotate/blame, three-way merge** | covered | `git.rebase_interactive` `git.blame` `git.blame_inline` `git.conflict_list` `git.merge_editor` | T937: a three-pane merge editor (theirs, result, yours; the base on demand) with accept left, right, both or neither per change, apply non-conflicting changes, and `git add` on a save that leaves no marker. The result pane is not edited in place, choices are per change rather than per line, and it takes one conflicted file at a time. |
| **Services tool window** (Docker, databases, servers) | covered | `oc.containers` `oc.images` `db.connections` | The OC menu (T700 onward) for containers; databases are IDE-20. |
| **Remote Development, Gateway, Remote-SSH** | covered | `file.open_remote` `file.reconnect_remote` `oc.open_workspace` | Own spec: [remote editing](../../spec/remote-editing/index.md). Runs against a real Kubernetes cluster and WSL are still open (T718a, T718b). |
| **Code With Me, Live Share** | covered | `cowork.host` `cowork.join` `cowork.follow` | Behind the opt-in `cowork` Cargo feature. Own spec: [cowork](../../spec/cowork/index.md). |
| **HTTP client** (JetBrains `.http` files) | covered | `tools.http_send` `tools.http_copy_curl` `tools.http_environment` | T680. |
| **Database tools** | covered | `db.connections` `db.execute` `db.schema_compare` |  |
| **Test runner with gutter icons, coverage** | covered | `tools.test_panel` `tools.test_rerun` `project.test_at_point` `tools.load_coverage_file` | A **Run test** code lens above each test stands in for the gutter icon (IDE-12). |
| **Scratch files** | covered | `file.scratch` |  |
| **Presentation mode** | partial | `view.zen` | Zen mode hides the chrome. Missing: a larger font, which in a terminal belongs to the terminal. |
| **IntelliCode, AI-assisted completion** | partial | `inline_completion.trigger` `inline_completion.accept` | T618: ghost-text completion from a language server or the AI provider. Missing: AI ranking of the completion list. |
| **NuGet or package-manager UI, solution explorer** | covered | `view.explorer` `project.dependencies` | T939. The file explorer and the project types of `vix-tasks` stand in for the solution explorer; **Project → Dependencies…** lists what `Cargo.toml` (workspace members included), `package.json`, `pyproject.toml` and `go.mod` declare, with the lock file's version, and opens the declaring line. It is read-only: it never asks a registry for newer versions or installs anything ([no network](../../spec/security/index.md#no-network-without-the-user-t891)); a dependency is added or updated by editing the manifest. |
| **Profiler, memory and performance tools, snapshot debugging** | won't | — | A profiler is a product of its own and its views (flame graphs, allocation timelines) need pixels. Run the platform's profiler (`perf`, Instruments, `samply`) as a task or run configuration (IDE-5). |
| **GUI designers (WinForms, XAML), UML diagrams** | won't | — | A designer is a mouse-driven canvas, which a terminal cannot draw. Diagrams as text (Mermaid in Markdown and Org) stay. |
| **Decompiler** | won't | — | Language servers that can show library code (rust-analyzer's sources, jdtls's decompiled classes) do it through Go to Definition; Vix adds no bytecode tooling of its own. |
| **An own code-analysis engine** (ReSharper, IntelliJ inspections) | won't | — | Diagnostics, quick fixes and refactorings come from language servers and linters (T907 adds Ruff and Biome beside the main servers). A per-language semantic engine is what those servers already are. |
| **Settings sync** | won't | — | Syncing needs an account service, and Vix opens no network connection the user did not start ([security](../../spec/security/index.md#no-network-without-the-user-t891)). **Export Settings…** and **Import Settings…** (T555) move a setup by hand. |

<!-- ide-parity:end -->

# Vix Improvement Plan

Major improvements across capabilities, functionality, documentation,
tutorials, and examples. This plan is the "why and what"; the actionable
checklist lives in [`tasks.md`](tasks.md). Both are written to be executed
incrementally by an AI agent (or a human) one branch at a time.

## Current state (baseline, 2026-07-11)

- **Feature-rich core.** ~98 workspace crates under `crates/`, a thin App
  shell in `tui/src/`. The editor already has folding, keyboard macros,
  bookmarks, multi-cursor, splits, LSP, DAP, git hunk staging, a DB
  workbench, Org-roam, an HTTP client, 15 locales, 9 keymap families, and a
  large Tools suite. The suggested-features backlogs (2026-06/07) are done.
- **Spec-driven.** One spec per crate at `crates/<crate>/spec/index.md`,
  cross-cutting specs at repo-root `spec/`. Specs and code are kept in sync.
- **Docs exist but are shallow and partial.** 112 markdown files (~8,000
  lines) across ~56 topics — roughly half the user-facing surface has a docs
  page, and pages average ~70 lines.
- **Almost no tutorials or examples.** No tutorial content at all, no
  in-editor tutor, and only 2 cargo examples (`headless_edit`,
  `list_commands`).
- **Thin quality infrastructure.** CI has only `release.yml` (no test/lint
  workflow), no benchmarks, no fuzzing, no TUI snapshot tests beyond 3
  integration test files.
- **No extensibility.** No plugin or scripting system; every feature is
  compiled in.

The theme of this plan: the *feature surface* is unusually broad for a young
editor, but the *platform around it* — extensibility, performance evidence,
CI, docs depth, onboarding — has not kept pace. The highest-leverage work is
now in that platform.

**Status (2026-11-07).** The baseline above is historical. Phases 0–5 and
Runs A–L, N, P and V are done; the workspace has 147 member crates and is
versioned 2.0.2, released through dist on every channel except a public
container image. `tasks.md` has 347 tasks ticked, 17 open and one half done
(T608), counting subtasks. Run M and Run O are now done except
the open items listed in `tasks.md` § "Suggested execution order". Of the
2026-10-28 plans,
Cowork, OC and IDE parity are implemented, and remote editing is done
except T718 (other authorities). Of Run R, the AI-off switch, MCP server,
LSP status, Large File Viewer, social cards, theme gallery, launch kit
(T745) and localized landing page (T748) are done;
the install channels of T742 exist only as unverified templates, and
T743's container image is built on every version tag but not public yet.
Of Run S (IM), everything but the demo (T757) and Matrix (T758) is done.
Run W (the DB workbench) is done, T783 included; T787 is open.
The live list is `tasks.md` § "Suggested execution order".

## Hard rules (apply to every task)

These come from `AGENTS.md` / `CLAUDE.md` and are non-negotiable:

- `unsafe_code = "forbid"`, `missing_docs = "deny"` and `clippy::pedantic`
  from the root `[workspace.lints]`, which every crate inherits with
  `[lints] workspace = true`; clippy kept at zero warnings with
  `cargo clippy --workspace --all-targets -- -D warnings`. No blanket
  `allow`s.
- Every user-facing string goes through `t!` with keys in `locales/`
  for the 15 core languages (en es fr de cy ga gd pl pt ru ar hi bn zh ja).
  Run X also covers save decisions in every language offered by the chooser.
- One action id, one `run_action` arm; new features get a menu item, a
  palette command, and a keybinding when a free combo exists.
- Update the relevant `spec/` when intent changes; specs are the source of
  truth.
- Per-feature branch off `main`, kept green (build + clippy + tests), merged
  `--no-ff`, branch deleted.

## Phases

Ordered so that early phases protect and de-risk later ones. Within a phase,
tasks are independent unless noted.

### Phase 0 — Safety net (quality infrastructure)

Everything after this phase is large-scale code and content change; do this
first so regressions are caught mechanically.

1. **CI workflow.** A `ci.yml` GitHub Actions workflow: build, test, clippy
   (`-D warnings`), `cargo fmt --check`, on Linux + macOS, on push and PR.
   Cache with `Swatinem/rust-cache`. Also a docs job: link-check all
   markdown (`lychee` or similar) and `cargo doc --no-deps` warnings-clean.
2. **Dependency hygiene.** `cargo-deny` config (licenses, advisories,
   duplicate versions) wired into CI.
3. **TUI snapshot testing.** A test harness crate (or `tests/` helpers)
   around ratatui's `TestBackend`: render the app at a fixed size, assert
   against golden text screens (insta or hand-rolled). Seed it with ~10
   snapshots: welcome screen, editor with file, menus open, palette, find
   bar, git panel, table edit surface, help overlay.
4. **Benchmarks.** A `tui/benches/` suite (criterion): open a 100 MB file,
   insert/delete at scale in `vix-editor-core`, syntax highlight a large
   buffer, workspace search over a large tree, fuzzy palette scoring.
   Record baseline numbers in `docs/performance/index.md`.
5. **Fuzzing.** `cargo-fuzz` targets for the hand-written parsers:
   `vix-vcard-parser`, `vix-query`, the CSV/TSV/JSON/YAML/TOML converters,
   modeline parsing, macro token parsing. Fix whatever falls out.

### Phase 1 — Capabilities (engine and platform)

The genuinely new powers, biggest first.

1. **Scripting & plugin system (`vix-script`).** The largest capability gap:
   everything today is compiled in. Embed **Rhai** (pure-Rust, no `unsafe`,
   fits the workspace ethos) as a scripting layer:
   - Load user scripts from `~/.config/vix/scripts/*.rhai` and per-project
     `.vix/scripts/`.
   - Script API v1: register palette commands, bind keys, read/modify the
     active buffer (selection, line, whole text), prompt for input, show
     messages, run textops-style transforms.
   - Ship ~6 sample scripts under `tui/examples/scripts/` and document the API.
   - Design doc first at `crates/vix-script/spec/index.md` (API surface,
     sandboxing, error UX), then implement in slices.
2. **Modal-editing depth audit (Vi keymap).** The Vi keymap today is a
   binding table, not a modal engine. Assess and, if the gap is real,
   build `vix-modal`: normal/insert/visual modes, operator × motion
   composition (`d w`, `c i (`), counts, registers, dot-repeat. This is a
   large feature — spec first, land in slices (modes → motions → operators
   → text objects → repeat). Explicitly a *capability* investment: it makes
   the Vi keymap honest.
3. **Performance at scale.** Use the Phase 0 benchmarks to drive: lazy /
   incremental syntax highlighting for large buffers, parallel workspace
   search (walk + search on worker threads, `ignore` crate semantics),
   startup-time budget (measure, then defer non-critical init). Target
   numbers go in the spec: e.g. open 100 MB file < 1 s, keypress-to-frame
   < 16 ms on a 10 MB buffer.
4. **LSP depth audit.** Diagnose against the LSP 3.17 surface; fill the
   real gaps (candidates: semantic-token highlighting, document formatting
   via the server, signature help polish, workspace-wide diagnostics
   panel, multiple servers per buffer). Audit first — several of these may
   partially exist; the task is "close the audit list", not "assume
   missing".
5. **AI provider abstraction.** `vix-ai-panel` / `vix-ai-diff` / DB NL→SQL
   exist. Factor a `vix-ai-core` provider trait (Anthropic, OpenAI-compat,
   local Ollama endpoint), config-driven model/key selection, and add:
   inline "edit selection with instruction", commit-message generation in
   the Git panel, and doc-comment generation. Keep every AI action
   explicit-invoke (no background calls), redact file paths on request.
6. **Security & hardening (added 2026-09-03).** The 2026-07-12 audit
   covered the surface that existed then; the capabilities above open new
   ground it never scoped. A public `SECURITY.md`/disclosure policy, a
   trust prompt before auto-running a project's `.vix/scripts/*.rhai`
   (real today — T102/T103 already ship without one), a permission audit
   of persisted (not just temp) files, and a focused re-audit once
   scripting and AI actually ship. See `tasks.md`'s "Security & hardening"
   subsection (T131–T134) for the concrete list.

### Phase 2 — Functionality (user-facing features)

Smaller, high-value features; each follows the standard per-feature recipe.

1. **Structural search & replace** — comby/ast-grep-style pattern matching
   with holes (`$X`), scoped to selection/file/workspace, preview before
   apply.
2. **Theme editor** — live-preview editor for the 16-ish theme slots,
   saving to `~/.config/vix/themes/*.json`; plus 4–6 new bundled themes
   (Solarized both, Catppuccin, Tokyo Night, one high-contrast
   accessibility theme).
3. **Keybinding editor** — view effective bindings per keymap, detect
   conflicts, rebind and persist user overrides.
4. **Snippet editor** — create/edit snippets from inside Vix (currently
   JSON-file-only), with tab-stop placeholders (`$1`, `${2:default}`) if
   not already supported.
5. **Markdown preview scroll-sync + TOC** — keep preview aligned with the
   source cursor; a table-of-contents jump list.
6. **Git history browsing** — commit log panel, file history, show a
   commit's diff, checkout a file at a revision into a read-only tab.
7. **CLI surface** — `vix --diff a b` (open diff view directly), read from
   stdin (`cmd | vix -`), `vix --version --json`; document git
   difftool/mergetool configuration.
8. **Soft-delete to trash** — file-explorer Delete moves to the platform
   trash (with a setting to hard-delete), fixing an easy data-loss
   footgun.

### Phase 3 — Documentation

1. **Docs site (mdBook).** A `book.toml` + `SUMMARY.md` that assembles the
   existing `docs/**/index.md` pages into a navigable book, published via
   CI to GitHub Pages. Restructure top-level into: Getting Started, Guides,
   Features (the existing per-topic pages), Reference, Contributing.
2. **Coverage audit.** One docs page per user-facing crate/feature — ~98
   crates vs ~56 topics today. Generate the gap list mechanically (crate
   list minus docs dirs), then write the missing pages, each with: what it
   is, how to open it, keybindings per keymap, settings, and a text-mockup
   screenshot like the README's.
3. **Generated reference.** The action catalog (~130+ action ids), palette
   commands, settings keys, and per-keymap bindings are all data — generate
   reference pages from the source of truth (an `xtask` or the
   `list_commands` example grown up) so they can never drift. CI check that
   the generated pages are current.
4. **Getting-started guide + man page.** A single narrative
   `docs/getting-started/index.md` (install, first launch, the 10 things to
   learn first), and a generated man page (`clap_mangen`) shipped in
   release artifacts.
5. **Comparison + migration pages refresh.** `docs/for-vim-users`,
   `for-emacs-users`, `comparison` exist — extend with for-vscode-users and
   for-helix-users, and a feature-parity matrix.

### Phase 4 — Tutorials

1. **`vixtutor` — in-editor interactive tutorial.** The signature
   onboarding feature, like `vimtutor`: `vix --tutor` (and Help → Tutorial)
   opens a guided buffer in a scratch copy; lessons are markdown chapters
   with exercises performed in place; progress detection where cheap
   (e.g. "delete this line" checks the buffer). Chapters: moving around,
   editing, find/replace, multi-cursor, files & palette, git basics.
   Localized like everything else.
2. **Written tutorial series** at `docs/tutorials/`, each a task-oriented
   walkthrough against the demo workspace (see Phase 5):
   01 first session, 02 editing power techniques, 03 find/replace &
   multi-cursor, 04 the git workflow, 05 setting up LSP (rust-analyzer,
   pyright, typescript-language-server), 06 Org mode & roam, 07 the DB
   workbench, 08 HTTP client & the Tools suite, 09 make Vix yours (themes,
   keymaps, snippets, settings), 10 debugging with DAP.
3. **Recorded demos.** VHS (`charm vhs`) tape files checked into
   `docs/demos/` so terminal GIFs are reproducible; embed in README and
   the book. One tape per marquee feature (~8 tapes).

### Phase 5 — Examples

1. **Demo workspace** at `tui/examples/demo-workspace/`: a small realistic
   project containing source files in several languages, a `tasks.toml`,
   an `.http` file, an Org directory with roam notes, CSV/TSV data, a
   seeded SQLite database, and intentional TODO/FIXME comments — the shared
   fixture all tutorials and VHS tapes run against. `vix --demo` (or
   documented `cargo run -- tui/examples/demo-workspace`) opens it.
2. **Cargo examples** (grow from 2 to ~12), each a small documented program
   using the workspace crates as libraries: render a frame to text with
   `TestBackend`, theme load/modify/save round-trip, run a `vix-query`
   search over a directory, textops pipeline (sort/dedupe/case), org →
   Markdown/HTML export, record & replay a keyboard macro, drive an LSP
   server headless via `vix-lsp-core`, evaluate the calculator, parse a
   vCard, i18n lookup across locales.
3. **Config examples** at `tui/examples/config/`: annotated `config.toml`
   showing every settings key, a custom theme JSON, custom snippets, a
   `macros.toml`, and (post-Phase-1) sample Rhai scripts.
4. **Example CI check.** `cargo build --examples` and run the headless
   examples in CI so they can never rot.

### Comparator scan — ttt (2026-10-09)

[ttt](https://github.com/eugenioenko/ttt) (Go, MIT, "a TUI that feels like
a GUI") ships every two weeks; v1.5.0 → v1.7.1 (2026-09-10 → 2026-10-09,
~150 merged PRs) was read in full, plus its open issues. Every candidate
was checked against Vix's actual code before being kept. The ones Vix
already has were dropped: inline images (`ratatui_image`), git-status
colors in the explorer, reveal-active-file, trim trailing whitespace,
transparent background, `vix -` stdin buffers, `llms.txt`, LSP `file://`
percent-encoding, and dash-safe `git grep -e`. What's left, as **Run K**
in `tasks.md` (T569–T581):

1. **Security (T569–T574).** These come from ttt's own hardening PRs
   (#628 pipes/devices, #748 credential prompts, #651 flag-shaped
   queries, #698 read-only files, #673 diff memory). Following the same
   threads through Vix's code turned up one high-severity bug: **Git →
   Clone…** interpolates the prompted URL into a shell command
   *unquoted*. The others: remote VCS commands that can grab `/dev/tty`
   for a password prompt while the TUI is in raw mode; a file-open path
   with no guard against FIFOs, devices, huge files, or non-UTF-8 bytes;
   a `read_only` flag that is never set from file permissions; tests not
   proven network-free (ttt's AUR incident); and an unbudgeted gutter
   diff.
2. **Robustness (T575).** An App-level "chaos monkey": random
   key/mouse/resize streams driven through the real `App` on
   `TestBackend`, with per-iteration hang detection. Vix's `fuzz/` covers
   parsers only.
3. **Features (T576–T581).** LSP Restart Server and Show Server Log; an
   opt-in "stage everything?" step when committing with nothing staged;
   scrollbar markers for git changes, diagnostics, and search matches;
   `theme = "auto"` from the terminal's real background color; Move Line
   across collapsed folds; autoscroll while drag-selecting past the
   edge.

Larger or speculative ideas from the same scan (per-script persistent
storage and gutter-click hooks for Rhai, runtime-loadable grammars, a
right-docked bottom panel, a remote-control socket for multiplexer
integration) go to the `tasks.md` Ideas backlog rather than to tasks.

### Capability Cargo features (researched 2026-10-09)

**Goal.** Make whole capabilities, such as the **DB** menu and its
workbench (`sql`) or the **Git** menu and its integration (`git`),
optional at build time, the same way tree-sitter grammars already are
(`syntax-*`/`lang-*`, forwarded to `vix-editor-core`).

**This reverses a past decision, and the plan has to answer it.** T101
put scripting behind a `scripting` feature. T103 made it unconditional
again, reasoning that once a crate is wired into the App shell (startup,
palette, menu, prompts) it is as core as `vix-editor`. T111 made the same
call for `vix-modal`. That reasoning holds only as long as there's no
payoff. Measured today, some areas have a real payoff and some don't:

| Area | Third-party crates that disappear when off | Native C | Process/network surface removed | Coupling into the App shell |
|---|---|---|---|---|
| `sql` (vix-db, vix-edit-sql) | **48** (sqlx×6, tokio, libsqlite3-sys, tracing, …) | bundled SQLite | TCP to Postgres/MySQL, `ssh` tunnels, password command | medium: ~500 lines inline in `tui/src/app.rs`; `vix-settings` holds `vix_db::Connection` |
| `image` | **81** (mostly from `image`'s default codecs: AV1 *encoder* rav1e/ravif, exr, tiff, …) | — | untrusted-file codec parsing | medium: `Tab.image` lives in `vix-editor` |
| `script` (vix-script) | **9**; rhai is one of the largest crates in the build | — | runs user `.rhai` | easy-medium: already isolated in `tui/src/app/scripts.rs` |
| `terminal` (vix-terminal) | **10** (portable-pty, vt100, nix 0.28, …) | — | interactive shell in a PTY | easy |
| `http` + `ai` | **2** alone; **88** together with `sql` (rustls, **ring**, url/idna/icu, keyring) | ring | all outbound HTTP; `ai_command` shell | easy (http), medium (ai is also used by Git's commit message and DB assist) |
| `git` (+`jj`) | **0** | — | spawning `git`/`jj` | medium-hard: git feeds explorer colors, status bar, gutter, dashboard; `tui/src/app/git.rs` also hosts the jj and DAP dispatch |
| `lsp` / `dap` | **0** | — | spawning servers/adapters | hard: completion popup reused by Org-roam/contacts; `lsp_enabled` already exists as a runtime off switch |
| `org` | **0** | — | none | hard (143 menu leaves, Emacs keymap, `vix-column-view`, settings) — **not worth flagging** |

So `sql`, `image`, `script`, and `terminal` are worth gating for build
size, compile time, and C toolchain needs. Turning off `sql`+`http`+`ai`
leaves tree-sitter as the only C in the default build, which also eases
the musl cross-build. `git`, `jj`, `lsp`, `dap`, and `ai` are worth
gating only to shrink attack surface for locked-down builds, so they come
later. `org` stays unconditional.

**Design.**

1. **Every capability feature is on by default.** `default = ["syntax-common", "sql", "git", …]`.
   Released binaries and every install channel stay byte-for-byte the
   same in content. Minimal builds are `--no-default-features --features
   …`. Whether to *ship* a minimal variant is a separate distribution
   decision; each extra variant multiplies cargo-dist artifacts and SBOMs.
2. **Gate at the root, filter at runtime. Do not scatter `cfg` through
   `vix-menu`/`vix-palette`.** One `Capability` enum in the root, with
   `Capability::enabled()` = `cfg!(feature = "…")`, and one mapping from
   action-id prefix to capability (`db.`→Sql, `git.`→Git, `jj.`→Jj,
   `ai.`→Ai, `run.`→Dap, …). `build_menus()` drops top-level menus and
   leaves whose capability is off, and so does the palette. A disabled id
   reached any other way (keymap, script `bind_key`, typed in the
   palette) gets a translated message: "*X* is not included in this
   build". That leaves `vix-menu`/`vix-palette` free of `cfg`.
   `#[cfg(feature)]` then lives only where a crate actually has to be
   absent: optional `dep:` edges, App fields, the dispatch functions,
   poll calls in `main.rs`, and the `tui/src/ui/*` draw calls.
3. **Settings never lose data.** Before any gating, move the plain data
   types `vix-settings` borrows (`vix_db::connect::Connection`,
   `vix_dap::DebugAdapter`, `vix_org_capture::CaptureTemplate`) out of
   those crates, so they are compiled into every build.
   `Settings::save` (confy) writes back only fields it knows. If those
   fields were gated, a no-`sql` build would silently delete the user's
   `db_connections` on the next save.
4. **Fix shared plumbing first.**
   - `menu_index_for_alt` (`tui/src/app.rs::menu_index_for_alt`) hard-codes Alt-mnemonic
     indices (`g`→9, …). Dropping Run, AI, DB, or JJ would send every
     later mnemonic to the wrong menu, so it must look menus up by name.
   - The root re-declares sqlx/tokio/futures-util/ureq/portable-pty but
     never uses them. They have to go, or the feature will not shrink
     anything.
   - The dead `optional` root `tree-sitter-*` deps create stray implicit
     features, so they go too.
   - Do the cheap win before adding any flag: `image` is pulled in with
     default features (`image-defaults`), which compiles an AV1
     *encoder* Vix never uses. Narrowing it to png/jpeg/gif/webp may
     remove most of `image`'s 81 crates on its own.
5. **CI keeps every combination compiling.** No job builds anything but
   default features today, so gated code would rot immediately. Add a
   Linux job: `--no-default-features` build plus test, and
   `cargo hack --each-feature`. The source-text checks stay
   default-feature-only: `dispatch_scan` + `tui/tests/action_catalog.rs`,
   menu-bar insta snapshots, and the `list_commands --write` /
   `generate_man` diffs.
6. **Specs.** A new `spec/cargo-features/index.md` holds the
   capability→crates→action-prefix table, the rules above, and the
   T103 reversal with its rationale. `crates/vix-script/spec/index.md` §
   "Packaging: not a Cargo feature" is updated to point there. The
   README/AGENTS.md feature sections say what each flag removes.

**Order** (tracked as **Run L**, T582–T594 in `tasks.md`): plumbing and
the image slimming → settings decoupling → capability framework + CI
matrix → `sql` → `image` → `script` → `terminal` → `http`/`ai` →
`git`/`jj` → (optional) `lsp`/`dap` → distribution decision. Extract
each area's inline dispatch into its own `tui/src/app/<area>.rs` first
(DB, AI, HTTP, terminal are still inline in `tui/src/app.rs`; jj and the DAP
`run.*` arms are misfiled in `tui/src/app/git.rs`). That refactor is worth
doing even if a flag never lands.

### New capabilities and code quality (researched 2026-10-21)

All 594 earlier tasks are done, so this round started fresh with three
read-only research passes. Two compared Vix with the 2026 state of the art:
Helix 25.x, Zed, Neovim 0.11/0.12, VS Code, Kakoune, Fresh, ttt, and Emacs
(Magit, wdired). One pass covered language intelligence and core editing,
the other UX, workflow and platform. The third pass measured code quality
with clippy, `cargo machete`, `cargo tree -d`, a timed test run,
`cargo-mutants`, and function-length and spec-drift scripts. Each candidate
was checked against Vix's actual code before it was kept. The kept items
are **Run M** in `tasks.md` (T595–T638).

**The finding in one line:** LSP *breadth* is complete (35 methods wired,
T123 closed), but several features stop at a first version. Examples:
completion that doesn't filter as you type, no snippet expansion,
diagnostics that never show their text in the editor, full-document sync,
and a one-level debugger. The platform also has gaps that matter in daily
use: no clipboard over SSH, no live settings reload, no per-project
settings, and no crash recovery for unsaved buffers.

1. **Code quality and correctness (T595–T611).**
   - *Crash bug.* One real crash: an Org table sort by time slices a string
     by bytes (in `crates/vix-org-table/src/lib.rs`), the same bug class as T559,
     and 154 `string_slice` sites remain workspace-wide.
   - *Correctness.* A process-global in-memory clipboard that still makes a
     known test flaky. Spellcheck recomputed on every frame. Discarded
     `Result`s that hide failures (a script-trust decision can be lost).
   - *Build hygiene.* Lint attributes repeated in 124 crate roots, while 15
     build targets (benches, some tests, a `build.rs`) get no lints at all.
     About 27 unused root dependencies. 215 hard-coded internal version
     pins. Breaking API changes shipped in minor versions of published
     crates, with no semver check.
   - *Unwraps.* About 40 draw-path `unwrap()`s that a signature change
     removes.
   - *Tests.* nextest (75.8 s wall vs 32.6 s of actual test time), mutation
     testing, coverage, a DAP mock adapter, and overlay snapshots.
   - *Larger refactors.* One overlay priority table shared by drawing and
     key routing, and typed errors in library crates.
2. **Language intelligence and editing (T612–T624).** Completion
   filter-as-you-type and auto-trigger, with `textEdit` and
   `additionalTextEdits` (auto-import). LSP snippets through the existing
   `vix-snippets` engine. Inline diagnostics. Incremental `didChange` and
   ranged semantic tokens. Tree-sitter textobjects and function/class
   motions. Debugger depth (conditional/log breakpoints, attach, a variable
   tree). Inline ghost-text completion. Pull diagnostics. Outgoing calls and
   type hierarchy. Document colors and links. Multi-cursor depth (Kakoune
   split/select-in-selection). File-rename and watched-file notifications.
   On-type formatting.
3. **UX, workflow and platform (T625–T638).** OSC 52 clipboard over SSH and
   tmux. Live settings reload. Per-project and per-language settings, gated
   by workspace trust. Synchronized output, focus events and color-depth
   fallback. Hot-exit backups of unsaved buffers. Picker preview and resume.
   Terminal scrollback and multiple terminals. Problem matchers with
   next-error. Interactive rebase. Stash list and worktrees. An Agent Client
   Protocol (ACP) client. Oil-style directory editing. A Rhai plugin
   installer. An undo-tree visualizer.

**Sequencing.**
- T595 (crash) comes first. The cheap quality items (T596–T601, T604) go
  next, because they shorten every later task's feedback loop, nextest
  especially.
- Then the high-value, small-to-medium features: T612/T613 (completion +
  snippets), T614 (inline diagnostics), T625–T627 (OSC 52, settings reload,
  project settings).
- The large items (T618 ghost text, T635 ACP, T624 rebuilt multi-cursor
  motions, T611 overlay table) come last. Each should get a spec written
  and agreed before code.
- T616 (textobjects) should land before Run B's deferred modal work
  (T112–T115), which would bind it as `if`/`af`.

**Deliberately not proposed.** The scan found these already in Vix:
- kitty keyboard protocol, OSC 11 background detection
- jump labels, bookmarks, session restore
- wgrep, 3-way merge, project frecency, `--doctor`
- semantic tokens, inlay hints, code lens, linked editing, LSP
  restart/log, tree-sitter injections, large-file prompt

These were left out on purpose: ex-command scripting (excluded by the
`vix-modal` spec) and anything already in the Ideas backlog (remote/SSH,
collaborative editing, runtime grammars, remote-control socket). Duplicate
dependency versions all come from third-party crates, and `deny.toml`
already warns on them.

### Comparator scans — Fresh and ttt (2026-10-25)

Two read-only passes, each checked against Vix's code and against every
earlier run and the Ideas backlog:
- **ttt:** a delta scan of v1.8.0–v1.9.0 (~210 PRs merged after Run K's
  cut-off, plus open issues).
- **Fresh** ([sinelaw/fresh](https://github.com/sinelaw/fresh), a Rust
  CUA-style terminal IDE): its first dedicated pass, covering its whole
  `docs/` tree and its last 100 PRs.

**The finding in one line:** Vix's breadth already matches both. What
they add is correctness at the edges, and a few editing primitives Vix
lacks.

1. **Run N, from ttt (T650–T658).** Following ttt's git and LSP fixes
   through Vix's code turned up real bugs, four of them reproduced with
   real `git`:
   - **High (T650).** Starting Vix in a repo subdirectory breaks the
     gutter, and Stage Hunk can overwrite a *different* file's index
     entry, because paths relative to Vix's root reach git, which reads
     them relative to the repository root.
   - **Medium (T651–T654).** Paths with brackets are read as globs.
     Format-on-save edits can land on another tab. Editable search
     results can overwrite a line that changed underneath them, and
     they turn CRLF into LF. "Save All" saves only the active tab.
   - **Small (T655–T658).** Hardening (the trust prompt, guarded
     reload), Git panel Open Changes, and parity items.
2. **Run O, from Fresh (T659–T667).**
   - Piping the selection through a shell command, the most-missed basic
     primitive (T659).
   - Editable side-by-side diff, making `vix --diff` a real difftool
     (T660).
   - Legacy encodings and BOMs, a real gap for an editor with ~15 locales
     (T661).
   - Auto read-only for dependency paths, safe saving of hard-linked
     files, and a selectable gutter diff base (T662–T664).
   - Branch-range review with comments (T665).
   - A terminal-to-editor bridge (T666).
   - Trust-gated project environment activation (T667).

Larger or speculative ideas go to the Ideas backlog: code tours,
self-update, color-aware theme snapshots, lazy loading of huge files,
Fresh's Orchestrator and daemon mode, and small polish from both. The
remote/SSH and remote-control-socket entries now carry Fresh's designs.

**Sequencing.** T650 first. The rest of Run N is a run of small
independent fixes and should come before Run O's features. In Run O,
T659 comes first. T663, T666 and T667 wait on T629, T631 and T627.

### User-requested features and four researched plans (2026-10-28)

**Features (T680–T685).** REST Client depth (`###` blocks, variables,
response chaining), an interactive Git Graph, a Todo Tree, Prettier, and
FHIR and HL7 v2 clients. Each extends something that exists: the HTTP
client, `git.log_graph`, the TODO Finder, `vix-format-tool`.

**Four plans, each with a spec.** Written from knowledge without live web
research; every plan's first task re-checks the facts it rests on.
1. **Cowork** ([`spec/cowork`](spec/cowork/index.md), T690–T697). Real-time
   multi-user editing. CRDT, host-relayed, host-owned disk, per-user undo,
   view-only by default, behind a `cowork` Cargo feature. T690 is a spike to
   choose the CRDT.
2. **OC** ([`spec/open-container`](spec/open-container/index.md),
   T700–T708). An Open Container Initiative menu that drives Docker, Podman
   or nerdctl through their CLIs with `--format json`, mirroring VS Code's
   Container Tools. No socket client in v1.
3. **Remote editing** ([`spec/remote-editing`](spec/remote-editing/index.md),
   T710–T719). Emacs TRAMP and Zed-style: an `Authority` trait first (428
   `std::fs` call sites in 38 files), then a shell-based SSH authority, then
   a remote agent. The abstraction is the cost; T710 lands alone.
4. **IDE parity** ([`spec/ide-parity`](spec/ide-parity/index.md),
   T720–T727). A Visual Studio and JetBrains feature table rated by fit for a
   terminal editor. Recommended first: Local History, Search Everywhere,
   Run configurations, organize imports. GUI designers, decompilers and
   profilers are a deliberate no.

### Improvements and promotion, researched (2026-10-29)

A web survey of Zed 1.0 (Apr 2026), Neovim 0.12, Helix 25.07, Fresh and
Emacs 30/31, and of the landing pages of Zed, Helix, Micro, Fresh, Starship
and Ratatui.

**Assessment.** Vix's breadth is already ahead of every terminal
comparator: LSP, DAP, Tree-sitter, Git and Jujutsu, Org, a DB workbench, a
REST client and containers in one binary. Its risk is depth on the
daily-driver loop. Completion as you type (T612), inline diagnostics
(T614), incremental sync (T615), OSC 52 over SSH (T625), live and
per-project settings (T626, T627) and hot exit (T629) are still open, and
the musl build crashes (T670). These matter more to a first-week user than
any new tool, so they come before new vertical features and before the
2.0 launch.

**What the field moved to.** The clear trend of 2025–26 is agents: Zed's
Agent Client Protocol (Vix's T635), parallel agents per worktree, open
edit-prediction and LSP inline completion (T618), and an explicit "AI
optional" switch. Smaller trends: plugin managers with lockfiles (T637),
trust prompts for project config (Vix already has workspace trust), and
huge-file handling as a headline claim.

**Promotion.** The best pages lead with a short category claim, one
install line, one real demo, then one GIF per headline feature, a
comparison, an honest FAQ and hard numbers. The README and site were
reworked on these lines on 2026-10-29. What is left needs assets,
measurements or the user's decisions: social cards, a theme gallery,
more install channels, a "try without installing" route, measured
performance numbers, a 2.0 launch kit, listings, a community home and a
translated landing page.

Tasks: **Run R, T730–T748.**

### IM — instant messaging for people editing together (2026-10-29)

Spec: [`spec/instant-message`](spec/instant-message/index.md). The
research is blunt: free-floating chat inside editors gets removed (Zed
dropped channel chat in 2025) or dies with its product (Code With Me,
Atom Teletype), while threads anchored to code (Replit's Inline Threads)
and chat scoped to a live session survive. So Vix's **IM** menu builds:

1. **Code-aware messages**: `path:line` references that open on Enter,
   shared selections and locations, sent only after the user sees them.
2. **Anchored threads**: comments on a line that follow the code,
   resolvable, stored in the workspace, so they work with no network.
3. **Session chat over Cowork's encrypted link**, with verified
   identities and nothing to set up, plus shared session notes.
4. **A bridge to an open protocol** for team channels: IRCv3 over TLS
   first (small, no SDK), Matrix later behind its own feature, since
   real end-to-end encryption needs the large pre-1.0 `matrix-sdk`.

It never pops up on its own, sanitizes every received character before
drawing it (no escape sequences, no bidi overrides), and keeps history in
memory unless the user opts in. Voice, video and proprietary chat
services are out of scope.

Tasks: **Run S, T750–T759.**

## Run T — local-first CI and CD (proposed 2026-11-04)

Hosted CI has become the weakest part of the delivery chain: GitLab has had no
usable pipeline since 2026-08-29 (`ci_quota_exceeded`), GitHub is the only
forge that runs the macOS and Windows matrix and is the part that costs money,
and the four hand-kept copies of the gate drift. Meanwhile the real bar,
`scripts/check`, already runs locally before every landing. The plan is to make
that the authority and the forges a cheap verifier:

1. **Tier the gate** (`fast` / `push` / `full`) and time every step (T760).
2. **Sign the result.** A gate attestation bound to the tree hash, enforced by a
   `pre-push` hook and verified in seconds by a forge job (T761).
3. **Trim hosted CI** to one Linux job per push, with the OS matrix,
   `cargo hack`, mutants and chaos on a schedule or tags (T762).
4. **Decide caching** (`kache` versus a shared target dir or `sccache`) (T764).
5. **Cover other operating systems locally where possible** (T765), and run a
   spike on a self-hosted Forgejo runner for native macOS (T763).
6. **Release from the maintainer's machine**, signed, with the workflow as the
   fallback (T766), and **one CI entrypoint** for every forge (T767).
7. **Evaluate** `act`, Dagger, `nix flake check` and Woodpecker once (T768).

Risks: a self-reported pass is not proof (keep one independent Linux job on a
forge that does not bill Vix); a self-hosted runner executes whatever a
workflow says (no fork pull requests); GitHub's self-hosted runner charge was
postponed, not cancelled. Full assessment and the option table:
[`spec/local-ci`](spec/local-ci/index.md). Tasks: T760–T768 in `tasks.md`.

## Run U — another GUI front end (2026-11-06)

Vix had five desktop GUIs, each a full, independent implementation so the
toolkits can be compared. T769 adds a sixth on BUI (Blender's UI as a
library), the first to use a C-kit toolkit. It is deliberately thin: BUI's
window, input and `canvas` painter around the unchanged `App`, with elements
only for text the canvas cannot draw. Its spec,
[`gui/vix-bui/spec`](gui/vix-bui/spec/index.md), lists what works and what does
not. Task: T769 in `tasks.md`.

T791 adds a seventh on [zgui](https://github.com/zortax/zgui), a reactive,
CSS-styled Rust framework with a retained wgpu renderer. It is the first
whose own extension point fits a terminal grid: one custom element paints
quads and shaped glyph runs on the engine's pipelines, through the window's
font system. Spec: [`gui/vix-zgui/spec`](gui/vix-zgui/spec/index.md).

## Run W — database workbench, from dbjoy (researched 2026-11-07)

[dbjoy](https://github.com/agustind/dbjoy) (Swift, MIT, a month old) is a
native macOS PostgreSQL client. Its README, its engine-neutral core and its
MCP server were read, and every candidate was checked against
`crates/vix-db/src`. Vix already has most of the basics, and covers SQLite and
MySQL too, with no external tools. Full assessment:
[`spec/comparisons/dbjoy.md`](spec/comparisons/dbjoy.md). What is left, as
**Run W** in `tasks.md` (T774–T786), in this order:

1. **Don't lose work (T774).** `Ctrl+C` reconnects today, which silently
   ends an open transaction. Cancel on the server instead and keep the
   session.
2. **Find the problem fast (T775, T776).** Jump to the error's position,
   show server notices, and show PostgreSQL plans as a tree that marks the
   slow steps and the bad row estimates.
3. **Edit data safely (T777, T778).** Stage inserts and deletes as well as
   updates, require each statement to touch exactly one row, offer enum and
   `CHECK` values, allow `=expr` cells, and search rows on the server.
4. **Know the schema (T779, T780).** Incoming foreign keys and dependent
   views; completion that resolves aliases.
5. **Protect production (T781).** Environment tags with stronger rules on
   `production`, and connection strings pasted into the form.
6. **Move data (T782, T784, T786).** Copy for AI, whole-table export from one
   snapshot, and running `.sql` files with psql meta-commands caught first.
7. **Schema compare (T785)**, the largest task: diff two connections and
   write an ordered migration, PostgreSQL first.

T783, sharing saved connections with MCP clients, relaxed two written MCP
safety rules (no keyring, no sockets), so it waited for the maintainer, who
accepted it; it is built opt-in per connection and read-only, and the new rules
are in [`spec/mcp-server`](spec/mcp-server/index.md). Not taken:
dbjoy's database copy (bundled `pg_dump`/`psql`, drops every schema in the
target), an assistant that reads query results (Vix's assistant sees the
schema only), and GUI-only conveniences.

## Run X — worldwide editing (assessed 2026-11-19)

A developer selecting a search result needs the cursor on the match. A writer
resolving a save conflict needs to understand which copy will survive. Address
these two workflows first. Calendar layout can proceed independently.

| Priority | Evidence at `98c988cc` | Improvement |
| --- | --- | --- |
| 1. Result navigation | Workspace search passed a regex byte offset to the editor as a character column. LSP direct jumps convert protocol columns, but the static symbol, reference and diagnostic lists copy the raw protocol column into their rows. | Use the existing character conversion in both workspace search surfaces (T794). Carry the originating server's encoding through LSP result lists (T795). Verify at the cursor after selecting a row. |
| 2. Save warnings | The locale chooser lists 27 languages. Of 3,974 catalog keys, 15 languages have an entry for every key. Ten others have five entries each, and the two constructed languages (Klingon and Sindarin) have eleven and nine. Twelve languages fall back to English for all three save warnings examined. | Start with overwrite, conflict and encoding failures. Cover the decision and its available choices in each chooser language, and test those keys individually (T796). |
| 3. Calendar layout | The month grid counts from Monday, the weekday heading is one translated string and a mouse click selects a date by its grid column. Translating the heading alone cannot change which date a column selects. | Persist an independent first-weekday preference. Drive the header, date placement and hit testing from the same grid (T797). |

To reproduce the catalog counts, run
`cargo test -p vix-tui --test main i18n_keys::i18n_coverage_report_and_floor -- --nocapture`.
That report measures the presence of entries. Review of wording belongs
in the save-warning task. The [worldwide spec](spec/worldwide/index.md#acceptance-criteria-for-worldwide-editing)
defines the outcomes and [Run X in the checklist](tasks.md#run-x--worldwide-editing)
gives each change a reproducible acceptance case.

## Run AA — lessons from VSRustium (2026-12-02)

[VSRustium](https://github.com/rokartur/vsrustium) rebuilds VS Code 1.148.0
in Rust on GPUI, written by AI agents in ten days (about 547,000 lines, about
$9,200 of model calls). It is a different product from Vix (a GUI clone that
runs VS Code's own extensions), so its scope is not a model. Its bookkeeping
and measuring are. Full study, evidence and ranking:
[`spec/lessons/vsrustium`](spec/lessons/vsrustium/index.md).

Strategic takeaways, and where they fit:

1. **Numbers that fail, not numbers that are read.** Vix already measures
   from outside (T744, T830); add budgets with noise margins and a checker
   that refuses timing verdicts on a loaded machine (T886), memory peaks
   sampled from launch (T887), and the same harness for the desktop GUIs
   (T892). This extends Phase 0's safety net and Run T's local-first gate:
   timing stays off hosted CI, the checker's self-test runs in the gate.
2. **Every claim names its check.** A VS Code migration ledger (T890) turns
   Run Z's one-off VS Code audit into a table whose rows must cite an
   existing test, using the mechanism `spec/acceptance` already has; docs that
   cite code by path and symbol are checked too (T894).
3. **Generated, not hand-kept, status.** The run status in `tasks.md` is
   generated and checked (T888), as their README's coverage block is.
4. **Agents work to a contract.** A fixed brief for worktree agents is in
   [`agents/workflow.md`](agents/workflow.md#briefing-a-worktree-agent)
   (T889, done); what agent work costs is the maintainer's call (T895).
5. **Prove the privacy claim.** No network without the user, checked by a
   call-site invariant and an idle capture (T891).

Not taken, on purpose: a 1:1 clone of another editor, a JavaScript extension
host, one giant crate, a vendored GUI-toolkit fork, CI jobs allowed to stay
red, and checks only one machine can run. The study gives the reasons.
Tasks: T886–T895 in `tasks.md`.

## Run AB — lessons from OpenIDEA (2026-12-02)

[OpenIDEA](https://github.com/l0ng-ai/openidea) rebuilds the IntelliJ way of
working as a Tauri app with a Rust core. In six weeks it reached about 4,900
commits and 11,700 stars. Its lesson for Vix is **how it proves what it
claims**, not its feature list: an outside-in benchmark against the incumbent
with the conditions stated, budgets for every hot path, evals on real language
servers with pinned versions and human-owned goldens, per-language fixtures
with run and debug smoke, and a rule for what evidence each kind of change
carries. Full notes: [`spec/lessons/openidea`](spec/lessons/openidea/index.md).

| Takeaway | Where it fits | Tasks |
| --- | --- | --- |
| Measure from the outside, against other editors, with conditions | Phase 0 safety net and the "core UX before breadth" focus: startup, memory and quit are what a first-hour user feels | T900, T901 |
| Prove language features against real servers and adapters | Run Q IDE parity and the first-hour gaps (LSP, DAP) | T902, T903, T907 |
| Parity as a checked ledger with a "won't do" list | [`spec/ide-parity`](spec/ide-parity/index.md), keymaps | T904, T905 |
| Evidence by kind of change | The landing workflow in [`agents/workflow.md`](agents/workflow.md) | T906 |

Not adopted: a webview front end, a WebAssembly plugin runtime (borrow its
capability model only if a script ever gets file, network or process
access), an incumbent's name in the product's name, and throughput as a goal.
Timing checks stay out of `scripts/check`.

## Lessons from IntelliJ Community (assessed 2026-12-02)

A read-only study of JetBrains/intellij-community
([`spec/lessons/intellij`](spec/lessons/intellij/index.md)) found little
to copy in features and more in process. The IntelliJ Platform's breadth
(PSI, plugins, a global read/write lock) is not a model for Vix. Its newest
guards against drift are: specs that link tests with a check, an always-on
freeze watchdog, edits described as data, and rules for agents.

Where the takeaways fit this plan:

- **Phase 0 (safety net).** Spec-to-test links checked for every spec
  (T920), one inventory of blocking work on the input thread (T922), and
  agent guide budgets with an owner check before new responsibilities
  (T927). Each is a small repository check, like T833's lints.
- **First-hour UX before breadth.** An always-on stall record (T921), one Esc
  closing every overlay with focus restored (T925), and readiness notices
  where data is still loading (T924). These make slowness and partial
  results visible instead of silent.
- **IDE parity.** A keymap ledger for the IntelliJ keymaps (T926) replaces
  hand-written claims with a test, and [`spec/ide-parity`](spec/ide-parity/index.md)
  should cite tests for every row it marks covered.
- **Later.** One edit-plan type for every multi-file edit (T923) when Cowork
  or remote editing next touches the edit paths; signal-based end-to-end
  waits (T928) and a benchmark baseline per machine (T929) when those test
  files next change.

Not adopted, with reasons in the lessons page: a plugin model, a global
lock, per-language indexes, a hidden-flag registry, telemetry and settings
sync. Copy ideas only: IntelliJ's Apache-2.0 code cannot join Vix's
`GPL-2.0-only` licence option.

## Lessons from Romacs (assessed 2026-12-09)

[Romacs](https://github.com/romacs-org/romacs) rebuilds GNU Emacs as a Lisp
machine in Rust with a GPU display, runs GNU's Lisp and test suite, and is
eight weeks old (0.1.1, one author, 9,512 commits). Its product is not a
model for Vix: it is GUI-only, Linux-only, and its largest cost is an Emacs
Lisp runtime. Its rules are: each names the check that enforces it. Full
study, evidence and ranking: [`spec/lessons/romacs`](spec/lessons/romacs/index.md).

| Takeaway | Where it fits | Tasks |
| --- | --- | --- |
| UI text names actions; keys are resolved from the active keymap | First-hour UX: a hint that names the wrong key is a broken first hour for every non-default keymap user | T994 |
| Hold code smells to the merge-base, nothing stored | Phase 0 safety net beside clippy pedantic; stops `app.rs`-sized files from growing | T995 |
| Upstream editors as pinned behavior oracles, divergences listed | IDE parity and the keymap ledgers (T904, T905): from bindings to behavior | T996 |
| One contract for every outside program | First-hour gaps (missing language server, DAP adapter, database client) and the security audit | T997 |
| Measure the freeze while typing during bulk work; slope probes in the gate | The performance work of T744, T830, T900 and T921 | T998, T999 |
| Traps and decisions beside the code; branches do not edit shared files | The landing workflow and parallel worktree agents ([`agents/workflow.md`](agents/workflow.md)) | T1000, T1001 |

Order: T994 and T995 first (most value, smallest), then T997 and T1000,
then T996, T998 and T999; T1001 waits for the maintainer's decision.

Not adopted, with reasons in the study: a Lisp runtime, a GPU-only front
end, libffi and unsafe annotations, an embedded browser, mail and PDF engine,
Lean proofs, and headline speedups ahead of the full table. A live image that
keeps terminals and agent sessions across a restart is recorded as an idea,
not a task. Romacs is GPL-3.0-or-later and partly GNU code: ideas only.

## Lessons from Org Mode Zero (assessed 2026-12-11)

[Org Mode Zero](https://github.com/ezjones/org-mode-zero) is a GPU desktop Org
editor in Rust (v0.1.1, one author, public since 2026-12-10). It covers less
of Org than Vix (no clocking, column view, archive, Babel or table formulas),
but what it covers is checked against 600 cases produced by Emacs 30.2 itself,
its commands change only the bytes they mean to, and it shares a folder safely
with a running Emacs. Full study, evidence and ranking:
[`spec/lessons/org-mode-zero`](spec/lessons/org-mode-zero/index.md), with its
own [plan](spec/lessons/org-mode-zero/plan.md).

| Takeaway | Where it fits | Tasks |
| --- | --- | --- |
| An honest Yes / Partial / No table of Org coverage | The vix-org spec and user docs | T1007 |
| Org commands return edits, not a whole new buffer | Every Org command (`set_content` in `tui/src/app/org.rs` and `roam.rs`) | T1008 |
| Emacs-generated Org goldens with a checked differences list | Shares the recorder with Run RX's T996 | T1009 |
| Org depth for the daily loop: keyword sets and logging, repeaters, agenda dates | Core UX before breadth, for Org users | T1010, T1011, T1012 |
| Coexist with Emacs; cross-file refile written target first | Safety of writes to files other than the active buffer | T1013, T1014 |
| Narrowing, `#+STARTUP`, remembered folds; capture drafts and `vix capture`; word goals; a measured index | Comfort, after the above | T1015–T1018 |
| A board view by TODO state | New surface: the maintainer decides | T1019 |

Not adopted, with reasons in the study: a GPU-only front end, embedded Typst,
DOCX and EPUB export, motion as a feature, a system-wide hotkey, bundled
themes, and its parody branding. GPL-3.0-or-later: ideas only.

## Sequencing & dependencies

- Phase 0 first, in full — it is cheap (~days) and everything else leans on
  it.
- Phase 1.1 (scripting) and 1.2 (modal) are the two big rocks; run them as
  spec-first, multi-branch epics. They can proceed in parallel with Phases
  2–5, which are many small independent branches.
- Phase 5.1 (demo workspace) before Phase 4 (tutorials reference it) and
  before the VHS tapes.
- Phase 3.3 (generated reference) before writing docs pages that would
  duplicate the data by hand.

## Risks & mitigations

- **Scope creep on scripting/modal.** Both are editors-within-the-editor.
  Mitigation: spec-first with an explicit v1 cut line; land vertical slices
  that are each shippable.
- **Docs drift.** 140 crates × hand-written pages will rot. Mitigation:
  generate what is data (Phase 3.3), link-check in CI, and keep the
  spec-per-crate discipline as the deep source with docs as the friendly
  layer.
- **Binary size.** New grammars and demos add weight. Mitigation: keep
  the tree-sitter feature-gating pattern; track binary size in CI.
  (Rhai/scripting itself ended up a plain dependency, not a feature flag
  — see `crates/vix-script/spec/index.md`'s "Packaging" section for why
  the original default-on-feature plan changed once T103 actually wired
  it into the App shell.)
- **Locale fan-out cost.** Every string × 15 languages. Mitigation: batch
  locale updates per branch; machine-translate then flag for review, as
  established practice.
- **New capabilities widen the attack surface.** Scripting and AI both
  add ways for external input (a cloned repo's `.vix/scripts/`, an AI
  provider's response) to reach the editor. Mitigation: the Security &
  hardening tasks (T131–T134) — audit and harden each capability's real
  surface once it ships, don't assume the design doc's intent already
  covers it.

## Definition of done (per phase)

A phase is done when: all its tasks in `tasks.md` are checked; workspace
builds with zero clippy warnings; tests (including new snapshots/benches
smoke) pass; specs updated; docs/book builds without broken links; and the
CHANGELOG has an entry per user-visible change.

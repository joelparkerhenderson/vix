# Lessons from IntelliJ Community

**Status:** assessment and advice (2026-12-02). Nothing on this page is
built yet unless it says so. The tasks it proposes are T920–T929 in
[`tasks.md`](../../../tasks.md#run-ij--lessons-from-intellij-community-2026-12-02);
the strategic summary is in [`plan.md`](../../../plan.md#lessons-from-intellij-community-assessed-2026-12-02).

*Sources: a read-only partial clone of
[JetBrains/intellij-community](https://github.com/JetBrains/intellij-community)
at commit `dbf3592016dc` (2026-12-02), read as data (nothing built or
run), plus read-only GitHub API calls for the repository figures. Every link
below is pinned to that commit. Vix facts come from this repository at
`9d2a1a21`. Earlier JetBrains rows in [`spec/ide-parity`](../../ide-parity/index.md)
were written from memory; this page checks the platform ideas against the
source.*

## What the project is

IntelliJ Community is the open-source part of the JetBrains IDE codebase and
the base of the IntelliJ Platform
([`README.md`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/README.md#L5)). It is Java and Kotlin, builds with Bazel
(a migration still in progress, same file), and dates from 2011 on GitHub.

| Figure (2026-12-02) | Value | Evidence |
| --- | ---: | --- |
| Files at HEAD | 293,896 | `git ls-tree -r` of the clone |
| Kotlin / Java files | 88,162 / 92,599 | same |
| Rust files | 1,004 | same; launcher (`native/XPlatLauncher`), build and test tools (`tools/bt`) |
| `plugin.xml` descriptors | 268 | same |
| Commits on `master` | about 545,800 | GitHub API, pagination of `/commits` |
| Contributors listed by GitHub | about 2,680 | GitHub API, pagination of `/contributors?anon=1` |
| Stars / forks | 20,776 / 6,171 | GitHub API |
| Open pull requests | 172 | GitHub search API |

**Licence.** Source files carry the header "Use of this source code is
governed by the Apache 2.0 license" (for example
[`ReadAction.java`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/core-api/src/com/intellij/openapi/application/ReadAction.java#L1)).
The root [`LICENSE.txt`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/LICENSE.txt#L1) is not the Apache licence: it
is the "JetBrains Open-Source Build Terms" (version 1.3, effective 2026-06-15)
for the binary builds, which covers data collection, update checks and
feedback. GitHub therefore reports the licence as `NOASSERTION`.

## Facts, with evidence

### Agents and specs (the newest and most transferable part)

- **One template renders every agent guide.** `AGENTS.md` says it is
  generated from `.ai/*` ([`AGENTS.md`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/AGENTS.md#L1)). The renderer writes the
  guides, skill stubs for each harness, and the tool permissions of Claude
  Code and Codex from one `tool-permissions.json`
  ([`README.md`:68](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.ai/README.md#L68)).
- **Skills have a byte budget.** Each skill description is at most 160 bytes
  and all of them together at most 6 KiB, checked when the guides render
  ([`README.md`:105](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.ai/README.md#L105)). 41 skills are listed in one index
  ([`INDEX.md`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.agents/skills/INDEX.md#L1)).
- **Writing rule.** Every artifact, reports to the user included, follows
  ASD-STE100 Simplified Technical English. "In a report to the user, say
  what you left out and why" ([`AGENTS.md`:21](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/AGENTS.md#L21)).
- **Search outputs are never cut.** "Never cut a search output with `head`
  … because a cut output proves no absence" ([`AGENTS.md`:50](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/AGENTS.md#L50)); the test
  runner's digest must be read whole ([`SKILL.md`:42](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/testing/SKILL.md#L42)).
- **Owner check before a plan.** Before a plan adds a responsibility, an
  agent searches for an existing owner and writes an "Existing owners" line
  per owner ([`SKILL.md`:30](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/duplicate-and-dead-code/SKILL.md#L30)).
  Copy detection runs as a gate for exact copies and as a report for
  renamed and semantic copies (same file).
- **Specs link tests.** Plugin specs live in `spec/*.spec.md` with
  frontmatter `targets` and `[@test]` links next to each requirement; the
  links "are the canonical test inventory"
  ([`SPEC_GUIDE.md`:10](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.ai/spec/SPEC_GUIDE.md#L10)). A spec holds only observable
  behavior; mechanics go to doc comments, rationale to a decision record,
  policy to `AGENTS.md` ([`SPEC_GUIDE.md`:62](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.ai/spec/SPEC_GUIDE.md#L62)). "Never delete a
  sentence without moving it" ([`SPEC_GUIDE.md`:76](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.ai/spec/SPEC_GUIDE.md#L76)).
- **A test checks the spec links.** The plugin manager specs mark missing
  coverage with `Untested:`, describe implemented behavior only, and are
  verified by `PluginManagerSpecReferencesTest`
  ([`README.md`:22](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/spec/plugin-manager/README.md#L22),
  [line 24](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/spec/plugin-manager/README.md#L24),
  [line 33](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/spec/plugin-manager/README.md#L33)).

### Architecture

- **Threading: one global read/write lock plus the UI thread.** Writes were
  allowed only on the event dispatch thread; the docs say this "sometimes"
  puts file I/O on that thread and causes "1-minute-long freezes", and that
  moving writes to a background thread is ongoing work
  ([`docs/notebooks/3-ReadWriteLock.ipynb`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/docs/notebooks/3-ReadWriteLock.ipynb)).
  A third lock state, write-intent, exists for compatibility (same notebook).
- **Cancellable reads.** A non-blocking read action can be interrupted when
  a write is about to happen and is then restarted, so its body must be
  side-effect free or idempotent
  ([`NonBlockingReadAction.java`:22](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/core-api/src/com/intellij/openapi/application/NonBlockingReadAction.java#L22),
  [line 27](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/core-api/src/com/intellij/openapi/application/NonBlockingReadAction.java#L27)).
  The coroutine guide asks every review to "name the owning scope and the
  exact moment it is cancelled" ([`SKILL.md`:26](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/platform-coroutines-structured-concurrency/SKILL.md#L26)).
- **Dumb mode.** While indexes update, "the IDE offers only limited
  functionality", and code declares whether it is dumb-aware
  ([`DumbService.kt`:64](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/core-api/src/com/intellij/openapi/project/DumbService.kt#L64)).
- **Declarative edits.** A `ModCommand` is "a transparent command that
  modifies the project/workspace state"; all of its kinds are records, so
  one "can be easily serialized and sent … to a different process", and it
  "does not do anything by itself"
  ([`ModCommand.java`:42](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/analysis-api/src/com/intellij/modcommand/ModCommand.java#L42),
  [line 50](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/analysis-api/src/com/intellij/modcommand/ModCommand.java#L50),
  [line 59](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/analysis-api/src/com/intellij/modcommand/ModCommand.java#L59)).
  Quick fixes and intentions are being migrated to it (skill
  `modcommand-migration` in the index).
- **Search Everywhere, second version.** A provider streams items through a
  suspending collector "used for back pressure: if the UI doesn't need more
  items, the collector.put() will suspend"
  ([`SeItemsProvider.kt`:37](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/searchEverywhere/shared/src/SeItemsProvider.kt#L37)). The
  module is split into `shared`, `frontend` and `backend` for remote
  development; the old `SearchEverywhereContributor` is deprecated.
- **Keymaps inherit.** `Mac OS X 10.5+` names `parent="$default"` and
  stores only differences
  ([`Mac OS X 10.5+.xml`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-resources/src/keymaps/Mac%20OS%20X%2010.5+.xml#L1)).
  The default keymap lists 421 actions and 443 keyboard shortcuts
  (`$default.xml`). Keymaps for VS Code, Eclipse, Visual Studio, Xcode,
  Sublime Text and Emacs ship as data, the VS Code one as a plugin that only
  declares two `bundledKeymap` files
  ([`plugin.xml`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/plugins/keymaps/vscode-keymap/resources/META-INF/plugin.xml#L1)).
- **Freeze detection is always on.** `PerformanceWatcherImpl` reads an
  "unresponsive interval" from the registry, writes thread dumps when the
  UI thread stalls, and notifies `freezeListener` extensions
  ([`PerformanceWatcherImpl.kt`:107](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/src/com/intellij/diagnostic/PerformanceWatcherImpl.kt#L107),
  [line 126](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/src/com/intellij/diagnostic/PerformanceWatcherImpl.kt#L126),
  [line 252](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/src/com/intellij/diagnostic/PerformanceWatcherImpl.kt#L252)).
- **Registry.** `registry.properties` alone holds 858 keys (1,792 lines
  with their descriptions), and new keys must be declared in plugin
  descriptors instead ([`registry.properties`:8](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/util/resources/misc/registry.properties#L8)).
- **Plugins.** Extensions are declared in `plugin.xml` and loaded lazily;
  dynamic load and unload needs a list of checks and can still require a
  restart ([`DynamicPlugins.kt`:200](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/src/com/intellij/ide/plugins/DynamicPlugins.kt#L200)).
- **The platform now has an LSP client API** for languages it does not model
  itself ([`LspServerDescriptor.kt`:32](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/lsp/src/api/LspServerDescriptor.kt#L32)).
- **Local History** groups file changes into named actions and labels
  ([`LocalHistory.kt`:11](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/lvcs-api/src/com/intellij/history/LocalHistory.kt#L11)).

### Testing

- **Light and heavy fixtures.** Shared, lazily built fixtures per class and
  per test, torn down in dependency order
  ([`README.md`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/testFramework/junit5/src/fixture/README.md#L1)); timeouts
  through one boundary, `timeoutRunBlocking`, and "observable completion
  signals … over sleeps" ([`SKILL.md`:119](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/writing-tests/SKILL.md#L119)).
- **End-to-end Driver.** UI tests drive a real IDE over JMX and call actions
  by id (`driver.invokeAction("SearchEverywhere")`)
  ([`README.md`:1](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/remote-driver/README.md#L1)). Rules: never sleep; "comment
  out the action being tested and confirm the test fails"; no retries in
  the SDK ([`SKILL.md`:15](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/driver-ui-tests/SKILL.md#L15),
  [line 17](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/driver-ui-tests/SKILL.md#L17),
  [line 20](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/driver-ui-tests/SKILL.md#L20)).
- **Benchmarks keep their decisions.** Micro-benchmarks are "not run in CI",
  but kept "so the decisions made on their basis could be re-viewed"
  ([`readme.md`:4](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-tests/benchmarks/readme.md#L4)).
  `PlatformTestUtil.assertTiming` is deprecated for a `Benchmark` API with
  warm-up and attempts
  ([`PlatformTestUtil.java`:877](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/testFramework/src/com/intellij/testFramework/PlatformTestUtil.java#L877)).

### Accessibility and language

- The accessibility skill makes WCAG 2.2 the standard and lists checks for
  each UI change: Tab and Shift+Tab traversal in layout order, a focus
  indicator that is never clipped, Escape closes every dialog and popup
  ([`SKILL.md`:15](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/ui-accessibility/SKILL.md#L15),
  [line 44](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/.claude/skills/ui-accessibility/SKILL.md#L44)).
- User-visible strings live in `*Bundle.properties` (490 bundles); language
  packs override them at run time (`DynamicBundle`,
  [`DynamicBundle.java`:45](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/core-api/src/com/intellij/DynamicBundle.java#L45)).

## What it does well

1. **Agent rules that remove ambiguity.** Single-source guides, permission
   lists rendered per harness, skill budgets, the "never cut an output" rule
   and the owner check are each a small, checkable rule.
2. **Specs that point at tests,** with a test that fails when a link breaks,
   and an explicit `Untested:` marker instead of silence.
3. **Responsiveness treated as a product feature:** a watchdog that is always
   on, thread dumps written on a freeze, and dumb mode made visible.
4. **Edits as data.** A quick fix that returns a description of its edit can
   be previewed, sent to another process and tested without a UI.
5. **Keymaps as data with inheritance,** so a platform keymap is a short list
   of differences.

## What Vix should learn (ranked by value for effort)

| Rank | Lesson | Vix today | Proposal | Value | Effort | Task |
| ---: | --- | --- | --- | --- | --- | --- |
| 1 | Specs link tests, and a test checks the links | Only [`spec/acceptance`](../../acceptance/index.md) is checked (`tui/tests/acceptance_links.rs`); 121 spec files hold backticked `module::name` paths, many of them test names, with no check | A repository check that every test a spec names exists, and an `Untested:` marker for a requirement with no test | High | Low–medium | T920 (done) |
| 2 | An always-on stall record | `VIX_PROFILE` is opt-in ([performance](../../../docs/performance/index.md#profiling-a-session-vix_profile)); specs still list work on the UI thread (Git for agent worktrees, agent saves, `$aadToken`) | Record any input that takes over a threshold to reach the screen, with its action id, in a local log and in Messages; no network | High | Medium | T921 |
| 3 | A written list of blocking work on the input thread | Scattered "UI thread" notes in specs | One inventory, checked by a test like `spawn_sites.rs`, each entry with a task or a reason | High | Low | T922 |
| 4 | Escape and focus rules for every overlay | Action sweep presses Esc twice and checks no panic | Every overlay closes on one Esc and gives focus back to the pane that had it | Medium–high | Low | T925 (done) |
| 5 | Readiness ("dumb mode") made visible | Replace in Files marks a partial index; other surfaces do not say | A readiness contract: surfaces that read the file index or a language server say when the data is incomplete | Medium | Low–medium | T924 (done) |
| 6 | Keymap claims checked against upstream data | The two IntelliJ keymaps were written by hand | A parity ledger for the most-used IntelliJ actions, with a test and a list of deliberate differences | Medium | Medium | T926 (done) |
| 7 | One edit-plan type for every multi-file edit | `App::apply_reviewed` covers three sources; LSP workspace edits and agent edits have their own paths | One plan type with fingerprints, preview, apply through the authority and an outcome report | Medium | Medium–high | T923 (done) |
| 8 | Agent guide budgets and an owner check | `AGENTS.md` plus two skills; the seven GUI front ends hold about 34% copied code (the T834 \`vix-gui-core\` spike, branch \`spike/vix-gui-core\`, not yet on \`main\`) | A skill index with a size budget in `scripts/check-docs`, and an owner check step in `agents/workflow.md` | Medium | Low | T927 |
| 9 | End-to-end tests wait on a signal, not on time | `tui/tests/e2e_tmux.rs` polls the screen | A test-only "frame drawn" signal the tmux tests wait on, and the "make it fail first" rule | Medium | Low–medium | T928 (done 2026-12-03) |
| 10 | Benchmarks keep a history | Criterion compares only with the last local run | A report that compares the current run with a recorded baseline per machine, never a gate | Low–medium | Low | T929 (done 2026-12-02) |

## What Vix should not copy, and why

- **The global read/write lock and write-intent state.** JetBrains' own
  notes record minute-long freezes from I/O on the UI thread and a long
  migration away from it. Vix's model (the `App` owns state; workers get
  snapshots and a generation, and stale results are dropped, T869) is the
  better fit for Rust and must stay.
- **A plugin model.** `plugin.xml` extension points and dynamic unloading
  carry a large compatibility surface, and unloading still can need a
  restart. Vix chose no plugins ([comparisons](../../comparisons/index.md));
  Rhai scripts and capability features cover extension.
- **PSI, stubs and per-language indexes.** That is decades of work per
  language. Vix uses Tree-sitter and LSP, and IntelliJ itself added an LSP
  client API for languages it does not model.
- **A registry of hundreds of hidden flags.** 858 keys in one file is hard
  to test in every combination. Vix should keep settings visible and
  capability features compile-time.
- **Usage statistics (FUS) and cloud settings sync.** Both conflict with
  Vix's local-first, no-telemetry stance; the binary build terms show how
  much legal text such collection needs.
- **The build system.** Bazel generated from `.iml` files is a cost Vix
  does not need; Cargo is enough.
- **The UI-toolkit stack** (Swing, Compose, Jewel): Vix's front ends are
  ratatui and seven independent GUI shells.

## Risks

- **Licensing.** The source is Apache-2.0, but Vix offers `GPL-2.0-only`
  among its licence choices (`Cargo.toml`), and Apache-2.0 code cannot be
  combined into a GPL-2.0-only work. So copy **ideas and facts only**, never
  code, XML or text. Key bindings for T926 are facts about default
  behavior; write them by hand and cite the upstream files. Do not vendor
  keymap XML. The root `LICENSE.txt` is the binary build terms, not the
  source licence; do not cite it as "the licence".
- **Trademarks.** "IntelliJ" and "JetBrains" are JetBrains trademarks. Use
  them only to name the keymap and the comparison, as Vix does today; do not
  claim compatibility or endorsement.
- **Parity claims.** [`spec/ide-parity`](../../ide-parity/index.md) marks
  rows "covered" from memory. A "covered" claim should cite a Vix test (T920
  makes that checkable) and stay narrower than the JetBrains feature it
  names. Vix's Local History, Search Everywhere and run configurations are
  simpler than JetBrains'; the docs should say so.
- **Sustainability of agent-written code.** JetBrains, with thousands of
  contributors and per-directory `OWNERSHIP` files, still needs leases, an
  owner check, a copy lint and generated guides to keep agents in line. Vix
  has one maintainer and about 3,000 commits in six months, mostly by
  agents. The cheap guards (T920, T922, T927) cost little and catch drift
  early; without them, copies such as the GUI modules grow.
- **Scale.** IntelliJ's scale (about 545,800 commits) is not a target. Copying
  its breadth would dilute Vix's focus on a fast terminal editor.

## How Vix compares (honest)

| Area | IntelliJ Community | Vix |
| --- | --- | --- |
| Language intelligence | Own PSI, stubs and indexes for Java, Kotlin and more; LSP client for others | Tree-sitter plus LSP only; quality depends on the server |
| Refactoring | Deep, language-aware, previewed | LSP code actions with preview (T722); no own refactoring engine |
| Debugger | XDebugger API, many runtimes | DAP client |
| Responsiveness | Always-on freeze watchdog; heavy JVM start | Fast start (see [performance](../../../docs/performance/index.md)); profile only when `VIX_PROFILE` is set |
| Extensibility | Thousands of plugins | No plugins by design; Rhai scripts |
| Keymaps | About ten bundled, more as plugins; inheritance | Fourteen built-in, terminal-first; no inheritance |
| Specs and tests | Specs with `[@test]` links in some plugins only | A spec per crate, enforced by `scripts/check-docs`; test links checked only for acceptance tests |
| Agent process | Rendered guides, skills, leases, SafePush | `AGENTS.md`, two skills, worktrees, signed gate evidence |
| Licence | Apache-2.0 source; binary build terms with data collection | Multi-licence source; no telemetry |
| Terminal use | Not a terminal application | Terminal first; seven GUI front ends, one (`vix-egui`) qualified on one target (T871) |

Vix wins on start-up time, footprint, terminal use, licence choice and
privacy. IntelliJ wins on language depth, refactoring, debugging breadth and
ecosystem, and Vix should not try to close those gaps head-on.

## See also

- [IDE parity](../../ide-parity/index.md): the feature-level table.
- [Comparisons](../../comparisons/index.md): Vix against other editors.
- [Lessons index](../index.md).

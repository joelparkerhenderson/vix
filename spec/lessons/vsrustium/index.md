# Lessons from VSRustium

**Status:** research and advice (2026-12-02). Nothing on this page is built
yet unless it says so. The adopted lessons are Run AA, T886–T895 in
[`tasks.md`](../../../tasks.md#run-aa--lessons-from-vsrustium-2026-12-02),
and the strategy is in [`plan.md`](../../../plan.md#run-aa--lessons-from-vsrustium-2026-12-02).

*Sources: a shallow clone of [rokartur/vsrustium](https://github.com/rokartur/vsrustium)
at `f4d6aab` (2026-12-02), read as data only: nothing from it was built, installed
or run. Repository facts from the GitHub API on the same day. Line links below
are pinned to that commit. Vix facts from this repository at `9d2a1a21`.*

## What it is

VSRustium calls itself "VS Code, rebuilt in Rust": VS Code 1.148.0's workbench,
editor and services rewritten as one native Rust process drawn with GPUI, while
extensions run unchanged in VS Code's own extension host on Bun
([README, line 23](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/README.md#L23)). It is MIT, by one maintainer, and was
written by AI agents in 462 sessions from 2026-11-23 to 2026-12-02: 124,700
model calls, 16.3 billion tokens, about $9,183 at list prices
([README, "Cost"](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/README.md#L89-L101)). On 2026-12-02 the repository had 675
stars, 35 forks and 42 open issues; it was created on 2026-11-25.

Measured from the clone: 1,271 Rust files and 547,478 lines under `native/`,
nine crates, of which `app` holds 832 of the 934 files the architecture
document counts ([ARCHITECTURE, "Crates"](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/ARCHITECTURE.md#L37-L52)).

## Facts, with evidence

| Topic | What they do | Evidence |
| ----- | ------------ | -------- |
| Upstream as a read-only input | VS Code is a plain checkout of the release tag in an `upstream/` folder that the build reads and never edits; the few changes the extension host needs are patch files applied to a build copy, plus a product overlay. | [AGENTS, line 3](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/AGENTS.md#L3), [port/patches](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/patches) |
| One ledger as the source of truth | A Work table (decisions, milestones with "done when" checks) and a Units table with one row per upstream folder: milestone, status (`todo`, `stub`, `ported`, `verified`, `removed`, `n/a`), open gaps and "the narrowest check that proves it". A script checks the two tables agree. | [port/ledger.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/ledger.md), [port/tools/ledger-check.ts](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/ledger-check.ts) |
| What "1:1" means | "Matches 1:1" means upstream's tests or a named check against VS Code pass. The units were 439 `verified`, 127 `removed`, 28 `n/a` when counted from the clone. | [README, line 76](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/README.md#L76) |
| How parity is checked | Upstream's `vscode-api-tests` run against the port with a pass count compared with the reference app's; pixel diffs of still windows against the reference; paired UI runs that drive both apps through one step file; ported upstream unit tests under their names, with `#[ignore = "test.skip upstream"]` mirroring upstream's skips. | [docs/testing.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/docs/testing.md#L36-L62), [port/results/api-tests.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/results/api-tests.md) |
| Generated progress | The README's coverage block (counts, pie chart, per-area bars) is written by a script from the ledger between `coverage:start`/`coverage:end` markers; CI checks it. | [README, lines 46–85](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/README.md#L46-L85), [port/tools/readme-coverage.ts](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/readme-coverage.ts) |
| Agent coordination | A coordinator splits work across worktree workers with a verbatim brief contract: name each ledger row and its check, name the files other workers own, small commits, no push or merge, a closed gap leaves its ledger cell in the commit that closes it; final answer per gap with "the command and its real result". | [.agents/skills/port-crew](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/.agents/skills/port-crew/SKILL.md) |
| Rules for agents | Cite the upstream file a change follows; a difference is a recorded decision; before writing something new, read how 2 or 3 open-source projects do it and name them; docs cite code as path plus symbol, never a line number, and a script fails on a stale citation. | [AGENTS, lines 19–29](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/AGENTS.md#L19-L29) |
| Outside-in benchmark | `port/tools/bench` launches whole apps with a folder and measures from outside: time to window, "ready" (first 2 s with the process tree under 10% of a core), CPU until ready, idle CPU from 60 to 90 s, quit time, and memory of the whole tree sampled every 250 ms and on every fork and exit (peak and settled, footprint and RSS). Runs alternate between apps; median of 5 after a warm-up. | [port/tools/bench](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/bench), [port/results/benchmark.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/results/benchmark.md) |
| Budgets that fail | Each whole-app metric has a budget and a noise margin in a JSON file; a checker exits 1 on a regression and refuses a timing verdict when the machine's load was over 10 (memory counts at any load). A budget moves only with a new measurement in the same commit. Timing gates do not run on hosted CI. | [docs/performance.md, lines 9–25 and 72–91](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/docs/performance.md#L9-L91), [port/budgets.json](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/budgets.json) |
| Frame gates | Ignored release-mode tests gate typing (p95 under 16 ms in a 50,000-line file) and scroll frames (under 8 ms), and a render-count test, which counts draws instead of time, runs in CI. | [docs/performance.md, "Frame times"](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/docs/performance.md#L27-L35) |
| Comparators named | Before measuring, they wrote down how others compare Zed and VS Code (Is It Snappy films, Typometer, Zed's own profilers) and why their tool differs. | [port/notes.md, line 962](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/notes.md#L962) |
| GPUI | gpui-fast, a fork of Zed's GPUI with a retained mode, pinned by commit, with changed crates vendored; only `app` depends on GPUI, the other eight crates are plain data and I/O with `#![forbid(unsafe_code)]`. | [ARCHITECTURE, lines 52–56](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/ARCHITECTURE.md#L52-L56) |
| Extension host | Upstream's own extension host bundled from the checkout, run on Bun, speaking upstream's `PersistentProtocol` and RPC over a Unix socket; Bun needed four patches gated on `process.versions.bun` (no native watchdog, `require` interception, an `onLoad` rewrite for ESM extensions). Extensions come from Open VSX. | [port/notes.md, lines 14–29](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/notes.md#L14-L29), [docs/extension-host.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/docs/extension-host.md) |
| Terminal | libghostty-vt (Ghostty's VT core, built with Zig) through a forked libghostty-rs, pinned by commit; throughput rose from 143 MB/s (alacritty_terminal) to 700 MB/s, at a cost in per-cell reads they then optimized. | [port/notes.md, lines 635–637](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/notes.md#L635-L637) |
| Privacy | No telemetry; a network capture asserts zero outbound requests in a 10-minute idle session, and a source search asserts no telemetry endpoint string ships. | [ARCHITECTURE, lines 130 and 197](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/ARCHITECTURE.md#L130), [port/tools/network-capture](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/network-capture) |
| Removed by decision | AI features, sign-in, Settings Sync, Microsoft services, telemetry, remote and tunnels (their extension API kept inert). | [port/notes.md, "Copilot Chat"](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/notes.md#L31-L39) |
| Where work runs | Builds, tests and GUI checks run on one shared Mac Studio through a mirroring script; the reference comparisons need that machine and a GUI session. | [AGENTS, line 20](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/AGENTS.md#L20), [port/tools/studio](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/studio) |
| CI | Ledger, docs, license and advisory checks, a SAFETY-comment clippy job, `cargo test --workspace` on macOS and Linux, and a smoke run of the app; the Linux test jobs are marked `expected-red` with `continue-on-error`. | [.github/workflows/ci.yml, lines 110–127](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/.github/workflows/ci.yml#L110-L127) |
| Licensing | MIT, "derived from VS Code by Microsoft, whose notice it keeps"; a check fails on any GPL-only crate; "Not affiliated with Microsoft. Visual Studio Code is a trademark of Microsoft." | [README, lines 128–132](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/README.md#L128-L132), [port/tools/check-licenses](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/tools/check-licenses) |

## What it does well

1. **Every claim names its check.** A ledger row is not "done" by assertion:
   it names the narrowest test, script or result file that proves it, and a
   decision to differ is written down where the next agent will find it.
2. **The benchmark is honest about itself.** Method, raw samples, machine load,
   memory pressure and the runs that went badly are all published; peak and
   settled memory are both reported because a 10 s snapshot had missed a peak
   about twice the settled size ([benchmark.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/results/benchmark.md)).
3. **Budgets are machine-checked, and noise is handled on purpose.** Margins
   come from the spread of the samples; a timing verdict on a loaded machine is
   "no result", not a pass or a fail; timing never runs on shared runners, so
   no gate "fails at random and gets ignored".
4. **Performance rules carry their regressions.** Each hot-path rule cites the
   bug that motivated it (14 regexes compiled per row made a settings scroll
   frame 37 ms) ([docs/performance.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/docs/performance.md#L48-L60)).
5. **Agents get a contract, not a chat.** The brief template and "final answer:
   per gap, closed with the command and its real result, or open and why" make
   a worker's report checkable.
6. **Upstream stays pristine.** A read-only checkout plus patch files makes an
   uplift a diff to triage (a skill maps every changed upstream file to a
   ledger row) rather than a merge.

## What Vix should adopt, ranked

Ranked by value over effort. Each is a task in Run AA.

| Rank | Lesson | Vix today | Effort | Task |
| ---- | ------ | --------- | ------ | ---- |
| 1 | **Budgets that fail.** A budget and margin per outside-in metric, a checker that exits 1 on a regression and refuses timing verdicts on a loaded machine, with a self-test on planted numbers. | `scripts/bench-editors` measures well (T744, T830) but nothing fails when a number moves; [`docs/performance`](../../../docs/performance/index.md) is read by people only. | Small | T886 (done 2026-12-02) |
| 2 | **Peak and settled memory, sampled from launch.** Sample the tree from the fork, on every child start and exit, and report the peak and the settled figure apart. | Memory is sampled for 3 s *after* the first screen, so a startup peak before it is only seen for single-process editors (`wait4`). | Small | T887 (done 2026-12-02) |
| 3 | **Generated status blocks.** Counts that people read (tasks done and open per run) generated between markers and checked for staleness, as the README coverage block is. | The "Suggested execution order" status in `tasks.md` is hand-written and dated 2026-11-08. | Small | T888 (done 2026-12-03) |
| 4 | **A brief contract for worktree agents.** A verbatim template with named owned files, done-when checks and a checkable final answer. | Vix runs many worktree agents (`agents/workflow.md`) but each brief is improvised. | Small | T889 (done here) |
| 5 | **A VS Code migration ledger.** One row per thing a VS Code user relies on (default keys, `tasks.json` and `launch.json` import, settings), with status and the narrowest named test, checked like `spec/acceptance`'s table. | Run Z's VS Code migration audit was a one-off; the VS Code keymap and the import (`project.import_vscode`) have tests, but no table says what is covered. | Medium | T890 (done) |
| 6 | **No network without the user, checked.** A repository invariant listing every network call site and its user trigger, and an outside-in capture of an idle session. | Vix sends no telemetry, but nothing proves the absence of an unprompted request. | Medium | T891 (done) |
| 7 | **Outside-in numbers for the desktop GUIs.** The same harness for `vix-egui` (the qualified front end, T871) and `vix-gpui`: time to window, ready, peak and settled memory, idle CPU, quit, next to the GUI editors installed. | GUIs are unmeasured; Zed is left out of the terminal comparison as a GUI editor. | Medium | T892 (done 2026-12-04) |
| 8 | **Draw only when something changed.** A deterministic test that counts frames over simulated idle time, as their render-count gate counts draws. | T749 found the TUI drawing every 500 ms with no input; idle CPU is 0 now, but no test keeps idle draws at what the spec allows. | Small–medium | T893 (done 2026-12-03) |
| 9 | **Docs cite code as path plus symbol, checked.** Extend `scripts/check-docs` so a `path::symbol` code span must name a file that defines the symbol. | `check-docs` checks paths, not symbols; footnotes name test functions without a check. | Medium | T894 (done) |
| 10 | **Agent cost and session accounting.** Totals of sessions, model calls and tokens per run, from local logs, aggregated only. | `AI_STATEMENT.md` says how AI work is identified, not what it cost. Publishing anything needs the maintainer's say-so. | Small, after a decision | T895 |

Also worth keeping in mind without a task: "before writing a new piece from
scratch, read how 2 or 3 open-source projects do it and name them" is what
Vix's comparator scans already do (dbjoy, Fresh, ttt); the GPUI invariant
"only one crate depends on the toolkit; everything else is plain data with
millisecond tests" is the same direction as the T834 shared GUI core spike,
and supports it.

## What Vix should not copy, and why

- **A 1:1 clone of another product.** Their bar is "the same as VS Code
  1.148.0", which makes every upstream release a treadmill: the 1.147 to 1.148
  uplift alone touched about 209,000 upstream lines and is in progress
  ([ledger, line 43](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/ledger.md#L43)). Vix's identity is a
  terminal-native, spec-driven editor; borrow VS Code's behavior where users
  expect it (keys, `tasks.json` and `launch.json` import), not its whole
  surface.
- **Running VS Code's JavaScript extension host.** It brings the extension
  ecosystem, and with it a JavaScript runtime, patches to upstream that must
  be re-applied per release, and third-party code running with the user's full
  rights. Vix chose LSP, DAP, ACP, MCP and Rhai scripts instead, and says "No
  JavaScript" in [`spec/comparisons`](../../comparisons/index.md); keep it.
- **One giant crate.** Their `app` crate is about 316,000 lines; CI caches
  rustc's incremental state by hand because rebuilding it is most of the job
  ([ci.yml, lines 132–140](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/.github/workflows/ci.yml#L132-L140)). Vix's
  148 focused crates are the better shape.
- **A vendored fork of the GUI toolkit.** gpui-fast plus vendored crates is a
  framework to maintain. `vix-gpui` pins GPUI Kit exactly instead; keep the
  front ends thin.
- **Expected-red CI.** Their Linux test jobs run with `continue-on-error`.
  Vix's rule is no retries and no tolerated failures ([`spec/test`](../../test/index.md#flaky-tests));
  keep it.
- **One shared build machine as the only place checks can run.** Their GUI and
  reference checks need the maintainer's Mac Studio, so outside contributors
  cannot reproduce them. Vix's gate runs on any machine and on three forges.
- **Volume as the measure.** About 547,000 lines in ten days is impressive
  throughput, but a ledger row is "verified" because an agent wrote its
  evidence; the checker proves the tables agree, not that the evidence ran.
  Vix should require the cited test to exist (T890) and keep its gate as the
  proof.

## Risks they carry

- **Trademark.** The name starts with "VS", the tagline says "VS Code", and
  the look is VS Code's. Microsoft's trademark guidance is the usual reason
  forks pick their own names (VSCodium, Code - OSS). The README's disclaimer
  helps, but the name is the exposure. For Vix: keep "VS Code" to
  comparison and migration pages that describe it, as
  [`spec/trademarks`](../../trademarks/index.md) and the comparison rules
  already do.
- **Licensing.** VS Code's source and built-in extensions are MIT, so a port
  that keeps the notice is fine, and Open VSX (not Microsoft's Marketplace,
  whose terms limit it to Microsoft's own products) is the right gallery. The GitHub
  commit list ends at VS Code's own 2015 "Hello Code" commit, so the
  repository carries upstream's history beside the port's, even though its
  tree holds only the port. For Vix: if code or tests are ported from VS Code,
  keep MIT provenance per file and in the license inventory; never port from a
  GPL editor into Vix's permissively licensed crates.
- **Parity claims.** The README counts 435 of 435 covered parts as matching
  VS Code 1.148.0 1:1, while the ledger's uplift row says every reference,
  baseline and paired UI run stays on 1.147.0 until the uplift closes
  ([ledger, line 43](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/ledger.md#L43)); the README does show 43 open
  uplift items. The 1:1 count is a statement about checks against 1.147.0 plus
  open work, not about 1.148.0 today.
- **Benchmark conditions.** The published medians come from 5 runs on a shared
  machine at a load of 22 to 62 ([benchmark.md](https://github.com/rokartur/vsrustium/blob/f4d6aabdf09aeb2c5975e6a12a83d35368c0cac5/port/results/benchmark.md));
  the method is sound, the absolute times are soft, and the Zed times were not
  published for that reason.
- **Sustainability.** Over half a million lines written by agents in ten days,
  by one maintainer, depends on continued agent spending (about $9,200 so far)
  and on one person's review. The docs are unusually good for that; the risk is
  review depth, not documentation.

## How Vix compares, honestly

| | VSRustium | Vix |
| - | --------- | --- |
| What it is | A native GUI IDE that reproduces VS Code, extensions included | A terminal editor with an IDE's built-ins; seven thin desktop front ends over the same `App` |
| Size | ~547,000 lines of Rust, 9 crates, 10 days | ~459,000 lines of Rust in `crates/`, `tui/` and `gui/`, 148 member crates, since 2026-06-08 |
| Source of truth | The ledger plus upstream's source | Per-crate specs, checked by `scripts/check-docs` |
| Extensions | Unmodified VS Code extensions from Open VSX | LSP, DAP, ACP, MCP, Rhai scripts; no marketplace |
| GUI | Full VS Code look on GPUI, pixel-checked against the reference | A ratatui cell grid painted by each toolkit; `vix-egui` qualified (T871) |
| Memory | 223 MiB settled, 488 MiB peak footprint with the VS Code source open | 19 MiB empty, 33–35 MiB with a 10,000-line file (TUI; not the same workload) |
| Tests | ~4,000 tests, upstream API tests, pixel and paired UI checks | Unit, property, integration, acceptance, snapshot, action and keymap sweeps, tmux end to end, fuzz, mutation |
| CI | GitHub Actions, Linux expected red | One gate on three forges, signed gate attestation, no retries |
| Rules | `unsafe` allowed in two crates with SAFETY comments | `unsafe_code = "forbid"` everywhere, `clippy::pedantic`, `missing_docs = "deny"` |
| Localization | Upstream's NLS keys, so VS Code language packs work | Vix's own catalog, 15 locales complete |

VSRustium is far ahead of Vix on GUI fidelity, on the extension ecosystem and
on parity evidence against a named reference. Vix is ahead on memory, on the
strictness of its build rules, on reproducible checks any contributor can run,
and on spec-driven documentation. They are not competing for the same user;
Vix should borrow their measuring and bookkeeping, not their scope.

## See also

- [`spec/comparisons`](../../comparisons/index.md): other comparator studies
  (dbjoy, coding agents).
- [`docs/performance`](../../../docs/performance/index.md): Vix's numbers and
  methods today.
- [`spec/test`](../../test/index.md#benchmarking): how benchmarks are organized.

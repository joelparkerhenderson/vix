# Lessons from Romacs

**Status:** research and advice (2026-12-09). Nothing here is implemented
unless its row says done; the adopted lessons are tasks T994–T1001 in
[`tasks.md`](../../../tasks.md#run-rx--lessons-from-romacs-2026-12-09)
and the strategic summary is in [`plan.md`](../../../plan.md#lessons-from-romacs-assessed-2026-12-09).

*Sources: a read-only shallow clone of [romacs-org/romacs](https://github.com/romacs-org/romacs)
at commit `54196e4` (2026-12-07 19:25 +0200, version 0.1.1), read as data
(nothing was built or run), and the GitHub API (read-only) for repository
figures. Every file link below is pinned to that commit. Vix facts are from
this repository at `9d343cc9`.*

## What it is

Romacs calls itself "a Lisp machine in Rust with a Smalltalk-style live
image" whose runtime is Emacs Lisp ([README](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/README.md)). Rust holds
object memory, the collector, the evaluator, loading, processes and a GPU
display; GNU's Lisp and Romacs's own Lisp run on it
([ARCHITECTURE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ARCHITECTURE.md)). It is a modified version of GNU
Emacs, not affiliated with the FSF ([NOTICE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/NOTICE)). It is a GPU GUI
program only: "there is no TTY frontend", and `-nw` "is not supported and
not planned" ([AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md)).

| Fact | Evidence |
| --- | --- |
| 40 workspace crates `crates/romacs-*` (VM, store, layout, wgpu renderer, regex, MCP relay, mail, browser helper, keeper, documents), plus patched upstream crates under `crates/vendor/` outside the workspace | [Cargo.toml](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/Cargo.toml), [ARCHITECTURE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ARCHITECTURE.md) |
| Size: about 614,000 lines of Rust in `crates/` (tests included, vendor excluded) and about 1,222,000 lines of Lisp in 1,354 `.el` files outside `lisp/packages/` (counted with `wc -l`) | the clone |
| Created 2026-10-14; 9,512 commits by 2026-12-09, one GitHub contributor; 13 stars, 0 forks; releases v0.0.19 (2026-11-02) to v0.1.1 (2026-12-07) plus a nightly | GitHub API |
| GPL-3.0-or-later; files from GNU Emacs keep their notices | [Cargo.toml](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/Cargo.toml), [NOTICE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/NOTICE) |
| x86_64 Linux only (glibc 2.39+, Wayland or X11, Vulkan); install by `curl … \| bash` with a SHA256SUMS check | [README](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/README.md#install) |
| GNU's test suite vendored byte-identical at a pinned GNU commit, less declared exclusions, each excluded area tied to a divergence file | [ARCHITECTURE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ARCHITECTURE.md#invariants), [gnu-tests-pin.json](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ledger/gnu-tests-pin.json) |
| 478 divergence files: one per deliberate difference from GNU, each with the mechanism, what GNU does, what Romacs does and why | [ledger/divergences](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ledger/divergences) |
| 27 `AGENTS.md` files: one root guide and one per subsystem, each at most 60 lines in fixed sections (Boundary, Contracts, Tests, Traps, Decisions); a check holds every backticked name to something that exists; a tool prints the notes for the paths a branch touches | [AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md#where-a-rule-goes) |
| A smells ratchet: totals (files over 800 lines, functions over 50 lines, `unwrap`/`expect`, allow attributes, TODOs, pedantic warnings, unsafe sites) held to the merge-base, counted from both trees, nothing stored; a deliberate new instance is declared where it occurs | [AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md), [smells.py](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/tools/lib/smells.py) |
| "Key hints: UI text names commands, never keys"; the key is resolved live from the active keymaps of the buffer that shows it | [AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md) |
| A service contract for every outside program: optional and found at run time, a clear message when absent, bounded frames, errors as data, a hello with version ranges, a new epoch after a restart, never a stall of the editor | [CONTRACT](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/CONTRACT.md) |
| Benchmarks against pinned GNU Emacs: median of 3 on a quiet host, user-space instructions (`perf stat -e instructions:u`) beside wall time, losses included; a "UI freeze" figure is the longest gap between ticks of a 5 ms main-loop timer during an operation, typing included | [benchmarks](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/doc/benchmarks.md) |
| Scaling probes, one file per probe, run in the gate in batch mode; "a pause whose cost grows with the session's history" is a defect | [performance.org](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/doc/performance.org), [AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md) |
| Other rules: no generated file committed (made where consumed); branches never edit shared counters, ledgers or baselines; no test pins a source line number; the gate binds its evidence to the frozen Git tree | [AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/AGENTS.md) |
| Agents: Claude Code, Codex and others run under an agent host that outlives the editor and keeps its MCP link across restarts; a keeper process holds a session's descriptors and children across restarts | [README](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/README.md), [agent-protocol](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/doc/agent-protocol.org) |
| Also: a CEF browser helper, a mail client with its own index, a PDF engine, a Lean model and proofs of the buffer store's pure algorithms, oracle pixel checks that must fail on planted mutants | [ARCHITECTURE](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/ARCHITECTURE.md), [lean/AGENTS](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/lean/AGENTS.md), [harness README](https://github.com/romacs-org/romacs/blob/54196e41612647cecafc649d542969bf5eb39494/crates/romacs-vm-gui/harness/README.md) |

## What it does well

1. **It holds itself to an upstream it does not control.** GNU's tests are
   vendored byte-identical at a pin, and every place Romacs differs is one
   file with a reason. "Like Emacs" becomes a checked claim with a list of
   exceptions, not a hope.
2. **Its rules are mechanical.** Almost every rule in `AGENTS.md` names the
   script or test that enforces it, and a new exception is declared in the
   code where it occurs (`#[expect(…, reason)]`, `SMELL(…)`, `TODO(#N)`).
3. **Ratchets without baselines.** The smells check compares the branch with
   its merge-base, both counted from the trees, so no stored number goes stale
   and no branch edits a shared baseline file.
4. **UI text never spells a key.** With several keymaps, a hint that says a
   key is wrong for everyone on another keymap; naming the command and
   resolving its key live keeps every keymap right.
5. **Outside programs have one contract.** The browser helper, the agent host
   and the keeper meet the same rules; absence is a message, never a hang.
6. **Responsiveness is measured as the user feels it.** The "UI freeze" while
   typing during a bulk command, and instruction counts that are less noisy
   than wall time, with the losses published beside the wins.
7. **Knowledge lives beside the code.** Each subsystem's "Traps" and
   "Decisions" sections keep what has bitten in the repository, in at most 60
   lines, instead of in someone's memory.

## What Vix should adopt

Ranked by value over effort. Vix context is given for each.

| # | Lesson | Vix today | Task |
| ---: | --- | --- | --- |
| 1 | Hints name actions, not keys | 27 English strings spell a modified key ("F5 run · Ctrl+O optimize", "Alt+D flips the direction", "C-u universal argument") and about 150 more name Esc, Enter or Tab; under the vi, Helix, IntelliJ or Emacs keymaps some of them are wrong | T994 |
| 2 | A merge-base ratchet on code smells | Clippy pedantic with no allows is enforced, but 115 non-test Rust files exceed 800 lines (`tui/src/app.rs` is 18,252) and nothing stops them growing | T995 |
| 3 | Pinned upstream editors as behavior oracles | T904 checks keymap *bindings* against upstream; editing *behavior* (vi operators, Emacs commands) is checked only against Vix's own expectations | T996 |
| 4 | One contract for outside programs | 34 `Command::new` call sites in 23 non-test files (language servers, DAP, ACP agents, database clients, git, formatters); behavior when a program is missing or hangs is decided per site | T997 |
| 5 | The UI freeze while typing during bulk work | T900 and T744 measure startup, memory and idle CPU against other editors; T921 records stalls; no benchmark types during a bulk command | T998 |
| 6 | Slope probes: cost that grows with size or history fails | T830 measured caches over a long session once; nothing in the gate fails when a per-key cost grows with file size or session length | T999 |
| 7 | Traps and decisions beside the code, printed for a branch | Crate specs hold behavior; what has bitten (stale target paths, gate flakes under load, the min-publish-age gate) lives in private agent memory, not the repository | T1000 |
| 8 | Branches do not edit shared files | Every branch edits `tasks.md` (ticks, the generated status block) and often `CHANGELOG.md` and `docs/reference/`; parallel worktree agents meet conflicts there | T1001 (a maintainer decision) |

### Already in Vix

- **Gate evidence bound to the tree.** `scripts/attest` records a signed note
  bound to the tree and the `pre-push` hook refuses `main` without one (T761).
- **Impact-based small gate.** `scripts/test-impact` selects the tests a change
  can reach, as Romacs's `tools/lib/impact.py` does.
- **Checks that must fail on a planted defect.** Vix's repository tests plant
  a broken case (for example `a_planted_broken_test_name_fails`, T920), as
  Romacs's pixel oracle must fail on three mutants.
- **An always-on stall record** (T921) and outside-in benchmarks with stated
  conditions (T744, T900).
- **Specs that name tests, checked** (T920), which covers part of Romacs's
  "what a file names must exist" rule; T894 checks cited code paths.

## What Vix should not copy

- **A Lisp machine and Emacs Lisp compatibility.** Vix's scripting and
  keymaps aim at many editors' users, not at running GNU packages; a
  language runtime is the largest single cost in Romacs.
- **GPU-only, no terminal.** The opposite of Vix's terminal-first design;
  the desktop GUIs are front ends over the same core, not a replacement.
- **libffi from scripts, unsafe annotations.** Vix forbids `unsafe`; the
  HOST/CLOCK/REENTRY comment classes exist to manage unsafe and a collector
  Vix does not have.
- **A browser engine, a mail client, a PDF engine in the editor.** Breadth
  that Vix's "core UX before breadth" rule puts behind first-hour work.
- **A live image and a keeper process.** Carrying terminals and agent
  sessions across a restart is attractive, but it is a large design; record
  it as an idea, not a task, until a user asks.
- **Lean proofs.** Proptest and differential tests give Vix most of the
  value at a fraction of the cost; revisit only for one small pure algorithm.
- **Headline speedups.** The README leads with the largest ratios ("181×");
  the full table has the losses. Vix should keep publishing the median, the
  conditions and the losses first (as T900 does).
- **Install by `curl | bash`.** Vix ships through package managers and
  attested releases.

## Risks

- **License.** Romacs is GPL-3.0-or-later and partly GNU Emacs code. Vix is
  offered under several licenses, permissive ones included, so no Romacs code,
  Lisp, test or text may be copied. Ideas only, written fresh.
- **Name and trademark.** "Emacs" is used in Romacs's name and claims; Vix
  should keep naming other editors only in comparisons ([`spec/trademarks`](../../trademarks/index.md)).
- **Agent-written volume.** 9,512 commits from one account in eight weeks
  and 1.8 million lines suggest most of it is written by agents. The rules
  above exist to keep such work honest; the volume itself is not a goal.
- **Claims not checked here.** The benchmark figures were not re-run; this
  page reports how they are measured, not that they hold.

## An honest comparison

| | Romacs | Vix |
| --- | --- | --- |
| Goal | A programmable Lisp machine that runs GNU Emacs's Lisp | A keyboard-friendly editor for users of many editors |
| Front end | GPU GUI only (Linux, Wayland or X11) | Terminal first; seven desktop GUI front ends |
| Platforms | x86_64 Linux | macOS, Linux, Windows; musl and package builds |
| Extension | Emacs Lisp, libffi, outside services | Scripts, keymaps, LSP, DAP, ACP, MCP |
| Upstream parity | GNU's tests vendored at a pin; 478 divergence files | Keymap bindings checked against upstream (T904); IDE parity ledger (T905) |
| Process rules | Smells ratchet, per-subsystem guides, service contract | Clippy pedantic with no allows, spec per crate, attested gate |
| Maturity | 0.1.1, eight weeks old, one author | 3.2.0 on crates.io, six months of releases |

Romacs is an Emacs for people who want Emacs, rebuilt for speed. Vix does not
compete with it for those users. What Vix can take is its discipline: rules
that each name their check, an upstream held as a pinned oracle, hints that
follow the keymap, and outside programs that fail politely.

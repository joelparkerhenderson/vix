# Testing

How Vix is tested, and which layer a new test belongs in. The rule that shapes
all of it: **editing logic is terminal-independent**, so almost everything can be
tested by building an `App`, feeding it events, and asserting on state — no TTY,
no sleeps, no screen scraping.

## The layers

| Layer | Where | What it is for | Runs in |
| ----- | ----- | -------------- | ------- |
| **Unit** | `#[cfg(test)] mod tests` beside the code | One pure function: the transform, the parser, the boundary case | `cargo test` |
| **Property** | Same, with `proptest` | Invariants over generated input — "the cursor a rewrite returns is always inside the text it returns" | `cargo test` |
| **Integration** | `tui/tests/integration/main.rs` | A real `App`: keys in, state out. Menus, actions, keymaps, overlays, files | `cargo test` |
| **Acceptance** | `tui/tests/integration/acceptance.rs`, and the tests [`spec/acceptance`](../acceptance/index.md) names | One named test per cross-feature promise (a tab one feature makes for another, one action reached by several routes, work kept across a restart), linked from both owning specs; `tui/tests/acceptance_links.rs` checks the table, the tests and the links agree (T813) | `cargo test` |
| **Snapshot** | `tui/tests/snapshots.rs` | Golden text screens — the actual rendered frame, not just state, for scenarios where the layout itself is the thing being tested; and golden style maps of a few screens, the TUI's visual regression (colors and text attributes, see [Visual regression](#visual-regression-t831)) | `cargo test` |
| **Repo invariants** | `tui/tests/i18n_keys.rs`, `tui/tests/code_lints.rs`, `tui/tests/spawn_sites.rs`, `tui/tests/blocking_calls.rs`, `tui/tests/secret_scan.rs` | Facts about the repository itself — every `t!` key exists, every call fills exactly the `%{name}` placeholders its string declares, every catalog entry has an `en` fallback | `cargo test` |
| **Action sweep** | `tui/tests/action_sweep.rs` | Every action id the dispatch scan finds (`vix_action_catalog::dispatch_scan`) runs once on a fresh `App`, its frame drawn wide and narrow, then any prompt it opened answered (`sweep`, Enter), then poked (hover, click and scroll over a grid of points, the navigation keys), then Enter on whatever is highlighted and Esc pressed twice — no panic, no hang. Runs in a sandbox like the chaos monkey (a `PATH` holding only a link to `git` and a fake `docker` that prints canned JSON listings with shell built-ins, a throwaway `HOME` and git config, no `SHELL`) over a workspace that is a throwaway repository with history, a branch, a stash and a change but no remote, re-executing its own test binary, killed after 10 minutes with the action it was on named. It is the cheapest way to draw every overlay under test and coverage | `cargo test` |
| **Keymap sweep** | `tui/tests/action_sweep.rs` | Every keymap (`vix_keymap_model::KEYMAPS`) fed `C-x` and `C-c` with each letter (plain and Ctrl), the Space leader with each letter, plain letters in normal mode and a few Vim `:` commands, drawing after each; same sandbox, a fresh `App` after a quit | `cargo test` |
| **End to end** | `tui/tests/e2e_tmux.rs` | The real `vix` binary in a real terminal: a detached tmux session on a private server socket (`tmux -L`, never a person's own sessions), a throwaway `HOME`, keys sent with `send-keys` and the screen read with `capture-pane`. Every wait is on Vix's frame signal, never on time (see [End-to-end tests wait on a signal](#end-to-end-tests-wait-on-a-signal-t928)). Covers what in-process tests cannot: terminal setup, the event loop, input decoding, teardown and the command line. Skipped without tmux; Unix only | `cargo test` |
| **Smoke** | `tui/tests/db_smoke.rs`, `tui/tests/lsp_smoke.rs` | Subsystems with an external dependency, skipped when it is absent | `cargo test` |
| **Language smoke** | `tui/tests/integration/lang_smoke.rs`, `tui/tests/fixtures/language-tools.toml` | Real language servers and debug adapters, pinned, against the demo workspace's apps: completion, hover, definition, references, a quick fix, rename, format, run, tests, rerun failed, breakpoints, frames, variables, evaluate, step, resume (T902, T903; [`crates/vix-lsp/spec`](../../crates/vix-lsp/spec/index.md), [`crates/vix-dap/spec`](../../crates/vix-dap/spec/index.md)). Ignored; a missing or differently versioned tool is a `SKIP` line | `scripts/language-smoke` |
| **Fuzz** | `fuzz/fuzz_targets/` | Parsers and text transforms against input nobody thought of | `cargo +nightly fuzz run <target>` |
| **Mutation** | `.github/workflows/mutants.yml`, `.cargo/mutants.toml` | Whether the tests notice a change: `cargo mutants` rewrites an operator or a return value and expects some test to fail. Weekly in CI, advisory | `cargo mutants -p <crate>` |
| **Benchmark** | `tui/benches/`, `crates/<crate>/benches/` | The per-keystroke and per-frame paths, so latency regressions are visible | `cargo bench` |
| **Documentation** | `scripts/check-docs` | Links resolve, every crate owns a spec, the crate map is complete, `README.md` twins match, no tracked file keeps a merge-conflict marker (outside markdown code fences and the `conflict` fuzz target's seeds in `fuzz/corpus/conflict/`), every agent skill is indexed in `agents/skills.md` with its description within budget (T927), CSpell finds no unknown word in the markdown | `scripts/check` |

`scripts/check` runs the gate the way CI does: fmt, build, clippy at pedantic
with `-D warnings`, the test suite, `cargo doc` with `-D warnings`, and the
documentation checks. Fuzzing and benchmarks are deliberately outside it — one
needs nightly, the other needs a quiet machine.

The integration layer lives in `tui/tests/integration/` (T143) but compiles
inside the `vix` library's own test build (T674: `tui/src/lib.rs` includes it as
`#[cfg(test)] mod integration`, with `extern crate self as vix` so its
`vix::…` paths still resolve). That lets the tests read `App` state that is
`pub(crate)` rather than public API. `tui/Cargo.toml` sets `autotests = false`
and declares two more test targets. `tui/tests/main.rs` has the other files in
`tui/tests/` as its modules (one link step and one process, not one per file;
run one with `cargo test -p vix-tui --test main <module>::`). A new file there
is a new `mod` line in `tui/tests/main.rs`, never a new `[[test]]` entry. The
tests that install a fake authority (the slot is process-wide) are modules of
a second binary, `tui/tests/authority.rs`, where each holds one shared lock
(`crate::slot()`). A helper under `tui/tests/support/` that several modules
use is declared once, at the binary root, and they `use crate::<helper>`. A test that re-executes its
own binary in a sandbox names itself with `crate::test_path(module_path!(),
"<name>")`, since `--exact` needs the module path, and checks that the child
really ran it. The library's integration layer is
split by area: `common.rs` holds the shared
fixtures/helpers (`app_at`, `key`/`ctrl`, `type_str`, `buffer_with`, …), and
each area gets its own file — `catalog.rs`, `db.rs`, `editing.rs`, `find.rs`,
`git.rs`, `keybindings.rs`, `keymaps.rs`, `lsp.rs`, `menu.rs`, `org.rs`,
`palette.rs`, `panels.rs`, `scripting.rs`, `workspace.rs` — so a change stays a
small diff and `cargo test -p vix-tui --lib integration::<area>::` targets
just that slice. The split is by rough topic, not a strict taxonomy; a test that doesn't
obviously belong anywhere lands in `editing.rs`, the catch-all.

### A long corpus test splits its loop across scoped workers (T991)

A unit test that checks a fixed corpus one case at a time, and dominates its
crate's suite, may divide the corpus round-robin across up to four
`std::thread::scope` workers (capped at `available_parallelism`). It keeps
its one test name and its assertion messages: a failing case panics inside its
worker with the same message, and the scope re-raises the panic on the test's
thread. `vix-modal`'s
`motion::tests::line_local_motions_agree_with_the_whole_text_originals`
(2,281 texts) does this; the crate's unit suite went from 13.4 s to 4.5 s
warm on a 4-plus-core machine.

### End-to-end tests wait on a signal (T928)

An end-to-end test never sleeps and never polls the screen on a timer. With
`VIX_TEST_FRAME_FILE` set to a path, `vix` opens it for appending before its
first frame and writes `frame <frames drawn> keys <key presses read>` after
every frame (`vix::frame_signal`; nothing happens when the variable is unset).
`tui/tests/e2e_tmux.rs` points it at a named pipe that a thread of the test
reads, so a wait is a blocking receive bounded by a deadline:

- **A key is read before the next is sent.** `Session::keys` and
  `Session::type_text` count the key presses they send and wait for a frame
  line whose `keys` has reached that count: that frame was drawn with every
  key handled (a save on `Ctrl+S` is on disk by then). So an `Escape` is
  never read together with the key after it, which decodes as one
  Alt-modified key, and one `Ctrl+Q` quits.
- **The screen is looked at after each frame.** `Session::wait_until` and
  `Session::wait_for` read the screen, and if it is not yet right wait for
  the next frame line, since tmux may show a frame a moment after Vix signals
  it and an idle Vix draws twice a second.
- **The end of the pipe is the exit.** `Session::wait_exit` waits for Vix to
  close the pipe, which it does when it exits.
- **No watchdog.** No test pauses for a fixed time or sends a key twice.
  Until T935 the image test needed one: the graphics query left a reader
  thread blocked on the terminal when tmux (with no outer terminal) never
  answered, and that thread took the next key. The probe now leaves nothing
  reading the terminal ([editor spec](../../crates/vix-editor/spec/index.md#the-graphics-probe-t935)),
  so `e2e_tmux::an_image_on_the_command_line_leaves_the_keyboard_working`
  waits on the frame signal like every other test; with the old probe it
  fails on its first key.

**Make it fail first.** A new end-to-end test is first run with the action it
tests removed (the key not sent, the arm not run) and seen to fail; only then
is it kept. A test that passes without its action proves nothing. For T928
itself, `e2e_tmux::screen_reader_mode_from_the_palette_is_confirmed` without
its `Enter` fails on its wait for "Screen-reader mode on".

## Writing an integration test

```rust
let mut app = app_at(Path::new("."));      // an App with a realistic viewport
buffer_with(&mut app, "hello", 0);         // content + cursor
app.on_key(ctrl('d'));                     // or app.run_action("edit.delete.word")
assert_eq!(app.editor.active_tab().unwrap().text(), "ello");
```

- **Assert on state, not on rendered text.** The locale is process-global, so a
  translated string can race with another test; assert on buffer content, action
  ids, or i18n *keys*.
- **Drive the real path.** Prefer `on_key` when testing a binding and
  `run_action` when testing behavior — that is the difference between "does
  `Ctrl+D` do this" and "does this action do this".
- **Platform-specific behavior gets a platform-aware assertion**
  (`if cfg!(target_os = "macos") { … } else { … }`), so the test still runs, and
  still means something, on the CI that is not that platform.
- **Nothing may touch the machine.** The system clipboard is opt-in
  (`vix_clipboard::use_system`, called only by `main`), so a test run cannot
  overwrite what the developer copied; files go under a temp directory keyed by
  `std::process::id()`.
- **Scratch files go away.** A test makes its temporary files and directories
  under `vix_fileops::user_dirs::temp_dir()`, never `std::env::temp_dir()`
  itself: in a test build that is a `tmp` directory inside the per-process
  isolated root, and the next test process to start removes the roots of the
  processes that have ended (`crates/vix-fileops/spec/index.md`, "User
  directories"), so a run leaves at most its own root behind and the system
  temporary directory gains one `vix-isolated-home` entry, ever. Code that
  writes a temporary file (`write_private_temp`, the tutorial's working
  directory) takes the same directory, which outside tests is the system one.
  A `vix-tui` test that needs an `App` but no particular workspace roots it
  in a fresh, empty one, `test_scratch::ScratchApp` (or a `Scratch` guard
  kept alive for the test), never in the temporary directory itself:
  `App::new` lists its workspace root, and a shared temporary directory can
  hold hundreds of thousands of entries, which once stalled the suite for
  over an hour.
- **Git is assumed; the developer's git config is not.** The suite needs `git`
  on `PATH` (the snapshot and T634 tests always have), so a test that needs a
  repository builds a throwaway one and runs by default — never `#[ignore]`,
  and never this checkout, which a source tarball does not have. Build it with
  `common.rs`'s `init_git_repo` (branch `main`, a fixed identity, and local
  `commit.gpgsign`/`tag.gpgsign` off, `core.hooksPath` at the repo's own hooks,
  `core.autocrlf` off) and talk to git only through `fixture_git` /
  `commit_all`, which point `GIT_CONFIG_GLOBAL` at the null device, set
  `GIT_CONFIG_NOSYSTEM` and `GIT_TERMINAL_PROMPT=0`, and fail on a git error.
  The app's own git calls still read global config, so the local settings are
  what keep a global `commit.gpgsign=true` or a passphrase-protected SSH key
  from signing, failing or hanging a test (T792).
- **The developer's shell is not run either.** An integrated terminal opened
  in a test runs `/bin/sh`, never `$SHELL`: `common.rs`'s App builders
  (`app_at`, `app_with`, `app_at_with`) set the App's `terminal_shell`
  from `test_shell`, which only tests set (T934). An interactive `zsh` or
  `bash` reads the developer's start-up files, which may start a framework
  and other programs (language-manager hooks), and writes the developer's
  history file when it exits; an interactive `/bin/sh` reads no start-up
  file unless `ENV` names one. `terminals::a_test_terminal_runs_bin_sh_not_the_developers_shell`
  keeps it so.
- **`#[ignore]` is for what CI cannot provide**, with the reason in the
  attribute: the untracked `./dictionaries` set, a real `rust-analyzer` or
  Vim, the language smoke's real servers, toolchains and adapters, a test that only runs as another test's child process, and a known-flaky
  test in quarantine (`#[ignore = "flaky: T<n>, <reason>"]`, see "Flaky
  tests"). `tui/tests/code_lints.rs` fails on a bare `#[ignore]`. Run them by hand with
  `cargo test -p vix-tui --lib -- --ignored` (and `--test main lsp_smoke::`,
  `-p vix-spellcheck`).

## Snapshot testing

`tui/tests/snapshots.rs` renders a whole frame instead of asserting on state: it
boots an `App` the same way an integration test does, drives it with scripted
key events, draws one frame to a ratatui `TestBackend` (100×30 by default),
flattens the buffer to plain text (one line per row, trailing spaces
trimmed), and compares it to a golden file under `tui/tests/snapshots/` with
`insta::assert_snapshot!`.

```rust
let mut app = app_at(Path::new("."));
type_str(&mut app, "fn main() {}\n");
let screen = render_screen(&mut app, 100, 30);
insta::assert_snapshot!(screen);
```

Reach for a snapshot when the *layout* is the thing under test — a dialog's
framing, a dock's column widths, how a long line truncates — not when a plain
state assertion already says it. Most behavior still belongs in
`tui/tests/integration/main.rs`; snapshots are for the cases where "what does the
screen look like" is the actual question.

Every snapshot test pins the locale to `en`
(`rust_i18n::set_locale("en")`) before rendering — `rust_i18n::locale()` is
process-global, so leaving it to chance would make a screen's golden text
depend on test run order. Each app also opens a small synthetic fixture
tree under `/tmp` (keyed by a per-test tag plus the process id), never the
real repo root — a live checkout carries local-only untracked entries
(build output, downloaded dictionaries, …) that differ between a
workstation and a fresh CI checkout.

Two gotchas that cost real debugging time and are easy to reintroduce in a
new scenario:

- **A scenario that opens a real file embeds its full canonicalized path
  in the status bar — twice** (`Tab::display_path` and
  `t!("status.opened", path = ...)`, and `Editor::open` always
  `path.canonicalize()`s, which macOS resolves through `/private`). Two
  independent traps, both confirmed by CI failures (the second one *after*
  the first was already fixed and had passed once on CI — it takes more
  than one green run to trust a path-adjacent snapshot):
  - At a narrow viewport the renderer can truncate one or both copies
    *before* anything downstream sees them, at a cutoff that itself
    depends on the OS's path length. Root fixtures under `/tmp` rather than
    `std::env::temp_dir()` (long and session-specific via `TMPDIR` on
    macOS), and render such a scenario at a wide-enough viewport that
    neither copy ever truncates on the worst case (macOS).
  - Even fully untruncated, the status bar right-aligns trailing fields
    (language, line ending, cursor position) against the *real,
    pre-redaction* path length — so swapping the path substring for a
    same-length token still leaves behind a length-dependent amount of
    padding, which differs across machines and even across runs on the
    same machine (PID digit count alone shifts it). Don't try to
    reconstruct the "correct" padding; replace the **whole row** with a
    fixed placeholder whenever it contains the root path.
- **A fixture that needs a real git repo** (e.g. to exercise the git
  changes panel) must force the branch name explicitly (`git init -b
  <name>`, not `init.defaultBranch`, which differs by machine —
  `master`/`main`/a custom default) and set `commit.gpgsign false` locally,
  so the fixture's commit never inherits the developer's real
  `commit.gpgsign=true` and invokes their actual signing key just to build
  a throwaway test fixture (the integration tests' `init_git_repo` does all
  of this; see above).

After writing a new scenario, run the suite **twice** (a plain `cargo test
--test main snapshots::` after the `INSTA_UPDATE=always` pass) — a fixture keyed
by the process id will produce a *different* golden file on the second run
if anything process-id-dependent leaked into the screen, which a single
run can't catch.

**Reviewing/updating snapshots**: a snapshot test compares against the
committed `.snap` file, and it must be run and reviewed like a diff, not
regenerated and trusted blind.

```sh
cargo test --test main snapshots::                    # fails on any mismatch
INSTA_UPDATE=always cargo test --test main snapshots:: # writes the new .snap files
git diff tui/tests/snapshots/                             # read every line before committing
```

With `cargo-insta` installed (`cargo install cargo-insta`), `cargo insta
review` gives an interactive accept/reject prompt over the same `.snap.new`
files instead of a raw `git diff`. Either way: a snapshot changing is a
signal, not a formality — read *why* the screen changed before accepting it.

### Visual regression (T831)

A text snapshot cannot see a color. The `styles_*` tests in
`tui/tests/snapshots.rs` draw a frame the same way and snapshot
`render_styles` instead: a legend giving each distinct cell style
(foreground, background, modifiers, as ratatui prints them) a symbol in the
order it first appears, then the screen as a grid of those symbols, one per
cell and untrimmed, with the rows `render_screen` redacts redacted the same
way. A theme color, a highlight capture, a selection or cursor-line style or
the 256- and 16-color downsampling changing shows as a changed legend line or
a changed run of symbols, reviewed like any snapshot. The scenarios: an
opened Rust file (syntax colors) in truecolor, 256 and 16 colors (setting
`App::terminal_caps.color_depth`, which every frame is reduced to), the File menu open, and the same with the bundled Nord theme. They are
deterministic because an `App` built without a terminal draws truecolor and
the default theme. The theme is process-wide
(`vix::theme_model::set_custom`), so every test in the file that changes or
depends on it holds one lock (`DefaultTheme::hold`), starts from the default
theme and puts it back. Checked by a planted change: one unit of the default
theme's comment color (`tui/themes/dark.json`) fails the truecolor style
snapshot while the text snapshots of the same screens pass. The GUIs' pixel
screenshots are not covered (see `tasks.md` T831).

## Fuzzing

`fuzz/` is a separate workspace (nightly + sanitizer instrumentation), so the
root `cargo build` never touches it. Targets cover the code that parses input
Vix did not write (29 targets): `textops`, `org_table`, `lsp_frame`, `vcard`, `conflict`,
`http_request`, `query_replace`, `tabular_convert`, `structured_convert`,
`macro_tokens`, `im_message`, `agent_frame`, `jupyter_wire`, `notebook`, `sql_split`, `edit_value`, `settings_toml`, `substitute`, `codeowners`,
`acp_wire`, `cowork_invite`, `fhir_parse`, `hl7_message`, `irc_wire`, `jwt_decode`, `mcp_jsonrpc`, `modeline`, `org_parse`, `snippets_json`. See [`fuzz/README.md`](../../fuzz/README.md) for running them,
minimizing a crash, and adding a target. `.github/workflows/fuzz.yml` runs every
target for two minutes each week (see [`spec/ci`](../ci/index.md)); a new target
is added to its matrix too.

A fuzz target asserts **invariants**, not merely the absence of a panic — "a
returned cursor is a valid offset into the returned text", "render then parse
keeps every row". Those assertions are what turn a fuzzer into a bug-finder
rather than a crash-detector: the hline-only-table bug (`align` deleting a `|-`
line instead of squaring it up) was caught by the round-trip assertion, not by a
panic. Get the invariant itself right, though — `tabular_convert`'s first run
asserted CSV round-trips *exactly*, and immediately "failed" on the
formula-injection guard deliberately rewriting `@`-leading fields; the
fixed-point framing (`write(parse(write(rows))) == write(rows)`) it now uses
survives that intentional rewrite. A fuzz target that's wrong about what the
code is supposed to do is as much a false alarm as no invariant at all.

When a target finds something: minimize it (`cargo +nightly fuzz tmin`), then
write the minimized input as a **unit test in the crate that owns the code**.
The generated corpus is not committed (only a few hand-written `seed-*` inputs per target); the regression is.

## Mutation testing

`cargo mutants` changes one thing at a time (`<` to `<=`, a function body to
`Ok(())` or `Default::default()`), rebuilds, and runs the crate's tests; a
**missed** mutant is a behavior no test asserts. `.github/workflows/mutants.yml`
runs it every week (see [`spec/ci`](../ci/index.md)) in two parts (T606, T831):

- every mutant of the small pure crates, in one job;
- the core crates `vix-editor-core`, `vix-fileops`, `vix-git`, `vix-lsp` and
  `vix-db`, only in code changed in the last seven days (`--in-diff`). All of
  their mutants together are about 5,900 (2,075 in `vix-editor-core`, 2,854 in
  `vix-db`), days of runner time; one week of changes was about 1,800. Each crate
  is split into shards of at most about 200 mutants (`--shard k/n`, at most 16
  per crate) with its own test timeout, so every job stays under the runner's
  six hours. A manual run can name another starting ref, or `full` for every
  mutant.

Both parts are **advisory**: a missed mutant is a report (the job summary lists
them, `mutants.out/` is uploaded), not a failure. The core crates have never
had a full pass, so their survivors, and which of them are equivalent, are not
known yet; failing on them now would fail every week on code nobody touched
beyond a refactor. Once a full run has been triaged (a test per real gap, an
entry in `.cargo/mutants.toml` per equivalent mutant), the weekly diff run is
meant to fail on a missed mutant, since it only sees code changed that week.

`.cargo/mutants.toml` lists only mutants proven **equivalent** (no observable
difference), each with the reason; a mutant a test could kill gets the test.
Locally, run one crate at a time (`cargo mutants -p vix-list-state --timeout 60`
takes about 20 seconds; `cargo mutants --list -p <crate>` shows what would run,
and `--in-diff <file>` limits it to a diff). Output goes to `mutants.out/`
(ignored by git; the previous run moves to `mutants.out.old/`).

## Benchmarking

`tui/benches/` holds Criterion benchmarks of the App, one file per area:

| Bench | Covers |
| ----- | ------ |
| `text_ops` | The pure transforms, at 100 and 2,000 lines — they rebuild their unit ranges from the whole buffer on every keystroke |
| `editor_ops` | Opening a file (parsing it, up to a ~100 MB synthetic file — highlighting is a separate, always-lazy, per-viewport cost that `render_ops` measures), typing, a 10k-operation burst of random inserts/deletes, pasting, undo, whole-buffer line transforms, and a keystroke plus the frame after it at 4 KiB to 64 MiB (`editor/keystroke`, T858) |
| `search_and_palette` | The three per-keystroke search paths: find-in-buffer, workspace search (up to a generated 10k-file tree; since T869 key-to-return, time to first result and time to complete are measured apart, as `workspace_search/keystroke`, `first_result` and `complete`, beside `rescan`, the keystroke and its scan together), and palette fuzzy filtering. `tui/examples/workspace_search_latency.rs` prints cold and warm percentiles of the same three for a 10,000-file tree |
| `startup` | Cold-start cost: `App::new` (theme scan, editor/menu/LSP-client setup) and `refresh_git` (the three `git` subprocesses a real workspace's cold start pays), benchmarked separately; and the large-checkout open-time exercise (T823, `-- open/`): a seeded 20,000-file checkout generated in a temp directory, opened with a fresh `App` per run, timing the first editable frame and the first Quick Open result locally and through the in-process `FakeAuthority`, printed as median / p90 / min / max with versions, workspace size, capabilities and load average. Its language-server half (`-- lsp/`, first semantic definition and first actionable diagnostic) runs only with `VIX_BENCH_LSP=1` and a working `rust-analyzer`; the default run starts no server. Under `cargo test --benches` (no `--bench` flag) only the Criterion smoke run happens |
| `frame_ops` | The two per-*frame* buffer scans found and fixed by T510/T511: the editor diff gutter (`vix_git::diff_marks`) and the sticky-scroll/breadcrumb declaration scan (`vix_palette::symbols`; since T858 the frame reads up from one line instead, measured by `editor_ops`' `editor/keystroke`) |
| `gutter_diff` | The git gutter diff against `HEAD` (`vix_git::diff_marks`, T574) for lightly edited and heavily rewritten buffers, so the 40 ms deadline and the 50,000-line cap stay visible |
| `render_ops` | Drawing: one viewport's syntax highlight with the cache cold (top, middle and end of 1,000 to 125,000-line files; it should stay flat as the file grows), and a whole `ui::draw` of the `App` into a 200×50 terminal, both an unchanged redraw and a redraw after a keystroke, up to a 500,000-line file |

The pure crates on those paths carry their own benches under
`crates/<crate>/benches/` (`vix-editor-core`, `vix-textops`, `vix-palette`,
`vix-find-panel`, `vix-diff-view`, `vix-org`, `vix-greedy-wrap`,
`vix-review`), each with `criterion` as a dev-dependency from
`[workspace.dependencies]` and a `[[bench]]` entry with `harness = false`.
They time the crate's own functions at large-input sizes (10,000 to 1,000,000
lines, 100,000 paths) on inputs generated in code, never fixtures from the
network or `$TMPDIR`, so `cargo bench -p <crate>` builds only that crate and
its dependencies. A new hot path in a crate gets its bench there; a path that
needs the `App` goes in `tui/benches/`. The gate builds and lints every bench
(`--all-targets`) but never runs one, and CI has no timing threshold.

```sh
cargo bench                                  # everything
cargo bench -p vix-org                       # one crate's benches
cargo bench --bench editor_ops               # one file
cargo bench -- editor/open                   # one group; Criterion compares to the last run
```

`cargo bench` runs under `[profile.bench]` (speed-optimized, no LTO) rather
than letting it inherit `[profile.release]` (`opt-level = "z"`, `lto = "thin"`
— tuned for a small shipped binary, not representative hot-path timing, and
slower to relink for a benchmark someone reruns often).

Criterion stores each run under `target/criterion/` and reports the change from
the previous one, so the workflow is: measure, change, measure again, and read
the percentage. That is how the query-compilation cost was found — opening a
*200-line* file cost 26 ms, and the fixed cost stood out against the 5,000-line
case. Caching the compiled Tree-sitter query took it to 0.6 ms.

For a real session rather than one operation, `VIX_PROFILE=<file> vix …`
(`tui/src/profile.rs`) times every tick, frame and input in the terminal
event loop and writes percentiles, the count of inputs slower than 16 ms to
reach the screen, and the slowest inputs to that file on exit. It is off,
and times nothing, unless the variable is set.

Benchmark what the user waits for: a keystroke, a frame, a file open. Do not
benchmark what runs once at startup or what is dominated by I/O. See
[`docs/performance/index.md`](../../docs/performance/index.md) for one
machine's baseline numbers.

Everything above is measured from inside the process. Two outside-in
harnesses launch the real release binary instead, on demand only:

- `scripts/bench-editors` (T744, T830) opens a fixed file in Vix and the other
  terminal editors installed, in a 120 × 40 pseudo-terminal, and reports time
  to first screen, memory and idle CPU.
- `scripts/bench-compare` (T900, from [the OpenIDEA lessons](../lessons/openidea/index.md))
  launches the apps listed in `scripts/bench-compare.toml` (each with its
  command, readiness marker and quit command: `vix`, Helix, Neovim and, on
  macOS, Zed) on one project, the same way for each, and records time to the
  first frame that shows the project (screen text for a terminal app, the
  first on-screen window for a GUI app), ready (the start of the first 2 s
  in which the whole process tree used under 10% of one core), CPU until
  ready, idle CPU, peak and final memory of every process the launch started
  (language servers included) and time to quit. Apps run interleaved, the
  order rotating each round, after warm-up rounds; every attempt, failed
  ones included, is kept with its reason in `runs.json`, and `report.md`
  gives median (min–max) and valid/attempted per metric with the machine,
  load, versions, project, cache state and run count. An app whose instance
  is already running (the data file's `single_instance` patterns, for an
  app that would hand the launch to that instance) is refused, never
  killed. No comparison number is published without those conditions
  beside it.
- The desktop GUIs (T892, lesson 7 of [VSRustium](../lessons/vsrustium/index.md))
  are measured by the same harness with the apps file
  `scripts/bench-guis.toml`: the release builds of `vix-egui` and
  `vix-gpui` and, on macOS, Zed and VS Code, each opening the project folder
  with one file, by the first on-screen window of the launched process tree
  (the window list is macOS's; a title is read only with Screen Recording
  permission). An app file may write files into the app's fresh `HOME`
  first (VS Code's settings: AI features off, no welcome page, trust prompt,
  telemetry or update check, in a throwaway `--user-data-dir`, which makes
  it an instance of its own); an app stopped by force (VS Code ignores
  `SIGTERM` on macOS) says so with `unmeasured` and gets no quit time.
  Every app measured is published, the ones faster than Vix included.

Both share `scripts/benchlib.py`, which samples a process tree from its
launch (T887, below). `scripts/bench-editors` also judges its runs against
budgets (T886, [below](#whole-app-budgets)). Their self-tests run in the gate
and in hosted CI on fixture programs and planted numbers and judge no time:
`scripts/test-bench-editors` (a child that allocates and frees 200 MiB
before its first screen shows a peak of at least 200 MiB and a settled
figure under it; a helper forked and gone between two timed scans is still
counted; the budget verdicts on planted runs) and `scripts/test-bench-compare`
(a fake app measured on every round, quit by signal and by keys; a crash and
a timeout that each fail every attempt with the reason; an app already
running refused and left running; rotation, warm-ups and the report; an
app's files written into its home; the GUI apps file loading, its unbuilt
front ends reported missing, no window opened).

### Criterion budgets

`scripts/bench-budgets.json` (T901, from the OpenIDEA lessons) names an
upper bound, the mean in microseconds, for each user-facing bench id: a
keystroke and its frame (`editor/keystroke`), opening a file
(`editor/open`), workspace search's first result, palette filtering
(`palette/fuzzy`), a whole redraw (`render/frame`), and the crate benches on
the keystroke path (`core/render`, `palette/rank`, `greedy_wrap/words`). The
file also holds a relative regression tolerance (20 %), an absolute floor
(microseconds) and the name of a saved Criterion baseline. After a
`cargo bench`, `scripts/bench-budgets` reads `target/criterion/` and reports
each id as within budget, **over budget** (mean over its bound) or
**regressed** (mean more than the tolerance over the same id in the saved
baseline, and by more than the floor, so noise in a microsecond number does
not count); an id with no estimate is reported as missing and fails only with
`--strict`. It exits 1 on an over-budget or regressed id, and gives no verdict
(exit 3) while the 1-minute load is over the file's limit. It times nothing.

The budgets file is **changed by the maintainer only**, never by an agent to
make a run pass, and each change comes with the measured run it was set from,
recorded in [`docs/performance`](../../docs/performance/index.md) in the
same commit. The run is saved as the comparison baseline with
`cargo bench -- --save-baseline budget` (a plain `cargo bench` overwrites
Criterion's own `base` with every run, so it cannot be the reference).

### A baseline per machine

Criterion compares a run only with the run before it. `scripts/bench-baseline
record` (T929, from the IntelliJ lessons) keeps the mean and median of every
bench in the last run under a machine name, in `bench-baselines/<name>.json`
with the date, commit and `rustc` version; the directory is ignored by Git,
and the maintainer commits one with `git add -f` when a decision rests on it.
`scripts/bench-baseline compare` prints, per bench, the recorded mean, the
current one and the change, flagging a change over `--threshold` (10 % by
default) either way. It reports and never fails: exit 0 whatever the numbers,
2 for a usage error or a machine with no baseline.

The budget checkers and the baseline report have self-tests on planted
numbers (`scripts/test-bench-editors`, `scripts/test-bench-budgets`) that
run, with `scripts/test-bench-compare`, in the `push` tier of
`scripts/check` and in CI's `scripts-tests` job; they time nothing. No timing check runs in the gate or in hosted CI.

A benchmark shows how fast a path is; whether work stays off the input
thread is a correctness property and gets a deterministic test instead. The
pattern (T869, `tui/tests/authority_search.rs`): install an authority whose
reads wait until the test releases them, start the background work, and
check that the keys under test are processed while it is held, with a
watchdog that releases it after 20 s so a regression fails instead of
hanging. Such tests live in a test binary of their own, since the authority
slot is process-wide.

### Whole-app budgets

Built by T886, T887 and T892 (the desktop GUIs). The method is
borrowed from [VSRustium](../lessons/vsrustium/index.md).
`scripts/bench-editors` measures the real binary from outside, and every run
it writes with `--json` records the 1-minute load average at the start and
end of each launch, the highest of them (`max_load_1m`) and the commit. The
rules:

- Each outside-in case and metric (time to first screen, the peak and the
  settled memory of the whole process tree, idle CPU) has a budget and a
  noise margin in one budgets file next to the harness, `scripts/bench-editors-budgets.json`: the budget is
  the median of the published samples and the margin their spread (max − min),
  with a floor (2 ms, 1 MiB, 1 % of a core). `scripts/bench-editors --check
  RUN.json` reads a `--json` run (`--targets` or the comparison, whose Vix
  rows it reads) and exits 1 when a median is over its budget by more than its
  margin; `--propose-budgets RUN.json` prints a budgets file from a run by
  the same rule. The memory metrics are `peak_rss_mib` and
  `settled_rss_mib`, and where the system reports them
  `peak_footprint_mib`/`settled_footprint_mib` (macOS) or
  `peak_uss_mib`/`settled_uss_mib` (Linux); a run from before T887, which
  has only `tree_rss_mib`, is judged on that figure as its peak and has no
  settled figure. A metric the checker does not know is a file error.
- `--check` and `--propose-budgets` also read a `scripts/bench-compare`
  `runs.json` (T892): each Vix app in it (`vix-egui`, `vix-gpui`) is the
  case `<app> (bench-compare)`, its measured attempts only (warm-ups,
  refusals and other editors left out), the first window read as
  `first_screen_ms` and the final figures as the settled ones, with three
  more metrics, `ready_ms`, `cpu_until_ready_s` and `quit_ms`, judged as
  times (withheld on a loaded machine).
- A time measured on a loaded machine (1-minute load over the file's
  `load_limit_1m`, or no load recorded) is **no result**: it neither passes
  nor fails, and the run is repeated. Memory and idle CPU are judged at any
  load. Exit codes: 0 all within budget, 1 one over, 3 none over but a verdict
  withheld (no result, or a budgeted case the run did not measure), 2 a usage
  or file error.
- Memory is sampled from the launch, including on each child's start and
  exit, and the peak and the settled figure are reported apart (built, T887:
  `scripts/benchlib.py`'s `TreeSampler`). It scans every 0.25 s from the
  child's exec (before it, the child is a copy of the harness) and again on
  every fork, exec and exit of a process of the tree (kqueue on macOS; on
  Linux the tree's child lists are re-read every 10 ms). A scan reads every
  live process once: resident size, CPU time and, on macOS, the footprint
  (`proc_pid_rusage`'s `phys_footprint`, what Activity Monitor calls Memory),
  on Linux the USS (`smaps_rollup`'s private lines). The peak is the largest
  sum of one scan, the settled figure the last scan. A process once seen
  counts while it lives even if it is re-parented, and its CPU after it
  exits. A peak that lasts less than the gap between two scans can still
  be missed; the editor process's own `ru_maxrss` from `wait4` is kept
  beside it.
- Timing checks run on a quiet machine by hand, never in `scripts/check` or
  hosted CI, where a check that fails at random gets ignored. The checker's
  own self-test, `scripts/test-bench-editors` on planted runs (within budget,
  over budget, over budget on a loaded machine) and on fixture children (the
  memory sampling), does run in the gate.
- A budget changes only with a new measurement in `docs/performance` in the
  same commit, made by the maintainer; raising one says what the cost bought.

## Repository invariants

Some rules are about the repository rather than any one function, and they are
tested like anything else:

- **Every `t!` key exists in `locales/`.** A missing key does not fail the
  build — `rust_i18n` returns the key itself, and the UI shows `confirm.delete`
  where a sentence belongs.
- **Every call fills the placeholders its string declares**, and passes no
  argument the string has nowhere to put. `locale` is exempt: `t!` reserves it
  for choosing the target locale, so it can never be a placeholder name — a
  string that tried (`Language: %{locale}`) rendered the placeholder verbatim.
- **Every catalog entry is a locale map with an `en` fallback.**

The scanner reads `t!` calls with a paren-balanced walk of the argument list, so
`path.display()` does not end it early; a call whose arguments continue on the
next line is skipped rather than reported with half of them.

### Blocking work on the input thread (T922)

The thread that reads keys also runs every action, so any call below makes
the editor wait until it returns. This is the one list of them; specs that
mention work "on the UI thread" link here. `tui/tests/blocking_calls.rs`
reads this table: it fails when a listed call is no longer in its file the
listed number of times (outside test code and comments), and when the App
(`tui/src/app.rs` and `tui/src/app/`) gains a call to
`std::process::Command::output` (`.output()`), `std::fs::read` or
`std::fs::write` that no row counts. A new one needs a row (what it waits
on, its worst measured time, and a task or the reason it stays) or a move
to a worker. The always-on stall record (T921,
[`docs/performance`](../../docs/performance/index.md#the-stall-record-t921))
shows which of these users actually feel.

Times were measured on 2026-12-02 on an Apple M4 Max (macOS 27.2, APFS,
warm cache) with a scratch release-build program doing the same calls,
worst of 20 to 50 runs, unless the row cites another source. A synced
atomic write (`write_atomic_private`) waits for macOS to flush the data to
the disk itself, which is why it costs far more than a plain `fs::write` of
the same size.

| Site | Call | Count | Waits on | Worst measured | Task or reason it stays |
| --- | --- | ---: | --- | --- | --- |
| `tui/src/app/native_agents/worktree.rs` | `crate::git::run(` | 1 | Git for a worktree conversation ([ai-agents/worktrees](../ai-agents/worktrees.md)): creating the checkout and branch, and verifying them before each turn | 397–422 ms for `git worktree add` of this repository (2,600 files); more for a large one | Stays for now: once per conversation, and the user is waiting for the agent anyway. Open item in the worktrees spec. |
| `tui/src/app/git_stash_worktree.rs` | `crate::git::worktree_add(` | 1 | **Git → Worktrees → Add**; stands for the Git menu commands, which run on this thread except the partial-clone ones (T800f, [git-monorepos](../git-monorepos/index.md)) | The same 397–422 ms | Stays: a menu command the user started and waits for; partial-clone fetches already moved (T800f). |
| `crates/vix-git/src/lib.rs` | `"--is-inside-work-tree"` | 1 | The `git rev-parse` every Git action makes first | 7.2 ms; 107–158 ms under other load ([git-monorepos](../git-monorepos/index.md)) | Stays: short, and the action needs the answer before it can start. |
| `crates/vix-git/src/lib.rs` | `"--get-regexp"` | 1 | Once per directory, the `git config` that tells a partial clone | 6.1 ms | Stays: once per directory. |
| `tui/src/app/git.rs` | `crate::git::diff_marks(` | 1 | The change gutter's Myers diff | Bounded: a 40 ms deadline, none over 50,000 lines (T574, [vix-git](../../crates/vix-git/spec/index.md)) | Stays: bounded by design. |
| `tui/src/app/native_agents.rs` | `self.conversation.save()` | 4 | An agent conversation save ([ai-agents/storage](../ai-agents/storage.md)): the transcript rewritten whole, synced, once per reply and per prompt | 15 ms for a 1 MiB transcript, twice when the chooser entry changes; grows with the conversation | Stays for now: the save is what makes a reply durable; open item in the storage spec. |
| `tui/src/app/native_agents.rs` | `spawn(&turn.argv(), &cwd)` | 1 | Starting the provider process and its first write ([ai-agents/providers](../ai-agents/providers.md)) | 1.8 ms to spawn and reap a process | Stays: quick; the turn itself runs on reader threads. |
| `tui/src/app/native_agents/handoff.rs` | `s.handoff(entry)` | 1 | Reading a handoff's source transcript whole ([ai-agents/handoffs](../ai-agents/handoffs.md)) | 0.13 ms per MiB read | Stays: one read when the user picks a source. |
| `tui/src/app/http.rs` | `self.http_prepare_with(false)` | 2 | Filling a request's variables; `{{$aadToken}}` runs `az account get-access-token` ([vix-http-client](../../crates/vix-http-client/spec/index.md)) | About 1 s with `$aadToken` (the vix-http-client spec; not re-measured, as it signs in to Azure); otherwise under 1 ms | Stays until token caching: only a request that uses `$aadToken` pays it, after the user confirmed it (T848). |
| `tui/src/app/hot_exit.rs` | `store.write(key.as_key(),` | 2 | A hot-exit backup of a buffer up to 4 MiB on the idle pass, or any size when the backup worker cannot run ([hot exit](../../crates/vix-undo-store/spec/hot-exit/index.md)) | 16.6 ms for a synced 4 MiB write | Stays: larger buffers already go to the worker (T859). |
| `tui/src/app/hot_exit.rs` | `fs::read(` | 1 | The file on disk, to diff it with an interrupted save's copy | 0.13 ms per MiB read | Stays: the user asked for the diff. |
| `tui/src/app/hl7.rs` | `fs::read(` | 1 | The HL7 TLS settings' PEM files, when a message is sent | 0.28 ms (4 KiB) | Stays: a few small files per send. |
| `tui/src/app/im.rs` | `fs::write(` | 1 | Rewriting one IM history file | 0.24 ms for 1 MiB | Stays: small, after an edit the user made. |
| `tui/src/app/jupyter/results.rs` | `fs::write(` | 2 | Writing a Jupyter image to show it or to save it beside an Org file | 0.24 ms per MiB | Stays: images are size-capped. |
| `tui/src/app/notebook.rs` | `fs::write(` | 1 | Writing a notebook output image to show it | 0.24 ms per MiB | Stays: as above. |
| `tui/src/app/commit_cleanup.rs` | `fs::write(` | 1 | Cleanup before commit (T938, off by default) writing each cleaned staged file, between a `git status`, a `git add` per changed file and Prettier when configured ([git panel](../../crates/vix-git/spec/git-panel/index.md#cleanup-before-commit-t938)) | 0.24 ms per MiB written (the `fs::write` figure above); the git and Prettier runs around it were not measured | Stays: opt-in, and the user started the commit and waits for it, as for the Git menu commands; the language-server steps already wait without blocking. |
| `tui/src/app/picker_panels.rs` | `fs::write(` | 1 | **Save theme** writing the theme's JSON | 0.09 ms (4 KiB) | Stays: one small file. |
| `tui/src/app/tutor.rs` | `fs::write(` | 2 | The tutorial writing its chapters to a temporary folder | 0.09 ms per chapter | Stays: small files, once. |
| `tui/src/stall.rs` | `append(&path, &stall.line(` | 1 | The stall record's one line (T921) | 0.09 ms | Stays: only after an input already stalled. |
| `tui/src/app/acp.rs` | `.output()` | 3 | Nothing: an ACP terminal's captured output, already in memory | — | Not a process call; listed because the scan matches the name. |
| `tui/src/app/oc/workspace.rs` | `.output()` | 1 | `devcontainer up`, inside `start_remote_job` | — | Already on a worker thread, not this one. |

### The smell ratchet (T995)

A branch may not add code smells. `scripts/smell-ratchet`, a step of
`scripts/check` (push and full tiers, after the generated-docs checks), counts
four things in this checkout and in its merge base with `main`, both from the
trees, and fails when the branch has more (lesson from
[Romacs](../lessons/romacs/index.md)):

| Smell | Rule |
| ----- | ---- |
| A file over 800 lines | No such file may grow, and no file may newly pass 800 lines |
| `.unwrap()` and `.expect(` calls | The total may not grow |
| `#[allow(…)]` and `#[expect(…)]` attributes (inner ones too) | The total may not grow |
| `TODO` and `FIXME` line comments with no task id (`T123`) on the line | The total may not grow |

Nothing is stored: the base's counts are read from its tree on every run, so
there is no baseline file to update or to merge. A drop needs no record. A
total, not a per-file count, is compared for the last three, so moving code
between files passes. A deliberate new instance is declared where it is:
`SMELL(reason)` on its line takes the line out of the count, and
`SMELL(reason)` in a file's first ten lines lets a long file grow. The failure
names each file that grew, with the count before and after. Without a `main`
branch the step is skipped, and on `main` itself only uncommitted changes are
compared; `--base REV` compares with another commit.

What is counted is the non-test Rust under `src/` of `tui/`, `crates/vix-*`
and `gui/vix-*`:

- not a file in a `tests` directory or named `tests.rs`, `*_tests.rs`,
  `tests_*.rs` or `test_*.rs`;
- not a file with a `#[test]` outside a test module (a test module of its
  own, such as `cov_r3.rs`);
- in any other file, only the code before the first `#[cfg(test)]` at the
  start of a line, since the test module comes last (code after it is not
  counted). A file's length is the whole file's.

Calls and attributes are found with comments and string literals blanked, so
one in a doc example or a string is not counted. A note is a line comment
whose text starts with `TODO` or `FIXME`, or that has `TODO:`, `TODO(`,
`FIXME:` or `FIXME(`; the bare word in a sentence (Org's `TODO` keyword) is
not one.

There is one counter: `count_smells` and `smells` in
`tui/tests/support/quality_metrics.rs`, printed by `cargo run --example
list_commands -- --smells [ROOT]` as one tab-separated line per file, and
totalled in the "Code smells" section of
[`docs/reference/quality-metrics.md`](../../docs/reference/quality-metrics.md).
Its tests are in `tui/tests/quality_metrics.rs`
(`smells_count_code_outside_tests_and_skip_declared_lines`,
`a_long_file_reports_its_length_unless_declared`,
`the_smell_table_covers_non_test_source_files_only`).
`scripts/test-smell-ratchet` tests the comparison in a scratch repository with
a stand-in counter: planted growth of each kind fails, and a declared line, a
moved smell and a drop pass.

### Traps beside the code (T1000)

A crate spec says what the crate does; what has bitten someone changing it
used to live only in an agent's private memory. A spec page may now end with a
`## Traps` section (lesson from [Romacs](../lessons/romacs/index.md)): a list
of at most 20 lines, each trap one item that says what goes wrong, what to do
instead, and the task or commit that found it. `scripts/check-docs` fails a
Traps section that is longer, holds anything but list items, or has a trap
with no task id or commit (it runs a self-test first). A trap that no longer
applies is deleted, not kept as history.

`scripts/notes` prints the Traps and the `## Tests…` sections of the specs
that own the files changed since the merge base with `main` (the base and the
changed files come from `scripts/test-impact`), or of the paths given;
`--all` prints every trap. A file in a package is owned by that package's
`spec/` directory (the GUIs share `gui/spec`); `scripts/`, the forge
workflows and the root Cargo and toolchain files by
[`spec/local-ci`](../local-ci/index.md) and [`spec/ci`](../ci/index.md); a
test file by this page as well. Run it before changing code and put its output
in a worktree agent's brief
([`agents/workflow.md`](../../agents/workflow.md#briefing-a-worktree-agent)).
`scripts/test-notes` tests it in a scratch repository.

### Every test a spec names exists (T920)

A spec that names a test promises the test exists; a renamed or deleted test
used to leave the promise dangling. `tui/tests/spec_test_names.rs` reads every
markdown page under `spec/`, `crates/*/spec/` and `gui/**/spec/` (`README.md`
twins left out) and checks each code span that has the shape of a test
reference:

- **`<path>.rs::<name>`** with the path under a `tests/` directory: a
  `#[test]` (or `#[tokio::test]`) function `name` is in that file.
- **`<module>::<name>`** where `<module>.rs` is a file under a `tests/`
  directory of `tui/`, a crate or a GUI (`tui/tests/integration/<module>.rs`
  for most App tests) and `name` is lower case with at least three words:
  such a function is in a file of that name. Test names are sentences, so
  `org::agenda` (a function) and `pdf::MAX_FILE_BYTES` (a constant) are
  not read as tests.

A span of that shape that is not a test goes in the test's `NOT_TESTS` list
with its reason; an entry no spec writes any more fails, so the list holds
only live exceptions. A requirement with no test says so on its own line,
starting `Untested:` and naming what is untested (a bare marker fails);
`docs/reference/quality-metrics.md` counts these lines. The test also runs
its checker on a planted page whose renamed test must fail. The readers
(`tui/tests/support/spec_refs.rs`) are shared with the App acceptance table
(`acceptance_links.rs`), the [VS Code migration ledger](../vscode-migration/index.md)
(`vscode_ledger.rs`, T890), whose rows cite tests in the same two forms plus
`<path>.rs::<name>` for a unit test in a source file, the
[IDE parity ledger](../ide-parity/index.md) (`ide_parity_ledger.rs`, T905),
whose rows cite tests the same way and action ids Vix must dispatch, and the
upstream keymap tables (`keymap_upstream.rs`, T904).

Code a document cites by `<path>.rs::<symbol>` that is not a test is checked
by `scripts/check-docs` (T894): the file must still define the symbol, and a
citation by line number fails.

### Agent skill budgets (T927)

Every agent session reads the `description` of every skill in
`.claude/skills/`, so `scripts/check-docs` keeps them small and findable. It
fails when a `.claude/skills/<name>/SKILL.md` has no `description` in its
front matter, when one description is over 320 bytes (UTF-8) or all of them
together are over 4096 bytes, when the front matter's `name` is not the
directory name, when a skill has no entry (a link to its `SKILL.md`) in the
[skills index](../../agents/skills.md), or when the index lists a skill that is
gone. A self-test runs first on planted skills (one with an oversize
description, one with none, one unlisted, an index entry for a missing
skill, and fourteen that fit alone but not together), so a checker that
stopped catching any of them fails the gate. The owner check before a new
crate, module or responsibility is a step of the
[workflow](../../agents/workflow.md) rather than a check: a search proves
nothing a script can read.

### Project-specific lints (T833)

`tui/tests/code_lints.rs` holds the rules clippy cannot express. It scans
`tui/src/` and every `crates/*/src/` as text, so it runs under `cargo test`
(and so in `scripts/check` and CI) with no extra tool:

- **No `println!`, `eprintln!`, `print!`, `eprint!` or `dbg!` in library
  code.** The TUI owns the terminal: a stray print scribbles over the frame, and
  a diagnostic belongs in the message drawer. The allowlist names each file that
  may print, with the exact number of print macros it holds and why, so a new
  print in an allowlisted file fails too: `tui/src/main.rs` (the command line:
  `--version`, `--json`, usage and start-up errors), `tui/src/app.rs`
  (`App::on_exit` runs after the terminal is restored, so stderr is the only
  channel left), `tui/src/crash.rs` (the panic hook) and `tui/src/mcp.rs`
  (`vix --mcp`: stdout is the protocol). An allowlisted file that no longer
  exists fails as well.
- **A literal given to a user-message sink goes through `t!`.** The sinks are
  the App's `messages.info`, `messages.warn`, `messages.error` and
  `messages.push`, `status = …` and `status.push_str(…)`, on `self` or
  `app`, in `tui/src/`. The expression handed to one (up to its `;` or `,`,
  or the bracket that closes around it) fails when it holds a string literal
  with a letter outside `{…}` placeholders and no `t!(` call. A literal of
  only placeholders and punctuation (`format!("{e}: {}", …)`) passes. Its
  allowlist is empty; an entry needs a reason (and a `TODO(T833)` for a real
  violation). The first run found one real violation, `Paste failed: {e}`,
  now `msg.paste_failed`.
- **Not checked: blocking I/O in async code.** The workspace has two async
  call paths, `vix-db` (`session`, `table_export`, `conn`) and the
  `vix-jupyter` worker, and each runs `block_on` on its own
  current-thread Tokio runtime on a thread of its own, one task at a time. A
  blocking call there (the table export's `std::fs` writes) stalls only that
  job, which is waiting for it anyway, so the rule would forbid nothing that
  matters. Revisit it if a shared multi-task runtime appears.

- **Every `#[ignore]` says why** (T831, T863). Every `.rs` file under `src/`,
  `tests/`, `examples/` or `benches/` of `tui/`, `crates/*/` and `gui/*/`,
  test code included, is read
  for `#[ignore]` attributes: a bare one or an empty reason fails, and a
  reason starting with `flaky` must read `flaky: T<n>, <reason>` with
  `T<n>` an open (`- [ ]`) task in `tasks.md`, so ticking the task while the
  quarantine stays fails too. See "Flaky tests".

Test code is exempt from the first two rules: an item under a `cfg` that names `test`
(not `not(test)`), and every file of a module declared inside one, including
through `#[path]`. Comments and the contents of string and character literals
are never read as code, so a snippet body such as `"println!($0);"` is not a
print. Examples, benches, build scripts and `tests/` live outside `src/` and
are not scanned. The same file keeps `.github/pull_request_template.md` and
`.forgejo/pull_request_template.md` (GitHub's and Codeberg's copy of the
contributor checklist) identical.

### Contributor docs match the crate graph (T836)

`tui/tests/docs_crate_graph.rs` runs `cargo metadata --no-deps --offline` and
checks what the contributor docs say about the workspace against it:

- **The architecture diagram's arrows are real.** In every `flowchart`/`graph`
  Mermaid block of `docs/architecture/index.md`, an arrow between two nodes
  whose labels start with a workspace crate name is a direct normal or build
  dependency (dev-dependencies do not count). A subgraph titled
  `Layer N (M crates)` holds only crates of layer `N` (the longest chain of
  workspace dependencies below the crate; 0 for none), and the workspace has
  exactly `M` of them; the page's "directly on N of the M" sentence about
  `vix-tui` matches too.
- **Crate names are real.** Every `vix-…` name in backticks on that page and in
  `agents/share/crate-map.md` is a workspace member or a `gui/` crate; a name
  with `*` matches at least one member.
- **The crate map is complete and the counts agree.** Every member crate is
  named in the crate map (directly or through a `*` pattern), and every
  "N `vix-*`", "N focused `vix-*`", "N focused crates" or "N feature crates"
  count in `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, `README.md`,
  `index.md`, `llms.txt`, the crate map, the architecture page and
  `docs/development.md` equals the number of member crates under `crates/`.

Adding or removing a crate therefore fails this test until the counts are
updated, which is the moment to place the crate in the crate map.

### The cookbook's recipes are real (T828)

`docs/cookbook.md` tells readers which menu item, action id and key does each
job, in fixed forms that `tui/tests/cookbook.rs` checks against the source:

- **A bold menu path** (`**File → Save**`) is a real menu, submenu or item
  by its English label in `vix_menu::all_menus`; an action id in parentheses
  after it is the one that item runs. A bold span holding a menu path must not
  wrap across lines, so none goes unchecked.
- **A key followed by an action id** (`` `C-s` (`file.save`) ``) is bound to
  it in the generated `docs/reference/keybindings-apple.md`, or in the keymap
  named after a comma (`` `C-x C-s` (`file.save`, Emacs) ``); a chord's last
  key is looked up under its prefix's section. The shared bindings count for
  every keymap.
- **Every action id in parentheses** is in `docs/reference/actions.md`, or
  starts with a dynamic prefix (`view.keymap:`, `view.locale:`, …).
- The page keeps at least 80 recipes, and the test fails if it finds fewer
  than 150 menu paths, 25 keys or 150 action ids, so a change in how recipes
  are written cannot make the checks silently match nothing.

Keys that belong to one panel or dialog (the Git Changes panel, the DB
workbench, the terminal) are written in bold, not in that form, and are not
checked.

The same menu-path check runs on the user guides listed in `CHECKED_GUIDES`
(`docs/find`, `docs/bottom-dock`, `docs/im`, tutorial 01; T757), each of which must
hold at least one bold menu path. A palette-only command whose name holds an
arrow (*Search in Workspace → Dock*) is written in italics there, not bold.

All three checks, menu paths, keys and action ids, run on the pages listed
in `CHECKED_PAGES`: the FAQ (`docs/faq.md`), tutorials 16 to 18 and the
editing patterns under `docs/patterns/`, written in the cookbook's forms
(T828, fifth and sixth slices). Each must hold at least one menu
path and one action id
(`cookbook::faq_and_tutorial_menu_paths_actions_and_keys_are_real`). A menu
item that exists only in a build with a user's own files, such as a custom
theme under **View → Theme**, is not written as a bold path there.

### Crate layering rules (T833)

`tui/tests/crate_layering.rs` enforces the five layering rules of
[`docs/architecture`](../../docs/architecture/index.md#layering-rules): nothing
depends on `vix-tui`, only `vix-input` and `vix-tui` depend on `crossterm`,
no `*-core`/`*-model` crate reaches a `*-panel`/`*-picker`/`*-preview`/`*-view`
crate, no GUI under `gui/` names another, and `vix-mcp-server` reaches no
such UI-surface crate (T860). It reads `cargo metadata` (through
`tui/tests/support/crate_graph.rs`, shared with `docs_crate_graph.rs`) and the
GUI manifests, and each failure names the edge (`from -> to`, and for rule 3
the whole chain). A unit test feeds each rule a small broken graph so the
messages stay right. The same module writes
`docs/reference/crate-layers.md` from `cargo run --example list_commands --
--write`, so the gate's "generated reference docs current?" step keeps it in
step with the workspace.

### Quality metrics (T833)

`docs/reference/quality-metrics.md` is the quality-metrics dashboard, written
by the same `list_commands --write` run from
`tui/tests/support/quality_metrics.rs` and so kept current by the same gate
step. It holds only numbers that are deterministic and cheap: read from the
source tree as text (comments and string-literal contents masked out, offsets
kept), with no build, test run, coverage run or network, in well under a
second. For the workspace and the desktop GUIs it gives lines of Rust under
`src/`, under `tests/` and elsewhere; `#[test]`/`#[tokio::test]` functions;
property tests (`#[test]` inside `proptest!`) and their blocks; fuzz targets;
Criterion benchmark files; `#[ignore]` attributes and how many are flaky
quarantine (`#[ignore = "flaky…"]`); `allow`/`expect` lint suppressions under
`src/`; and a table per crate.

Line counts are rounded (T873), because exact ones changed with every source
edit, so nearly every branch had a stale page after a rebase and failed the
gate's generated-reference step. The summary's three line totals are rounded
to the nearest 1,000 and the per-crate *src* and *tests* columns to the
nearest 100, halves up (`round_to`, checked arithmetic, the count itself on
overflow); a non-zero count that would round to 0 shows as `<500` or `<50`,
and 0 stays `0`. The page's intro says so. Every other number stays exact:
crate counts, test, property-test, ignore and suppression counts, fuzz and
benchmark files, translation keys and allowlist sizes, since those change only
when the thing they count does. A line count can still move when it crosses a
rounding boundary. It also gives the crate count per layer (from
`crate_graph::layers`), the translation keys with each locale's count,
missing count and completeness, and the size of each written-down exception
list: `PRINT_ALLOWED` (files and print macros) and `SINK_ALLOWED` in
`code_lints.rs`, `allow` lines in `scripts/secret-patterns`, equivalent
mutants in `.cargo/mutants.toml` and ignored advisories in `deny.toml`.
Public items lacking examples are not counted: telling an item's docs apart
needs a parse of every item, not a text scan. Line coverage (`cargo llvm-cov`,
`bin/test-coverage`), mutation score (`mutants.yml`) and flakiness
(`scripts/flaky-hunt`) need a build or many runs and stay where they are
measured; the page ends with pointers to them. `tui/tests/quality_metrics.rs`
tests the counters on small inputs (masking, test/property/ignore counts,
catalog parsing, the allowlist reader, number formatting and line rounding).

### The editing patterns run (T828)

Each page under `docs/patterns/` (not its index) shows a workflow as a
`Before:` fenced block, numbered steps and an `After:` fenced block.
`tui/tests/integration/patterns.rs` has one test per page: it puts the page's
`Before:` block in a buffer, runs the page's steps with the same actions and
keys a user would (`App::run_action` for a menu item, `App::on_key` for a
key or typed text), and asserts the buffer equals the page's `After:`
block. A limit a page warns about (Select All Occurrences matches inside
longer words) has a test of its own,
so the page changes when the behavior does. The pages are also in the
cookbook test's `CHECKED_PAGES` above.

### Cheat sheets (T828)

`docs/reference/cheat-sheet-<keymap>.md` is one cheat sheet per keymap,
written by `cargo run --example list_commands -- --write` from
`tui/tests/support/cheat_sheet.rs` and the real data: the keymap's
`vix_keybindings::TABLES` entry, `vix_keybindings::SHARED`,
`vix_menu::all_menus` (not `menus`, which a host's action filter can
change), and the action catalog and palette for titles, all in English
whatever the process locale. It lists each action the keymap gives a key,
once, under the first top-level menu holding it, by its path inside that
menu (`Lines → Sort`), with every key: a chord is its context's name, a
space and the key; a shared key counts unless the keymap's top level binds
the same key itself (its own dispatch runs first). Actions in no menu
follow, grouped by the part of their id before the first `.` or `:` (an id
with neither under "No prefix"). Keys a user rebinds in `keybindings.toml`
are not shown; the sheet is the defaults.
`tui/tests/cheat_sheets.rs` fails when a committed sheet differs from what
the generator would write (so does the gate's "generated reference docs
current?" step), and checks the chord, shadowing and grouping rules on a
planted table.

### Generated run status (T888)

The status at the top of "Suggested execution order" in `tasks.md` is
generated, not written by hand (lesson 3 of
[VSRustium](../lessons/vsrustium/index.md)). Between the lines
`<!-- status:start -->` and `<!-- status:end -->` (each a line of its own; a
marker quoted in a sentence does not count), `cargo run --example
list_commands -p vix-tui -- --write` writes the total of tasks and how many
are ticked, partial and open, then a table with the same counts per `## `
heading and the ids of the tasks left under it. A task is a line `- [x] **T<n>`
(ticked), `- [~] **T<n>` (partial: started, some of it done, what is left said
in the task) or `- [ ] **T<n>` (open), indented subtasks (`T718b`) included;
lines in a fenced block and checkboxes without a task id (`**(a)**`) are not
tasks. The counter is `tui/tests/support/task_status.rs`, shared by the
example and the test.

`tui/tests/task_status_block.rs` runs in every gate tier that runs the
`vix-tui` tests: `the_tasks_md_status_block_is_current` fails when the block
differs from what the command would write, with the command to run, and when a
task line has another checkbox (`[X]`); the other tests plant a small file to
check the states, subtasks, headings, a fence, a quoted marker and that a tick
without regenerating is stale. A flaky-test quarantine (see "Flaky tests") may
name a partial task as well as an open one.

### Secret scanning (T832)

`tui/tests/secret_scan.rs` fails `cargo test` when a tracked file holds what
looks like a real credential (see [`spec/security`](../security/index.md) for
the patterns and the allowlist rule). It reads the working tree of every file
`git ls-files` lists, so it needs no history, no network and no extra tool, and
it is skipped with a note where `git` or the checkout is missing. Its rules
and allowlist are read from `scripts/secret-patterns`, shared with the
pre-commit hook (T833); the patterns there are spelled so the file never
matches itself, and the self-tests build their fake secrets at run time. A test
also checks that the hook still names that file. The hook's side is tested by
`scripts/test-attest`, which also checks that `tui/tests/code_lints.rs` still
compiles alone with `rustc` (no crate), as the hook runs it that way.

## Flaky tests

A test that fails now and then is a race until shown otherwise, usually in the
test, sometimes in Vix. Four that broke the gate on 2026-11-26/27 under a load
average of 50 to 150 show the usual shapes: Esc and `C-q` sent back to back
reached Vix in one read and decoded as Alt+`C-q`, which does not quit
(`tui/tests/e2e_tmux.rs`); `cat`'s own late copy of a line landed between two
echoed pieces a PTY test expected together (`vix-terminal`); a file was changed
once, before the watcher's first snapshot, so the change was never reported
(`crates/vix-authority/tests/ssh_agent.rs`); and a freed port was taken by another
process before the test bound it again (`vix-db`). Each was fixed in the test,
by handling what it had assumed could not happen (resending `C-q` until Vix
exits, dropping `cat`'s copy before comparing, changing the file until the
change is seen, accepting one rebind in five tries), not by rerunning it.
Since T928 the end-to-end tests go further: they send no key until Vix has
read the last one, so the Esc-and-`C-q` race cannot happen and `C-q` is sent
once ([End-to-end tests wait on a signal](#end-to-end-tests-wait-on-a-signal-t928)).
Two more, from the gate at load 23 to 40 on 2026-12-01, had the same shapes.
The fake ACP agent killed or released a command a fixed 0.5 s after starting
it, before a loaded Python had printed its first line, so the "killed terminal
stops updating" test saw no output at all (`tui/tests/integration/acp.rs`);
the agent now polls `terminal/output` until the command has printed, and
`vix_acp::Terminal` reports an exit only once its reader threads have read the
output to the end (the unit tests used to sleep 100 ms for that). And a PTY test
ran `printenv`, which printed and exited at once: on macOS, a line the child
wrote is lost if it closes the PTY before Vix's reader thread reads it (1 child
in 400 under load), so the screen stayed empty (`vix-terminal`); the child now
reports both variables in one line and stays alive. That loss was real for any
short-lived command in a Vix terminal on macOS, not only in the test, and was
fixed in Vix (T884): it keeps its own copy of the PTY slave open until the
child has exited, so the child's exit is no longer the last close of the
terminal (`crates/vix-terminal/spec`). T884 found two more. A stand-in
Jupyter kernel set its SIGINT `trap` only after publishing its connection
file, so an interrupt sent as soon as the kernel was ready could reach `sh`
while it still waited for the `mv` that published the file, and `sh` ignores
a SIGINT its foreground child does not die of
(`crates/vix-jupyter/tests/launched_kernel.rs`); the trap now comes first. And
a test read `vix_menu::menus()`, which is filtered by the build's
capabilities once any test in the binary has built an `App`
(`tui/tests/action_catalog.rs`); it now reads the unfiltered
`vix_menu::all_menus()`. A test that reads process-wide state another test
can set first is order-dependent even when it passes alone: give it state of
its own, or read the version that does not depend on the order.

T885 hunted two that failed in gates at a load of about 10, with twelve
to sixteen copies of each test binary looping side by side. The
`launched_kernel.rs` tests launched their kernels on loopback TCP, where Vix
picks five free ports and lets them go for the kernel to bind; another socket
on the machine took one first in 3 runs of 300 (the fake kernel's bind failed
with `AddrInUse`, so the kernel never became ready and the test timed out, in
whichever test drew the short straw). They now use IPC, Vix's own transport
on Unix, whose socket files in a private directory nobody else can take; TCP
stays covered by the fakes that bind port 0 before Vix connects. That left
`restarting_a_kernel_vix_did_not_launch_asks_it_to_restart` failing 7 runs in
2400 at a load of 50, and this one was Vix's: shutting down a kernel it had
not launched waited for any `shutdown_reply`, so the reply to the test's
earlier restart request, still unread, ended the wait at once, and the
sockets closed before the shutdown request had been written. The wait now
takes only the reply to its own request (0 in 2400 after), and
`shutting_down_an_attached_kernel_waits_for_its_own_reply` sends the two back
to back against a fake that answers the shutdown late (it failed every run
before the fix). A helper that waits on a fake now reports the handle's
events when it times out, which is what showed the early `Dead`. And
`vix-terminal`'s PTY tests failed with "failed to openpty: Unknown error:
-6" in 6 runs of 120: no PTY was leaked (no orphaned child held one, and the
count of `/dev/ttys*` stayed near 36 of `kern.tty.ptmx_max`'s 511), but
macOS's `openpty` sometimes returns the kernel's internal `EREDRIVEOPEN`
while other PTYs are being opened, and the next open succeeds. That failure
was Vix's to handle, not the test's: opening a terminal now tries the PTY
open up to five times with a growing pause (0 in 1440 after). This is not a
test retry; the test still runs once and fails on any error Vix reports. The
same hunt turned up `cat`'s late copy of a pasted line once more, landing
between two echoed keys (2 in 480); the test now waits for both copies of the
line before it types.

T934: `terminals::an_exited_terminal_restarts_in_place_keeping_its_transcript`
failed a gate at a load of about 28 ("timed out after 10s waiting for the
condition"), and alone took 1.4 to 10.75 s. Timing each step under load
showed the time went to the first command's answer: the test's terminal ran
the developer's `$SHELL` (an interactive `zsh` and every start-up file
it reads), and that start-up, not Vix, took
over 10 s at a load of 50 to 180, in every terminal test of the module, not
only this one. Vix's restart and exit path was never the slow part. The
tests now run `/bin/sh` (see "The developer's shell is not run either"
above). With the old and new test binaries run side by side, twelve copies
of each at a time under 24 busy loops and a second build (load 160 to
300), 63 of 120 runs of the module failed before (this test in 32) and 0 of
120 after, and the slowest run of the module went from 19.7 s to 1.4 s.

T940: `frame_gate::tests::a_keystroke_redraws_only_the_cells_it_changed`
(T830) failed a gate at a load of about 50 and passed alone. Its cell counts
did not depend on time: with pauses of up to 4 s before every tick and
frame, it still counted 3,000, 0, 41 and 3 cells. They depended on the live
theme, which is one process-wide value that every frame reads: a cell's
colors are part of what `Buffer::diff` compares, and
`integration::menu::menu_pointer_hover_walks_the_submenu_levels` hovers
every **View → Theme** row, previewing each theme, so when it ran between
two of the test's frames an "unchanged" frame changed 484 to 2,417 cells and
a typed character 1,605. Running the test with only the `integration::menu`
tests beside it reproduced it in 8 runs of 15. Both tests, and the other
tests that switch the live theme (the High Contrast menu item, the theme
editor's live preview, a custom theme applied), now hold
`test_scratch::live_theme_lock`, the lock `tui/tests/integration/common.rs`
already gave the theme tests, moved into the crate so unit tests in `src/`
take the same one. Counts, the test with the menu, theme, accessibility,
picker-panel and crash tests beside it, 32 test threads, 16 busy loops (load
50 to 70): 32 of 80 runs failed before and 0 of 80 after; the whole library
test binary under the same busy loops (load up to 180): 1 of 6 runs failed
before, 0 of 16 after. The gate's log had no panic message for it either:
the crash-report test swaps the process-wide panic hook while it runs, and
its hooks swallowed a panic from another test's thread and wrote that
panic's report into the test's own folder, where it could push the test's
own report out (the crash test failed beside it once in those 80 runs).
Its hooks now write no report for another thread's panic and pass it on to
the harness's hook: with a test panicking 400 times beside it, all 400
messages reach the output and the crash test passes, where before it failed
every time. A test that compares two frames' cells must hold the
live-theme lock, and so must a test that switches the live theme.

A hunt that starts its copies as background jobs of `sh` (`cmd &`) runs
them with SIGINT ignored, which a child cannot undo with a `trap`, so every
SIGINT test fails; reset it first (`perl -e '$SIG{INT}="DEFAULT"; exec @ARGV'`).

**No automatic retries.** `scripts/check`, `scripts/ci` and the forge CI run
each test once, and `.config/nextest.toml` sets `retries = 0` in both of its
profiles (it used to retry once locally and twice in CI, which passed the run
and only marked the test `FLAKY` in the log). A retry turns a race into a
green run that nobody reads, and the race still ships: hunt a suspected flake
with `scripts/flaky-hunt`, fix it, or quarantine it.

**Hunting.** `scripts/flaky-hunt` confirms or rules out a suspected flake:

```sh
scripts/flaky-hunt -n 30 -l cpus -p vix-authority --test ssh_agent
scripts/flaky-hunt -n 50 -l 8 -p vix-tui --test main -- e2e_tmux::
scripts/flaky-hunt -n 10 -c 'cargo build -p vix-tui --target-dir /tmp/load' -p vix-db
```

It builds once (`cargo test --no-run`), then runs `cargo test` with the given
arguments (`--no-fail-fast` added) `-n` times in a row, optionally while
`-l N` busy loops (`cpus`: one per CPU) or a `-c` shell command (a second
build) load the machine, and ends with each failed test, how often it failed
and in which runs, read from libtest's `test NAME ... FAILED` lines. A run
that fails naming no test (a crash, a kill) is listed as such. `-x` stops at
the first failing run; logs of a hunt with failures are kept (`-k DIR` picks
where). It exits 0 when every run passed, 1 when one failed, 2 on a usage
error and 3 when the build failed, and stops its load either way. Nothing
proves a test free of races, but 30 clean runs under `-l cpus` make a
timing flake unlikely, and a failing one gives the run's log to read. On
Linux, `cargo nextest run --stress-count N` does the same without the load.
`scripts/test-flaky-hunt` tests the script with a stub `cargo` (part of the
`push` tier).

**Quarantine.** A flaky test that cannot be fixed at once is marked
`#[ignore = "flaky: T<n>, <reason>"]`, with `T<n>` an open task in
`tasks.md` to fix it and the reason naming the race as far as it is known. The
lint above enforces the form and that the task is still open; a quarantined
test still runs with `--ignored` and under `scripts/flaky-hunt`
(`-- --ignored`). Fixing it removes the attribute in the same change that
ticks the task. Quarantine is the exception: no test is in it today.

## Traps

- A git fixture turns off `commit.gpgsign` and `tag.gpgsign`, or isolates the
  global config. With a developer's `tag.gpgsign=true`, a plain `git tag v1`
  fails with "no tag message?" (61699474).
- A PTY test does not assert on the output of a command that exits at once:
  on macOS under load the line can be lost, and a fixed sleep before reading
  a child's output is a race (T884).
- `post_quantum::nothing_builds_a_library_without_the_hybrid` runs
  `cargo tree --offline` for every target, so a fresh machine needs
  `cargo fetch` first (landing T991).
- A comment added to a test file can move a rounded count in
  `docs/reference/quality-metrics.md`; regenerate it before the gate
  (13135f8a).
- The theme is one process-wide value and every `App` built applies its
  saved theme to it, so a test of another theme loses races with tests
  running beside it. Check the theme held for the whole frame and retry
  (`styles_theme_other_than_default`, ce5c0804).
- A chaos-monkey "HANG" can be slowness. Replay with the report's whole
  command, `--events` included, and `--slow 100` to see which events (T977).

## Test impact

`scripts/test-impact` (T831) answers "which crates' tests can this change
break?": every workspace crate with a file changed since a base, plus every
workspace crate that depends on one of them, directly or through another, by
a normal, build or dev dependency (a change to `vix-git` can break a
`vix-tui` test as surely as its own). It reads the dependency graph from
`cargo metadata --no-deps` (no network, no build) and the changes from git.

```sh
scripts/test-impact                          # -p flags: changed crates + dependents
scripts/test-impact --direct                 # only the changed crates
scripts/test-impact --format names           # one crate per line
scripts/test-impact --base origin/main --format markdown   # a pull request report
```

- **The base** is the merge base of `HEAD` and `main` unless `--base REF`
  names another commit; committed, staged, unstaged and untracked files all
  count, and a deleted file counts for the crate it was in.
- **A file's crate** is the nearest `Cargo.toml` above it that names a
  workspace member. `fuzz/`, `gui/` and `matrix/` are Cargo workspaces of
  their own, so their files, like documentation, specs, scripts and CI
  files, reach no workspace crate; the report lists them by top-level
  directory.
- **The whole workspace** (`ALL`) when a root `Cargo.toml` or `Cargo.lock`,
  a toolchain or lint file (`rust-toolchain*`, `clippy.toml`, `rustfmt.toml`,
  `deny.toml`), anything under `.cargo/`, `scripts/check` or
  `scripts/test-impact` itself changed, or when there is nothing to compare
  with (no `main`, a `--base` that is not a commit). Guessing small there
  would skip tests a change can break.
- **The markdown report** gives the base, the number of changed files, each
  affected crate with why it is there (`changed`, or `depends on <crate>`
  naming the crate it was reached through), the `cargo test -p …` command for
  exactly those, and the files outside the crates.

It is used in three places. The `fast` tier of `scripts/check` lints the
changed crates and tests the whole set; `--scope changed` limits `cargo doc`
and semver to the same set ([`spec/local-ci`](../local-ci/index.md)). And a
GitHub pull request's `plan` job writes the markdown report to the run's
summary through `scripts/ci test-impact` ([`spec/ci`](../ci/index.md)), a
report only: CI still runs the whole workspace on every pull request, since
the per-push `check` job is the one Linux job and splitting it would cost more
than it saves. `scripts/test-test-impact` tests the script against a
throwaway repository holding a four-crate workspace and the real
`cargo metadata` (part of the `push` tier and the CI `scripts-tests` job);
`scripts/test-check-groups` checks the `fast` tier's use of it.

What it does not do: it maps files to crates, not to tests, so a change to one
function still runs every test of every crate it reaches, and a crate that
reads another's files at run time (a test reading `docs/`, the reference
generator) is not linked to them; the `push` and `full` tiers and CI run
everything for that reason.

## Manual scenarios

A few things still need a human at a terminal, because they *are* the terminal:

| Scenario | Steps | Expect |
| -------- | ----- | ------ |
| File open/close | **File → Open**, choose `hello.txt`; then **File → Close** | The text appears, then the editor is empty |
| Quit | **File → Quit** | The process exits and the terminal is restored (no stray mouse-tracking or bracketed-paste escapes) |
| Terminal paste | `Cmd+V` / middle-click a multi-line block | One undo step removes all of it; indentation is unchanged |
| Mouse | Click, drag, wheel; click tabs, dock edges, menu names | Cursor placement, selection, scrolling, resizing |
| Images | Open a PNG | It renders in a read-only tab on a graphics-capable terminal |
| Suspend | `Ctrl+Z`, then `fg` | The screen is restored, and mouse/paste modes still work |

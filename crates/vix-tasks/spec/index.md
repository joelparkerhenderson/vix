# Tasks

Project task running: named tasks, per-project-type lifecycle commands,
discovered tasks, subprojects, and test-at-point. It has three parts:

- **Named tasks** (`tasks.toml`): user-configured commands, merged with
  project-type defaults and tasks discovered from the project's own build
  tooling. **Project → Run Task…** (`project.run_task`) lists the merged set
  and runs the chosen one; **Tools → Tasks…** (action `tools.tasks`, also in
  the command palette) lists only the `tasks.toml` tasks.
- **Project lifecycle** (the **Project** menu, `project.*`): six fixed
  command slots — configure/compile/test/install/package/run — resolved from
  the detected project type(s), a per-project override file, and a per-user
  cache, in that precedence order. Available for the workspace root and, via
  **Project → Subproject**, for any monorepo subproject.
- **Test at point** (`project.test_at_point`): finds the test enclosing or
  preceding the cursor and runs just that one, for the languages `vix-tasks`
  supports.
- **CMake projects** (**Project → CMake**, `project.cmake.*`, T799): configure
  presets, the File API's target list, the chosen build and launch targets,
  and the commands that build, test, run and debug them; see
  [CMake projects](#cmake-projects-t799).

All of the above resolves *what command string to run*; running it (spawning
the shell, streaming output, reporting exit status) always goes through
`App::run_command`/`run_command_in`, exactly like a manual Run Command —
output streams to the bottom dock and the completion posts to the
notification panel (Info on exit 0, Error otherwise).

## Named tasks (`tasks.toml`)

Loaded from `<root>/tasks.toml`, falling back to `<root>/.vix/tasks.toml`:

```toml
[[task]]
name = "build"
command = "cargo build"

[[task]]
name = "test"
command = "cargo test"
```

Tasks with an empty `name` or `command` are dropped. If neither file exists or
parsing fails, the chooser reports `status.no_tasks`.

**Project → Run Task…** merges three tiers into one list (`vix_tasks::task`):
user-configured (`tasks.toml`) tasks, one default task per detected project
type per lifecycle slot, and tasks discovered from the project's own build
manifests (below). On a name collision the user-configured entry wins, then
the project-type default, then the discovered task; a task promoted by a
higher-precedence tier keeps its original list position. Discovered task
names are always tool-prefixed (`npm:build`, `just:test`, …), so they cannot
collide with a user or project-type name by construction.

- The chooser is a list of `name — command` rows; `↑`/`↓` move, `Enter` (or a
  row click) runs the highlighted task, `Esc` cancels.
- Running a task calls `App::run_command`, so output streams to the bottom
  dock and the completion posts to the notification panel — exactly like a
  manual Run Command.

## Project types

`vix_tasks::project_type` recognizes a project directory's build tooling by
marker-file presence: `cargo`, `npm`/`yarn`/`pnpm`/`bun` (told apart by
lockfile — `package.json` alone means `npm`), `make`, `just`,
`python-poetry`/`python` (told apart by `pyproject.toml`'s content:
`[tool.poetry]` means `python-poetry`, otherwise a bare `pyproject.toml` is
unclassified), `go`, `deno`, and `cmake` (`CMakeLists.txt`; registered before
`make`, since an in-source CMake build writes a `Makefile` beside it — see
[CMake projects](#cmake-projects-t799)). More than one type can match a directory
(e.g. `cargo` + `just`); [`default_lifecycle`](../src/lifecycle.rs) merges
their default commands, earliest-registered type winning a slot collision.
Each type declares up to six default commands, one per lifecycle slot below —
a `None` means that type has no sensible default for that slot (e.g. `deno`
has no `configure`/`compile`/`install`/`package` default).

## Project lifecycle (the Project menu)

Six command slots, each a menu item / action id / `C-c p c <letter>` chord:

| Slot        | Action              | Chord       |
| ----------- | -------------------- | ----------- |
| Configure   | `project.configure`  | `C-c p c o` |
| Compile     | `project.compile`    | `C-c p c c` |
| Test        | `project.test`       | `C-c p c t` |
| Install     | `project.install`    | `C-c p c i` |
| Package     | `project.package`    | `C-c p c p` |
| Run         | `project.run`        | `C-c p c r` |

Each opens a confirm/edit prompt seeded with the *resolved* command, then runs
the (possibly hand-edited) result. Resolution (`App::resolve_lifecycle`,
`vix_tasks::lifecycle::effective_lifecycle`) applies, lowest to highest
precedence:

1. The merged project-type default for the slot (`default_lifecycle`).
2. The shareable `<root>/.vix/project.toml` override — meant to be checked
   into the repo and shared with a team. TOML keys `configure`, `compile`,
   `test`, `install`, `package`, `run`; a missing file or unparseable TOML
   falls through to "no override" rather than erroring.
3. The current session's resolved-command cache — an edited command sticks
   for the rest of the session (and across restarts, via the session store)
   until **Project → Discard Command Cache** (`project.discard_command_cache`)
   clears it. The override file is untouched by discarding the cache.

If a slot has no command at any tier, the prompt is skipped and
`status.project_no_command` is reported instead.

Two more top-level actions round out the menu:

- **Run Task…** (`project.run_task`) — the three-tier merged task list
  above, scoped to the workspace root. **Tools → Tasks…** (`tools.tasks`)
  lists only the `tasks.toml` tier.
- **Repeat Last Task** (`project.repeat_last_task`, `C-c p c X`) — re-runs
  whichever project command (a lifecycle slot, a named task, a run
  configuration or a CMake command) ran most recently, or reports
  `status.project_no_last_command` if nothing has run yet this session. It
  runs in the directory the command first ran in (a subproject's, for
  `project.subproject.*`) with the problem matcher it first ran with,
  whichever file is active now, so its diagnostics resolve and Next Error
  jumps to the same package's file (T817). Only the command string is
  persisted, so a command restored from the session store runs at the
  workspace root with `auto`.

Every accepted lifecycle command also pushes onto that slot's run history
(`vix_tasks::history::push_history`, `DuplicatePolicy::IgnoreConsecutive` — a
command equal to the slot's current last entry is not pushed again) and
updates the project's last-run-command-of-any-kind.

### Persistence

Two tiers, matching the precedence above:

- **Shareable**: `<root>/.vix/project.toml` — a team-shared override file.
  The host never writes its lifecycle keys; the one table it writes is
  `[cmake]` (the CMake choices below), and only when the file parses, keeping
  its other keys (comments are not kept).
- **Private, per-user**: the resolved-command cache, per-slot history, and
  last-run command, held in `App` and persisted to the session store keyed
  by workspace root, lazily loaded once per run
  (`ensure_project_session_loaded`) and written back by `save_session`. A
  run that never touches a `project.*`/`project.subproject.*` action carries
  the previous save forward unchanged rather than overwriting it with empty
  defaults.

## Task discovery

`vix_tasks::discover_*` parses seven kinds of build-tool manifest into named
tasks, each prefixed with its tool so it cannot collide with a user or
project-type task name. All are pure parsing functions (no I/O); the host
reads whichever manifests are present at a directory and merges the results:

| Source              | Manifest(s)                                         | Prefix     |
| -------------------- | --------------------------------------------------- | ---------- |
| npm/yarn/pnpm/bun    | `package.json` `scripts`                             | `npm:` etc.|
| Deno                 | `deno.json`/`deno.jsonc` `tasks` (JSONC comments stripped by a line-based heuristic) | `deno:`    |
| Composer              | `composer.json` `scripts` (string or array, array joined with `&&`) | `composer:`|
| just                  | `justfile`/`.justfile`/`Justfile` recipe headers (name at column 0, not a `name := value` assignment) | `just:`    |
| go-task               | `Taskfile.yml`/`.yaml` `tasks:` mapping (parsed as YAML, any valid shape) | `task:`    |
| Rake                  | `Rakefile` + any `*.rake` files at the root or under `rakelib/` | `rake:`    |
| Make                  | Plain named targets in a `Makefile` (`^name:` at column 0, skipping `.`-prefixed and `%`-pattern targets) | `make:`    |

Malformed input (bad JSON/YAML, a missing or wrongly-typed key) is not an
error: the affected source contributes no tasks rather than failing the
whole merge.

## Subprojects

For monorepos, `vix_tasks::subproject::find_subprojects` scans a project's own
file listing (gitignore-aware, supplied by the host) for any directory below
the root containing a project-type marker file, one `Subproject` per such
directory (deduplicated, sorted by relative root). The root itself is never a
subproject of itself. A directory whose only marker is `CMakeLists.txt` and
that lies below a CMake root or another CMake directory is not a subproject:
it is an `add_subdirectory` of that project, not a project of its own.

The nearest subproject of one file needs no listing (T800c):
`marker_paths_above` names every marker file that could make one of the
file's ancestors (its own directory up to and including the root) a
subproject, the host checks which exist, and
`nearest_subproject_from_markers` applies the same rules to those, so its
answer is the one `nearest_subproject` gives over a complete listing (a
property test checks this). The root's markers are part of the question
because a CMake root decides whether a `CMakeLists.txt` below it counts.

**Project → Subproject** (`C-c p c m …`) mirrors the top-level lifecycle
family, resolved at the *nearest enclosing subproject of the active file*
(`nearest_subproject_for_active_file`) rather than the workspace root. The
App finds it by walking up from the active file's directory: it asks the
workspace's authority about `marker_paths_above` in one
`Authority::metadata_batch` (one round trip on a remote machine) and counts
only regular files. It never consults the file index, so the answer is the
same right after a file opens, while the background index is still being
built, past the index's 150,000-file cap and below its depth bound. Only
what is in the working tree counts: a manifest that `.gitignore` hides or a
vendor directory holds still marks its directory, and a manifest a sparse
checkout leaves out is not there, so the file falls to the next subproject
up, or to none (decision: the walk reports the project the file's own
directory tree defines, as a build run there would see it). **Find File**
lists the subproject's files from the file index once that is complete; while
it is still being built or was cut short, it walks the subproject's own
directory instead (its first 5,000 files, the index's own walk options) — same
six lifecycle slots plus **Find File** (`project.subproject.find_file`,
`C-c p c m f`), which opens the palette scoped to that subproject's
directory, and **Search in Subproject…** (`search.subproject`, T800d), which
opens Search in Workspace with its include-path filter set to `^<dir>/`, so
only that subproject's files are read (clearing the field widens it again).
The Git menu's **In Subproject ▸** uses the same lookup (`crates/vix-git/spec`,
Path scopes). Any subproject action reports `status.project_no_subproject` when
the active file is not inside one. The active file is placed under the root
by its path, and, when that prefix does not match, by both paths
canonicalized (a root given through a symlink, such as macOS's `/var`, while
tabs hold canonical paths; T847). The override file and command
cache/history stay workspace-root-scoped — only the project-type detection
and the run's working directory vary by subproject.

## Test at point

`project.test_at_point` (`C-c p c .`) resolves the test enclosing or
preceding the cursor in the active buffer and runs it directly — no confirm
prompt. `vix_tasks::test_at_point` uses line-based regex heuristics per
language (scan upward from the cursor for the nearest matching
test-definition line), not a syntax tree: simpler and dependency-light, right
for a cursor inside or just below a single test body, but it does not
understand real block nesting. Supported: Rust, Python, Go,
JavaScript/TypeScript, Ruby (RSpec and Minitest), and Elixir. Not
implemented: Java, Erlang, F#.

The command runs with its output captured for the Test panel and its results
merged into the panel's suite (T818, `crates/vix-test-runner/spec`), so the
row it produces has the same identity as one from a full run and can be
rerun from the panel. The Python command passes `-v`
(`python -m pytest -v FILE::NAME`) so pytest prints the per-test line the
panel parses.

`vix_tasks::test_at_point::tests_in_file` (T726) applies the same rules to a
whole file and lists every test in file order as `(line, TestMatch)`, the line
being the one that names the test (Rust: the `fn` line after `#[test]`). The
host draws a local **Run test** code lens on each of those lines where the
language server put no lens of its own (see `spec/ide-parity`); running one
goes through the same Test panel capture as test-at-point.
`knows_tests_in(ext)` says whether either function knows a test syntax for a
file extension, so the host skips copying a buffer's text for a file in which
they would find nothing — a 100 MB log, say (T749).

## Problem matchers and next-error (T632)

Every command that runs through `App::run_command_in` — a task, a lifecycle
slot, Repeat Last Task, test-at-point, a run configuration, **Tools → Run Tests**
and a manual **Run Command** — has its output scanned for *problems* (compiler
errors, lint findings, failing tests) as it streams into the bottom dock, the
way VS Code's `problemMatcher`, Emacs's `compilation-mode` and Vim's quickfix
list do. Version-control and container commands, which run without a shell
(`run_argv`), are not scanned.

`vix_tasks::matcher` is pure: it reads output lines and returns `Problem`s
(`file` as printed, 1-based `line`, optional 1-based `column`, `Severity`
error/warning/info, a one-line `message`, and the `source` matcher). It never
touches the filesystem.

### Built-in matchers

| Name (aliases)        | Recognizes |
| --------------------- | ---------- |
| `rustc` (`cargo`)     | An `error[E…]: msg` / `warning: msg` header followed, possibly lines later, by its ` --> file:line:col` arrow (multi-line); `note:`/`help:` blocks and arrows without a pending header are ignored. A `thread '…' panicked at file:line:col:` line, its message taken from the next line (and the older `panicked at 'msg', file:line:col` form). |
| `gcc` (`clang`)       | `file:line:col: error: msg`, `fatal error:` and `warning:` (column optional). Also catches mypy's `file:line: error: msg`. Notes are ignored. |
| `tsc`                 | `file(line,col): error TS1234: msg` and the pretty `file:line:col - error TS1234: msg`. |
| `eslint`              | The default *stylish* format (a file-name line, then indented `line:col  error  msg  rule` rows — multi-line), plus the `compact` and `unix` formats. |
| `python` (`pytest`)   | A traceback: each `File "f", line N` frame, ended by the unindented `SomeError: msg` line, gives one problem at the innermost frame (multi-line); pseudo-files like `<string>` are skipped. pytest's long-format `path.py:N: SomeError` lines and `path.py:N: SomeWarning: msg` warnings (a frame line `path.py:N: in test_x` is not a problem). |
| `go`                  | `file.go:line[:col]: msg`, with the leading indentation of `go test` failure lines allowed. Stack-trace lines (`/x/y.go:12 +0x1d`) are not problems. |

Before matching, ANSI color escapes are stripped and a line is cut to its first
4,096 bytes. The same `(file, line, column, message)` is kept only once (cargo
prints a warning for every target it builds), and a run keeps at most
`MAX_PROBLEMS` (5,000) problems.

### Choosing a matcher

A `[[task]]` in `tasks.toml` may name one with `matcher`:

```toml
[[task]]
name = "lint"
command = "npx eslint src"
matcher = "eslint"
```

`MatcherSpec::parse` accepts:

- missing, empty or `"auto"` — every built-in matcher at once (the default, and
  what every command other than a `tasks.toml` task with a `matcher` uses);
- `"none"` or `"off"` — no matching;
- a built-in name or alias from the table above — only that matcher;
- anything else — a custom regular expression with the named groups `file` and
  `line` (both required), and optionally `column`, `severity` (text starting
  `err`/`fatal` is an error, `warn` a warning, anything else info; absent means
  error) and `message` (absent means the whole line). An invalid expression, or
  one missing a required group, is reported in the notification panel and the
  run falls back to `auto`.

### Paths

A problem's `file` is resolved by `matcher::resolve_path(cwd, file)` against the
**working directory of the run that printed it** (the workspace root, or a
subproject's directory for `project.subproject.*`): an absolute path is kept, a
relative one is joined to the cwd, and `.`/`..` are folded lexically. The host
falls back to the workspace root when the cwd-relative path is not a file
(cargo prints workspace-root-relative paths from a member's directory).

Matching never reads a file. A matched file is read only when the user acts —
**Go → Next/Previous Error**, `Enter` in the Problems panel, or a click in the
bottom dock — and only if it exists; the inline text below is drawn only on a
buffer that is already open. A path pointing outside the workspace (a
dependency's source, a Python standard-library frame) is listed like any other,
but nothing is opened until the user picks it.

### Results

`matcher::ProblemList` holds the last run's problems, the cwd they resolve
against, and a navigation cursor. A new scanned run clears it when it starts;
when the run ends the status line reports the count.

- **Go → Next Error** (`go.next_error`) and **Go → Previous Error**
  (`go.prev_error`) step through the list in output order across files, like
  Emacs's `next-error`, **wrapping around** at either end: the first press of
  Next visits the first problem, of Previous the last. Each opens the file at
  the problem's line and column (recorded in the jump history) and shows
  `Problem i of n` with the message in the status line; a file that does not
  exist is reported instead of opened. With no problems they report
  `status.no_task_problems`. Both belong to the `tasks` capability. The Vi
  command line's quickfix aliases run them: `:cn[ext]` is Next Error,
  `:cp` / `:cprevious` and `:cN[ext]` are Previous Error (T841).
- **`:cope[n]`** (Vi command line, T841) opens a **Task Problems** view of the
  same list, Vim's quickfix window: the static-results panel with only the
  task rows (`Enter` jumps). Unlike the Problems panel it needs no language
  server, so it works in every build; with no problems it reports
  `status.no_task_problems`.
- **The Problems panel** (`lsp.diagnostics`) lists them after the language
  servers' diagnostics as a task source: `rel:line: [severity] message
  (matcher)`; `Enter` jumps.
- **Inline**: on the active buffer, problems for its file are drawn as
  end-of-line virtual text on their own layer (`VirtualTextLayer::TaskProblems`,
  after the LSP `Diagnostics` layer), colored by severity, following the same
  `inline_diagnostics` setting (`off`, `cursor-line`, `all`).
- **The bottom dock** click jumps through `matcher::locate(line)` first — every
  built-in single-line pattern plus the rustc arrow and the Python `File "…",
  line N` frame — resolved against the last run's cwd, and falls back to the
  plain `path:line[:col]` parse. `locate` is the one `path:line` parser later
  terminal work (T666) can reuse. Property tests (`crates/vix-tasks/tests/locate_props.rs`,
  T831): a location printed in each built-in format (rustc arrow and panic,
  gcc with and without a column, both tsc forms, Go, a Python frame), with any
  file name, line and column and with or without ANSI colors, reads back from
  `locate`; `scan` with the gcc, tsc or Go built-in finds exactly its own
  one-line problems, in order, from mixed output; neither panics on arbitrary
  text.

Repeat Last Task re-runs a command with the matcher it first ran with (T817); a
command restored from the session store, where only the string is kept, runs
with `auto`.

## As implemented in Vix

`vix-tasks` is pure logic — detection, resolution, discovery, merging, and
history/test-at-point policy, over plain data (file contents, directory
listings, cursor positions) with no filesystem or process I/O of its own — so
every module is unit-tested without a live editor or project. The host
(`tui/src/app.rs`) does all I/O, prompting, running, and persistence: reading
manifests and `.vix/project.toml`, the `ProjectSlot`-addressed confirm/edit
prompt, `resolve_lifecycle`/`discovered_tasks_at`, and the session-store
read/write pair described above. The `vix-menu` crate owns the **Project**
menu structure and its `C-c p c …` chords.

This crate absorbed the earlier standalone `vix-projectile` crate; there is
no separate crate by that name.

## Run configurations (T724)

`run_config` reads `.vix/run.toml` (`[[config]]` tables: `name`, exactly one of
`command` or `compound`, optional `cwd`, `env`, `before`). `parse` validates
(`RunConfigError::{Parse, Duplicate, Invalid}`); `plan(configs, tasks, name)`
flattens a configuration into ordered stages — `before` entries first (a name
that is not a configuration may be a `tasks.toml` task, and a shared
dependency runs once), a compound's members together in one stage — and
reports `Unknown`, `Cycle` or `NotFound`. `Plan::shell_command(Shell)` renders
one line for the host's single command pipeline: stages joined by `&&`, so a
stage starts only when the one before it succeeded. On POSIX a stage's members
run as background jobs, each pid kept and waited for with `wait <pid>` (a bare
`wait` discards their statuses); a member that failed is named on stderr, which
the output dock shows, as `vix: <name> failed (<status>): <command>`, and the
stage fails when any member did. On `cmd.exe` (no job control) the members run
in order; a failed member prints `vix: <name> failed` (metacharacters in the
name become `_`) and ends the line with status 1, so the rest of its stage and
every later stage are skipped (T817). `cmd.exe` binds `&&` tighter than `||`,
so each member's `||` handler, and each stage of a longer plan, is
parenthesized: without that a member that succeeded skipped the rest of the
line and the run reported success (T979). `cwd` and `env` are applied with
quoting, and a step's `cwd` is scoped to that step (a POSIX subshell,
`pushd`/`popd` on `cmd.exe`), so later steps still start in the project
root. Acceptance (`crates/vix-tasks/tests/run_config_exec.rs`, under `sh` and
under `cmd.exe`): a first-member failure, a last-member failure and all
members succeeding — the dependent's marker, the exit status and the failed
member's name. Pure: no I/O besides
`load`. Documented in `docs/ide-parity/index.md`.

## Debug targets (T821)

The debugger's **Run → Start** picks an adapter from the active file and runs
that file. A *debug target* names what to debug instead, so a session can be
started from any file in the workspace. Targets live beside the run
configurations in `.vix/run.toml` (tracked, so a team shares them):

```toml
[[debug]]
name = "server"
adapter = "lldb"                 # a debug_adapters entry's adapter_id
before = ["build"]               # run configurations or tasks.toml tasks
program = "target/debug/server"  # relative to the project root
args = ["--port", "8080"]
cwd = "services/api"             # optional, relative to the project root
env = { RUST_LOG = "debug" }     # optional
```

`debug_target::parse` validates the `[[debug]]` tables (a non-empty `name`,
unique among the targets, a non-empty `adapter` and `program`;
`RunConfigError::{Parse, Duplicate, Invalid}`) and ignores `[[config]]`, as
`run_config::parse` ignores `[[debug]]`. `debug_target::prerequisite` plans
`before` with the run-configuration planner (`run_config::plan_before`: each
name is a configuration or a task, shared dependencies run once, `Unknown` and
`Cycle` as for `plan`). `DebugTarget::program_path` and `cwd_path` resolve
against the project root (an absolute path stays as written; no `cwd` is the
root), and `DebugTarget::launch_arguments` gives the `launch` arguments the
host merges last: `args` (an array), `cwd` and, when set, `env` (an object).

The host (`tui/src/app/debug_target.rs`):

- **Run → Debug Target…** (`run.debug_target`) lists the targets; Enter runs
  the highlighted one. With none it says so (`status.debug_target_none`). A
  `run.toml` that does not parse (an unknown field such as `adapter_id` in a
  `[[debug]]` table) is reported in Messages and, its first line, on the
  status line.
- Starting a target looks its adapter up by `adapter_id` in the
  `debug_adapters` setting, never by the active file
  (`status.debug_target_no_adapter` when no entry has that id). With a
  prerequisite it runs the plan through the task runner (output in the bottom
  dock) and starts the adapter only when the command exits 0; a failed or
  cancelled prerequisite leaves the adapter unstarted and reports
  `status.debug_target_prerequisite_failed` in the status line and Messages.
  Without one the adapter starts at once. The adapter receives `launch` with
  `program` set to `program_path` and the `launch_arguments` merged last
  (`vix_dap::Dap::start_launch_with`), and every breakpoint in the workspace,
  so a breakpoint in another package's file stops there.
- **Start or Continue** (`run.start_or_continue`, `F5` in every keymap but
  `IntelliJ`'s, where it is `Shift+F9`; palette *Debug: Start or Continue*): a paused session continues; a
  running one is left alone (`status.debug_already_running`); otherwise the
  last target started in this run of Vix starts again, else the only target,
  else the target picker when there are several, else **Run → Start** for the
  active file. `Shift+F5` (`IntelliJ`: `Ctrl+F2`) is **Run → Stop**, and
  `IntelliJ`'s `F9` is **Run → Continue**.
- **Project → Edit Run Configurations** opens the same file.
- In an untrusted remote workspace both actions wait for trust, like
  `run.start` (T714).

`debug_target::cargo_executable` reads `cargo … --message-format=json` output
and returns the last `compiler-artifact` executable; the rust-analyzer
**Debug** lens uses it (see `crates/vix-dap/spec`).

## Importing VS Code tasks and launch configurations (T821)

**Project → Import VS Code Tasks and Launch…** (`project.import_vscode`) reads
`tasks.json` and `launch.json` from the project's `.vscode` directory (JSON with comments and
trailing commas) and shows a preview before anything is written:
`vscode_import::preview` turns a documented subset of fields into
`[[config]]` and `[[debug]]` tables and lists everything it could not carry
over; `vscode_import::render` writes the TOML that Enter appends to
`.vix/run.toml` (Esc saves nothing). The combined file is parsed before it is
written, so an import never leaves a file `run.toml` cannot read.

| VS Code | Vix | Notes |
| --- | --- | --- |
| task `label` | `[[config]] name` | |
| task `type` `shell` / `process` | `command` | any other `type` is an *extension task type* (`npm`, `cargo`, `typescript`, …): skipped and listed |
| task `command` + `args` | `command` | each argument quoted as one POSIX word when it needs it |
| task `options.cwd` / `options.env` | `cwd` / `env` | |
| task `dependsOn` (string or list) | `before`, or `compound` for a task with no `command` | a dependency that is not imported is dropped and listed |
| launch `name` | `[[debug]] name` | |
| launch `type` | `adapter` | `python` becomes `debugpy`; a type with no `debug_adapters` entry is listed |
| launch `request` `launch` | | `attach` configurations are skipped and listed |
| launch `program`, `args`, `cwd`, `env` | the same | no `program` (for example a `module` or `cargo` launch): skipped and listed |
| launch `preLaunchTask` | `before` | |

`${workspaceFolder}` (and the older `${workspaceRoot}`) is resolved: a
leading `${workspaceFolder}/` is dropped (paths are relative to the project
root anyway) and a bare one becomes `.`. Every other variable (`${file}`,
`${env:NAME}`, `${input:…}`, …) is an *unresolved variable*: the entry is
imported with the text as written and the preview lists it. Any other field
(`problemMatcher`, `group`, `presentation`, `console`, `stopOnEntry`,
per-platform `windows`/`osx`/`linux` blocks, `compounds`, `inputs`, …) is an
*unsupported field*: ignored and listed. A name already in `run.toml` (or
repeated in the source) is skipped and listed.

Each field above is a row of the [VS Code migration ledger](../../../spec/vscode-migration/index.md)
(T890), with its status and the test that proves it.

Workspace trust: in a remote workspace the action waits for trust (T714). A
local workspace whose trust was declined shows the preview but refuses to save
(`msg.vscode_import_untrusted`): importing makes the repository's commands one
key away.

## Dependency view (T939)

**Project → Dependencies…** (`project.dependencies`, palette **Project:
Dependencies**) lists the dependencies the workspace declares, read-only, in
the shared pick-one overlay: one row per declaration with its name, the
requirement as written, where it comes from when not a registry (`path …`,
`git …`, `workspace`, `package <real name>` for a renamed crate), the
Cargo features or Python extras asked for, *optional* when declared so, the
version the lock file pins (or *not locked*), then the section and the
manifest's `path:line`. Enter (or a click) opens the manifest at the line
that declares it; Esc closes. A project with no manifest at its root says
so (`status.dependencies_none`) and opens nothing.

| Ecosystem | Manifests read | Sections | Lock file |
| --- | --- | --- | --- |
| Cargo | the root `Cargo.toml` and each `[workspace] members` entry (`*`, `?` and `**` globs, less `exclude`) | `dependencies`, `dev-dependencies`, `build-dependencies`, each also under `target.<cfg>`; `workspace.dependencies` | `Cargo.lock` (several versions of one crate are all shown) |
| npm | the root `package.json` and its `workspaces` packages (or `pnpm-workspace.yaml`'s `packages`, `!` excluding) | `dependencies`, `devDependencies`, `peerDependencies`, `optionalDependencies` | `package-lock.json` (v1 to v3, a package's nested install first), else `pnpm-lock.yaml` (format 5 to 9, the peer suffix dropped) |
| Python | the root `pyproject.toml` | PEP 621 `project.dependencies` and `project.optional-dependencies`, PEP 735 `dependency-groups`, Poetry `tool.poetry.dependencies`, `dev-dependencies` and `group.<name>.dependencies` (not `python`, the interpreter) | `uv.lock`, else `poetry.lock`, names compared as PEP 503 normalizes them |
| Go | the root `go.mod` | `require`, single-line and block, `// indirect` ones as `require (indirect)` | `go.sum`: the required version when listed, else the last one listed |

A member with `workspace = true` shows the workspace's requirement. A
manifest or lock file that does not parse contributes nothing rather than an
error. Rows are in manifest order (Cargo, npm, Python, Go; root first, then
members by path) and by line within a manifest.

**No network.** Versions come only from lock files already on disk; the view
never asks a registry what is newer and never runs a package manager, so it
adds no site to `tui/tests/network_sites.rs` (T891) or
`tui/tests/spawn_sites.rs`. Adding or updating a dependency is an edit of the
manifest the view opens. Because it runs nothing, the action is core in every
build, not part of the `tasks` capability (`Capability::for_action` in
`tui/src/capability.rs`).
Files are read through the workspace authority, so it works in a remote
workspace too; member globs are matched against the file index, which honors
`.gitignore`.

Code: `crates/vix-tasks/src/deps.rs::scan` (with `parse_cargo_manifest`,
`parse_package_json`, `parse_pyproject`, `parse_go_mod`, `expand_members`),
`tui/src/app/dependencies.rs::open_dependency_view` and the
`ChoicePurpose::Dependencies` arm of the overlay in `tui/src/app/ide_parity.rs`.
Tests: `crates/vix-tasks/src/deps.rs::cargo_sections_members_and_lock_versions`,
`crates/vix-tasks/src/deps.rs::package_json_sections_workspaces_and_package_lock`,
`crates/vix-tasks/src/deps.rs::pnpm_lock_and_workspace_yaml`,
`crates/vix-tasks/src/deps.rs::pyproject_pep621_pep735_poetry_and_locks`,
`crates/vix-tasks/src/deps.rs::go_mod_requires_and_go_sum`,
`crates/vix-tasks/src/deps.rs::member_globs`, and in the App
`ide_parity::the_dependency_view_lists_manifests_with_locked_versions_and_opens_the_declaring_line`.

## CMake projects (T799)

A workspace whose root holds `CMakeLists.txt` is a CMake project. **Project →
CMake** (`project.cmake.*`) chooses what to configure, build and launch, and
the lifecycle slots (`project.configure` … `project.run`, so the `C-c p c …`
chords and Repeat Last Task) resolve to the CMake commands for those choices.
`vix_tasks::cmake` holds the logic; it starts no process. Every command runs
through `App::run_command`, so output, cancel, the problem matchers (`gcc`
covers GCC and Clang diagnostics, giving Next Error and the Problems panel)
and the notification behave as for any task.

| Item                       | Action                                | Does |
| -------------------------- | ------------------------------------- | ---- |
| Select Configure Preset…   | `project.cmake.select_preset`         | Picker: a "no preset" row, then the visible configure presets |
| Select Build Type…         | `project.cmake.select_build_type`     | Picker: `Debug`, `Release`, `RelWithDebInfo`, `MinSizeRel` |
| Configure                  | `project.cmake.configure`             | Write the File API queries, then configure |
| Select Build Target…       | `project.cmake.select_build_target`   | Picker: `all`, then every buildable target with its type |
| Select Launch Target…      | `project.cmake.select_launch_target`  | Picker: the executable targets |
| Build / Clean / Install    | `project.cmake.build` / `clean` / `install` | `cmake --build` (the build target), `--target clean`, `cmake --install` |
| Test                       | `project.cmake.test`                  | `ctest --test-dir B --output-on-failure` |
| Run Test…                  | `project.cmake.select_test`           | Picker over the CTest tests; runs the chosen one (`-R ^name$`) |
| Test at Point              | `project.cmake.test_at_point`         | Runs the C/C++ test case at the cursor through `ctest -R` |
| Run                        | `project.cmake.run`                   | Build the launch target, then start it |
| Debug                      | `project.cmake.debug`                 | Build the launch target, then start it under the debugger |
| Edit CMake Settings        | `project.cmake.edit_settings`         | Open `.vix/project.toml`, adding a commented `[cmake]` starter |

Outside a CMake project every item but Edit CMake Settings only reports
`status.cmake_not_project`. In an untrusted remote workspace the items that
run something wait for trust, like the other project commands.

### Presets and configure

`presets_from` reads `CMakePresets.json` and `CMakeUserPresets.json` (the
files `cmake --list-presets` lists; Vix reads them rather than running CMake
to list them): every visible configure preset, project file first, with
`inherits` applied (a string or a list; earlier parents win; an unknown or
circular parent is `CmakeError::Inherits`), `hidden` presets used only as
parents, and `binaryDir`'s `${sourceDir}`, `${sourceParentDir}`,
`${sourceDirName}`, `${presetName}`, `${generator}`, `${dollar}` and
`${pathListSep}` expanded (`$env{…}` is left to CMake). `include` is not
followed. Malformed JSON is `CmakeError::Presets`, reported once, and the
pickers then offer only "no preset".

Configure is `cmake --preset P` (plus `-B build` when no preset in the chain
sets `binaryDir`), or without a preset `cmake -S . -B DIR`, `DIR` being the
`build_dir` setting or `build`. It always passes
`-DCMAKE_EXPORT_COMPILE_COMMANDS=ON`, and `-DCMAKE_BUILD_TYPE=T` for the
chosen build type (without a preset and with no choice, `Debug`; with a
preset and no choice, the preset's own). The build type also reaches
`--config` / `-C` for multi-config generators.

### Settings (`[cmake]` in `.vix/project.toml`)

```toml
[cmake]
preset = "dev"          # absent: no preset (cmake -S . -B <build_dir>)
build_type = "Debug"
build_dir = "build"     # only without a preset
jobs = 8                # cmake --build -j 8 (absent: -j, the native default)

[cmake.targets.dev]     # per preset; "no-preset" without one
build = "core"          # absent: all
launch = "app"

[cmake.launch.app]      # per launch target
args = ["--verbose"]
cwd = "data"            # relative to the workspace root; absent: the root
env = { APP_LOG = "debug" }
```

Choosing in a picker writes this table (`save_settings`) and refreshes the
status-bar segment `CMake <preset/type or build dir> · <build target> ▸
<launch target>` (`ui.cmake_indicator`), shown in a CMake workspace from
startup. A project file that does not parse is never overwritten
(`CmakeError::ProjectFile`, reported). A chosen preset that no longer exists
counts as no preset.

### Targets from the File API

Configure first writes the stateless queries `<build>/.cmake/api/v1/query/
codemodel-v2` and `cache-v2` (empty files), so CMake writes their replies.
`load_reply` reads the newest `reply/index-*.json` (the greatest name; CMake
names them by time), the code model's targets for the chosen build type's
configuration (or the first), each target's `type` (`TargetKind`:
executable, the five library kinds, utility), `sources` and `artifacts`
(relative ones joined to the build directory), and the cache entries. A reply
names files in its own directory only; a name with a path separator or `..`
is refused. With no reply yet the target pickers say to configure first
(`status.cmake_configure_first`). Target lists never come from scraping
`--target help`.

The build-target picker offers `all` (no `--target`, so every generator builds
its default) and every target but `INTERFACE_LIBRARY` ones, by name; the
launch-target picker offers the executables. The launch target's program is
its first artifact.

### Lifecycle slots

In a CMake workspace root, `Resolved::lifecycle` replaces the slots it defines
before the `.vix/project.toml` override and the command cache apply: configure
as above, compile `cmake --build B [--target T] -j`, test `ctest`, install
`cmake --install B`, package `cpack --config B/CPackConfig.cmake`, and run
(only with a launch target whose artifact the reply lists) the Run command
below. `project.configure` writes the File API queries when its prompt opens.
A CMake *subproject* keeps the static `cmake` project-type defaults
(`cmake -S . -B build` …), run in its own directory.

### Tests

`list_tests` reads the generated `CTestTestfile.cmake` tree (following
`subdirs(…)` and `include(…)`, so `gtest_discover_tests` results appear once
the tests are built), at most 512 files, without running `ctest -N`;
`…_NOT_BUILT` placeholders are skipped. Test at Point (`test_name_at`, the
same upward line scan as [Test at point](#test-at-point)) recognizes
GoogleTest `TEST`/`TEST_F`/`TEST_P`/`TYPED_TEST`(`_P`) as `Suite.Name`
(regex `Suite\.Name(/[0-9]+)?$`, so a parameterized `Prefix/Suite.Name/N`
matches), Catch2/doctest `TEST_CASE("…")`, `TEST_CASE_METHOD(F, "…")` and
`SCENARIO("…")` (as `Scenario: …`), and Boost.Test `BOOST_AUTO_TEST_CASE`,
`BOOST_FIXTURE_TEST_CASE` and `BOOST_DATA_TEST_CASE`, anchored `^name$`. It
selects the name the CMake discovery helpers register; a test added by hand
under another name is not found that way (Run Test… still lists it).

### Run and debug

**Run** is one `&&`-chained line: build the launch target, `cd` to its
working directory, apply its environment (`env K=V` on POSIX, `set` on
`cmd.exe`), then start the artifact with its arguments, each quoted as one
word. **Decision:** it runs in the bottom dock through the task runner, like
every other project command (output, cancel, problem matching), not in the
integrated terminal, so it works in builds without the `terminal` feature; a
program that reads standard input belongs in a terminal of its own.

**Debug** runs the build as a task and, when it exits 0, starts the debug
adapter configured for C/C++ (the first `debug_adapters` entry handling
`cpp`, `c`, `cc` or `cxx`) with `launch` arguments `program` (the artifact),
`args` (an array), `cwd` and `env` (an object), through
`vix_dap::Dap::start_launch_with`; with no such adapter it reports
`status.debug_no_adapter`. A failed or cancelled build starts nothing.

### Language server

Configure always exports `compile_commands.json`. The built-in `clangd`
(`crates/vix-lsp` defaults) gets `--compile-commands-dir=<build>` for the
resolved build directory when the workspace root is a CMake project
(`App::builtin_lsp_servers`); a `clangd` the user configured in
`lsp_servers` is left as written. The argument is fixed when the server
starts, so after changing the preset restart the language server.

### Tests of this feature

`crates/vix-tasks/src/cmake/tests.rs` (parsers, settings round trip,
commands, test at point, a never-panics property test);
`crates/vix-tasks/tests/cmake_stub.rs` (a stub `cmake` script that answers
the File API queries, so presets, configure, target listing, test listing and
selection are tested without CMake; and an opt-in run against a real
`cmake` that returns early when it is not on `PATH`);
`tui/tests/integration/cmake.rs` (the pickers, persistence, status segment,
lifecycle resolution, Run, Test at Point and clangd through the real `App`).

Code: `vix_tasks::cmake`, `tui/src/app/cmake.rs` (`App::run_cmake_action`),
`App::resolve_lifecycle`, `ChoicePurpose::Cmake`.

## Language smoke (T903)

Each app of the demo workspace (`tui/examples/demo-workspace/{rust,py,go,c,ts}-app`)
carries a `tasks.toml` (`run`, `test`, and `build` where there is one) and,
where a pinned adapter can debug it, a `.vix/run.toml` debug target whose
`before` is the `build` task. The ignored language smoke runs the `run` task
from **Tools → Tasks…**, the tests through the Test panel and the debug
target from **Run → Debug Target…** against the real toolchains, and checks
the output, the rows and the stops (see [`crates/vix-dap/spec`](../../vix-dap/spec/index.md)
"Real-adapter smoke (T903)"; `scripts/language-smoke --debug`).

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-3**: a task problem opens its file at the reported line and column, in the tab that already holds it with unsaved edits: `acceptance_task_problem_opens_the_open_unsaved_tab_at_its_line`.
- **AT-7**: a failed test row leads by keyboard to its source line, its raw output and a rerun of only that case: `test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Discovery scans, matcher stepping and test-at-point lookups use `get`, `windows`, `floor_char_boundary` and `checked_*`. **Declared (DISCOVERY-F1):** a stray Ruby `end` with nothing open leaves the block depth at 0; a configuration with no command is the empty command; brace depth that would overflow `i64` stays at its extreme (deeper than any real file).
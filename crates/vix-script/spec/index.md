# Scripting

Rhai-based user scripting: load, sandbox, and run scripts against the active
buffer. Vix is compiled-in only today — every command is Rust shipped in the
binary. `vix-script` is the escape hatch: a user (or a project) can drop a small
[Rhai](https://rhai.rs/) script on disk and get a new palette command, a new
keybinding, or a one-off buffer transform, without a rebuild.

**Status**: the engine core (T102) and host wiring (T103) are both implemented.
Scripts under `Settings::scripts_dir()` and `<App::root>/.vix/scripts/` load
at startup and on `script.reload`; registered commands are namespaced into
the command palette and Tools → Scripts → Run… lists them all; `prompt` opens
a real single-line prompt (`PromptKind::Script`) and answering it re-invokes
`on_submit`; `message`/`error` go to the message drawer; errors at load or
invocation are reported, never a panic. T104 (script keybindings — wiring
`bind_key`'s results into the real keymap) is now done too, via the
`vix-keybindings` override layer (`crates/vix-keybindings/spec/index.md`,
epic complete as of T104j) — a script's `bind_key` request actually fires
through `App::on_key` now, resolved against `keybindings.toml` and every
other script's requests together, with the conflict-handling contract
below finally enforced for real. T105 (sample scripts + docs) is done too:
sample scripts in `tui/examples/scripts/` and the guide in
`docs/scripting/index.md`.

## Why Rhai

- **Pure Rust, no `unsafe`** — fits `#![forbid(unsafe_code)]` at every crate
  root in this workspace without an exception.
- **Embeds without an async runtime or a subprocess** — a script runs
  in-process, synchronously, inside the same single-threaded event loop as
  everything else `App::on_key` dispatches. No new concurrency model to
  reason about.
- **Closed by default** — Rhai's standard library has no file, network, or
  process API. A script's *only* capabilities are the Rust functions this
  crate registers (§ Execution model, "Sandboxing"); there is nothing to
  explicitly disable, because nothing unregistered exists to call. One real
  exception, found by a T134 audit and now fixed rather than just
  documented as a gap: `import` is a *language-level* statement, not a
  registered function, and `Engine::new()`'s default module resolver could
  load and run a second `.rhai` file from disk that the user never
  reviewed — closed by installing a `DummyModuleResolver` (§ Execution
  model, "Sandboxing").
- **Familiar syntax** — C-like expressions, `fn`, `let`; closer to Rust than
  Lua, without asking a scripter to learn a new language family.

## Script discovery

Two locations, both non-recursive, both `*.rhai` only:

| Scope | Path | Resolved by |
| ----- | ---- | ----------- |
| Global | `<config dir>/scripts/*.rhai` | a new `Settings::scripts_dir()`, the same `confy`-config-dir-relative pattern as `Settings::themes_dir()`/`macros_path()` |
| Project | `<root>/.vix/scripts/*.rhai` | `App::root`, the same `<root>/.vix/…` pattern `vix-tasks` already uses for `.vix/project.toml` and the `.vix/tasks.toml` fallback — no upward parent-directory search |

Both directories are optional; a missing one is not an error, just nothing
to load from there. A third source, installed **plugins** (enabled ones
only, `<config dir>/scripts/<name>/*.rhai`), is described in § Plugins.

**Load timing**: all scripts under both paths load once at startup (after
`App::new`, before the first frame — mirrors how `vix-tasks` loads project
tasks). `script.reload` (Tools → Scripts → Reload) re-scans both directories
without restarting: every currently-registered command and binding is
dropped and discovery runs again from scratch, so a script that was deleted
or renamed doesn't leave a stale command behind.

**Project scripts require workspace trust (T132).** Global scripts always
load — the user put them directly under `Settings::scripts_dir()`, not some
repo's own author. A workspace's `.vix/scripts/` scripts are different:
cloning an untrusted repo and opening it in Vix would otherwise run its
scripts silently at startup (sandboxed — no file/network access — but still
able to read/rewrite the open buffer, spam messages, or plant a fake
`prompt()` on first open). The first time a workspace with at least one
project script is opened, `App` shows a one-time trust prompt ("Trust this
workspace and run them?") before loading them; the answer is persisted per
workspace root in the session store (`vix_session::WorkspaceSession::
scripts_trusted: Option<bool>` — `None` not yet asked, mirroring VS Code's
Workspace Trust model but binary rather than a "restricted mode"). A
decline isn't a permanent lockout: `script.reload` re-checks trust every
time, so a user who changes their mind can just reload to be asked again.
Only an explicit `y` trusts; `n`/`Esc` decline; Enter and every other key
are ignored. Because the prompt opens at startup or on reload, keys arriving
within 250 ms of it opening (`SCRIPT_TRUST_KEY_GUARD`) are dropped as well
(T655), so a key typed ahead of the prompt can never answer it.
The keymap's quit chord (a key bound alone to `file.quit`: `Ctrl+Q` in the
Apple, VS Code, Zed, Fresh and ttt keymaps) quits from the prompt without
answering it (T932): no decision is recorded, so nothing is trusted and the
question comes back on the next launch; the unsaved-changes question still
runs first. Quitting approves nothing, so the 250 ms guard does not apply to it
(`t932_welcome_quit::the_trust_question_quits_on_ctrl_q_without_answering`).
The same prompt and decision also gate a workspace's `.vix/settings.toml`
(T627, `crates/vix-settings/spec`), so the prompt lives in
`tui/src/app/trust.rs` and exists in every build, `script` capability or not.
This crate's own `discover`/`load_all` know nothing about trust at all —
gating which directories get passed in is host wiring (`App::load_scripts`),
the same "resolving real paths is the host's job" split this section
already draws for `Settings::scripts_dir()`/`<App::root>/.vix/scripts`.

**Name collisions**: a script is identified by its file stem (`foo.rhai` →
`foo`). If a project script and a global script share a stem, the project
one shadows the global one entirely — the global script does not load, not
"loads but its commands lose ties." This matches "project settings win over
global ones" elsewhere (`.editorconfig`, `.vix/project.toml`).

## Execution model

A script's top level runs once, at load time, and should do nothing but
call `register_command`/`bind_key` — the registration functions below. The
*handler* functions it registers run later, once per invocation (a palette
pick, a bound key), each a fresh, independent call into the script's Rhai
scope. There is no `await`, no coroutine, no way for a handler to suspend
mid-run and resume later: a handler either finishes synchronously within
its one host call, or (§ Prompting for input) ends by requesting a prompt
and is *re-invoked* — a new call, not a resumed one — as a different named
function when the user answers it.

**Sandboxing**: closed by default (§ Why Rhai). Nothing here needs an
explicit permission system for v1 — a script cannot read a file, open a
socket, or spawn a process, because no Rhai-visible function does any of
those things. If a later version wants to grant one of those deliberately
(e.g. an opt-in `read_file` for a project script that ships its own data),
that is a new, separately-specified capability, not a relaxation of this
default.

`Runtime::new` also installs a `rhai::module_resolvers::DummyModuleResolver`,
so `import` always fails — verified empirically (a T134 audit, 2026-09-16):
before this, `Engine::new()`'s default `FileModuleResolver` let `import
"some_file";` load and execute a real `.rhai` file resolved against the
process's *current working directory*, printing a value that file defined.
That mattered specifically because of the workspace-trust model (T132): the
trust prompt shows the user one script file and asks them to trust *it* —
`import` would have let that one reviewed file silently pull in and run a
second file the user never saw at all. `eval` is deliberately left enabled:
it only runs more Rhai code inside the same `Engine`, so it reaches nothing
`import` or a direct call couldn't already — see
`crates/vix-script/tests/sandbox.rs` for the regression tests proving both
(`import` refused unconditionally; `eval` still can't reach an unregistered
function).

**Resource limits**: the `Engine` sets Rhai's built-in caps before running
any script — a maximum operation count per invocation (so an infinite loop
is caught deterministically, without a wall-clock timer or a second
thread), plus caps on expression depth, string size, and array/map size.
Hitting a cap ends the script the same way any other runtime error does
(§ Error handling) — Rhai's own error message names which limit was hit.
As implemented (T102): 10,000,000 operations, expression/statement depth 64,
1,000,000-character strings, 100,000-element arrays/maps — generous enough
that no reasonable script should ever notice them; revisit if one does.

## API v1

Every function below is a **Rhai-visible native function** this crate
registers on the `Engine`, called *from* script code. Buffer/selection
functions use **character offsets**, matching `vix-find-panel`'s convention
("operate on `&str` with character offsets") — not bytes, not `(line, col)`.

### Registering commands

```rhai
register_command("uppercase_selection", "Uppercase Selection", "on_uppercase");

fn on_uppercase() {
    set_selection_text(selection_text().to_upper());
}
```

- `register_command(id, label, handler)` — `id` is this script's own
  identifier for the command (unique within the script, not globally);
  `label` is the palette entry text, shown **verbatim** — script-authored
  text is not routed through the host's `t!`/`locales/`, the same as a saved
  macro's name or a file name isn't (a plugin translates its own labels by
  passing `tr("key")` here, § Translations); `handler` names a `fn` in the same
  script, called with no arguments when the command runs.
- The palette entry itself is namespaced `script:<script-stem>:<id>` — as
  implemented (T103), `App::run_action` dispatches any `script:`-prefixed
  action to the matching script's handler; the id is also what
  `App::command_recents` persists, so it survives a session restart and
  keeps ranking that command by recency even after a `script.reload`.
  Every loaded command is also listed by Tools → Scripts → Run… — a chooser
  overlay, not a per-command menu item: `vix-menu`'s submenu lists are fixed
  at compile time, so a runtime-sized, ever-changing command list lives in
  a chooser instead (`App::script_chooser`), the same shape `tools.tasks`/
  `Edit → Play Saved Macro…` already use for *their* dynamic lists. The
  Tools → Scripts menu itself stays exactly two static leaves, `Run…`
  (`script.run`, opens that chooser) and `Reload` (`script.reload`).

### Key bindings

- `bind_key(key_token, command_id)` — binds a key to a command this same
  script already registered. `key_token` reuses `vix-macros`' token
  grammar exactly (`C-`/`A-`/`S-` modifier prefixes, e.g. `C-c`, `S-Tab`,
  `Enter`, `a`) rather than inventing a second one — as implemented (T102),
  the token is validated with `vix_macros::decode_key` at registration
  time, so a malformed token (typo'd modifier, unknown key name) is a load
  error (§ Error handling) naming the bad token, not a binding that's
  silently recorded and never fires.
- Conflict handling — **done, T104j**: every loaded script's `bindings`
  feed `App::resolve_key_overrides` (`crates/vix-keybindings/src/
  overrides.rs`'s `resolve`) alongside `keybindings.toml`'s persisted
  overrides, in one combined batch. The contract fixed here holds for
  real now: a conflicting `bind_key` is **reported, never silently
  clobbered** — two requests (from any mix of scripts and/or the user's
  `keybindings.toml`) claiming the same token are **both rejected**, with
  an error naming the token and every source; a script's binding that
  simply claims a token a *built-in* keymap binding already owns is not a
  conflict — the script wins outright, same as a user override — but is
  reported once, informationally, so the built-in's silence isn't a
  surprise. Either way, a script cannot silently steal a key the built-in
  keymap or another script already owns.

### Buffer & selection

| Function | Effect |
| -------- | ------ |
| `buffer_text() -> String` | whole active-buffer text |
| `set_buffer_text(text)` | replace the whole buffer |
| `selection_text() -> String` | selected text, or `""` if there is no selection |
| `set_selection_text(text)` | replace the selection; with no selection, insert at the cursor |
| `current_line() -> String` | the line the cursor is on |
| `cursor_offset() -> int` | cursor position, as a character offset |
| `set_cursor_offset(n)` | move the cursor to character offset `n`; `n` outside `0..=len` is a script error naming the figure and range, never moved to the nearest end |

These are the whole surface for v1 — enough for a script to read text,
transform it in Rhai, and write it back, which is what "run textops-style
transforms" (plan.md) means here: a script *implements* its own transform
out of these primitives, rather than this crate exposing vix's internal
`vix-textops` functions as a second, parallel API.

**As wired (T103)**: `set_buffer_text` calls `Editor::set_content` (one undo
step); `set_selection_text` calls `Editor::paste_text`, the same path a real
paste uses — it replaces the selection if there is one, else inserts at the
cursor, matching this table's "with no selection, insert at the cursor"
exactly, and stays one undo step either way. Both are blocked on a
read-only buffer (reported via the message drawer, § below); a bare
`set_cursor_offset` with no text change still moves the cursor even then —
moving the cursor isn't an edit. With no active tab (or an image tab, which
has no text buffer), every getter returns empty/zero and every setter is a
no-op; `message`/`error`/`prompt` still apply regardless.

### Prompting for input

```rhai
register_command("rename_word", "Rename Word Under Cursor", "on_rename");

fn on_rename() {
    prompt("New name:", "on_rename_answer");
}

fn on_rename_answer(answer) {
    // ... use `answer` ...
}
```

- `prompt(message, on_submit)` — opens a single-line input prompt showing
  `message`. Enter calls the script's `on_submit` function (named, like a
  handler) with the entered text as its one argument — a **new** call, not
  a resumed `on_rename`; whatever `on_rename` needs after the answer has to
  live in script-global state or be re-derived, since Rhai state is not
  captured across the two calls beyond the script's own global scope. Esc
  cancels — `on_submit` is not called at all. As implemented (T103), this is
  a real `App::prompt` (`PromptKind::Script`) — the same single-line prompt
  overlay every other host-driven prompt uses — showing `message` as its
  title verbatim; `App::pending_script_prompt` carries which script and
  which `on_submit` to re-invoke, and is cleared on both submit and Esc.
- No richer prompt shapes (multi-field, a chooser list, a `y/n/!/q`
  step-through) in v1 — this is deliberately the same shape as a saved
  macro's rename prompt, not a UI toolkit.

### Messages

- `message(text)` — informational, non-blocking, goes to the message
  drawer.
- `error(text)` — same drawer, error styling. Still just a message: raising
  it does not stop the script, and it never reaches the host as a panic.

### Clock

- `now() -> String` — the system's local date, `YYYY-MM-DD` (`jiff::Zoned::
  now()`, `strftime("%Y-%m-%d")`). Added in **T105**: v1 originally had no
  clock function at all, and a sample script (a timestamp signature)
  needed one to genuinely auto-timestamp anything rather than asking the
  user to type today's date by hand. Deliberately just the date, not a
  full timestamp with time-of-day or time zone — the smallest addition
  that unblocks the sample; a script wanting more precision has no way to
  get it in v1, same "cut line, not an oversight" reasoning as everything
  in § "What's deliberately not in v1".

### Translations (T735)

A plugin ships its own strings per locale, so its commands appear in the
user's language (Fresh's plugins can):

```rhai
register_command("upper", tr("cmd.upper"), "on_upper");
fn on_upper() { message(tr("msg.done", #{ count: 3 })); }
```

- `tr(key) -> String` — the script's string for `key` in the active locale.
- `tr(key, args) -> String` — the same, then each `%{name}` replaced by
  `args.name` (a Rhai map; values rendered with `to_string`) — the host's
  own `t!` placeholder syntax. A placeholder with no argument stays as
  written.
- `locale() -> String` — the active locale code (`en` until the host sets
  one).

**Where the strings live**: `<plugin>/locales/<code>.toml`, one file per
locale, shared by every script of that plugin. String values only; nested
tables flatten into dotted keys (`[cmd] upper = "…"` is `cmd.upper`), the
key shape of the host's own `locales/*.yml`. A file stem must be a locale
code (1–35 ASCII letters, digits, `-`, `_`, starting with a letter). Only
regular files directly in `locales/` are read; symlinks and
subdirectories are skipped, the same rule as discovery. A file over 1 MiB,
one that doesn't parse, or one with a non-string value is skipped whole and
reported as a load error under the plugin's name (`locales/<file>: …`) —
the plugin's scripts still load, with whatever other locales parsed. Loose
global and project scripts have no catalog: their `tr` returns the key.

**Same lookup as `t!`**: the active locale, then each tag truncation
(`pt-BR` → `pt`), then `en`. A key no table has returns the key itself
(not `t!`'s `<locale>.<key>` placeholder), so an untranslated string is
still readable. The catalog is the plugin's own, not the host's table
`t!` reads: merging script keys into that global table would let a plugin
override Vix's own strings, and one plugin another's. Each `LoadedScript`
keeps an `Arc<Catalog>`; `Runtime::invoke` and `Runtime::load_with_catalog`
point `tr` at it before running, so one plugin never reads another's
strings.

**Locale**: the host calls `Runtime::set_locale(rust_i18n::locale())` before
each load (`App::load_scripts`), and changing the UI language (View →
Locale, or a settings file that changes `locale`) reloads the loaded
scripts (`App::relocalize_scripts`) so labels built by `tr` at load time
follow it.

**No new capability.** `tr` and `locale` read only strings the host loaded
from the plugin's own directory before the script ran; a script cannot name
a file, so the sandbox (§ Execution model) is unchanged. The catalog files
are data: discovery is non-recursive, so `locales/` is never searched for
`.rhai`, and nothing in it is compiled. They are inside `<name>/`, so they
are covered by the plugin's trust digest (§ Plugins, "Trust") — editing a
translation after enabling disables the plugin like editing code.

## Error handling

Two moments, two different failure shapes, neither ever reaches the host as
a Rust panic — a script is third-party input the same way a `.vcf` a user
opened is, and "never crash" is the literal bar (tasks.md T101):

- **At load** (startup or `script.reload`): a `.rhai` file that fails to
  parse, or whose top level errors while registering commands, is skipped —
  its file name and the Rhai error go to the message drawer, and every
  *other* script still loads normally. One broken script does not take
  scripting down.
- **At invocation** (a handler runs): a runtime error — a Rhai type error,
  an unhandled exception the script raised, a resource limit hit — aborts
  just that call. The error (script stem plus the Rhai message, which
  itself typically names the failing function) goes to the message drawer.
  **This is not transactional**: whatever
  buffer mutations the handler already made before the error stay made:
  Rhai has no rollback, and this crate does not add one for v1. A script
  that must leave the buffer consistent on failure needs to structure its
  own logic that way (compute the new text fully before calling
  `set_buffer_text`/`set_selection_text`, rather than mutating
  incrementally) — worth saying explicitly in the T105 sample-script docs,
  not just here.

## Plugins (T637)

A **plugin** is a git repository of Rhai scripts, installed with one
command instead of copied by hand. It adds no capability: a plugin's
scripts run in exactly the sandbox above (same registered functions, same
`DummyModuleResolver`, same resource limits). Installing a plugin only
decides *where the files come from* and *whether they load*.

### Commands

| Command | Effect |
| ------- | ------ |
| `vix --plugin install <git-url>[@rev]` | clone into `<scripts dir>/<name>/`, check out `rev` (a branch, tag or commit; default: the remote's default branch), pin the resulting commit in `plugins.lock`. The plugin starts **disabled**. |
| `vix --plugin list` | print every plugin in `plugins.lock`: name, state, short commit, URL |
| `vix --plugin update [name]` | fetch and move one plugin (or every plugin) to the newest commit of its `rev` (or of the remote's default branch), re-pinning the lock |
| `vix --plugin remove <name>` | delete `<scripts dir>/<name>/` and its lock entry, trust record included |

Each prints a short report and exits without starting the editor, the same
shape as `--doctor`/`--export-settings`. Inside Vix, **Vix → Plugins…**
(`script.plugins`) opens a chooser listing every installed plugin with its
state; Enter enables a disabled (or changed) plugin and disables an enabled
one, then reloads scripts. The `script.` prefix puts the action under the
`script` capability, so a build without scripting hides it.

`<name>` is the URL's last path segment with any `.git` suffix removed
(`https://example.com/me/vix-case.git` → `vix-case`): ASCII letters,
digits, `.`, `_` and `-`, at most 64 characters, not starting with `.` or
`-`. A URL or rev that starts with `-` (option-shaped) is refused before
`git` runs. `rev` is the text after the last `@` that comes after the last
`/` and `:` — so `git@host:me/repo.git` has no rev, and
`file:///srv/repo.git@v1` has rev `v1`.

### Layout

```text
<config dir>/
  plugins.lock                 # TOML, one [[plugin]] table per plugin
  scripts/                     # Settings::scripts_dir()
    loose.rhai                 # a global script, as before
    <name>/                    # one installed plugin (a git checkout, detached HEAD)
      *.rhai                   # its scripts: top level only, non-recursive
      locales/<code>.toml      # its translations (T735): data, never code
      ...                      # anything else is ignored by discovery
```

A plugin's scripts load with stem `<name>/<file stem>` (`vix-case/upper.rhai`
→ `vix-case/upper`), so its palette ids are `script:vix-case/upper:<id>` and
can never collide with a global or project script (those stems have no
`/`). Only regular files at the plugin's top level load; a subdirectory, a
symlink, or a non-`.rhai` file does not — the same rule as the global
directory. Plugin data lives in subdirectories of `<name>/`, which
discovery never reads as code: today that is `locales/` (T735, § API v1
"Translations").

### `plugins.lock`

```toml
[[plugin]]
name = "vix-case"
url = "https://example.com/me/vix-case.git"
rev = "v1"                     # omitted when none was given
commit = "3f1c…"               # the full commit checked out
trusted = "9a0e…"              # SHA-256 of the trusted code; omitted while disabled
```

A missing file is an empty lock. An unreadable or malformed one is reported
and loads no plugin. It is written to a temporary file and renamed, so a
crash mid-write never leaves a half-written lock.

### Trust

A plugin loads only when its entry's `trusted` digest equals the digest of
its directory **now**: SHA-256 over every file and symlink under
`<name>/` (`.git` excluded), each recorded with its relative path, sorted.
Enabling records the current digest; disabling removes it. Three rules
follow, each a bug another editor's plugin manager shipped (ttt #992,
#961/#1009, #936):

- **An update that changes the code does not inherit trust.** `update`
  recomputes the digest after checkout and clears `trusted` when it
  differs, so the plugin comes back disabled. Because the check runs at
  every load against the live files, a local edit after enabling disables
  it too (state *changed*) until the user enables it again. An update that
  leaves every file identical keeps its trust.
- **Remove and disable drop the trust record.** It lives in the lock entry
  itself; `remove` deletes the entry, `disable` clears the field. Nothing
  is kept elsewhere, so reinstalling the same URL starts disabled.
- **Symlinks cannot escape.** After every clone or update, each symlink
  under `<name>/` must resolve (following any chain) to a path inside
  `<name>/`. A link that points outside — or doesn't resolve — fails
  `install` (the clone is deleted, nothing is locked) and fails `update`
  (the previous commit is checked out again). Discovery never follows a
  symlinked `.rhai` file either, as a second line.

The boundary is the plugin's own directory, stricter than the scripts
directory: one plugin cannot link into another's files.

### Git

Install and update shell out to the user's `git` through `vix_git::run` —
the same `PATH`-resolved binary every other git feature uses, so
credentials, SSH agents and proxies behave as on the command line. Every
call passes `-c protocol.ext.allow=never`; clone uses
`--no-recurse-submodules` and a staging directory (`.<name>.installing`)
that is renamed into place only after the symlink check passes. These live
behind `vix-script`'s `plugins` Cargo feature (`dep:vix-git` +
`vix-git/process`), which the App shell turns on only with **both** its
`script` and `git` features; without it, `install`/`update` report that git
is not in this build, while `list`, `remove`, the chooser and loading still
work.

### Code

`crates/vix-script/src/plugins.rs`: `PluginPaths`, `Lockfile`/`LockEntry`
(`parse`, `to_toml`, `load`, `save`), `parse_spec`, `name_from_url`,
`digest`, `state`, `enable`, `disable`, `remove`, `check_symlinks`,
`discover_enabled` (which sets each script's `locales_dir`, T735), and (feature `plugins`) `install`/`update`. Host wiring:
`tui/src/cli.rs` (`--plugin`), `tui/src/plugin_cli.rs` (argument dispatch
and the translated report, `run_cli`), `tui/src/main.rs`
(`handle_plugin_command`), `tui/src/app/scripts.rs` (`App::load_scripts`,
`App::with_plugin_paths`, `open_plugin_chooser`).
Tests: `crates/vix-script/tests/plugins.rs` (lockfile round trip, install
from a `file://` bare repo made in a temp dir, and the three trust rules),
`tui/tests/integration/scripting.rs` (the chooser).

## Packaging: a Cargo feature again (T586)

T101 originally gated this behind a `scripting` Cargo feature; T103 reversed that
once `vix-script` was wired into the App shell, and T111 made the same call for
`vix-modal`. Run L reversed it again, for measured reasons: rhai is one of the
largest single crates in the build. The `script` capability feature (default-on)
is the framework in [`spec/cargo-features/index.md`](../../../spec/cargo-features/index.md);
T590 attaches `dep:vix-script` to it. Until then it is an empty feature that only
drives the runtime filter, and `vix-script` is still compiled in.

## What's deliberately not in v1

Cut lines, not oversights — each is a bigger design question than this spec
needs to answer to unblock T102:

- **No file or network access.** Sandboxing (§ Why Rhai) depends on this
  being closed by default; opening it is a separately-specified capability,
  not a v1 feature.
- **No script-to-script communication or shared state.** Each script's Rhai
  scope is its own; nothing here lets one script call another's function or
  read its state.
- **No async, no coroutines, no true "pause mid-handler."** § Execution
  model's re-invocation-as-a-new-call design for `prompt` is the whole
  answer for v1 — it avoids needing Rhai execution to suspend across host
  events at all.
- **No richer prompt UI** (multi-field forms, choosers, a query-replace-style
  step-through) — one single-line `prompt` per § Prompting for input.
- **No workspace-search or multi-file API** — buffer/selection functions
  operate on the *active* buffer only; a script cannot iterate open tabs or
  read another file.

## Crate shape (implemented, T102)

- `engine.rs` — the Rhai `Engine` construction (resource limits, § Execution
  model) and every native function in § API v1; the types that cross the
  host boundary: `Command`, `KeyBinding`, `LoadedScript`, `LoadError`,
  `HostMessage`, `PromptRequest`, `HostState`, `InvokeOutcome`, and the
  `Runtime` struct itself (`Runtime::new`, `Runtime::load`,
  `Runtime::invoke`).
- `discovery.rs` — `discover(global_dir, project_dir) -> Vec<DiscoveredScript>`:
  non-recursive `.rhai` listing under each (both optional) with the
  project-wins stem-shadowing rule. Takes plain `&Path`s — it does not call
  `Settings::scripts_dir()` or know about `App::root` itself; resolving
  *which* directories those are is T103's job (host wiring), kept out of
  this crate so it stays host-agnostic.
- `catalog.rs` — `Catalog` (T735): a script's translations, `load_dir`,
  `insert_toml`, `lookup` (the fallback chain) and `translate` (with
  `%{name}` placeholders); tested in `crates/vix-script/tests/translations.rs`.
- `lib.rs` — the public surface: re-exports plus `load_all(runtime,
  global_dir, project_dir) -> (Vec<LoadedScript>, Vec<LoadError>)`, which
  combines `discover` + reading each file + `Runtime::load`, skipping a
  script that fails to read or fails to load without aborting the rest.

**`Runtime`'s design**: a snapshot-in/effects-out model rather than a host
trait object or `unsafe` pointer games (`#![forbid(unsafe_code)]` is a hard
rule here too). `Runtime::invoke` takes an owned [`HostState`] built by the
caller from the real editor, seeds an `Rc<RefCell<HostState>>` the
registered native functions close over, runs the handler, and hands the
mutated `HostState` back — the host then applies whatever `*_written` flags
came back true, shows any `messages`, and opens a `prompt` if requested.
Nothing here holds a live reference into the real `App`; each `invoke` is a
self-contained value round trip. `register_command`/`bind_key` use a
separate `Rc<RefCell<Registry>>`, reset before each `Runtime::load`, since
they're load-time-only and unrelated to a running handler's state.

Every `vix-script` test drives this directly — construct a `Runtime`, `load`
an inline `.rhai` source string, `invoke` a handler with a hand-built
`HostState`, assert on the `InvokeOutcome` — no real `App`, no terminal, and
no files on disk beyond `discovery.rs`'s/`load_all`'s own filesystem tests
(a `std::env::temp_dir()`-rooted scratch directory, same pattern as
`vix-editorconfig`'s), the same terminal-independent-testing principle as
everywhere else in this repo (`spec/test/index.md`).

## Errors (T610)

`CatalogError`; `Catalog::insert_toml` returns `Result<(), CatalogError>` and adds nothing on error (`Catalog::load_dir` still reports `"<file>: <reason>"` strings):

| Variant | Meaning |
| --- | --- |
| `Parse { message }` | the locale file is not valid TOML |
| `NotAString { key }` | the value at dotted `key` is neither a string nor a table |
| `Read { message }` | the file could not be read (used by `load_dir`) |

The type is `#[non_exhaustive]` with a hand-written `Display`/`Error` (no `thiserror`). `Display` is the same text the earlier `String` error carried, so the translated `status.convert_failed` line is unchanged.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The plugin spec parser and the locale-tag fallback use `split_at_checked`, `strip_prefix` and `rsplit_once` instead of slicing, and the content digest uses `u64::try_from` for lengths. `set_cursor_offset(n)` no longer clamps `n` to the buffer (a bound for an out-of-range input, which `RCA-DECL-6` forbids): an offset outside `0..=len` raises a script error, `set_cursor_offset: <n> is not an offset in 0..=<len>`, and the cursor does not move. This is a behavior change, decided by the project owner, and `cursor_offset()` raises an error rather than returning a value if the offset does not fit an integer.

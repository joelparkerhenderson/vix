# Desktop GUIs (`vix-gpui`, `vix-egui`, `vix-iced`, `vix-gtk4`, `vix-slint`, `vix-bui`, `vix-zgui`)

Native desktop windows for Vix on macOS, Windows and Linux, built seven
times — on [GPUI](https://github.com/longbridge/gpui-kit) (via Longbridge's
GPUI Kit), [egui](https://github.com/emilk/egui) (via eframe),
[iced](https://github.com/iced-rs/iced), [GTK 4](https://gtk.org) (via
gtk4-rs), [Slint](https://slint.dev),
[BUI](https://github.com/ppmpreetham/BUI) (Blender's UI) and
[zgui](https://github.com/zortax/zgui) — each a complete, independent
implementation, so the toolkits can be tried and compared side by side
before committing to one.

**Status:** experimental. GUI Phase 0 (T640) and Phase 1 (T641, T642)
shipped, with iced, GTK 4 and Slint front ends added in T647 BUI in T769 and zgui in T791; Phase 2 (native components) not started, and waits on choosing a
toolkit. One front end, `vix-egui`, is the production candidate (T871); see
[Support qualification](#support-qualification-t871). The other six stay
experimental, and the comparison stays open.

```sh
cargo run --manifest-path gui/Cargo.toml --release -p vix-gpui [-- FILE…]
cargo run --manifest-path gui/Cargo.toml --release -p vix-egui [-- FILE…]
cargo run --manifest-path gui/Cargo.toml --release -p vix-iced [-- FILE…]
cargo run --manifest-path gui/Cargo.toml --release -p vix-gtk4 [-- FILE…]   # needs GTK 4 installed
cargo run --manifest-path gui/Cargo.toml --release -p vix-slint [-- FILE…]
cargo run --manifest-path gui/Cargo.toml --release -p vix-bui [-- FILE…]    # needs CMake
cargo run --manifest-path gui/Cargo.toml --release -p vix-zgui [-- FILE…]
```

Each GUI forwards `--features ai-agents` to the shared App. Its AI menu opens
the same conversation picker, input and approval UI as the TUI.

All take the same command line as `vix` (`vix::cli::Cli`).

The workspace also holds the crates.io umbrella package `vix` (`gui/vix`,
T883): `cargo install vix` installs the terminal editor, and a feature per
front end (`--features egui`, …) adds that front end's binary. Its own spec:
[`gui/vix/spec/index.md`](../vix/spec/index.md).

## Layout

`gui/` is one Cargo workspace (separate from the repo root, like `fuzz/`)
with one crate per front end:

| Crate      | Contents |
| ---------- | -------- |
| `vix-gpui` | The GPUI front end: a GPUI view holding the `App`, painting via GPUI's text system, GPUI keystrokes, native menus and file dialog through GPUI itself. GPUI Kit pinned `=0.8.0`. |
| `vix-egui` | The egui front end: an `eframe::App`, painting via egui's painter, egui events, fonts loaded by family name through `fontique`, native menus (macOS) through `muda`, file dialog through `rfd`. eframe pinned `=0.37.0`. |
| `vix-iced` | The iced front end: an Elm-style application whose `canvas` paints the grid, a zero-size widget that enables the input method at the cursor, events through a subscription, native menus (macOS) through `muda`, file dialog through `rfd`. iced pinned `=0.14.0`. |
| `vix-gtk4` | The GTK 4 front end: a `DrawingArea` painted with Cairo and Pango, an `IMMulticontext` driven by the key controller, a GIO menu bar (native on every platform), `FileChooserNative`. gtk4-rs 0.11 against the GTK 4.0 API, so it builds with Ubuntu 22.04's GTK 4.6. |
| `vix-slint` | The Slint front end: `.slint` markup compiled at startup by `slint-interpreter` (Slint's generated Rust contains `unsafe` code, which this workspace forbids), per-row repeaters of background, text and line elements whose models are diffed after each frame, a generated `MenuBar` (native on macOS and Windows), file dialog through `rfd`. Slint pinned `=1.18.1`; used under the GPL-3.0-only, so `vix-slint` itself is `GPL-3.0-only`. |
| `vix-bui` | The BUI front end: one BUI `canvas` painted from the cell grid in a monospace font found through `fontique` and registered as BUI's default family, elements above it for bold, italic and per-character fallback (which BUI lacks), BUI's own window and input, native menus (macOS) through `muda`, file dialog through `rfd`. `blenderui` pinned `=0.4.0`, GPL-2.0-or-later, so `vix-bui` is `GPL-3.0-only`. Its own spec: [`gui/vix-bui/spec/index.md`](../vix-bui/spec/index.md). |
| `vix-zgui` | The zgui front end: one zgui custom element that fits the grid to its CSS box and paints it on zgui's quad and glyph pipelines, text shaped through the window's own font system (`Shaper::shape_line`, ligatures off), zgui's window, listeners and timer, native menus (macOS) through zgui's own `with_menu`, file dialog through `rfd`. zgui pinned `=0.1.0` (Apache-2.0). Its own spec: [`gui/vix-zgui/spec/index.md`](../vix-zgui/spec/index.md). |

| `vix` | The crates.io umbrella package (T883): no code of its own, one binary per front end (and `vix` for the terminal editor), each a one-line `main` over that package's library entry point, behind one feature each. Not in `default-members`. Its own spec: [`gui/vix/spec/index.md`](../vix/spec/index.md). |

**Library and binary (T883).** Each front end's code is a library
(`src/lib.rs`, its modules private) whose one public item is `pub fn run()`,
the whole program, returning what `main` returned before; `src/main.rs` only
keeps the Windows `windows_subsystem` attribute and calls it. The umbrella
package's binary of the same name calls the same `run`, so both are one
program, with the same name, window title, app id and `--version`.

Each crate also carries its own copy of the parts that do not depend on
the toolkit: a ratatui cell-grid `Backend` (`grid`), color resolution and
per-row background runs / text spans (`render`), the keystroke rules
(`key_rules`), the native menu tree from `vix-menu` (`menu_tree`),
font-family choice (`font_choice`), and startup plus the scripted
screenshot run (`startup`).

## Independent implementations

**Each GUI implementation has its own, independent GUI code; there is no
common GUI library.** A front end depends on the Vix App (package
`vix-tui`, library `vix`) and the shared Vix crates such as `vix-input` and
`vix-i18n`, and on nothing from another front end — no shared GUI crate and
no `path` into a sibling's sources. When two front ends need the same logic
(the cell grid, the key rules, the menu tree), each keeps its own copy and
may change it for its toolkit without touching the others. So each front
end can be kept, changed, or deleted on its own, and comparing toolkits
compares complete implementations. Logic that every front end needs and
that is not about the GUI belongs in the App (`tui/src`) or a `crates/`
member, as `App::start` / `App::tick` / `App::poll_interval` do.

## Phases

1. **Phase 0 — decouple input** (T640). Every input handler takes the
   backend-neutral `vix-input` types; only the terminal loop converts
   crossterm events. See
   [`crates/vix-input/spec/index.md`](../../crates/vix-input/spec/index.md).
   Startup and the loop's background work are `App::start`, `App::tick`,
   `App::poll_interval` (`tui/src/app/event_loop.rs`), shared by every front end.
   Every front end also offers back what an interrupted save left, as the
   terminal does: `App::notice_interrupted_saves` is called from its
   `startup::start`, not from `App::new`, so tests never read the real home
   (T969).
2. **Phase 1 — the whole App in a window** (T641 GPUI, T642 egui; T646
   made each front end self-contained). The unchanged `ui::draw` renders
   each frame into a cell grid, which each front end paints with a monospace font. Every panel,
   overlay, picker and dock works identically to the terminal.
3. **Phase 2 — native components** (not started): docks, tables, Markdown,
   and a custom element drawing `vix-editor-core`'s buffer with proportional
   text, migrating one panel at a time with the cell grid as the fallback.

## Licenses

Each front end is a distributed binary, so it carries the licenses its
framework and the rest of its linked dependencies allow, not automatically
all five of Vix's source licenses: its `Cargo.toml` `license` and its own
`LICENSE` file state that subset, and `scripts/check-binary-licenses`
recomputes it from `gui/Cargo.lock` and fails on any difference. Today
`vix-gpui`, `vix-egui`, `vix-iced` and `vix-gtk4` are `Apache-2.0 OR
BSD-3-Clause OR MIT OR GPL-3.0-only` (GPUI is Apache-2.0 only, and every
toolkit stack links Apache-2.0-only crates, which rule out GPL-2.0-only)
and `vix-slint` is `GPL-3.0-only` (Slint, used under its GPLv3 option), and so is
`vix-bui` (BUI is GPL-3.0-or-later from 0.4.1; 0.4.0 was GPL-2.0-or-later,
and the Apache-2.0-only crates rule out GPLv2 either way); `vix-zgui`
has the five-way choice (zgui is Apache-2.0, and its Stylo is MPL-2.0).
A new front end, or a toolkit upgrade, follows the same rule. See
[`spec/license/index.md`](../../spec/license/index.md) ("Binary licenses").

## Behavior every front end implements

- **Workspace folder.** A lone folder argument (`vix-egui ~/src/app`) is the
  workspace root, as for the terminal binary (`Cli::root_dir`; the folder is
  left out of the files `App::start` opens, `Cli::without_workspace_dir`).
  Otherwise the root is the current directory.
- **Version and help (T942).** `--version` (`-V`), `--version --json`,
  `--help` (`-h`) and an argument that does not parse behave as in the
  terminal binary, with the front end's own name: `vix-egui --version`
  prints `vix-egui 3.1.0` (`Cli::version_text`, the same text the terminal
  `vix` prints as `vix 3.1.0`, and the same JSON with its `name`),
  `--help` prints clap's reference with `Usage: vix-egui …`, both exit with
  status 0, and a bad argument prints clap's error and exits with status 2.
  The command line is parsed first thing in `run`, so none of these
  re-execs through the login shell, installs the crash reporter, loads or
  creates settings, connects to the display or opens a window: they work on a
  headless machine and in a package manager's test (Homebrew's
  `vix-zgui --version`). A Windows release build is a GUI-subsystem program
  with no console of its own, so there the text reaches a pipe or a
  redirected file (`vix-egui --version | more`), not the console it was
  typed in.
- **Login-shell `PATH`.** After that, `run` calls
  `vix::reexec_with_login_shell_path`: a GUI started outside a terminal (the
  macOS Dock or Finder, a Linux desktop launcher) inherits the session's
  minimal `PATH`, so it would not find `~/.cargo/bin/rust-analyzer`,
  Homebrew's tools or `mise`'s; it re-execs itself once with the login
  shell's `PATH` put first (see `crates/vix-project-env/spec`, "Login shell
  PATH").
- **Rendering.** Text is drawn in *spans* — maximal same-style stretches of
  a row — each placed at its exact cell column; any non-ASCII cell (box
  drawing, Nerd Font icons, CJK, emoji) is its own span, so a fallback glyph
  never shifts the rest of its row. Bold uses the primary family's bold face;
  italic, underline and strikethrough come from the cell's modifiers;
  `REVERSED` and `DIM` fold into the colors.
- **Input** is shaped like what crossterm delivers for the same key
  (each crate's `key_rules`): typed characters for plain typing, the
  unmodified key for `Ctrl`/`Alt`/`Cmd` chords ("Option as Meta", so
  `Alt+letter` menu mnemonics work), `Shift+Tab` as `BackTab`,
  `Cmd`/Windows/Super as `SUPER` (Vix folds `Cmd` into `Ctrl` on macOS).
  Mouse positions map to cells; motion is reported per cell; wheel and
  trackpad deltas become whole scroll lines.
- **Menus.** The native menu bar is built from the `vix-menu` model; every
  leaf dispatches its action id to `App::run_action` (one action, one
  implementation). File gains one GUI-only item, **Open with System
  Dialog…** (`menu.item.file.open_native`).
- **Closing the window** runs Vix's own `file.quit` flow (unsaved-changes
  prompt, session save) instead of closing outright.
- **Background work** runs at `App::poll_interval`, calling `App::tick`, as
  the terminal loop does.
- **Fonts.** Menlo / Consolas / DejaVu Sans Mono by platform, or
  `VIX_GUI_FONT`. Vix's icons are Nerd Font glyphs, so both builds fall back
  per glyph to an installed "Symbols Nerd Font" or "… Nerd Font Mono" family;
  with none installed, icons show the missing-glyph box, as in a non-Nerd
  terminal.
- **Colors.** `Color::Reset` resolves to a dark or light default following
  the OS appearance; `theme = "auto"` follows it too.
- **Not applicable in a window:** suspend-to-shell (`Ctrl+Z`) is ignored;
  inline terminal images (`image` feature) are not shown.

## Where they differ

| | Text rendering | Native menu bar | File dialog | IME | Redraw model |
| --- | --- | --- | --- | --- | --- |
| `vix-gpui` | OS text stack (CoreText / DirectWrite / Linux); OS font fallback | macOS, Windows, Linux (GPUI) | GPUI | not yet (needs a GPUI input handler) | retained view, redrawn on `notify` |
| `vix-egui` | egui's own renderer (skrifa); fonts loaded explicitly via `fontique` | macOS only (`muda`: its Windows setup is an `unsafe fn`, forbidden here; Linux needs GTK) | `rfd` (macOS menu only) | commits type like text; candidate window at the cursor | immediate mode, `ui` per frame |
| `vix-iced` | cosmic-text with advanced shaping; system fonts and per-glyph fallback built in; icon spans drawn in the Nerd Font explicitly | macOS only (`muda`, clicks delivered as a subscription) | `rfd` (macOS menu only) | commits type like text, via a zero-size widget requesting the input method at the cursor | Elm-style: the grid is redrawn once per message (event, tick, menu click) |
| `vix-gtk4` | Pango over Cairo (software); OS font stack with per-glyph fallback | every platform (GIO menu model; the global bar on macOS) | `FileChooserNative`, every platform | commits through an `IMMulticontext`; candidate window at the cursor | retained `DrawingArea`, `queue_draw` |
| `vix-slint` | Slint's femtovg renderer (OpenGL) with parley / fontique; per-script fallback, icon spans given the Nerd Font family | macOS and Windows (Slint's `MenuBar`); none on Linux, where it would duplicate the in-grid bar | `rfd` (macOS menu only) | none (Slint enables IME only for a focused `TextInput`) | retained elements; per-row models diffed each frame |
| `vix-bui` | BUI's FreeType text: the monospace font replaces BUI's default family on the canvas, each character placed at its cell; bold, italic and fallback as elements, fallback chosen here per character from a fixed list (BUI has none; no shaping, no color emoji); box and block characters as rectangles; embedded Inter if no font is found; software raster on macOS | macOS only (`muda`, clicks polled by the tick job) | `rfd` (macOS menu only) | none | one `canvas` plus an element per styled item, rebuilt on a notify (input, or `App::poll_interval` by a timer thread) |
| `vix-zgui` | parley/fontique through the window's own `Shaper`, one shaped run per span with the cell's baseline imposed on every run; system per-character fallback after the Nerd Font families; wgpu glyph atlas | macOS only (zgui's `with_menu`, muda inside zgui; clicks through `on_menu`) | `rfd` (macOS menu only) | commits type like text (`ime_commit`); no preedit | retained custom element: repainted on an event, a tick that `App::poll_interval` says should redraw, or a resize; idle frames replay it |

Clipboard keys (`Cmd/Ctrl+X/C/V`) arrive as plain keys in every build
(egui needs `NativeOptions::clipboard_shortcuts = false` for that); Vix
reads the clipboard itself. In every build the in-grid Vix menu bar works
too.

## Support qualification (T871)

An external audit (PQ-10) found every GUI experimental, GUI CI advisory,
`vix-zgui` without a pixel check, and no GUI installing the crash-report
hook (every GUI installs it now; see "Crash diagnostics"). Supporting a GUI for production means naming its targets and owner and
keeping evidence for the user paths below. This is done for one front end;
the other six are unchanged and stay independent implementations (no code
was shared to qualify this one).

**Front end:** `vix-egui`. Chosen because it builds on all three desktop
platforms with no system toolkit (unlike `vix-gtk4`), is already released by
`dist` with installers, and delivers IME commits with the candidate window at
the cursor (`vix-gpui`, `vix-slint` and `vix-bui` have no IME).

**Owner:** the maintainer (the contact in [`SECURITY.md`](../../SECURITY.md)).

**Targets:**

| Target | Status |
| --- | --- |
| macOS on Apple silicon (`aarch64-apple-darwin`) | qualified: headless tests and the recorded real-window check below |
| macOS on Intel, Linux `x86_64`/`aarch64` (X11, Wayland), Windows `x86_64` | candidate: built and unit-tested by `gui.yml` and released by `dist`, but no real-window evidence yet, so not supported |

A candidate target becomes supported once the real-window check below is run
and recorded on it.

**Evidence per user path:**

| Path | Headless (`cargo test --manifest-path gui/Cargo.toml -p vix-egui`) | Real window |
| --- | --- | --- |
| Launch | `qualification::open_edit_save_and_reopen_through_the_window_input_path`: `startup::load` and `startup::start`, as `main` | the scripted window opens, draws and quits |
| Text input | the same test, through `keys::key_events` (the window's own conversion): typed text, a space, Enter, the save chord | typed text and Enter, scripted |
| IME | the same test: an `Ime(Commit("日本"))` event lands as typed text | not checked: needs a person with an input method (no scripted IME). No preedit in any build |
| Open, edit, save, reopen | the same test: the file on disk, then a fresh App on the file | edit, Ctrl+S, file read back, reopened in a second window |
| Recovery after a crash | `qualification::after_a_crash_the_next_start_offers_the_report`: the next start says a report is waiting, once; Help → Report a Crash… shows it read-only | a synthetic crash, then the next window's status line and message drawer say a report was saved |
| Interrupted save | `qualification::an_interrupted_save_is_offered_at_startup`: a seeded recovery record is offered | not checked |
| Crash report | `tests/crash_report.rs` runs the real binary in a subprocess with synthetic data and a temporary home and data folder | (the same subprocess) |

The qualification tests run their bodies in a child process (the test
binary re-run on one test) whose home, configuration, data, state and cache
folders are a temporary directory, so they never read or write the
developer's own folders and change no environment variable in the test
process.

**Recorded real-window check** (2026-11-28, macOS 27.2.1 on arm64, from
`5648d999` plus T871): the `screenshot` build, with a throwaway `HOME` and
`XDG_*` folders, typed `escape h i space t h e r e enter ctrl-s` into
`notes.txt` (`first line`); the file then held `hi there` and `first line`, a
second window showed both lines, a debug build run with
`VIX_EGUI_SYNTHETIC_PANIC` saved `crash-<stamp>.txt` and printed its path, and
the next window's status line read "Vix crashed last time. A report was saved
and nothing was sent". That check found a bug in the scripted keys: a
scripted `space` typed nothing (fixed; `keys::scripted` sends the space as
text, as egui-winit does). `gui.yml`'s `egui-qualification` job repeats the
same steps on every run, and is not advisory.

**Crash diagnostics.** `main` calls `startup::install_crash_reporting`
(`vix::crash::install_hook_for("vix-egui")`) before anything else that can
fail, so a panic in the window saves the same local report as the terminal
app's (`spec/crash-reports`), with `frontend: vix-egui`, the same scrubbing,
owner-only file, ten kept, and the next-start notice. Nothing is sent. In a
debug build only, `VIX_EGUI_SYNTHETIC_PANIC=<message>` makes `main` panic
right after loading settings, before any window opens: the synthetic crash
the subprocess test and the CI job use. A Windows release build has no
console, so the stderr line is not seen there; the next-start notice is.

The other six GUIs install the same hook too (each `run` calls its
`startup::install_crash_reporting`, `install_hook_for("<name>")`, right after
re-reading the login shell's `PATH`), but only `vix-egui` has the end-to-end
crash test above, and `vix-zgui` keeps no automated pixel check (its spec says
why); qualifying any of them means the same evidence as above.

## Errors (T610)

`vix-slint`'s `window::compile` and `window::create` return
`window::WindowError` instead of `String`:

| Variant | Meaning |
| --- | --- |
| `Compile { diagnostics }` | the `.slint` markup has compiler errors (one per line) |
| `MissingComponent` | the markup compiled but does not export the window component |
| `Create(PlatformError)` | the platform failed to create the window |
| `Property { name, source }` | an initial property could not be set |

The type is `#[non_exhaustive]` with a hand-written `Display`/`Error` (no
`thiserror`). `Display` is the same text the earlier `String` errors carried,
so the `vix-slint: …` line printed on startup failure is unchanged.

## Known limitations (Phase 1)

- `Option`-typed characters (`ß`, `€`) are unavailable on macOS because
  `Option` is treated as Meta.
- No inline IME preedit (composition) text in any build; `vix-slint` has
  no IME at all.
- `vix-iced` and `vix-gtk4` have no OS paste event (`App::on_paste`);
  paste keys reach Vix, which reads the clipboard.
- `vix-gtk4` treats smooth (trackpad) scroll deltas as lines: telling
  pixels from lines needs GTK 4.8's `EventControllerScroll::unit`, outside
  the 4.0 API it targets.
- `vix-slint` drops dead keys without Option (e.g. US-International) and
  reports Ctrl+Shift+punctuation as the shifted character; it uses two
  `unstable-*` Slint features (raw winit events for Option-as-Meta, and
  Slint's font collection for the icon font), safe only because Slint is
  pinned exactly.
- `vix-bui` has no text shaping, color emoji or IME, cannot veto the window's close box (so closing it skips the
  unsaved-changes prompt) and drops keys until the pointer has entered the
  window or been clicked in it: all BUI 0.4 limits; see its spec.
- `vix-zgui` takes light or dark from `VIX_GUI_THEME`, not the desktop,
  and has no screenshot smoke test (zgui 0.1 publishes no off-screen window
  or pixel readback); see its spec.
- Native menu labels are translated at startup; changing the locale at
  runtime does not relabel them until restart.
- Wide (CJK, emoji) glyphs are drawn at their cell position but sized by
  the fallback font.

## Distribution (T645, T647)

`vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint` are released from the
same version tag as the terminal app, by `dist` (the repo-root `dist-workspace.toml` lists this workspace as
`cargo:gui`; `[package.metadata.dist]` in each front end's `Cargo.toml`):

```sh
brew install --cask vixide/tap/vix-gpui       # macOS app; or vix-egui, vix-iced, vix-slint, vix-gtk4, vix-bui, vix-zgui
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vixide/vix/releases/latest/download/vix-gpui-installer.sh | sh
powershell -ExecutionPolicy Bypass -c "irm https://github.com/vixide/vix/releases/latest/download/vix-gpui-installer.ps1 | iex"
```

- **Artifacts** per front end: `.tar.xz` archives for macOS (Apple silicon
  and Intel) and Linux glibc (x86_64 and aarch64), a `.zip` and an `.msi`
  for Windows, shell and PowerShell installers, and a CycloneDX SBOM. No
  Homebrew formula (T879): a formula would shadow the cask of the same name. No musl build (a GUI links
  the system's windowing, GPU and font libraries) and no npm package.
- **Linux** release builds install the same system libraries as CI
  (`[package.metadata.dist.dependencies.apt]`); at run time the usual
  desktop libraries (xkbcommon, Wayland or X11, fontconfig, a Vulkan
  driver; OpenGL/EGL for `vix-slint`) must be present.
- **`vix-gtk4` is not released yet.** It links the system GTK 4, so a
  prebuilt binary needs a matching GTK at run time, and on Windows the GTK
  DLLs would have to ship beside it. Build it from source (Homebrew `gtk4`
  on macOS, `libgtk-4-dev` on Debian/Ubuntu).
- **`vix-slint` is GPL-3.0-only**: Slint is used under the GPLv3, so its
  binaries carry that license rather than Vix's five-way choice.
- **`vix-bui` has no release archives** either (build it from source; it
  needs CMake and, on Linux, the X11 headers). Its binary is GPL-3.0-only.
- **`vix-zgui` has no release archives** either.
- **Linux packages** (`.deb`, `.rpm`, Arch): every front end but
  `vix-gtk4`, `vix-bui` and `vix-zgui` too (T882): the Linux-packages
  workflow builds those two on the release's glibc 2.35 runners
  ([`spec/linux-packages`](../../spec/linux-packages/index.md)).
- **crates.io:** every front end is published (`publish = true` in this
  workspace), so `cargo install --locked vix-egui` and the like build it from
  source. Each `Cargo.toml` points `readme` at the repository `README.md`, whose
  "TUI & GUI capabilities" section compares them. Publish them after
  `vix-tui`, `vix-input` and `vix-i18n`, at the same version, and the
  umbrella package `vix` last, after all seven
  ([`gui/vix/spec/index.md`](../vix/spec/index.md), "Publishing"). `vix-gtk4`,
  `vix-bui` and `vix-zgui` set `[package.metadata.dist] dist = false`,
  because `dist` would otherwise ship every publishable binary.
- **Windows** release builds use the `windows` subsystem, so no console
  window opens beside the GUI (which also means `--help` prints nothing
  there); debug builds keep the console.
- **macOS app bundles and Homebrew casks** (T879): every front end, all
  seven, also ships as `<name>.app` (shown as `vix-egui`, `vix-gpui`, … in
  Finder, Launchpad, Spotlight and Open With) in a `<name>.app.zip` on the
  release, installed by the Homebrew cask `<name>`. The four dist front ends
  are universal; `vix-gtk4` (with Homebrew's `gtk4`), `vix-bui` and
  `vix-zgui` are built by the Homebrew job for Apple silicon only. Bundles
  are ad-hoc signed, not notarized. Everything about them, including that
  Open With does not yet pass the file in, is in
  [`spec/brew/casks.md`](../../spec/brew/casks.md). The archives' plain
  executables are unchanged.
- **Version.** `gui/Cargo.toml`'s `workspace.package.version` must equal the
  root's: one tag releases every app, and dist refuses a tag that does
  not match every app's version.

## Why a separate workspace

GPUI and egui each pull in a GPU stack (Metal / DirectX / Vulkan via wgpu),
windowing and font libraries; the terminal build, `cargo test --workspace`
and clippy at the repo root must never build them. Both toolkits are pinned
to exact versions (GPUI Kit ships breaking changes between minor releases),
so upgrades are deliberate tasks. The lint policy is restated in
`gui/Cargo.toml` (a separate workspace cannot inherit the root's
`[workspace.lints]`) and must be kept in step with the root.

```sh
cargo test   --manifest-path gui/Cargo.toml --workspace
cargo clippy --manifest-path gui/Cargo.toml --workspace --all-targets --all-features -- -D warnings
cargo fmt    --manifest-path gui/Cargo.toml --all --check
```

Linux needs the usual windowing/font system libraries (X11/Wayland,
xkbcommon, fontconfig, Vulkan); see `.github/workflows/gui.yml`.

### Render smoke test

With the opt-in `screenshot` feature on any front end,
`VIX_GUI_SCREENSHOT=out.png` waits for startup, runs the comma-separated
action ids in `VIX_GUI_SCREENSHOT_ACTIONS`, types the space-separated
keystrokes in `VIX_GUI_SCREENSHOT_KEYS` (GPUI syntax: `ctrl-p`, `shift-t`,
`enter`) through that front end's real input handling, saves the window as a
PNG, and quits:

```sh
VIX_GUI_SCREENSHOT=out.png VIX_GUI_SCREENSHOT_KEYS="escape ctrl-p c a r g o" \
  cargo run --manifest-path gui/Cargo.toml -p vix-egui --features screenshot -- tui/src/main.rs
```

(The leading `escape` closes the Welcome overlay a fresh profile opens on.)
Each captures in its own way: GPUI draws explicitly (`Window::draw`, then
`render_to_image`) and egui asks to paint while hidden
(`ViewportCommand::RequestPaintWhileHidden`), because a window that is not
visible (a CI runner, or one behind other windows) otherwise stops
painting; iced takes `window::screenshot` (it redraws after every message,
hidden or not); GTK 4 paints the grid into a Cairo image surface with the
same paint function, no window capture at all; Slint uses
`Window::take_snapshot`; BUI renders an off-screen (headless) BUI window
with its software raster, so it needs no display at all. `vix-zgui` has
no `screenshot` feature and is left out of the render loop: zgui 0.1.0's
published crates have no off-screen window or pixel readback. `vix-gpui`'s feature enables
`gpui-pre-platform`'s `test-support` directly, because GPUI Kit's own
`test-support` also pulls in its alternate GPUI Fast backend, whose exact
version pins conflict with the default backend's.

## Tests

Unit tests (`cargo test --manifest-path gui/Cargo.toml --workspace`) cover,
in each front end: its grid backend (drawing, cursor tracking, resize),
color and modifier resolution, row span/background planning, the keystroke
rules, the menu tree (every model leaf in order; File gains the system-dialog
item), font fallback choice, and its toolkit adapter
(GPUI keystroke parsing and modifier flags; egui's Key/Text/IME split,
Option-as-Meta, and scripted keystrokes round-tripping) and native menu
conversion.

Each front end's `tests/version.rs` (T942) runs its real binary with
`--version`, `-V`, `--version --json`, `--help`, `-h` and an unknown flag,
with a fresh empty home and configuration folders and no `DISPLAY` or
`WAYLAND_DISPLAY`, and checks the output, the exit status (0, or 2 for the
bad flag) and that the home is still empty afterwards; a run that has not
exited after five minutes (a window opened instead) is killed and fails.

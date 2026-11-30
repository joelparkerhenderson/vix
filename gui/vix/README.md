# Vix IDE™

**The terminal IDE that already knows your keys.** Version 3.1.0.

Save is `Ctrl+S`. Find is `Ctrl+F`. Everything else is in a menu bar or the
`Ctrl+P` command palette. Language servers, a debugger, Git, Org mode and a
database workbench come built in, so Vix is useful the moment it opens. It
has 14 keymaps (Apple, VS Code, Emacs, Vi, Helix, …), 21 themes and 15
interface languages, and forbids `unsafe` Rust in every crate.

This crate, `vix`, installs Vix from source: the terminal editor by default,
and any of its seven desktop GUIs with a feature flag.

```sh
cargo install vix   # installs the `vix` command (Rust 1.98 or newer)
vix                 # open the current directory
```

Press `Ctrl+P` to find a file, `F1` to see every shortcut, and `Ctrl+Q` to
quit.

## Features

Each feature installs one command. `tui` is on by default.

| Feature | Command | Toolkit | Binary license | Notes |
| --- | --- | --- | --- | --- |
| `tui` (default) | `vix` | [ratatui](https://ratatui.rs) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | The terminal editor: any terminal on macOS, Windows and Linux, over SSH and inside tmux. The most complete and most tested Vix. |
| `egui` | `vix-egui` | [egui](https://github.com/emilk/egui) (eframe) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | The production candidate among the desktop GUIs. IME typing; native menu bar on macOS. |
| `gpui` | `vix-gpui` | [GPUI](https://github.com/longbridge/gpui-kit) (GPUI Kit) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | The OS's own text rendering and a native menu bar on every platform. No IME typing yet. |
| `iced` | `vix-iced` | [iced](https://github.com/iced-rs/iced) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | Advanced text shaping and per-glyph font fallback; IME typing. |
| `gtk4` | `vix-gtk4` | [GTK 4](https://gtk.org) (gtk4-rs) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | Needs GTK 4 installed to build and run (`brew install gtk4`, `apt install libgtk-4-dev`). Full IME. |
| `slint` | `vix-slint` | [Slint](https://slint.dev) | **GPL-3.0-only** | Slint is used under its GPLv3 option. No IME typing yet. |
| `bui` | `vix-bui` | [BUI](https://github.com/ppmpreetham/BUI) (Blender's UI) | **GPL-3.0-only** | Needs CMake to build (and the X11 headers on Linux). |
| `zgui` | `vix-zgui` | [zgui](https://github.com/zortax/zgui) | Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-3.0-only | The newest front end, a first version. |

The desktop GUIs are **experimental**: the whole editor (every panel, overlay
and dock) in a native window, built seven times so the toolkits can be
compared. On Linux they need the usual desktop libraries to build
(windowing, xkbcommon, fontconfig, Vulkan; the list is in
[`scripts/gui-build-deps`](https://github.com/vixide/vix/blob/main/scripts/gui-build-deps)).

## Install with Cargo

```sh
cargo install vix                                   # vix (the terminal editor)
cargo install vix --features egui                   # vix and vix-egui
cargo install vix --features egui,iced              # vix, vix-egui and vix-iced
cargo install vix --no-default-features --features iced   # only vix-iced
cargo install vix --features gpui,egui,iced,gtk4,slint,bui,zgui   # all eight
```

Add `--locked` to build with the exact dependency versions Vix was tested
with. Each binary is the same program as the crate of its own name
([`vix-tui`](https://crates.io/crates/vix-tui),
[`vix-egui`](https://crates.io/crates/vix-egui), …), which you can also
install directly, for example `cargo install vix-egui`.

**`vix` and `vix-tui` both install a command named `vix`.** Cargo refuses
to install the second one over the first unless you pass `--force`, so if
you installed `vix-tui` before, either keep it or switch:

```sh
cargo uninstall vix-tui && cargo install vix   # or: cargo install vix --force
```

The same goes for `vix-egui` and the other GUI crates against
`cargo install vix --features …`. The old `vix` releases up to 1.7.2 are
superseded: `cargo install vix` replaces them with the real editor.

More build options of the terminal editor (more Tree-sitter grammars, the AI
agents, a minimal build) are features of
[`vix-tui`](https://crates.io/crates/vix-tui); see
[Cargo features](https://github.com/vixide/vix/blob/main/spec/cargo-features/index.md).

## Install without a Rust toolchain

Prebuilt programs come from every release:

```sh
# macOS or Linux, Homebrew
brew install vixide/tap/vix
brew install --cask vixide/tap/vix-egui   # a desktop GUI as a macOS app (or vix-gpui, vix-iced, …)

# Any platform with npm
npm install -g @vixide/vix

# macOS or Linux, installer script
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vixide/vix/releases/latest/download/vix-tui-installer.sh | sh

# The release archives through cargo-binstall (published metadata, not yet tried)
cargo binstall vix-tui
```

On Windows, use PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/vixide/vix/releases/latest/download/vix-tui-installer.ps1 | iex"
```

On Linux, every release also has `.deb`, `.rpm` and Arch packages of
`vix-tui` and six of the desktop GUIs (all but `vix-gtk4`) for x86_64 and
aarch64, for glibc 2.35 or newer. Download yours from the
[latest release](https://github.com/vixide/vix/releases/latest), then for
example:

```sh
sudo apt install ./vix-tui_*_amd64.deb      # Debian, Ubuntu
sudo dnf install ./vix-tui-*.x86_64.rpm     # Fedora, RHEL, Rocky
```

`cargo binstall vix` is not supported: binstall the per-program crates
(`cargo binstall vix-tui`), whose names match the release archives.

## Learn more

- [Website](https://vixide.github.io/) and
  [documentation](https://vixide.github.io/vix/)
- [Getting started](https://github.com/vixide/vix/blob/main/docs/getting-started/index.md) (every install route)
- [Changelog](https://github.com/vixide/vix/blob/main/CHANGELOG.md)
- [The desktop GUIs](https://github.com/vixide/vix/blob/main/gui/spec/index.md)
- [Source](https://github.com/vixide/vix) and
  [discussions](https://github.com/vixide/vix/discussions)

## License

Vix's source is offered under any of seven licenses: Apache-2.0,
BSD-3-Clause, MIT, GPL-2.0-only, GPL-3.0-only, OGL-UK-3.0 or CC-BY-SA-4.0. A
binary also contains the third-party crates it links, so each command above
can be distributed only under the licenses in its row of the table: the
crate's `license` field states the default build's (`vix`), and `vix-slint`
and `vix-bui` are GPL-3.0-only. See [`LICENSE`](LICENSE) and
[Binary licenses](https://github.com/vixide/vix/blob/main/spec/license/index.md#binary-licenses-t648).

Vix™ and Vix IDE™ are trademarks.

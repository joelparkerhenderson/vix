# `vix`: the crates.io umbrella package (T883)

The package a person finds at <https://crates.io/crates/vix>. Its page
(`README.md`, written for crates.io) says what Vix is now, which programs
exist and how to install each; `cargo install vix` installs the terminal
editor, and one feature per desktop GUI adds that front end's program.

Up to 1.7.2 the crate `vix` was the editor itself; from 1.8.0 Vix was
published as `vix-tui`, and 1.7.2 became a stub whose `vix` command only said
so (T644). This package replaces that stub (its old sources,
`packaging/crates-io-vix/`, are gone) at the workspace version.

## Where it lives

- A member of the **GUI workspace** (`gui/Cargo.toml`), at `gui/vix/`, because
  its optional dependencies are the GUI packages, and **never of the root
  workspace**: the root `Cargo.lock`, `cargo build` and the gate must not
  resolve or build a GUI toolkit (see `gui/spec/index.md`, "Why a separate
  workspace"). `scripts/check-binary-licenses` fails when `cargo metadata` of
  the root workspace lists any GUI package or this one.
- It is in `members` but not in `default-members`: its binaries have the
  same file names as the GUI packages' own (`target/debug/vix-egui`, …), so a
  plain `cargo build` in `gui/` builds each GUI once, and a `--workspace`
  build warns about the shared file names, which is harmless (both are the
  same program).
- `version.workspace`, like every GUI. `[package.metadata.dist] dist = false`:
  the release archives, installers and packages are built from `vix-tui` and
  each GUI package under their own names, never from this one.

## Features and binaries

| Feature | Optional dependency | Binary | Entry point |
| --- | --- | --- | --- |
| `tui` (default) | `vix-tui` | `vix` | `vix_tui::entry::run` |
| `gpui` | `vix-gpui` | `vix-gpui` | `vix_gpui::run` |
| `egui` | `vix-egui` | `vix-egui` | `vix_egui::run` |
| `iced` | `vix-iced` | `vix-iced` | `vix_iced::run` |
| `gtk4` | `vix-gtk4` | `vix-gtk4` | `vix_gtk4::run` |
| `slint` | `vix-slint` | `vix-slint` | `vix_slint::run` |
| `bui` | `vix-bui` | `vix-bui` | `vix_bui::run` |
| `zgui` | `vix-zgui` | `vix-zgui` | `vix_zgui::run` |

- `default = ["tui"]`. Each feature is exactly `["dep:<package>"]` and each
  `[[bin]]` has `required-features = [<its feature>]` (automatic binary
  discovery is off, so every binary is listed), so
  `cargo install vix` installs `vix`, `cargo install vix --features egui`
  adds `vix-egui`, and `cargo install vix --no-default-features --features
  iced` installs only `vix-iced`. A binary's name is its package's own
  binary name, so the GUI's window title, app id, configuration and crash
  report names are unchanged.
- **Each binary is a one-line `main`** over the library entry point of the
  package that owns the program: the same program, byte for byte, as that
  package's own binary (the CLI, exit codes, terminal restore, Windows
  `windows_subsystem` in release builds). `vix-tui`'s library is named
  `vix`, this package's name, so the dependency is declared with
  `package = "vix-tui"` and reached as `vix_tui`.
- The `vix` binary declares the same MUSL `#[global_allocator]` (mimalloc)
  as `tui/src/main.rs`, under the same `cfg(target_env = "musl")`: a library
  must not declare one.
- No feature forwards `vix-tui`'s or a GUI's own features (grammars,
  `ai-agents`, `screenshot`): those builds use the per-program crate
  (`cargo install vix-tui --features …`), and the README says so.
- `scripts/check-binary-licenses` checks this table against the package:
  one feature and one binary per GUI package in the workspace plus `tui`,
  each feature only enabling its own dependency, each binary requiring only
  its own feature and named like its package's binary, and `default` being
  `["tui"]`.

## Licenses (T648)

A binary's license is the license of the package whose program it is (its
linked graph is that package's, and nothing else), so:

- The package's `license` field states the **default build's** one binary,
  `vix`: the same expression as `vix-tui`'s. crates.io shows one license per
  crate, and the default build is what `cargo install vix` produces.
- A feature's binary carries its own package's license: `vix-slint` and
  `vix-bui` are GPL-3.0-only, the others are `Apache-2.0 OR BSD-3-Clause OR
  MIT OR GPL-3.0-only`. The README's features table and `LICENSE` list each.
- `scripts/check-binary-licenses` computes the default build's license from
  the dependency graph like every binary package's, and checks that the
  `license` field equals `vix-tui`'s and that each binary maps to a package
  whose own declared license it checks too.

## The crates.io page

`readme = "README.md"` is this package's own README, not the repository's:
the current version, what Vix is, the features table (feature, command,
toolkit, binary license, platform notes: GTK 4 for `gtk4`, CMake for `bui`,
no IME for `gpui` and `slint`), `cargo install` with and without features,
that `vix` and `vix-tui` both install a `vix` command (Cargo refuses the
second without `--force`), and the routes that need no Rust toolchain
(Homebrew formula and casks, npm, the installer scripts,
`cargo binstall vix-tui`, `.deb`/`.rpm`/Arch). Links are absolute, since
crates.io does not resolve repository-relative ones. The version line is
bumped with the workspace version.

- **docs.rs** builds the default features only, for one target
  (`[package.metadata.docs.rs]`): there is no library, and the GUI toolkits
  need system libraries its builders lack.
- **No binstall metadata.** The release archives are named after
  `vix-tui` and each GUI, and binstall would look for one archive holding
  every binary of this crate; `cargo binstall vix-tui` is the route.

## Publishing

`vix` is published **last**, after `vix-tui` and every GUI package, at the
same version: each dependency's `version` is the workspace version, and the
first release whose packages have the library entry points (`vix-tui`'s
`entry` module and each GUI's `run`) is the one after 3.0.0 (3.0.0 itself has
none, so this package cannot be published against it). When the workspace
version is bumped, these requirements are bumped with it. Publish from
`gui/`: `cargo publish -p vix` (see `docs/release/index.md`, step 5).

## Tests

- `scripts/check-binary-licenses` (in `scripts/check` and CI): the
  features and binaries table, the license rule, and that the root workspace
  holds no GUI package.
- `gui.yml` clippy and test the whole GUI workspace with every feature,
  this package included (on Windows without `vix-gtk4` and without this
  package, whose `gtk4` feature needs GTK).
- By hand: `cargo package -p vix --no-verify --list` (from `gui/`) lists
  `README.md`, `LICENSE`, `Cargo.toml` and `src/bin/*.rs`; `cargo check -p vix`
  with the default features and with `--no-default-features --features <f>`
  for each GUI feature.

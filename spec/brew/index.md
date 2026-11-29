# Homebrew

Vix publishes to Homebrew through its own tap,
[`vixide/homebrew-tap`](https://github.com/vixide/homebrew-tap) (T879,
T880). Once the tap is added, the terminal editor and each desktop app install
by their own names, on macOS and on Linux:

```sh
brew tap vixide/tap
brew install vix          # the terminal editor: the `vix` command
brew install vix-egui     # the egui desktop app (a cask): vix-egui.app on macOS, an AppImage on Linux
```

Without `brew tap`, the fully qualified names work too:
`brew install vixide/tap/vix`, `brew install --cask vixide/tap/vix-egui`.

| Name | Kind | Installs | Page |
|---|---|---|---|
| `vix` | formula | the `vix` command, its man page (macOS and Linux) | [formula.md](formula.md) |
| `vix-egui`, `vix-gpui`, `vix-iced`, `vix-slint`, `vix-gtk4`, `vix-bui`, `vix-zgui` | cask | macOS: `<name>.app` in `/Applications` and `<name>` on the `PATH`; Linux (all but `vix-gtk4`): `~/Applications/<name>.AppImage` and its desktop entry, so the app chooser shows `<name>` | [casks.md](casks.md) |

## Hard rules

- **One name per program, and it is the program's own name.** The formula
  for the `vix` command is `vix`; each desktop app's cask is its package
  name, and macOS shows that same name in Finder, Launchpad, Spotlight and
  "Open With", as the Linux desktop does in its app chooser and "Open With".
- **One cask per app, for both systems.** One template renders an `on_macos`
  and an `on_linux` part; there is no separate Linux cask name.
- **No formula shares a name with a cask.** `brew install NAME` prefers a
  formula over a cask of the same name, so a GUI formula would hide its
  cask. The GUIs therefore have no Homebrew formula (their `Cargo.toml`
  leaves `homebrew` out of dist's `installers`), and the release removes
  each old one from the tap.
- **Old names keep working.** The tap's `formula_renames.json` maps
  `vix-tui` (the formula's name up to 3.0.0) to `vix`, so `brew upgrade`
  migrates an existing install and `brew install vixide/tap/vix-tui`
  resolves to `vix`.
- **Nothing pushes outside a release.** Only the release's publish job (or a
  manual run of the same workflow behind the release gate) writes to the tap.
- **The tap holds generated files only.** The formula comes from dist, the
  casks from `packaging/homebrew/cask.rb.in`; never edit the tap by hand,
  except to fix a broken release.

## Name clashes

`homebrew/core` has no formula named `vix` and `homebrew/cask` no cask named
`vix` or `vix-*` (checked 2026-11-29 against the GitHub contents of both
repositories). A tap's formula is found by its bare name only while no core
formula has that name: if `homebrew/core` ever adds a `vix`, `brew install
vix` installs that one, and Vix's is `brew install vixide/tap/vix`. The docs
always show the qualified name next to the bare one for this reason.

## How a release publishes

`dist-workspace.toml`'s `publish-jobs` runs `./publish-homebrew`
(`.github/workflows/publish-homebrew.yml`) instead of dist's built-in
`homebrew` job, after `host` has created the GitHub Release, under the same
prerelease condition as the other publish jobs. It has three jobs:

1. **`macos-apps`** (`macos-latest`) downloads the GUIs' macOS archives,
   runs `scripts/desktop-apps release <tag>`, which builds each app bundle,
   zips it and writes `<file>.sha256` beside it ([casks.md](casks.md)), and
   uploads the zips and their checksum files to the release;
2. **`linux-appimages`** (a matrix: `ubuntu-22.04` for x86_64,
   `ubuntu-22.04-arm` for aarch64) downloads the GUIs' glibc archives for its
   architecture, fetches the pinned AppImage tools (`scripts/desktop-apps
   tools`, checksum-verified), runs `scripts/desktop-apps appimages <tag>`
   and uploads the AppImages and their checksum files to the release
   ([casks.md, "Linux"](casks.md#linux));
3. **`publish-homebrew`** (`macos-latest`, after both, as long as the macOS
   job succeeded) downloads the release's `vix.rb` (dist still generates the
   formula: the terminal app keeps `homebrew` in its installers) and both
   jobs' checksum files, renders the casks (`scripts/desktop-apps casks`),
   checks out the tap with `HOMEBREW_TAP_TOKEN` (see
   [`spec/homebrew-tap-token`](../homebrew-tap-token/index.md); no other job
   sees it), runs `scripts/desktop-apps tap` (copy `Formula/vix.rb`, write
   `Casks/*.rb`, remove `Formula/vix-tui.rb` and every GUI formula a cask
   replaces, merge `formula_renames.json`), `brew style --fix` as dist's job
   did, commits and pushes, rebasing up to three times on a concurrent push,
   and fails at the end if any app failed to bundle or a Linux job did not
   finish, after publishing the rest.

The workflow also has `workflow_dispatch` with a `tag` input, gated by
`release-gate.yml` like `linux-packages.yml`, to publish an existing
release again (for example the first release after this change, should its
run fail).

## Tests

- `scripts/desktop-apps check` (in `scripts/check`'s `packaging` step) is a
  static, offline check: `packaging/apps.json` names exactly the front ends
  under `gui/`; each app's Info.plist renders and parses with
  `CFBundleName`, `CFBundleDisplayName` and `CFBundleExecutable` equal to
  its name and a bundle identifier of its own; each cask renders with
  `cask "<name>"`, `app "<name>.app"` in `on_macos` and, for an app with an
  AppImage, `app_image` in `on_linux` and both Linux sums; each desktop entry
  has `Name`, `Icon` and `Exec` from the app's name; an app's Linux source
  agrees with dist (`dist` only where dist builds both glibc targets); an app
  without an AppImage says why; the pinned tools have an `https` URL and a
  sum per architecture; both icons exist (the PNG 256x256); no GUI's dist
  metadata asks for a Homebrew formula; `tui/Cargo.toml` names the formula
  `vix`; and `publish-jobs` runs `./publish-homebrew`, not `homebrew`.
- `scripts/test-desktop-apps` (its own `scripts/check` step, id
  `test-desktop-apps`) renders every plist (`plutil -lint` on macOS), every
  desktop entry (`desktop-file-validate` where installed, else a notice;
  names, `Exec`, `MimeType`) and every cask both macOS-only and with its
  Linux part (`ruby -c` where Ruby exists, and, where Homebrew is installed,
  `brew ruby` loads them as x86_64 and aarch64 Linux and both Macs and checks
  each gets its own URL, sum and artifacts); builds bundles from stand-in
  binaries (a universal one through `lipo` and an ad-hoc signature check on
  macOS); builds an AppImage with stand-in appimagetool and linuxdeploy and
  checks the AppDir layout, `AppRun` and the checksum file; checks that the
  tool download refuses a wrong sum; runs the macOS and Linux release steps on
  fake dist archives with a stand-in `cargo`; renders the casks from
  checksum files; and updates a fake tap.
- `scripts/test-ci` checks that `release.yml`'s `custom-publish-homebrew`
  comes after `host`, that both build jobs of a manual run need the release
  gate, that the tap job needs both, and that neither build job sees
  `HOMEBREW_TAP_TOKEN`.

## Needs the maintainer

- **`HOMEBREW_TAP_TOKEN`** keeps its current scope (contents read and write
  on `vixide/homebrew-tap`): deleting and adding files needs nothing more.
- **An Apple Developer ID** (and notarization credentials) would let the apps
  open without a Gatekeeper prompt; none exists. See
  [casks.md](casks.md), "Signing".
- **Not yet verified on a real release:** the job has never run. The first
  release after this change is its test; until it has run, the install docs'
  `vix` and cask commands describe the next release, not 3.0.0. The Linux
  half (T880) can only be verified there and on a real Linux desktop: see
  [casks.md, "Verified only by a real release on real
  Linux"](casks.md#verified-only-by-a-real-release-on-real-linux).

# Homebrew

Vix publishes to Homebrew through its own tap,
[`vixide/homebrew-tap`](https://github.com/vixide/homebrew-tap) (T879).
Once the tap is added, the terminal editor and each desktop app install by
their own names:

```sh
brew tap vixide/tap
brew install vix          # the terminal editor: the `vix` command
brew install vix-egui     # the egui desktop app: vix-egui.app (a cask)
```

Without `brew tap`, the fully qualified names work too:
`brew install vixide/tap/vix`, `brew install --cask vixide/tap/vix-egui`.

| Name | Kind | Installs | Page |
|---|---|---|---|
| `vix` | formula | the `vix` command, its man page (macOS and Linux) | [formula.md](formula.md) |
| `vix-egui`, `vix-gpui`, `vix-iced`, `vix-slint`, `vix-gtk4`, `vix-bui`, `vix-zgui` | cask | `<name>.app` in `/Applications`, and `<name>` on the `PATH` (macOS only) | [casks.md](casks.md) |

## Hard rules

- **One name per program, and it is the program's own name.** The formula
  for the `vix` command is `vix`; each desktop app's cask is its package
  name, and macOS shows that same name in Finder, Launchpad, Spotlight and
  "Open With".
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
prerelease condition as the other publish jobs. On `macos-latest` it:

1. downloads the release's `vix.rb` (dist still generates the formula: the
   terminal app keeps `homebrew` in its installers) and the GUIs' macOS
   archives;
2. runs `scripts/macos-app release <tag>`, which builds each app bundle,
   zips it, writes `<file>.sha256` beside it and renders its cask
   ([casks.md](casks.md));
3. uploads the zips and their checksum files to the release;
4. checks out the tap with `HOMEBREW_TAP_TOKEN` (see
   [`spec/homebrew-tap-token`](../homebrew-tap-token/index.md)), runs
   `scripts/macos-app tap` (copy `Formula/vix.rb`, write `Casks/*.rb`,
   remove `Formula/vix-tui.rb` and every GUI formula a cask replaces, merge
   `formula_renames.json`), `brew style --fix` as dist's job did, commits
   and pushes, rebasing up to three times on a concurrent push;
5. fails at the end if any app failed to bundle, after publishing the rest.

The workflow also has `workflow_dispatch` with a `tag` input, gated by
`release-gate.yml` like `linux-packages.yml`, to publish an existing
release again (for example the first release after this change, should its
run fail).

## Tests

- `scripts/macos-app check` (in `scripts/check`'s `packaging` step) is a
  static, offline check: `packaging/macos/apps.json` names exactly the
  front ends under `gui/`; each app's Info.plist renders and parses with
  `CFBundleName`, `CFBundleDisplayName` and `CFBundleExecutable` equal to
  its name and a bundle identifier of its own; each cask renders with
  `cask "<name>"` and `app "<name>.app"`; the icon exists; no GUI's dist
  metadata asks for a Homebrew formula; `tui/Cargo.toml` names the formula
  `vix`; and `publish-jobs` runs `./publish-homebrew`, not `homebrew`.
- `scripts/test-macos-app` (its own `scripts/check` step) renders every
  plist (`plutil -lint` on macOS) and cask (`ruby -c` where Ruby exists),
  builds bundles from stand-in binaries (a universal one through `lipo` and
  an ad-hoc signature check on macOS), checks the zip and that
  `scripts/verify-release` accepts its checksum file, runs the release step
  on fake dist archives with a stand-in `cargo`, and updates a fake tap.
- `scripts/test-ci` checks that `release.yml`'s `custom-publish-homebrew`
  comes after `host` and that a manual run needs the release gate.

## Needs the maintainer

- **`HOMEBREW_TAP_TOKEN`** keeps its current scope (contents read and write
  on `vixide/homebrew-tap`): deleting and adding files needs nothing more.
- **An Apple Developer ID** (and notarization credentials) would let the apps
  open without a Gatekeeper prompt; none exists. See
  [casks.md](casks.md), "Signing".
- **Not yet verified on a real release:** the job has never run. The first
  release after this change is its test; until it has run, the install docs'
  `vix` and cask commands describe the next release, not 3.0.0.

# Homebrew: the desktop app casks

Part of [`spec/brew`](index.md).

Each of the seven desktop front ends in `gui/` ships as a macOS application
bundle and a Homebrew cask of the same name:

| Cask | Bundle | Bundle identifier | Built from | Architectures | Needs |
|---|---|---|---|---|---|
| `vix-egui` | `vix-egui.app` | `io.github.vixide.vix-egui` | dist's macOS archives | universal (Apple silicon, Intel) | — |
| `vix-gpui` | `vix-gpui.app` | `io.github.vixide.vix-gpui` | dist's macOS archives | universal | — |
| `vix-iced` | `vix-iced.app` | `io.github.vixide.vix-iced` | dist's macOS archives | universal | — |
| `vix-slint` | `vix-slint.app` | `io.github.vixide.vix-slint` | dist's macOS archives | universal | — |
| `vix-gtk4` | `vix-gtk4.app` | `io.github.vixide.vix-gtk4` | `cargo build` in the publish job | Apple silicon | Homebrew's `gtk4` (`depends_on formula: "gtk4"`) |
| `vix-bui` | `vix-bui.app` | `io.github.vixide.vix-bui` | `cargo build` in the publish job | Apple silicon | — (CMake at build time only) |
| `vix-zgui` | `vix-zgui.app` | `io.github.vixide.vix-zgui` | `cargo build` in the publish job | Apple silicon | — |

`brew install vix-egui` (with the tap added; `brew install --cask
vixide/tap/vix-egui` without it) puts `vix-egui.app` in `/Applications`
and links `vix-egui` into Homebrew's `bin`, so it still starts from a
terminal with file arguments. All seven are listed in one file,
`packaging/macos/apps.json` (name, toolkit, source, architecture, formula
dependencies), which `scripts/macos-app` reads; there is one Info.plist
template and one cask template for all of them.

## The bundle

`scripts/macos-app bundle` assembles:

```text
<name>.app/Contents/Info.plist          packaging/macos/Info.plist.in, filled in
<name>.app/Contents/PkgInfo             APPL????
<name>.app/Contents/MacOS/<name>        the release binary (lipo -create for universal)
<name>.app/Contents/Resources/vix.icns  packaging/macos/vix.icns
```

- **The name macOS shows** is `CFBundleName` = `CFBundleDisplayName` =
  the package name, and the bundle directory has the same name, so Finder,
  Launchpad, Spotlight, the Dock and "Open With" all show exactly
  `vix-egui` (or `vix-gpui`, …). `CFBundleExecutable` is the binary of
  that name.
- **Document types.** `CFBundleDocumentTypes` declares the role `Editor`
  with rank `Alternate` for `public.text`, `public.plain-text`,
  `public.utf8-plain-text`, `public.source-code`, `public.script`,
  `public.shell-script`, `public.json`, `public.xml`, `public.yaml`,
  `public.comma-separated-values-text`, `public.tab-separated-values-text`
  and `net.daringfireball.markdown`, so "Open With" lists each app for text
  and source files (types that conform to these, such as `public.rust-source`
  or `public.python-script`, are covered) without making it the default
  editor. Decision, following MacVim: an `Alternate` rank, never `Owner`.
- **Other keys:** `CFBundleIdentifier` `io.github.vixide.<name>` (from the
  project's site domain), `CFBundleShortVersionString` and `CFBundleVersion`
  the release version, `LSMinimumSystemVersion` 11.0,
  `LSApplicationCategoryType` developer tools, `NSHighResolutionCapable`.
- **Icon.** `packaging/macos/vix.icns`, made from the site's favicon
  (`vixide.github.io/static/assets/favicon.svg`) with `rsvg-convert` at
  16–1024 px and `iconutil`. All seven apps share it.
- **Release asset:** `<name>-universal-apple-darwin.app.zip` (or
  `<name>-aarch64-apple-darwin.app.zip`), made with `ditto -c -k
  --keepParent`, and `<file>.sha256` in dist's `<hash> *<file>` format,
  which `scripts/verify-release` accepts.
- **Launching from Finder** gets a minimal environment; every front end
  already re-execs itself once with the login shell's `PATH` (see
  [`gui/spec`](../../gui/spec/index.md)).

## The cask

`packaging/homebrew/cask.rb.in` renders, per app: `version`, the zip's
`sha256`, its release URL, `name` and `desc`, a `livecheck` on the latest
GitHub release, `depends_on macos: ">= :big_sur"`, `depends_on arch: :arm64`
for the Apple-silicon-only apps, `depends_on formula: "gtk4"` for
`vix-gtk4`, `app "<name>.app"`, `binary` for the executable, a `zap` of
the saved application state only (the settings in `~/.config/vix` are shared
with the terminal editor and stay), and the signing caveat below.

## Signing

There is no Apple Developer ID and no notarization. Each bundle is signed
**ad hoc** (`codesign --sign -`) so the universal binary and the bundle carry
a consistent signature, which Apple silicon requires to run at all. Gatekeeper
still treats a downloaded ad-hoc app as unverified, so every cask's
`caveats` says so and gives both ways in: Control-click → Open once, or
`xattr -dr com.apple.quarantine /Applications/<name>.app`. The cask does not
strip the quarantine flag itself. With a Developer ID, the publish job would
sign with it (hardened runtime), notarize with `notarytool` and staple, and
the caveat would go; that needs the maintainer's Apple account and the
secrets `APPLE_DEVELOPER_ID_P12`, its password and a notarization API key.

## Why three apps are Apple-silicon only

`vix-gtk4`, `vix-bui` and `vix-zgui` have no dist release builds (`dist =
false`: GTK 4 must come from Homebrew at run time, and BUI and zgui are not
released through dist), so the publish job builds them with `cargo build
--release --locked` on its `macos-latest` (Apple silicon) runner. An Intel
build would need a second runner, and for `vix-gtk4` an Intel Homebrew GTK.
Intel Macs install those three with `cargo install --locked <name>`.
`vix-gtk4.app` links Homebrew's GTK 4 libraries under `/opt/homebrew`, which
the cask's `depends_on formula: "gtk4"` installs.

## From the old GUI formulas

Up to 3.0.0 `vix-egui`, `vix-gpui`, `vix-iced` and `vix-slint` were dist
formulas (a bare binary, also on Linux) and `vix-zgui` a hand-written
formula that compiled the crate. The release removes them from the tap, so:

- on macOS, an existing formula install stays until removed: `brew uninstall
  vix-egui && brew install --cask vixide/tap/vix-egui` (the cask's `binary`
  link would otherwise collide with the formula's);
- on Linux, where casks do not apply, the GUIs install from the release's
  `.deb`, `.rpm` and Arch packages
  ([`spec/linux-packages`](../linux-packages/index.md)), the shell
  installer, or `cargo install --locked <name>`.

Decision: no `tap_migrations.json` entry. That file moves a name to another
tap; here the tap and the name stay the same and only the kind changes, so
the one manual step above is documented instead of relying on a migration
Homebrew does not describe for this case.

## Known limits

- **"Open With" starts the app but does not yet open the file.** macOS hands
  the chosen file to a running bundle as an "open documents" Apple event,
  not as a command-line argument, and none of the front ends handles that
  event yet (eframe and the other winit-based toolkits do not expose it, and
  wiring it up needs a per-toolkit hook). The app opens with its usual
  start-up state. A file given on the command line, including through the
  cask's `binary` link, opens as before.

# Homebrew: the desktop app casks

Part of [`spec/brew`](index.md).

Each of the seven desktop front ends in `gui/` ships as a macOS application
bundle, six of them also as a Linux AppImage (T880), and each as one Homebrew
cask of the same name that installs whichever fits the system:

| Cask | Bundle | Bundle identifier | macOS built from | macOS architectures | Linux AppImage (x86_64, aarch64) | Needs |
|---|---|---|---|---|---|---|
| `vix-egui` | `vix-egui.app` | `io.github.vixide.vix-egui` | dist's macOS archives | universal (Apple silicon, Intel) | from dist's glibc archives | — |
| `vix-gpui` | `vix-gpui.app` | `io.github.vixide.vix-gpui` | dist's macOS archives | universal | from dist's glibc archives | — |
| `vix-iced` | `vix-iced.app` | `io.github.vixide.vix-iced` | dist's macOS archives | universal | from dist's glibc archives | — |
| `vix-slint` | `vix-slint.app` | `io.github.vixide.vix-slint` | dist's macOS archives | universal | from dist's glibc archives | — |
| `vix-gtk4` | `vix-gtk4.app` | `io.github.vixide.vix-gtk4` | `cargo build` in the publish job | Apple silicon | none (see [Linux](#linux)) | Homebrew's `gtk4` (`depends_on formula: "gtk4"`) |
| `vix-bui` | `vix-bui.app` | `io.github.vixide.vix-bui` | `cargo build` in the publish job | Apple silicon | `cargo build` in the publish job | — (CMake at build time only) |
| `vix-zgui` | `vix-zgui.app` | `io.github.vixide.vix-zgui` | `cargo build` in the publish job | Apple silicon | `cargo build` in the publish job | — |

`brew install vix-egui` (with the tap added; `brew install --cask
vixide/tap/vix-egui` without it) puts `vix-egui.app` in `/Applications`
and links `vix-egui` into Homebrew's `bin` on macOS, so it still starts
from a terminal with file arguments; on Linux it installs the AppImage and its
desktop entry (see [Linux](#linux)). All seven are listed in one file,
`packaging/apps.json` (name, toolkit, macOS source and architecture, formula
dependencies, Linux source, the Linux MIME types and the pinned AppImage
tools), which `scripts/desktop-apps` reads; there is one Info.plist template,
one `.desktop` template, one `AppRun` template and one cask template for all
of them.

## The bundle

`scripts/desktop-apps bundle` assembles:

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

`packaging/homebrew/cask.rb.in` is the one template for every app and both
systems. It renders, per app: `version`, the checksums, the release URL,
`name` and `desc`, a `livecheck` on the latest GitHub release, and

- an `on_macos` block: `depends_on macos: :big_sur` (Big Sur or newer),
  `depends_on arch: :arm64` for the Apple-silicon-only apps, `app
  "<name>.app"`, `binary` for the executable, a `zap` of the saved
  application state only (the settings in `~/.config/vix` are shared with the
  terminal editor and stay), and the signing caveat below;
- for an app with an AppImage, an `on_linux` block: `app_image
  "<name>-#{arch}.AppImage", target: "<name>.AppImage"`.

An app with an AppImage declares `arch arm: "aarch64", intel: "x86_64"` and
picks its download with `on_system_conditional macos:
"<macOS target>.app.zip", linux: "#{arch}.AppImage"`; its `sha256` is
per system and architecture (`arm:`, `intel:` (the same universal zip; left
out for an Apple-silicon-only app), `arm64_linux:`, `x86_64_linux:`), the
layout Homebrew's own `OnSystemConditionals` cop asks for. A macOS-only cask
(`vix-gtk4`) has one `sha256`, no `on_linux` block, and its `depends_on`
lines at the top level, so on Linux `brew install vix-gtk4` stops with
Homebrew's "requires macOS" message instead of failing on a missing URL.
`depends_on formula: "gtk4"` stays `vix-gtk4`'s.

`scripts/desktop-apps casks` renders every cask from the `.sha256` files the
macOS and Linux jobs produced. The macOS zip's sum is required; an app with
an AppImage whose two Linux sums are not both there gets a macOS-only cask and
a warning, and the publish job fails at its end (after updating the tap).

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

## Linux

On Linux (Homebrew on Linux), `brew install vix-egui` downloads
`vix-egui-x86_64.AppImage` or `vix-egui-aarch64.AppImage` and its
`app_image` stanza (Homebrew's `Cask::Artifact::AppImage`) moves it to
`~/Applications/vix-egui.AppImage`, reads the `.desktop` entry and the icon
embedded in the image (with `--appimage-extract`), rewrites the entry's
`Exec` to the installed path and its `Icon` to a copy of the icon, writes
it to `~/.local/share/applications/vix-egui.desktop` and refreshes the
MIME cache. The desktop's app chooser, launcher and "Open With" then show
**vix-egui**, the package name, as macOS does. `brew uninstall` removes the
entry again. There is no `binary` link on Linux: Homebrew's `app_image`
does not expose its install directory to a `binary` stanza, and the
launcher is the point; from a terminal, run `~/Applications/vix-egui.AppImage
FILE` or install the `.deb`/`.rpm`, which puts `vix-egui` on the `PATH`.

### The AppImage

`scripts/desktop-apps appimage` (one app) and `appimages` (every app, the
release step) assemble:

```text
<name>.AppDir/AppRun                       packaging/linux/AppRun.in: exec usr/bin/<name> "$@"
<name>.AppDir/<name>.desktop               packaging/linux/app.desktop.in, filled in
<name>.AppDir/<name>.png, .DirIcon         packaging/linux/vix.png (256x256)
<name>.AppDir/usr/bin/<name>               the release binary
<name>.AppDir/usr/lib/…                    the libraries linuxdeploy copies in
<name>.AppDir/usr/share/applications/<name>.desktop
<name>.AppDir/usr/share/icons/hicolor/256x256/apps/<name>.png
```

- **The desktop entry**: `Type=Application`, `Name=<name>`, `Exec=<name>
  %F`, `Icon=<name>`, `Terminal=false`, `Categories=Development;TextEditor;`,
  `GenericName=Text Editor`, `Comment` naming the toolkit, `Keywords`, and a
  `MimeType` list from `packaging/apps.json`: `text/plain` first, then
  Markdown, C and C++, Rust, Python, Go, Java, JavaScript, shell, JSON, XML,
  YAML, TOML, CSV, TSV, CSS, Makefile and CMake types, under their
  shared-mime-info names. Listing a type puts the app in "Open With" for it;
  it does not make the app the default, which stays the user's choice (the
  Linux counterpart of the macOS `Alternate` rank). `%F` hands the chosen
  files to the app as arguments, which every front end already opens, so on
  Linux "Open With" opens the file (unlike macOS, see [Known
  limits](#known-limits)).
- **The icon**: `packaging/linux/vix.png`, the 256 px image of
  `packaging/macos/vix.icns` (so of the site's favicon), extracted with
  `iconutil -c iconset`.
- **Libraries**: linuxdeploy copies in the shared libraries the binary links
  (its ELF `NEEDED` entries), except those its exclude list leaves to the
  system (glibc, libGL/EGL, X11, fontconfig, freetype and the like), and sets
  the binary's `RUNPATH` to them. What the front ends load with `dlopen`
  (Vulkan or GL drivers, Wayland and X11 client libraries, xkbcommon) comes
  from the system, as for the `.deb`/`.rpm`: a desktop session has them.
  The binaries are glibc builds from `ubuntu-22.04` runners, so the
  AppImages need glibc 2.35 or newer, like the Linux packages.
- **Tools, pinned**: appimagetool 1.9.1, the type 2 runtime 20251108 (passed
  with `--runtime-file`, so appimagetool downloads nothing) and linuxdeploy
  1-alpha-20251107-1, each per architecture, with their SHA-256 in
  `packaging/apps.json`. `scripts/desktop-apps tools` downloads them and
  refuses (and deletes) any whose sum differs; none comes from a `continuous`
  build. Each runs with `APPIMAGE_EXTRACT_AND_RUN=1` (no FUSE on the
  runners). appimagetool runs with `--no-appstream` (there is no AppStream
  metadata) and validates the desktop entry with its own
  desktop-file-validate.
- **Release assets**: `<name>-x86_64.AppImage` and
  `<name>-aarch64.AppImage`, each with `<file>.sha256` in dist's `<hash>
  *<file>` format, which `scripts/verify-release` accepts. Unsigned: the
  AppImage signature (`--sign`) needs a GPG key the project does not have,
  and Homebrew checks the cask's `sha256` anyway.
- **Built where**: the `linux-appimages` job of `publish-homebrew.yml`, a
  matrix of `ubuntu-22.04` (x86_64) and `ubuntu-22.04-arm` (aarch64), the
  runners dist builds the GUI archives on. `vix-egui`, `vix-gpui`,
  `vix-iced` and `vix-slint` come from the release's
  `<name>-<arch>-unknown-linux-gnu.tar.xz`; `vix-bui` and `vix-zgui` (no
  dist archives) are built there with `cargo build --release --locked`.

### Which apps have no AppImage, and why

Decisions (T880), each the conservative choice:

- **`vix-gtk4`: none.** It links the system GTK 4. An AppImage would have to
  bundle GTK 4 with its loaders, schemas, themes and input modules
  (linuxdeploy's gtk plugin), and that plugin's GTK 4 support is not
  reliable enough to ship; an image that relies on the host's GTK 4 instead
  breaks the AppImage promise and would fail without a message on a system
  that lacks it. Linux users install it with `cargo install --locked
  vix-gtk4` against their distribution's GTK 4. `packaging/apps.json` says
  `"linux": "none"` with this reason, and its cask stays macOS only.
- **`vix-bui`: included.** Its licensing allows it: Vix's `vix-bui` is
  GPL-3.0-only and BUI GPL-2.0-or-later, and the AppImage is built from the
  tagged, published source. Its toolchain (CMake and the X11 headers for
  BUI's C kit) is the one `gui.yml` already builds it with on both Linux
  runners. BUI loads libX11 at run time, from the system.
- **`vix-zgui`: included**, built like `vix-bui`.

### Verified only by a real release on real Linux

The tests run the scripts with stand-in tools (no network, no build) and,
where Homebrew is installed, load the rendered casks as Linux and macOS on
both architectures with `Homebrew::SimulateSystem`. They cannot show that:

- the pinned appimagetool, runtime and linuxdeploy run on the runners and
  produce an image that starts (FUSE-less extract-and-run included);
- linuxdeploy's library copy leaves nothing missing on other distributions;
- `brew install vix-egui` on a real Linux desktop (GNOME, KDE) installs the
  entry so the app chooser and "Open With" list **vix-egui** with its icon,
  and `brew uninstall` removes it;
- `vix-bui` and `vix-zgui` build on `ubuntu-22.04-arm` in the release job.

The first release after T880 is that test.

## From the old GUI formulas

Up to 3.0.0 `vix-egui`, `vix-gpui`, `vix-iced` and `vix-slint` were dist
formulas (a bare binary, also on Linux) and `vix-zgui` a hand-written
formula that compiled the crate. The release removes them from the tap, so:

- on macOS, an existing formula install stays until removed: `brew uninstall
  vix-egui && brew install --cask vixide/tap/vix-egui` (the cask's `binary`
  link would otherwise collide with the formula's);
- on Linux, the casks apply from T880 on (see [Linux](#linux)); an old
  formula install is removed the same way (`brew uninstall vix-egui && brew
  install --cask vixide/tap/vix-egui`). The GUIs also install from the
  release's `.deb`, `.rpm` and Arch packages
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
  cask's `binary` link, opens as before. On Linux the desktop entry's `%F`
  passes the file as an argument, so "Open With" opens it there.

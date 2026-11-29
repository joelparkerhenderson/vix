# Linux packages

Every release carries native Linux packages beside dist's archives and
installers (T668), so Linux users can install with their own package manager:

| Distribution | Format | Install |
|---|---|---|
| Debian, Ubuntu and derivatives | `.deb` | `sudo apt install ./vix-tui_<version>-1_amd64.deb` |
| Fedora, RHEL, Rocky, Alma, openSUSE | `.rpm` | `sudo dnf install ./vix-tui-<version>-1.x86_64.rpm` |
| Alpine | `.apk` (`vix-tui`, x86_64) | `sudo apk add --allow-untrusted ./vix-tui-<version>-r1.apk` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U ./vix-tui-<version>-1-x86_64.pkg.tar.zst` |

`apt`, `dnf` and `pacman` also accept the release URL directly for `.rpm`
(`dnf install https://…`); for `.deb` download the file first.

## What is packaged

- **Packages:** `vix-tui` (the `vix` command) and six desktop GUIs:
  `vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint`, which dist releases,
  and `vix-bui` and `vix-zgui` (T882), which it does not (`dist = false`).
  `vix-gtk4` has no package: it links the system GTK 4, which differs too
  much between distributions to build once for all of them
  (`cargo install --locked vix-gtk4`).
- **Architectures:** x86_64 (`amd64`) and aarch64 (`arm64`).
- **No rebuild.** `scripts/build-linux-packages` repackages the binaries in
  the release's own `<package>-<target>.tar.xz` archives with
  [nfpm](https://nfpm.goreleaser.com/), so a package's binary is
  byte-for-byte the one in the archive.
- **vix-bui and vix-zgui (T882).** They have no release archives, so the
  workflow builds them itself, before packaging (see "Pipeline"):
  `scripts/desktop-apps archives <version> --arch <arch> --out <dir>` builds
  every app whose `packaging/apps.json` entry says `"linux": "build"` with
  the same `cargo build --release --locked` the AppImage job uses
  ([`spec/brew/casks.md`](../brew/casks.md#linux)), and packs each as dist
  would: `<package>-<arch>-unknown-linux-gnu.tar.xz` holding
  `<package>-<arch>-unknown-linux-gnu/` with the binary, the app's own
  `LICENSE`, `README.md` and `CHANGELOG.md` (owners and times fixed, so
  the archive depends only on its files). `scripts/build-linux-packages`
  then treats them as release archives, so these packages too carry
  byte-for-byte the binary that was built. The archives are workflow
  artifacts, not release assets: a release still has no `vix-bui` or
  `vix-zgui` archive or installer. The build-time libraries come from
  `scripts/gui-build-deps`, the one list `gui.yml` and the AppImage job
  use too.
- **Files:**
  - the binary in `/usr/bin`
  - the license in `/usr/share/licenses/<package>/` (and, for `.deb`,
    `/usr/share/doc/<package>/copyright`)
  - README and CHANGELOG in `/usr/share/doc/<package>/`
  - `vix(1)` in `/usr/share/man/man1/` (`vix-tui`)
  - a `.desktop` launcher in `/usr/share/applications/` (each GUI), named
    by the package (`Name=vix-egui`, as the Homebrew casks name the app; see
    [`spec/brew/casks.md`](../brew/casks.md)), with `GenericName=Text Editor`
    and the toolkit in `Comment`
- **License field:** each package declares its binary's own license, read
  from its `Cargo.toml` (see [`spec/license/index.md`](../license/index.md),
  "Binary licenses"), so `vix-slint` and `vix-bui` are GPL-3.0-only and
  `vix-zgui` has the `gui/` workspace's license (`license.workspace =
  true`).

## Which build, and what it needs

- **Most packages are glibc builds**, needing glibc 2.35 or newer: every
  `.deb`, every Arch package, every GUI package, and the aarch64 packages
  (Ubuntu 22.04+, Debian 12+, Fedora 36+, RHEL/Rocky 10).
- **Static musl `vix-tui` (T670).** The release's
  `x86_64-unknown-linux-musl` build is fully static (no libc dependency;
  verified on real Alpine). `scripts/build-linux-packages` packages it as
  the Alpine `.apk` and as the x86_64 `vix-tui` `.rpm`, so that `.rpm`
  also installs on RHEL/Rocky 8 and 9 (older glibc). It declares no
  dependencies. Only `vix-tui` has a musl build; if a release lacks the
  archive, the x86_64 `.rpm` falls back to the glibc build and no `.apk`
  is made. The `.apk` is unsigned (install with `--allow-untrusted`).
  `scripts/test-build-linux-packages` tests this selection with a stub nfpm.
- **Dependencies.** The packages declare glibc, plus each binary's directly
  linked libraries:
  - `vix-gpui`: xkbcommon, xkbcommon-x11, xcb
  - `vix-slint`: fontconfig
  - `vix-bui`: the C++ runtime (`libstdc++6`, `libstdc++`; Arch's
    `gcc-libs`, already there for glibc), since BUI's C kit carries Blender
    C++ sources. Its FreeType is vendored and linked in.
  - `vix-zgui`: fontconfig (zgui's text stack uses fontique without its
    `fontconfig-dlopen` feature, so it links `libfontconfig.so.1`)
- **Run-time libraries.** The GUIs load the windowing and GPU libraries with
  `dlopen`, so these never appear as linked libraries: xkbcommon, Wayland or
  X11 with Xcursor/Xrandr/Xi, and Vulkan (`vix-gpui`, `vix-iced`,
  `vix-zgui`) or EGL/GL (`vix-egui`, `vix-slint`).
  - `vix-bui` loads only libX11 (BUI's X11 window host) and fontconfig
    (fontique's `fontconfig-dlopen`). BUI has no Wayland host, so on a
    Wayland session it runs through XWayland, and it draws in software:
    `vix-bui` builds BUI without its OpenGL renderer (no `gpu` feature).
  - A dependency is listed once: a run-time library that is also linked
    is a dependency, not also a recommendation.
  - `.deb` and `.rpm` list them as *recommends*.
  - Arch lists them as dependencies, because pacman has no recommends.

## Pipeline

- **Release.** `.github/workflows/linux-packages.yml` is a dist custom
  publish job (`publish-jobs = ["./publish-homebrew", "./publish-npm", "./linux-packages"]` in
  `dist-workspace.toml`), so it runs after the GitHub Release is created. It:
  1. builds `vix-bui` and `vix-zgui` in the `gui-archives` job, a matrix
     over x86_64 on `ubuntu-22.04` and aarch64 on `ubuntu-22.04-arm` (the
     runners dist builds the other GUIs on, so the same glibc 2.35), from
     the tagged sources, and hands the archives to the next job as workflow
     artifacts. It needs the release gate on a manual run, as the packaging
     job does, and sees no secrets (`contents: read`);
  2. downloads the release's Linux archives and adds those two;
  3. builds the packages;
  4. install-tests them on Debian 12, Ubuntu 22.04, Fedora 41 and Arch. Each test checks that the package manager resolves the
     dependencies, `vix --version` runs, and every GUI package built is
     installed and its `ldd` has no "not found". The static `.apk` is
     tested on `alpine:3` and the `vix-tui` `.rpm` also on Rocky 8 and 9;
  5. uploads the packages and `linux-packages.sha256` to the release;
  6. fails the run if any of the seven packages has no `.deb` for either
     architecture, or `gui-archives` failed. This comes after the upload,
     so a failed `vix-bui` or `vix-zgui` build leaves only that package
     out of the release (the same choice as the AppImage job);
  7. rebuilds and publishes the apt and dnf repositories, once a signing key
     is configured (see "Package repositories").
- **Manual run.** The same workflow can be run by hand (`workflow_dispatch`
  with a tag) to add packages to an existing release. `gui-archives`
  builds the tag's own sources, so for a tag older than T882 (without
  `scripts/desktop-apps archives`) that job fails and only the other five
  packages are uploaded.
- **Locally.** `python3 scripts/build-linux-packages --version <v>
  --archives <dir> --out <dir>` uses nfpm from `PATH`, or otherwise the
  pinned `goreleaser/nfpm` image through docker or podman.

## Package repositories

A signed APT repository and a signed RPM repository (T669), so
`apt install vix-tui` and `dnf install vix-tui` work from a configured
source and updates arrive through `apt upgrade` and `dnf upgrade`. The
build and the CI job exist; they switch on once the maintainer adds a signing
key and a host (see "Switching it on"). Until then nothing is published.

- **Builder.** `python3 scripts/build-package-repos --packages <dir> --out
  <dir> [--keep <published tree>] [--keep-versions 5] [--base-url <url>]`
  writes a static tree from the release's `.deb` and `.rpm` files:
  - `apt/`: `dists/stable/main/binary-{amd64,arm64}/Packages` and
    `Packages.gz`, `dists/stable/Release` (`MD5Sum` and `SHA256` of every
    index), `InRelease` (clearsigned) and `Release.gpg` (detached), and the
    packages in `pool/main/v/<package>/`. The `Packages` entries are
    written by the script from each package's own `control` file, read with
    the Python standard library (`control.tar.gz`, `.xz`, or `.zst`
    through Python 3.14, a `zstd` command or else `dpkg-deb`); no
    `apt-ftparchive` is needed.
  - `rpm/`: the packages in `rpm/packages/` and `rpm/repodata/` from
    `createrepo_c`, with `repomd.xml.asc` (detached signature). The
    script runs `createrepo_c` from `PATH`, or else in the pinned
    `fedora:41` image through podman or docker (podman first;
    `VIX_CONTAINER_CLI` picks the command).
  - `vix-archive-keyring.gpg` (the public key, binary, for `Signed-By`),
    `vix.asc` (armored, for dnf's `gpgkey`), `vix.sources` (a deb822
    source with `Signed-By: /etc/apt/keyrings/vix-archive-keyring.gpg`),
    `vix.repo` (`gpgcheck=1`, `repo_gpgcheck=1`), and `.nojekyll` so
    GitHub Pages serves every file as it is.
- **One suite.** `stable`, component `main`, for amd64 and arm64; the
  `.rpm` repository holds x86_64 and aarch64 together and dnf picks the
  architecture. The musl `vix-tui` `.rpm` is in it, so it also serves
  RHEL/Rocky 8 and 9.
- **Older versions.** `--keep` merges the packages of the published tree, so
  a user can still install or downgrade to a recent version. Only the newest
  `--keep-versions` (default 5) versions of each package and architecture
  stay, per format, ordered as dpkg orders versions. A new file with the same
  name as a kept one replaces it.
- **Signing.** gpg, with the armored private key in `VIX_PACKAGES_GPG_KEY`
  and its passphrase in `VIX_PACKAGES_GPG_PASSPHRASE`, imported into a
  throwaway `GNUPGHOME` that is deleted afterwards; the script never uses
  the caller's own keyring. Without a key it refuses to run unless given
  `--unsigned` (for tests). The `.rpm` packages are signed when they are
  built: with the same variables set, `scripts/build-linux-packages` adds
  nfpm's `rpm.signature`, so the `.rpm` files attached to the release are
  signed too. The `.deb` files stay unsigned, as usual for APT, where the
  signed `Release` covers them by hash.
- **CI.** The `package-repos` job of `linux-packages.yml` runs after the
  upload. Without the secret `VIX_PACKAGES_GPG_KEY` it prints a notice and
  does nothing. With it, it installs `createrepo-c` and `gnupg`, downloads
  the release's `.deb` and `.rpm` files, clones the current tree of the
  repository named by the Actions variable `VIX_PACKAGES_REPO` (for
  `--keep`), builds, and pushes the tree to that repository's `main` as a
  single commit (`--force`, so old package files don't stay in its history),
  with the token secret `VIX_PACKAGES_TOKEN`. The job's own token only reads
  (`contents: read`); the signing secrets are given only to the two steps
  that sign. A key without the token or the variable fails the job. Optional
  variables: `VIX_PACKAGES_URL` (default `https://vixide.github.io/packages/`)
  and `VIX_PACKAGES_KEEP` (default 5). GitHub Pages serves at most 1 GB, so
  lower `VIX_PACKAGES_KEEP` if the tree grows past it.
- **Tests.** `scripts/test-build-package-repos` (its own `scripts/check`
  step, id `test-build-package-repos`, and a release check) builds tiny real
  `.deb` files (one with `dpkg-deb` when installed, one in pure Python),
  checks every `Packages` field and `Release` hash, the pool layout,
  `--keep` and `--keep-versions`, and with a throwaway gpg key that
  `InRelease`, `Release.gpg` and `repomd.xml.asc` verify with `gpgv`
  against the published keyring (a stub `createrepo_c` stands in for the
  real one). The signature checks are skipped with a message when gpg or
  gpgv is missing; the APT checks always run.
- **Users.** [`docs/linux-repositories/index.md`](../../docs/linux-repositories/index.md)
  shows the apt and dnf setup.

### Switching it on

The maintainer, once:

1. makes a signing key (for example `gpg --quick-gen-key "Vix packages
   <…>" ed25519 sign 3y`) and stores `gpg --armor --export-secret-keys` as
   the Actions secret `VIX_PACKAGES_GPG_KEY` and its passphrase as
   `VIX_PACKAGES_GPG_PASSPHRASE`;
2. creates the repository `vixide/packages`, turns on GitHub Pages for its
   `main` branch, and sets the Actions variable `VIX_PACKAGES_REPO` to
   `vixide/packages`;
3. stores a token that may push to it (a fine-grained token with *Contents:
   write* on that repository only) as `VIX_PACKAGES_TOKEN`;
4. runs **Actions → Linux packages → Run workflow** for the latest release.

## Not yet

- **Distribution archives.** Getting Vix into Debian, Fedora, Alpine or the
  AUR proper is a packaging and maintenance commitment per distribution, not
  a build step.
- **Signatures.** Until the signing key exists (see "Package
  repositories"), the `.deb` and `.rpm` packages are unsigned. Use the
  release's `linux-packages.sha256` to verify downloads.

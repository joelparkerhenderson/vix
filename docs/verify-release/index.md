# Verifying a Vix download

For administrators installing Vix: for each way Vix is distributed, what
produced the file, what to check it against, what that check actually proves,
and the exact command. It was written for audit item PQ-09 (T870).

Three kinds of evidence appear below, and they answer different questions:

- **A signed manifest** (`SHA256SUMS` with `SHA256SUMS.sig`) ties every file it lists
  to the maintainer's SSH signing key. Only releases made with
  `scripts/release-local` have one. So far that is 2.0.0 alone.
- **Checksums** (`<file>.sha256`, `sha256.sum`, `linux-packages.sha256`) come from the same
  release page as the files. They prove that the download is complete and is
  the file that page lists. They do not prove who made it: someone who can
  change the page can change both.
- **Registry integrity and provenance** (Homebrew, npm, crates.io) is checked
  by the package manager against its own index or registry. Trust rests on
  that registry and on the account or workflow allowed to publish to it.

The **SBOMs** (`<program>.cdx.xml`) list what a program was built from. They are
evidence for a dependency review, not a way to check the binaries.

## Routes at a glance

One row per way Vix is distributed (T813): the artifact, who signed it, what
the check is trusted through, the command, and what a real download of it
gave. "Signer: none" means only a checksum from the same page or registry
stands behind the file.

| Route | Artifact | Signer | Trust source | Command | Real download (2026-12-02) |
|---|---|---|---|---|---|
| Release archives (2.0.1 and later) | `vix-tui-<target>.tar.xz` (`.zip` on Windows), one per GUI too | none | the GitHub Release page (HTTPS) | `scripts/verify-release DIR`, or `sha256sum -c <archive>.sha256` | 3.1.0 `vix-tui-aarch64-apple-darwin.tar.xz`: OK against its `.sha256` and `sha256.sum` |
| Locally signed release (2.0.0 only) | the archives, `SHA256SUMS`, `SHA256SUMS.sig` | the maintainer's SSH key, namespace `vix-release` | an allowed-signers file from the maintainer (not published yet) | `scripts/verify-release DIR --allowed-signers FILE --require-signature` | 2.0.0 `vix-tui-aarch64-apple-darwin.tar.xz`: good signature, OK |
| Shell and PowerShell installers | `vix-tui-installer.sh`, `vix-tui-installer.ps1` | none | **none**: no checksum on the release lists them | none for the script itself; the shell installer checks the archive it downloads against the SHA-256 written into it | 3.1.0: not covered, `scripts/verify-release` refuses them; the `.sh` holds the same archive SHA-256 as `sha256.sum` |
| Windows MSI | `vix-tui-<target>.msi` | none (no Authenticode signature) | the GitHub Release page | `Get-FileHash` against `<msi>.sha256`; `scripts/verify-release DIR` | 3.1.0 `vix-tui-x86_64-pc-windows-msvc.msi`: OK |
| Linux packages | `.deb`, `.rpm`, `.apk`, `.pkg.tar.zst` | none (no package signature) | the GitHub Release page | `sha256sum -c --ignore-missing linux-packages.sha256` | 3.1.0 `vix-tui_3.1.0-1_amd64.deb`: OK |
| Desktop app bundles and AppImages | `<app>-<target>.app.zip`, `<app>-<arch>.AppImage` | ad-hoc code signature on the `.app` (not notarized); none on the AppImage | the GitHub Release page | `scripts/verify-release DIR` (each has its `.sha256`) | 3.1.0 `vix-egui-universal-apple-darwin.app.zip`: OK |
| Minimal build | `vix-minimal-<target>.tar.gz` | none | the GitHub Release page | `sha256sum -c <archive>.sha256` | **not on 2.1.0 or 3.1.0** (last on 2.0.2) |
| Homebrew | formula `vix`, a cask per desktop app | none | the `vixide/homebrew-tap` repository | `brew fetch --formula vixide/tap/vix`, then compare with `sha256.sum` | 3.1.0 formula: its `aarch64-apple-darwin` SHA-256 equals `sha256.sum`'s (read from the tap) |
| npm (`@vixide/vix`) | the npm package | the npm registry's signature | the npm registry | `npm audit signatures` | 3.1.0: registry signature verified; **no provenance attestation** |
| crates.io (source) | `vix-tui-<version>.crate` | none | the crates.io index | `cargo install --locked vix-tui` | 3.1.0 `.crate`: SHA-256 equals the index `cksum` |
| SBOMs | `vix-tui.cdx.xml`, one per GUI | none | the GitHub Release page | none yet: no checksum lists them | 3.1.0: `vix-tui.cdx.xml` not covered; **no GUI SBOM** on the release |

## The verifier

`scripts/verify-release DIR` checks a directory of downloaded files offline, in
one pass, with every kind of material above that is in it. Download each
release into its own new, empty directory (the script rejects any file nothing
covers): the files you want and the release's checksum files, then run:

```sh
scripts/verify-release DIR                                  # checksums
scripts/verify-release DIR --allowed-signers FILE --require-signature   # signed manifest
scripts/verify-release DIR --version 3.0.0 --record verified.tsv        # keep a record
```

It checks the signature of `SHA256SUMS` (namespace `vix-release`) before it trusts
any line of it, then that every listed file exists and matches, that all
manifests naming a file agree, and that each `.sha256` names its own file. It
refuses a name with a directory part. Each verified file is printed with its
SHA-256, its target (read from the asset name) and what covered it, for
example:

```text
ok  vix-tui-x86_64-unknown-linux-gnu.tar.xz  sha256=…  target=x86_64-unknown-linux-gnu  checksum only (checksum:sha256.sum,…)
scripts/verify-release: OK 6 file(s) in …: 0 in the signed SHA256SUMS, 6 by checksums only
```

A file that only a whole-release manifest (`SHA256SUMS`, `sha256.sum`,
`linux-packages.sha256`) lists, and that you did not download, is reported as
`not downloaded` and skipped, so one archive and `sha256.sum` verify on their
own. A file whose own `<file>.sha256` you downloaded must be there, and at
least one file must verify. `--complete` requires every listed file (a whole
release). The exit status is 0 only when everything present verified.
`--require-signature` also fails any file the signed manifest does not list. The script needs only
`sh`, `awk`, `sha256sum` or `shasum`, and `ssh-keygen` for a signed manifest. Each
route below also gives the plain command, for a machine without the script.

## Release archives

- **Files:** `vix-tui-<target>.tar.xz` (`.zip` on Windows), and the same for each
  desktop GUI (`vix-gpui-<target>.tar.xz` and so on).
- **Material:** `<archive>.sha256` beside each, and `sha256.sum` for the whole
  release.
- **Command:** `sha256sum -c vix-tui-x86_64-unknown-linux-gnu.tar.xz.sha256`
  (macOS: `shasum -a 256 -c`), or `sha256sum -c --ignore-missing sha256.sum`.
- **Expected:** `vix-tui-x86_64-unknown-linux-gnu.tar.xz: OK`; a modified file
  prints `FAILED` and the command exits non-zero.

## Locally signed release

- **Files:** `vix-tui-<target>.tar.xz` / `.zip` for the three Makefile targets,
  their `.sha256`, `SHA256SUMS` and `SHA256SUMS.sig` (see
  [Releasing](../release/index.md)).
- **Trust source:** the maintainer's SSH signing key, the one that signs
  commits, in an allowed-signers file (`principal key-type key` per line).
  Vix does not publish that file yet; get the key from the maintainer through a
  channel you already trust.
- **Command:**

  ```sh
  ssh-keygen -Y verify -f allowed_signers -I <principal> -n vix-release -s SHA256SUMS.sig < SHA256SUMS
  sha256sum -c SHA256SUMS
  ```

- **Expected:** `Good "vix-release" signature for <principal>`, then `OK` for
  every file. An edited `SHA256SUMS`, another key or another namespace fails the
  first command; a modified archive fails the second.
  `scripts/release-local --verify-dir DIR` runs the same two checks.

## Shell and PowerShell installers

- **Files:** `vix-tui-installer.sh` and `vix-tui-installer.ps1` (one pair per GUI).
- **Material:** none. `dist` leaves the installers out of `sha256.sum` and
  gives them no `.sha256` (checked on 2.1.0 and 3.1.0), so nothing on the
  release vouches for the script itself.
- **What the shell installer checks:** it carries the SHA-256 of each archive
  it may download and stops when the download does not match; on 3.1.0 those
  values equal `sha256.sum`'s. The PowerShell installer checks nothing.
- **Command:** download the installer instead of piping it into a shell, read
  it, then run it; or skip it and download and check the archive as under
  Release archives.

## Windows MSI

- **File:** `vix-tui-<target>.msi` (and one per GUI). It is not Authenticode
  signed, so SmartScreen warns about an unknown publisher.
- **Command (PowerShell):**
  `(Get-FileHash .\vix-tui-x86_64-pc-windows-msvc.msi -Algorithm SHA256).Hash`
  and compare it with the file's line in `sha256.sum`.
- **Expected:** the two values are equal (case aside).

## Linux packages

- **Files:** `.deb`, `.rpm`, `.apk` and `.pkg.tar.zst` of `vix-tui` and the GUIs
  (`vix-bui` and `vix-zgui` built by the same workflow, the rest from the
  release's archives)
  ([`spec/linux-packages`](../../spec/linux-packages/index.md)). They carry no
  package signature: the `.apk` needs `--allow-untrusted`, and there is no apt or
  dnf repository key.
- **Material:** `linux-packages.sha256`, written by the same job after its
  install tests.
- **Command:** `sha256sum -c --ignore-missing linux-packages.sha256`.
- **Expected:** `OK` for each package you downloaded.
- **Evidence:** before uploading, the job installs the packages on Debian 12,
  Ubuntu 22.04, Fedora 41 and Arch (and the static ones on Alpine and Rocky
  8 and 9) and runs `vix --version` there; `scripts/test-build-linux-packages`
  tests which build each package takes.

## Minimal build

- **Files:** `vix-minimal-<target>.tar.gz` (`.zip` on Windows), uploaded after the
  rest of the release, so not in `sha256.sum`. 2.0.2 has them; 2.1.0 and 3.1.0
  do not.
- **Command:** `sha256sum -c vix-minimal-x86_64-unknown-linux-musl.tar.gz.sha256`.
- **Expected:** `OK`.

## Homebrew

- **Producer:** `dist` writes the formula with the archive's URL and SHA-256;
  the release's Homebrew job pushes it, and a cask per desktop app with its
  `.app.zip`'s and its AppImages' SHA-256, to the `vixide/homebrew-tap` repository
  ([`spec/brew`](../../spec/brew/index.md)).
- **Command:** `brew fetch --formula vixide/tap/vix` (`vix-tui` up to 3.0.0)
  downloads the archive and checks it against the formula; `brew fetch --cask
  vixide/tap/vix-egui` does the same for an app's zip (its AppImage on Linux), which also has a
  `<file>.sha256` on the release; `brew install` does the same.
- **Expected:** a `SHA256:` line equal to the archive's line in `sha256.sum`; a
  mismatch stops with `SHA256 mismatch`. That check trusts the tap, so comparing
  with `sha256.sum` is what ties it to the release.

## npm

- **Producer:** `.github/workflows/publish-npm.yml` publishes `@vixide/vix` with npm
  trusted publishing (OIDC) and keeps a token as a fallback until the trusted
  publisher is configured, so a version may have been published either way.
- **Command:** in a project that installed it, `npm audit signatures`.
- **Expected:** the package counts among the verified registry signatures. It
  also counts among the verified attestations only if that version was
  published through OIDC; one published with the token has no provenance.
- **Limit:** the package fetches the platform's release archive from the
  GitHub Release when it installs; npm's signature does not cover that
  download.

## crates.io (source)

- **Command:** `cargo install --locked vix-tui` builds from source.
- **Material and trust:** Cargo checks each downloaded `.crate` against the
  SHA-256 in the crates.io index, and `--locked` holds every dependency to the
  versions and checksums in the published `Cargo.lock`. crates.io has no
  publisher signature; trust rests on crates.io and the owners of each crate.
- **Expected:** the build finishes; a checksum mismatch stops it with an error
  naming the crate.

## SBOMs

- **Files:** `vix-tui.cdx.xml` from `dist`'s CycloneDX step and one per desktop GUI
  from `.github/workflows/sbom.yml`, both made by the same pinned
  `cargo-cyclonedx` ([`spec/ci`](../../spec/ci/index.md)).
- **Material:** none so far: `sha256.sum` does not list `vix-tui.cdx.xml`,
  and 3.1.0 carries no GUI SBOM.
- **Use:** feed it to your dependency or license review. It says what went into the build; it does not
  check a binary.

## Not published

These channels have templates in [`packaging/`](../../packaging/index.md) but
are not published, so there is nothing to verify yet. Do not install Vix
through them.

- **winget**: manifest not submitted to winget-pkgs.
- **Scoop**: no bucket exists.
- **AUR** (`vix-tui-bin`): not pushed; its PKGBUILD pins the release's SHA-256
  sums.
- **cargo binstall**: the metadata ships in the crate, untested.
- **Nix** flake: not built with Nix yet; it builds from source.
- **mise**: untested.
- **Container image** (`ghcr.io/vixide/vix`): pushed on each release, but the
  package is private.

The [getting-started page](../getting-started/index.md) keeps the same list.

## How this is tested

- `scripts/test-verify-release` builds release fixtures (real archives, `dist`-style
  checksum files, a Linux-packages checksum file, an SBOM, and a release
  signed with a generated key), verifies each in a clean environment
  (`env -i`), and checks that every modified fixture is rejected: an archive, a
  package, an SBOM, a rewritten `SHA256SUMS`, a missing or foreign signature, a
  missing or extra file, a name with a directory part.
- `scripts/test-release-local` runs the verifier on what
  `scripts/release-local` really produces, with `--require-signature`, and on a
  tampered copy.
- `scripts/packaging check` fails when this page misses a `dist` installer or a
  route, lists an unpublished channel as a route, or when `SECURITY.md` no
  longer agrees with it.

## Checked against real downloads (T813)

On 2026-12-02 one sample per route was downloaded from the published releases
into a new, empty directory and checked as above, on macOS (arm64):

- `scripts/verify-release` on 3.1.0's `vix-tui-aarch64-apple-darwin.tar.xz`,
  `vix-tui-x86_64-pc-windows-msvc.msi`, `vix-tui_3.1.0-1_amd64.deb` and
  `vix-egui-universal-apple-darwin.app.zip` with their `.sha256`,
  `sha256.sum` and `linux-packages.sha256`: OK 4 files, 75 listed files not
  downloaded. Before T813 the verifier refused this ordinary download, because
  `sha256.sum` lists every asset of the release; it now reports and skips them.
- 2.0.0's signed manifest: a good `vix-release` signature from the
  maintainer's key, and the archive in it.
- Homebrew: the tap's `vix` formula names the same SHA-256 for
  `aarch64-apple-darwin` as `sha256.sum`.
- npm: `npm audit signatures` in a new project with `@vixide/vix@3.1.0`
  (installed with `--ignore-scripts`) verifies the registry signature; the
  one attestation it reports is a dependency's, so 3.1.0 was published with
  the token.
- crates.io: `vix-tui-3.1.0.crate` from `static.crates.io` has the SHA-256
  the index lists as its `cksum`.

What the downloads showed, beyond the verifier fix: the installers and the
SBOM are covered by no checksum, the minimal build has not been on a release
since 2.0.2, the GUI SBOMs are missing from 3.1.0, and npm 3.1.0 has no
provenance. The table above says so per route. Not checked: `brew fetch` (it
needs the tap added to the machine), an MSI or package install, and Windows.

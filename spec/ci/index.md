# Continuous integration and delivery

Vix lives on three forges — GitHub, GitLab, and Codeberg — and `git push`
pushes to all three (`git remote -v` shows the three push URLs). Each forge
therefore carries its own CI configuration, and all of them enforce the same
gate: **the bar in [`scripts/check`](../../scripts/check)**.

> **Proposed direction:** make the local gate the authority and the forges a
> verifier — see [`spec/local-ci`](../local-ci/index.md).

## The gate

Every forge runs, in this order:

```sh
cargo fmt --all --check                                  # spec/rust-cargo-fmt
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings    # spec/rust-clippy-pedantic
cargo test --workspace
# T505: the headless examples must keep running, not just compiling; T828: the
# library-API examples each assert their own output (tui/examples/index.md).
# T990: one build of all of them, then each executable in order.
scripts/run-examples
cargo doc --workspace --no-deps                          # RUSTDOCFLAGS=-D warnings
cargo run --example list_commands -- --write && git diff --exit-code -- docs/reference/  # T305: generated reference current?
cargo run --example generate_man && git diff --exit-code -- tui/man/          # T307: man page current?
python3 scripts/check-docs                               # documentation integrity
```

**The examples build once (T990).** `scripts/run-examples` holds the one list
of example runs (`--list` prints it) for `scripts/check` and `scripts/ci
examples`. It builds every example with one `cargo build`, reads each
executable's path from cargo's JSON messages and runs them from the repository
root in order, stopping at the first failure; a `cargo run --example` per run
paid a cargo start-up and a workspace freshness check 20 times. Measured on
an Apple silicon Mac, debug profile: 21 s to 13 s with nothing to rebuild, 37 s
to 26 s after a change to `vix-tui`. With `CARGO_BUILD_TARGET` or a
`CARGO_TARGET_<TRIPLE>_RUNNER` set it falls back to `cargo run` for each run,
which applies the runner. `scripts/test-run-examples` tests it with a stub
`cargo`. The macOS and Windows job in `ci.yml` keeps its own shorter list
(no chaos monkey).

`scripts/check` also takes `--tier fast|push|full` (T760, see
[`spec/local-ci`](../local-ci/index.md)); the forges and a landing always mean
the default `full` tier, which is the list above plus the feature, semver,
packaging and license steps. `fast` and `push` print `OK (tier …)` lines and are
never a substitute.

`scripts/attest` (T761) runs the `full` tier and records a signed git note
under `refs/notes/vix-gate`, bound to the tree hash, that a `pre-push` hook
(`make hooks`) and a read-only `scripts/attest --verify` check; only `full`
counts. A forge job may use `--verify` to confirm that the gate already passed
for exactly this tree instead of re-running it. The record names every check
and whether it ran, was skipped or is delegated to a forge (T866); only a record
with every release check run qualifies a release (`--verify --release`, "Release
evidence" below). See [`spec/local-ci`](../local-ci/index.md), "The attestation".

Nothing merges that does not pass all nine. Run `scripts/check` (or
`make check`) locally first; CI should only ever confirm what the local gate
already said.

GitHub additionally runs an **MSRV** job: `cargo check --workspace --all-targets`
on the toolchain floor, which is the current stable release minus two (see
[`spec/rust-msrv-n-minus-2/index.md`](../rust-msrv-n-minus-2/index.md)). GitLab
gets the same signal for free by pinning its image to the floor.

Two things are deliberately **not** in the gate:

- **Fuzzing** needs nightly and a time budget, and it is a tool for the person
  changing a parser rather than a pass/fail bar. A crash it finds becomes a unit
  test, which *is* in the gate.
- **Benchmarks** need a quiet machine to mean anything; a shared CI runner would
  produce noise and false alarms. Run `cargo bench` locally, before and after,
  when touching a hot path.

See [`spec/test/index.md`](../test/index.md) for how the layers fit together.

## Files

| Forge    | CI                          | CD                              | Supply chain                       |
| -------- | --------------------------- | ------------------------------- | ---------------------------------- |
| GitHub   | `.github/workflows/ci.yml`  | `.github/workflows/release.yml` | `.github/workflows/security.yml`   |
| GitLab   | `.gitlab-ci.yml`            | `release` stage of the same file | `deny` job of the same file       |
| Codeberg | `.forgejo/workflows/ci.yml`, `docs.yml` | `.forgejo/workflows/release.yml` | `.forgejo/workflows/security.yml` |

Since T767 the forge files no longer carry their own command lists: they all
call the one entrypoint `scripts/ci` (next section). When the gate changes,
change `scripts/ci` and `scripts/check` together; the forge files change only
for forge-specific reasons (triggers, runners, tool installation, caching).

## One CI entrypoint (T767)

`scripts/ci <job>` is the single definition of what each CI job runs, and
`scripts/ci list` prints the job names. GitHub, Codeberg and GitLab are thin
wrappers: check out, install a toolchain or a pinned tool, cache, then call a
job. This replaces the earlier arrangement in which the same commands were
deliberately copied into each file, which is a standing risk of drift.

| Job | What it runs |
| --- | --- |
| `fmt`, `clippy`, `build`, `test` | `cargo fmt --check`; pedantic clippy `-D warnings`; build all targets; the tests (nextest plus doc tests when `cargo-nextest` is installed, else `cargo test`) |
| `examples`, `doc`, `reference-docs`, `man-page`, `licenses` | the headless examples (T505); rustdoc with warnings denied; the generated references and man page are current (T305, T307); the per-binary license check (T648) |
| `identifiers` | `scripts/identifier-scan`: no tracked file holds a private identifier (T931, [`spec/private-identifiers`](../private-identifiers/index.md)) |
| `check` | all of the above in order, `identifiers` first: the one Linux job on every push (T762) |
| `secret-history` | `scripts/secret-scan-history` over every fetched ref: no commit ever added a line that looks like a real secret (T832); refuses a shallow clone. Run by the `secret-history` job of each forge's security workflow, not by `check` |
| `feature-combos` | every feature combination (T587), run on the schedule and on tags |
| `docs-check`, `docs-links`, `docs-links-external`, `docs` | `scripts/check-docs`; lychee offline (blocking); lychee http(s) (advisory, marked so by the workflow); the first two together |
| `verify` | the signed gate attestation for the pushed tip (below) |
| `release-verify` | release-qualifying evidence for a release candidate, always required (T866; "Release evidence" below) |

What deliberately stays in a workflow file: triggers and path filters,
`concurrency`, runner images, installing Rust, CSpell, lychee, cargo-hack or
nextest, caching, and the jobs that are not part of the gate (`security`,
`release`, packaging, GUI, mutants, chaos, container, binary size, the mdBook
build and deploy, semver, offline tests, coverage, MSRV). Those are either
forge-specific or already a single named tool invocation. Moving them behind
`scripts/ci` is possible later but was not done in T767.

**`verify`.** It fetches `refs/notes/vix-gate` from `origin` and runs
`scripts/attest --verify` against the pushed tip (`VIX_CI_SHA`, else `HEAD`).
The allowed-signers file is the trust root and is supplied from outside the
pushed tree: the text of a repository secret or variable
(`VIX_ALLOWED_SIGNERS_DATA`, exposed from `secrets.VIX_ALLOWED_SIGNERS` on
GitHub and Codeberg and from the CI/CD variable of the same name on GitLab), or
a file path in `VIX_ALLOWED_SIGNERS`. A committed `.allowed_signers` and
`gpg.ssh.allowedSignersFile` are never consulted, because a push could replace
them. The job is **advisory first**: unless the variable `VIX_VERIFY_REQUIRED`
is `1`, a missing secret, a missing notes ref or a failed verification prints
`WARNING` and exits 0; with it set, each of those fails the job. Switch it to
required once a few attested pushes have verified cleanly. It runs only for
pushes (GitHub and Codeberg: `github.event_name == 'push'`; GitLab: the default
branch), because a pull request's merge commit has a tree nobody attested. The
verifier code (`scripts/ci`, `scripts/attest`) comes from the pushed tree, so
the real guard is review of changes to those files and branch protection on the
default branch; that is a limit of any in-repository check.

**What was and was not verified.** `scripts/test-ci` (in the `push` tier) tests
the job table with `VIX_CI_DRY_RUN=1`, checks that every `scripts/ci <job>` named
in the four forge files exists and that the old inline command lists have not
reappeared, and runs `verify` against a throwaway repository with a local bare
remote (valid, wrong signer, unattested tree, missing notes, signers from data
and from a file, committed `.allowed_signers` ignored, advisory versus required).
The forge workflows themselves **cannot be run locally**: the YAML was parsed
and the jobs they call were run, but the first real run on each forge is the
first test of the glue (checkout credentials for the notes fetch, secret
exposure, the GitLab job's `ssh-keygen`).

### Release evidence (T866)

No forge creates, uploads or publishes a release until the candidate's tree
has **release-qualifying** signed gate evidence: `scripts/attest --verify
--release` ([`spec/local-ci`](../local-ci/index.md), "Release-qualifying
evidence"), so a gate run that skipped `cargo-hack`, `cargo-semver-checks` or
CSpell, a record for another tree and a missing record all stop it. The one
shared contract is the job `scripts/ci release-verify`:

- the candidate is `VIX_RELEASE_TAG` (required). Its version (a leading `v` or
  `name/` prefix dropped) must be the candidate's workspace version in
  `Cargo.toml`. The commit is `VIX_CI_SHA`, else the tag fetched from the
  remote; when both are known they must agree;
- the trust root and the notes fetch are `verify`'s (`VIX_ALLOWED_SIGNERS_DATA`
  from the `VIX_ALLOWED_SIGNERS` secret or CI/CD variable, never a committed
  file), but it is **never advisory**: `VIX_VERIFY_REQUIRED` does not apply,
  and a missing secret, notes ref, record or check fails it.

Where each forge runs it, before the first release-creating or publishing step:

| Forge | Route | Gate |
| --- | --- | --- |
| GitHub | `release.yml` (dist) | `.github/workflows/release-gate.yml`, wired in through dist's supported `local-artifacts-jobs = ["./release-gate"]` in `dist-workspace.toml` (the workflow is regenerated, never edited, and `dist generate --check` passes for every mode). `host`, the job that creates the GitHub Release and uploads to it, lists the gate in `needs` and runs only if it succeeded; the Homebrew, npm and Linux-packages publish jobs and `announce` all come after `host`. A local-artifacts job, not a plan job: a failed plan job only skips the builds, and `host` accepts skipped builds, so it would have released anyway. `plan`'s `dist host --steps=create` makes no forge call for GitHub hosting (dist 0.33.1 computes URLs only), so `host` is the first release-creating step |
| GitHub | `release-minimal.yml` (tag) | a `release-gate` job calling the same workflow; `attach` needs it |
| GitHub | `container.yml` (tag) | the same; the image build (which pushes by digest) and so the tag merge need it; a manual dry run skips it and pushes nothing |
| GitHub | `linux-packages.yml` (manual run for a tag) | the same, with the dispatched tag; called from `release.yml` it is skipped (that run's gate passed) |
| GitHub | `packaging.yml` (after Release, or manual) | the same, with the release version; `render` and so every publish job need it |
| Codeberg | `.forgejo/workflows/release.yml` | a `release-gate` job; `release` (build + publish) needs it |
| GitLab | `release` stage | `release:gate`; `release:build` needs it, then `release:upload` and `release:publish` |

Tagging and publishing still need the maintainer: a tag is pushed only by a
person (see `AI_STATEMENT.md`), and `scripts/release-local --publish` still
asks for its typed confirmation; the gate only adds a refusal. Like `verify`,
the verifier code comes from the tree under release, so review of
`scripts/attest`, `scripts/ci` and the workflows stays the real guard.
`scripts/test-ci` runs `release-verify` against a throwaway repository (valid
evidence passes, also for a `v`-prefixed tag and for a tag fetched by name; no
tag, no signers, a wrong signer, a version mismatch, a tag on another commit, a
skipped mandatory check, an absent record and another tree's record fail) and
checks the forge files: each gate job and its `needs` edges above, and that
every workflow that creates, uploads or publishes a release on a trigger of its
own references the gate. Not run on a forge yet: the first tag is the first
test of the glue.

## Build caching and the local environment (T764)

The forge runners have no compiler-cache wrapper, so `scripts/ci` runs plain
`cargo`. The local gate does the same on purpose: `scripts/check` runs in a
clean room (no `kache`/`sccache` wrapper, `HOST_CC=cc`, `HOST_CXX=c++`; opt out
with `VIX_CLEAN_ROOM=0`), because a wrapper once made it pass or fail
spuriously. The reasoning, the options weighed and the target-directory advice
for concurrent agents are in [`spec/local-ci`](../local-ci/index.md) "Build
caching". Hosted caching stays `Swatinem/rust-cache`.

## Slim hosted CI (T762)

Hosted CI is deliberately thin, because the local `scripts/check` is the
authoritative gate ([`spec/local-ci`](../local-ci/index.md)) and hosted minutes
cost money or, on GitLab, are exhausted. Two tiers:

- **Every push to `main` and every pull request:** one Linux job that runs the
  fast gate (fmt, clippy, build, test, headless examples, rustdoc, generated
  references, binary licenses), plus the documentation checks (`check-docs`,
  lychee, mdBook). A **docs-only** change (only `*.md` and files under
  `docs/`, `spec/` or `agents/`, and not the generated `docs/reference/` or
  `tui/man/`) skips the Rust job but still runs the docs checks.
- **Weekly schedule, version tags and `workflow_dispatch`:** everything else.
  The macOS and Windows test matrix, `cargo hack --each-feature` and the other
  feature combinations, semver, offline tests, coverage, MSRV, binary size,
  the GUI matrix (`gui.yml`), mutation testing (`mutants.yml`), fuzzing (`fuzz.yml`) and the chaos
  monkey (`chaos.yml`, nightly) all run here. **No check was removed, only
  moved**: a regression they would catch surfaces on the next scheduled run or
  at the latest on the release tag.

Every workflow uses `concurrency` with `cancel-in-progress: true`, so a newer
push to the same ref cancels the superseded run; the scheduled run has its own
group so it cannot cancel a push to `main`. GitLab and Codeberg follow the
same split (Codeberg: `ci.yml` skips docs-only changes via `paths-ignore` and
runs the feature-combination step only on schedule, tags and dispatch;
`docs.yml` always runs the docs checks). GitLab is unchanged apart from a note
at the top of `.gitlab-ci.yml`: its pipeline is paused by CI-minute quota
(`ci_quota_exceeded` since 2026-08-29), so a red run there means no quota.

Hosted Windows and macOS are not replaced by anything local: they stay on
version tags, the weekly schedule and manual dispatch. What *is* local is a way
to find those failures first: `scripts/check-linux` (a Linux container) and a
documented Windows VM recipe, in [`spec/local-ci`](../local-ci/index.md)
("Local Linux and Windows coverage", T765).

## GitHub

Jobs in `ci.yml`. `plan` decides what this run needs (`full`: schedule, tag or
dispatch; `rust`: not a docs-only change). On a pull request it also writes
the test-impact report to the run's summary (T831, `scripts/ci test-impact`
with the pull request's base as `VIX_IMPACT_BASE`; see
[`spec/test`](../test/index.md#test-impact)): the changed crates and every
crate depending on them, each with the reason, and the `cargo test` command
for them. It is a report only (`continue-on-error`), changes nothing the run
does and exists on GitHub only; GitLab and Codeberg can call the same job.

- **check** — the one per-push Linux job: `fmt`, `clippy`, `build`,
  `nextest`, headless examples, `doc`, generated references and the binary
  license check. Needs `rust`.
- **docs-check**, **docs-links**, **docs-build** (+ **docs-deploy** on `main`) —
  the documentation checks, on every push and pull request.
- **scripts-tests** — the self-tests of the gate and release scripts, the same
  `scripts/test-*` suites `scripts/check` runs (`test-attest`,
  `test-secret-scan-history`, `test-identifier-scan`, `test-ci`, `test-check-linux`,
  `test-check-alpine`, `test-build-linux-packages`,
  `test-build-package-repos`, `test-release-local`, `test-verify-release`,
  `test-desktop-apps`, `test-clean-room`, `test-check-groups`, `test-check-gui`, `test-run-examples`, `test-smell-ratchet`, `test-notes`, `test-publish`,
  `test-flaky-hunt`, `test-test-impact`, `test-bench-editors`,
  `test-bench-compare`, `test-bench-budgets`, `test-network-capture`; the
  bench ones run the benchmark harnesses on fixture programs and the budget
  checkers on planted numbers, and judge no time, and `test-network-capture`
  runs the network capture's parsers on canned observer output (T891)), on `ubuntu-latest` with nothing installed beyond the
  runner image: each one works offline in a temporary directory with stub
  commands (no Docker, nfpm, createrepo_c or real key), and skips its optional
  checks when a tool (`plutil`, `lipo`, `ruby`, `brew`, …) is missing.
  `test-ssh-local` is not in it: it needs a real `sshd` and has its own
  workflow (see "SSH authority against a real sshd"). Needs `rust`.
- **test** — *full runs only.* `build` + `test` on `macos-latest` and
  `windows-latest` (T547, `tasks.md`; Linux is `check`). Windows joined the matrix because the
  release workflow's cross-builds only compile for distribution (via `dist`,
  on version tags) — they never run `cargo test`, so they can't catch an
  OS-specific runtime bug (e.g. shelling out via a hardcoded POSIX `sh`,
  T547's own finding). The job's default shell is `bash`
  (Git-Bash, preinstalled on the `windows-latest` runner image) rather than
  the platform-default PowerShell, so the same POSIX-syntax steps work
  unmodified on every OS in the matrix. GitLab and Codeberg stay Linux-only.
- **offline-test**, **feature-combos**, **semver**, **coverage**, **msrv**,
  **binary-size** — *full runs only.* **msrv** is `cargo check` on the toolchain floor declared by
  `workspace.package.rust-version` in `Cargo.toml`; bump the matrix entry when
  that floor moves. **binary-size** records its baseline from a full run
  on `main` and reports the size and delta in its job summary (see "Binary
  size" below).
  **coverage** runs `bin/test-coverage` (`cargo llvm-cov --workspace`,
  GUIs and fuzz targets excluded) and uploads
  `target/llvm-cov/cobertura.xml`, `lcov.info`, `summary.json` and the HTML report as the
  `cobertura` artifact; it is advisory (`continue-on-error`). `make coverage`
  runs the same command locally.

Caching is `Swatinem/rust-cache`.

Releases are produced by [`dist`](https://opensource.axo.dev/cargo-dist/)
(config in `dist-workspace.toml`): pushing a version tag builds the seven
target triples (`aarch64`/`x86_64-apple-darwin`, `aarch64`/`x86_64-unknown-linux-gnu`,
`x86_64-unknown-linux-musl`, `aarch64`/`x86_64-pc-windows-msvc`), the shell/PowerShell/npm/Homebrew/MSI installers, and the
GitHub Release, then runs the Homebrew job — the `vix` formula, the seven
macOS app bundles and their casks, pushed to `vixide/homebrew-tap` with the
`HOMEBREW_TAP_TOKEN` secret (see `spec/homebrew-tap-token`); everything about
it is in [`spec/brew`](../brew/index.md) — and publishes `@vixide/vix` to npm. npm uses
trusted publishing (OIDC): dist's built-in npm job can only use a token, so
`publish-jobs` runs the custom `.github/workflows/publish-npm.yml` (which can also be run by hand with a tag, `workflow_dispatch`, behind the same release-evidence gate as `linux-packages.yml`) instead,
with `id-token: write` given to the caller through
`github-custom-job-permissions`. npm checks the calling workflow, so the
package's trusted publisher on npmjs.com names `release.yml`. The
`NPM_TOKEN` secret stays as a fallback (the npm CLI tries OIDC first) until
a release has published through OIDC; then the secret is deleted and the
package set to refuse tokens. Windows on ARM is the terminal app only (each GUI lists its own
targets) and builds on the native `windows-11-arm` runner
(`github-custom-runners`), since dist's default Ubuntu cross-build can't
make the MSI (T658). That runner has no WiX, so
`.github/dist/build-setup.yml` installs a hash-pinned WiX 3.14 there (T771). macOS on ARM builds on
`macos-latest` through the same setting, because the `macos-14` runner dist asks
for is gone (T771). **Tag only a commit that is already on `main` on GitHub.**
`host` creates the GitHub Release with the tagged commit as its target, and
`GITHUB_TOKEN` gets `403 Resource not accessible by integration` for a target
that is on no branch; this is why 1.8.0 and every `2.0.1` rc failed there
(T771). The musl build job also gets the static-link flags as
`CARGO_ENCODED_RUSTFLAGS` from `.github/dist/build-setup.yml`, because dist
ignores `.cargo/config.toml`'s `rustflags` (T771). `release.yml` is **generated**: edit
`dist-workspace.toml` and re-run `dist init` (or the narrower `dist
generate --mode ci`), never the workflow by hand — `dist generate --check`
(every mode: the workflow and the MSI definitions in `tui/wix/` and
`gui/*/wix/`, which embed package metadata such as the homepage) fails if a
committed file has drifted from the config, the
same check-then-write shape `docs/reference/*.md`/`tui/man/vix.1`'s own
regenerate-and-diff gate uses. The GitHub-only **dist-workflow** job in
`ci.yml` runs it on every push and pull request, with the `dist` version
pinned in `dist-workspace.toml`, because `release.yml`'s own `plan` job fails
on drift only once a tag is pushed, too late to fix that tag (2.0.0 lost its
installers and packages this way, T770). A dependency bump to an action in
`release.yml` fails this job: change the pin in `dist` instead, or leave it.
`dist` hands every custom job the whole plan as the `plan` input, and the
plan carries the release notes, so it can pass Linux's 128 KB limit on one
environment string (3.1.0's was 188 KB, and every custom job failed with
"Argument list too long" before its first step). So no custom job puts the
plan in its environment: the publish jobs take only
`fromJSON(inputs.plan).announcement_tag` (`PLAN_TAG`) and `sbom.yml` only the
releases' artifact names (`PLANNED_ARTIFACTS`).
`dist-workspace.toml`'s `cargo-cyclonedx = true` (T554, tasks.md) makes
each release also generate and upload a CycloneDX SBOM for downstream
consumers doing their own supply-chain compliance: one `<package>.cdx.xml`
per released program (not per target; it lists the dependencies of every
target), `vix-tui.cdx.xml` and one per released desktop GUI. `dist` plans all
five, but its own step (in `build-global-artifacts`) runs `cargo cyclonedx`
in the root workspace only, and `gui/` is a workspace of its own, so until
T832 the four GUI SBOMs were planned and never written. They now come from
`.github/workflows/sbom.yml`, a custom job `dist` runs after the local builds
(`global-artifacts-jobs = ["./sbom"]`): it installs the same pinned
`cargo-cyclonedx` release `dist` installs (0.5.5, by its installer, downloads
retried), writes the `gui/` workspace's SBOMs, keeps the ones the plan names,
fails when one of them is missing, and uploads them as an `artifacts-*`
artifact that the `host` job adds to the GitHub Release. A release that
plans no GUI uploads nothing from it. This is verifiable only by a real
release: locally, `dist plan` lists the five SBOMs and the job's script, run
against that plan, writes exactly the four GUI files. `dist`'s
`cargo-auditable` option (dependency lists embedded in each binary for
`cargo audit bin`) is deliberately off: it would change every build job,
including Windows on ARM, in a way only a release can test, and the SBOMs
already list the same dependencies.

Who's authorized to do what here is governed by
[`AI_STATEMENT.md`](../../AI_STATEMENT.md), not by this file: an AI agent may
publish a crate to crates.io, and may judge on its own that a specific
release is ready to do that for, without asking first; it publishes through
`scripts/publish`, which refuses a commit without release-qualifying evidence
([`spec/local-ci`](../local-ci/index.md), "Publishing a crate"). Pushing the version
tag that triggers the pipeline above — and so the GitHub Release, the
installers, and the Homebrew tap push — is not covered by either grant and
still gets confirmed first.

### Local release path (T766)

The tag-triggered pipeline above is the normal release path (2.0.1 and 2.0.2
shipped through it). `scripts/release-local` is the local alternative, used for
real once, for 2.0.0's three archives: it builds the Makefile targets, signs
`SHA256SUMS` and, only with `--publish` and a typed confirmation, uploads with
`gh` and `tea`. It never creates or pushes a tag (only `--tag`, a local signed
tag). See [`spec/local-ci`](../local-ci/index.md).

What an administrator can check on each route's output (the signed
`SHA256SUMS` of the local path, the checksum files this pipeline writes, the
registries' own checks) is in [`spec/packaging`](../packaging/index.md),
"Verifying a download" (T870); a tag-built release has checksums and SBOMs
but no signature or attestation.

### Offline tests (T573)

GitHub only: an `offline-test` job builds the tests with the network, then
runs `cargo test --workspace --offline` inside `unshare -n` with only
loopback up (the AI/HTTP smoke tests use a local listener), as the
unprivileged user. A test that reaches the real network fails there instead
of in a downstream packager's sandbox. Test git helpers set
`GIT_TERMINAL_PROMPT=0`. Audit at introduction: no test used a real remote.

### Vim parity (T844)

GitHub only, *full runs only*: a `vim-parity` job builds Vim from a pinned tag
(`VIM_TAG`, `--with-features=normal`, no GUI) and runs the ignored test
`vim_parity::stock_rows_match_an_unconfigured_vim` with `VIX_VIM` pointing at
it. Every stock-Vim row of the parity table
(`tui/tests/integration/vim_parity.rs`, `crates/vix-modal/spec/index.md`,
"Vim-parity table") is typed into `vim -u NONE` and must give the result the
row records for Vim. The Vix side of the same table runs in every `check`.
Bump `VIM_TAG` deliberately and fix any row that changes.

### Minimal release variant (T594)

`.github/workflows/release-minimal.yml` (GitHub only, hand-written — unlike the
dist-generated `release.yml`, which it must not be merged into) builds `vix` with
`--no-default-features` for five targets on the same version-tag trigger,
packages each with the README, LICENSE, CHANGELOG and man page plus a SHA-256, and
attaches them to the GitHub Release once `release.yml` has created it (it polls for
up to 180 minutes; `GITHUB_TOKEN`-created releases cannot trigger a second workflow).
No installers: dist builds one app per package and every installer assumes one
binary per target. Not exercised on a runner until the next tag.

### Container image (T743)

`.github/workflows/container.yml` (GitHub only, hand-written) builds
`docker/Dockerfile` natively on `ubuntu-24.04` (amd64) and `ubuntu-24.04-arm`
(arm64) on the same version-tag trigger, pushes each by digest to
`ghcr.io/vixide/vix`, and joins them into `:<tag>` plus `:latest` (not for a
prerelease tag). It never runs on a branch push; a manual `workflow_dispatch`
run builds both architectures and pushes nothing. It has not run yet. See
[`packaging/index.md`](../../packaging/index.md).

### Mutation testing (T606, T831)

`.github/workflows/mutants.yml` (GitHub only) runs `cargo mutants` weekly (Sunday 04:15 UTC) and on demand:

- **`mutants`**: every mutant of the small pure crates (the workflow's `-p` list is the one
  record of which: 34 crates, from `vix-textops` and `vix-tags` to parsers like
  `vix-vcard-parser` and `vix-convert-tabular`), one 60-minute job.
- **`core-plan`** then **`core`**: the core crates `vix-editor-core`, `vix-fileops`,
  `vix-git`, `vix-lsp` and `vix-db`. All their mutants (about 5,900) would take days, so
  `core-plan` diffs the last commit older than seven days against `HEAD` (a dispatch's
  `since` input names another ref, or `full` for no diff), counts each crate's mutants in
  that diff with `cargo mutants --list --in-diff`, and emits a matrix of one job per
  shard: `ceil(n / 200)` shards per crate, at most 16 (`--shard k/n`), each with that
  crate's `--timeout` (60 s for `vix-fileops`, 120 s for `vix-editor-core` and
  `vix-lsp`, 180 s for `vix-git` and `vix-db`, which start processes and databases). A
  crate with nothing changed gets no job. The `cargo mutants` step stops at 330 minutes and
  the job at 350, under the runner's 360, so the report still uploads. Each job writes its
  counts of caught, missed and timed-out mutants and of those that do not build and the first 100 missed mutants to the job summary
  and uploads `mutants.out/` as `mutants-out-<crate>-<k>-of-<n>`.

Both are advisory (`continue-on-error`): a missed mutant points at an unasserted behavior,
and is reported, not failed. The core crates start report-only because they have never had
a full pass, so their survivors and equivalent mutants are unknown; once a `since: full`
dispatch has been triaged, the `core` jobs are to fail on a missed mutant, which then can
only be in code changed that week. `.cargo/mutants.toml` lists only mutants proven
equivalent. See [`spec/test`](../test/index.md).

### Fuzzing

`.github/workflows/fuzz.yml` (GitHub only) runs every target in `fuzz/fuzz_targets/` weekly
and on demand, one matrix job each, for 120 seconds (a dispatch can set another length), on
nightly with `cargo fuzz`. Unlike mutation testing it is not advisory: a target asserts
invariants, so a failure is a real bug. The job fails and uploads the crashing input as
`fuzz-<target>`, to be turned into a unit test in the owning crate (`fuzz/README.md`).

### Desktop GUIs (T641, T642, T647)

`.github/workflows/gui.yml` (GitHub only) builds the desktop GUIs — `gui/`, a separate Cargo
workspace the forges' main CI never builds (the local gate does,
[`spec/local-ci`](../local-ci/index.md), "The GUI workspace"): `vix-gpui` (GPUI), `vix-egui`
(egui), `vix-iced` (iced), `vix-gtk4` (GTK 4), `vix-slint` (Slint), `vix-bui` (BUI) and `vix-zgui` (zgui) — on macOS, Windows and Linux: `cargo fmt --check`, pedantic clippy with warnings
denied over all features, and the unit tests, all via `--manifest-path gui/Cargo.toml
--locked`. On macOS it also runs each front end's real render (the `screenshot` feature:
open the window, type into the command palette, save a PNG; `vix-bui`'s renders an off-screen BUI window; `vix-zgui` has none, since zgui 0.1 publishes no off-screen window or pixel readback) and uploads the images. Linux
installs the windowing/font system libraries, GTK 4 and OpenGL/EGL first; macOS installs
Homebrew's `gtk4`; Windows runners have no GTK, so `vix-gtk4` is excluded there. It is advisory (`continue-on-error`) and runs weekly, on version tags and on demand (T762), no longer on every push or PR. The matrix also includes
`ubuntu-22.04` and `ubuntu-22.04-arm`, the runners `release.yml` builds the GUIs on: dist
releases `vix-gpui`, `vix-egui`, `vix-iced` and `vix-slint` (not `vix-gtk4`, `vix-bui` or `vix-zgui`) from the same tag as `vix-tui` (T645; `dist-workspace.toml`
members `cargo:.` and `cargo:gui`), so a GUI that does not build there fails the whole release.
One job is not advisory: `egui-qualification` (T871) runs `vix-egui`'s tests and,
in a real window on macOS with a throwaway `HOME`, edits, saves and reopens a
file, crashes a debug build on purpose and checks the report and the next
start, because `vix-egui` is the production candidate.
See `gui/spec/index.md`.

### Packaging channels (T742)

`.github/workflows/packaging.yml` (GitHub only) checks the install-channel
templates under `packaging/` and the Nix flake, and, after the `Release`
workflow succeeds on a version tag, renders them for that release and
verifies them (`nix build`, `winget validate`, `makepkg`). Its publish jobs
(winget-pkgs, a Scoop bucket, the AUR) run only when the repository variable
`PACKAGING_PUBLISH` is `true` and the placeholder secret exists. See
[`spec/packaging`](../packaging/index.md). `scripts/packaging check` is also a
step of `scripts/check`.

### Chaos monkey (T575)

`.github/workflows/chaos.yml` (GitHub only) runs `tui/examples/chaos_monkey` nightly and on
demand: seeded random key, mouse, paste and resize streams into the real `App` on a
`TestBackend`, each iteration under a watchdog, inside an empty network namespace
(`unshare -n`, as in the offline test job). The example re-executes itself in a
sandbox (empty `PATH`, throwaway `HOME`) so a random command line cannot start
anything. A second pass runs the same streams with `--rtl 1` (Arabic, bidi reordering and the
mirrored layout forced on), and a third with `--churn 1` (T831): before about one event
in 25 the driver changes the workspace as another process would (rewrites a file with
generated contents: empty, CRLF, a byte-order mark, a 10,000+ character line, thousands of
lines, invalid UTF-8 with a NUL, no final newline, random Unicode; appends, deletes, renames,
replaces a file with a directory, deletes a directory; each write with a new modification
time), then calls `App::check_file_changes` so clean buffers reload and dirty ones warn at
once. The churn has its own generator, so a seed's input stream is the same with or without
it. It also asserts, after every event, that the cursor, selections and extra
carets lie inside the text. A failure prints the seed, Vix's own stack frames, the
last events and the command that replays it (`--seed N --iterations 1`, the same
`--events` and the pass's flag). `--slow MS` prints each event that took MS
milliseconds or more with its input and draw times, which finds the cause of a
watchdog timeout that is slowness and not a hang (T977). It is not in the per-push gate;
`scripts/check` (and `scripts/ci examples`) runs only a three-iteration fixed-seed smoke, and
a two-iteration one with `--churn 1`, so the driver cannot rot.

### SSH authority against a real sshd (T719)

`.github/workflows/ssh.yml` (GitHub only) runs [`scripts/test-ssh-local`](../../scripts/test-ssh-local)
on `ubuntu-latest` after installing `openssh-server`. The script starts a throwaway sshd **as
the runner user** (not root) on `127.0.0.1:22022` with a generated ed25519 host key and client
key, public-key login only, and its own `authorized_keys`; the client side gets its own
`ssh_config` (a `vix-test-sshd` host alias, a `known_hosts` holding exactly that host key,
`StrictHostKeyChecking yes`, no agent), reached through an `ssh` wrapper first on `PATH` that
adds `-F`. Nothing touches `~/.ssh` or the system sshd. It then runs only
`a_real_host_conforms` (`crates/vix-authority/tests/ssh.rs`) with
`VIX_TEST_SSH_HOST=vix-test-sshd`. Opt-in: path-filtered to `crates/vix-authority/**`, the
script and the workflow, plus `workflow_dispatch`, so it never slows an unrelated push or PR.
The per-push gate keeps testing the authority against a fake `ssh`. Developers run the same
script locally (Linux or macOS). Not yet exercised on a runner (added 2026-10-30).

### Kubernetes authority against a real cluster (T718a)

`.github/workflows/k8s.yml` (GitHub only) starts a `kind` cluster with
`helm/kind-action`, runs one `alpine:3` pod, and runs only
`a_real_kubernetes_container_conforms` (`crates/vix-authority/tests/container.rs`)
with `VIX_TEST_K8S=default/vixpod/vixpod`, so the conformance suite goes
through `kubectl exec`. Opt-in like the sshd job: path-filtered to
`crates/vix-authority/**` and the workflow, plus `workflow_dispatch`. The
per-push gate keeps testing the authority against a fake `kubectl`. Not yet
run on a runner (the test itself passed against a local kind cluster).

### Feature combinations (T587)

All three forges (a `feature-combos` job on GitHub and GitLab, a step on
Codeberg) run, for the `vix-tui` package: `cargo clippy --no-default-features
--all-targets -- -D warnings`, `cargo test --no-default-features`, and
`cargo hack check --each-feature --no-dev-deps`, so every capability feature
(`spec/cargo-features/index.md`) keeps compiling alone and all-off. `scripts/check`
runs the same three (the `cargo hack` step is skipped with a note when
`cargo-hack` isn't installed). The opt-in `ai-agents` feature has a Clippy build and shared App conversation tests.
The opt-in `cowork` feature is in no default or
`full` build, so the same job (and `scripts/check`) also runs `cargo clippy
--features cowork --all-targets -- -D warnings` and `cargo test --features cowork
--lib cowork` (its unit and two-peer loopback integration tests). The opt-in
`jupyter` feature is handled the same way: `cargo clippy --features jupyter
--all-targets -- -D warnings`, `cargo test --features jupyter --lib jupyter`
and `cargo test --features jupyter --test authority jupyter::` (the App against an
in-process fake kernel; no Python). The opt-in `matrix` feature (T793) too:
`cargo clippy --features matrix --all-targets -- -D warnings`, `cargo test
--features matrix --lib matrix` (the App against an in-memory helper) and
`cargo test -p vix-matrix-protocol --features net` (the helper pump against a fake
helper process; no Matrix server). The same job (and `scripts/check`) runs
`cargo test -p vix-editor-core --features syntax-all --lib textobject` (T616):
it compiles every bundled `textobjects.scm` against its grammar and runs the
per-language fixtures, which the default grammar set would skip. The checks that read source text or render the
whole product — `tui/tests/action_catalog.rs` (via `dispatch_scan`), the menu-bar
insta snapshots, `tui/tests/integration/menu.rs`'s Alt-letter test, and the
`list_commands --write` / `generate_man` diffs — are **default-feature only**: they
run in the normal job, and the snapshot and menu tests are gated on
`#[cfg(feature = "full")]`. Tests that need one capability gate on its feature
(`#[cfg(feature = "ai")]`, …), the same pattern as `lang-*` grammar tests.

### Semver (T602)

The GitHub `semver` job runs `cargo semver-checks --workspace` (pinned
`0.51.0`) against the version of each crate last published on crates.io. The
release type is inferred from the version in `Cargo.toml`, and an unchanged
version counts as a patch release, so a breaking public-API change fails until
the affected crates are bumped to a new major version. A crate never yet published (no
baseline) is excluded by name until its first release, then the `--exclude`
is dropped (kept in sync between `.github/workflows/ci.yml` and `scripts/check`).
No crate is excluded today: every workspace crate has a crates.io release
(the last ones excluded -- `vix-cowork*`, `vix-im*`, `vix-oci*`, `vix-jupyter*`,
`vix-acp`, `vix-mcp-server`, `vix-authority`, `vix-large-file` and the rest --
have been published since 2.0.0, and all passed against 3.1.0 when their
excludes were dropped). Earlier, `vix-matrix-protocol` was excluded until its
first publish in 2.0.2, and `vix-input` and `vix-tui` until 1.8.0 (T644).
`scripts/check` runs the
same command and skips it with a note when `cargo-semver-checks` (>= 0.51) isn't
installed. GitHub only for now: it needs network access to crates.io and
nothing about it is forge-specific, so GitLab and Codeberg can add it later.

## GitLab

Stages `check` → `test` → `release`, on the pinned `rust:1.98` image (the
MSRV — see [`spec/rust-msrv-n-minus-2/index.md`](../rust-msrv-n-minus-2/index.md)). The
`workflow.rules` block runs pipelines for merge requests, the default branch,
and tags, but never a duplicate branch pipeline beside an open merge request.
Cargo's registry and `target/` are cached per ref.

Its jobs call `scripts/ci` (see "One CI entrypoint"); the `verify` job is
advisory and default-branch only.

The `test` job's shared runner has, more than once, exhausted disk mid-link
building the workspace's test binary (`ld terminated with signal 7 [Bus
error]` / "No space left on device"; T010, `tasks.md`) — confirmed
independent of the `binary-size` job (it has its own, isolated cache; `test`
failed with `binary-size` untouched too). The link is dominated by *debug
info* pulled in from a handful of heavy dependencies (tokio/sqlx/tree-sitter/
image), not code size, so root `Cargo.toml`'s `[profile.test]` sets
`debug = 1` (line tables only) workspace-wide — panic backtraces still
resolve file/line under `RUST_BACKTRACE=1`, just without full variable/type
info. If this alone isn't enough, the next cheapest steps are `cargo test
--no-run` followed by per-crate test runs (so no single link holds the whole
workspace) and then a bigger runner tier.

The release stage runs only for tag pipelines and needs no secrets — GitLab's
`CI_JOB_TOKEN` covers both steps:

1. **release:build** — a static `x86_64-unknown-linux-musl` binary, tarred with
   `README.md`, `CHANGELOG.md`, `LICENSE`, plus a SHA-256 checksum file.
2. **release:upload** — pushes both files to the project's generic package
   registry, giving the assets a permanent URL.
3. **release:publish** — creates the GitLab Release linking those URLs.

## Codeberg

Codeberg runs **Forgejo Actions**, which is broadly GitHub-Actions compatible
with three differences that shape these files:

- Workflows live in `.forgejo/workflows/`, not `.github/workflows/`.
- `uses:` must be a **full URL**
  (`https://code.forgejo.org/actions/checkout@v4`); a bare `owner/action`
  resolves against the instance's default actions host rather than github.com.
- `runs-on: docker` selects Codeberg's shared runner, whose default image
  (`ghcr.io/catthehacker/ubuntu:act-latest`) carries Node — needed by
  JavaScript actions — but no Rust, so the workflows install the pinned
  toolchain with `rustup` and the C toolchain with `apt-get` (the Tree-sitter
  grammars, mimalloc, and image codecs are vendored C).

Codeberg's runners are a donated, shared resource, so CI is a **single job**
that runs the whole gate rather than several jobs that each recompile the
workspace. Since T762 the docs checks (`check-docs`, lychee) live in their own
`docs.yml` so a docs-only change, which `ci.yml` skips, still gets them, and the
slow feature-combination step runs only on schedule, tags and dispatch.

Releases mirror GitLab's: a static musl binary plus checksum, published with
`https://code.forgejo.org/actions/forgejo-release@v2`. It authenticates with
the automatic `FORGEJO_TOKEN`; if that token is read-only on the instance, add
a repository secret `RELEASE_TOKEN` (a personal access token with
`write:repository`) and it takes precedence.

### Enabling Codeberg CI

Actions are opt-in per repository: **Settings → Units → Actions** on
codeberg.org/vixide/vix. Without it, the workflow files are inert.

## Supply chain

See [`SECURITY.md`](../../SECURITY.md) for how to report a vulnerability
privately, supported-version policy, and what's deliberately out of
scope. This section covers only the automated supply-chain scan.

`cargo deny --workspace --all-features check` enforces [`deny.toml`](../../deny.toml)
on every push and pull request, and weekly on all three forges: RUSTSEC
advisories, an allow-list of licenses, wildcard/duplicate bans, and registry
sources.

It sits **outside** the gate above, on purpose. `scripts/check` is reproducible
offline from the lockfile; this is not — the advisory database moves under a
lockfile that has not changed, so a green run yesterday says nothing about
today. That is what the weekly schedule is for. It also means a red `deny` run
is not necessarily a red commit: it is often the world changing, not the tree.

Three details worth knowing before editing those files:

- **`--all-features`** puts the optional Tree-sitter grammar features in the
  graph. Without it, `syntax-all` grammars are invisible to the scan.
- **cargo-deny is pinned and checksummed**, not `cargo install`ed: a
  supply-chain gate should not itself install an unverified binary, and
  nothing in the job needs compiling. Bump the version and the SHA-256
  together, on all three forges.
- **GitLab has no in-YAML cron**, so its weekly run needs a schedule created
  in the UI (**Build → Pipeline schedules**). The `schedule` entry in
  `workflow.rules` is what lets such a schedule run at all.

The license allow-list is permissive-only, plus MPL-2.0 (per-file copyleft,
which does not reach the linking crate). Vix offers itself under
"Apache-2.0 OR BSD-3-Clause OR MIT OR GPL-2.0-only OR GPL-3.0-only OR OGL-UK-3.0 OR CC-BY-SA-4.0", so a
dependency with stronger terms would quietly take that choice away from anyone
who ships a build — this check is what makes that visible. Two consequences
are already recorded in the tree: `evalexpr` is pinned to 11.x because 12.0.0
relicensed to AGPL-3.0-only, and each ignored advisory in `deny.toml` carries
a dated note naming the dependency path and what would let it go — for
example `RUSTSEC-2026-0620` (`curve25519-dalek`'s AVX-512 backend), which
arrives through `vix-cowork-net → snow → curve25519-dalek` and stays until a
snow release allows `curve25519-dalek` 5.1.0. An ignore that no longer matches
any crate is removed (`RUSTSEC-2024-0436`, `paste`, in 2026-11, and
`RUSTSEC-2026-0459`, bundled SQLite, when sqlx 0.9.1 took the fix).

The same job also checks advisories in the two separate workspaces, each
against its own policy: `--config gui/deny.toml --manifest-path
gui/Cargo.toml` and `--config matrix/deny.toml --manifest-path
matrix/Cargo.toml` (the Matrix workflow runs the full `matrix/` check).
Each copies the root's `[advisories]` policy (`yanked = "deny"`, dated
ignores) and keeps only the root ignores that match its graph. `gui/deny.toml`
adds dated ignores for "unmaintained" notices the GUI toolkits pull in with no
maintained release to move to (`instant`, `pin-utils`, `rustybuzz`,
`ttf-parser`, `zbus_names`/`zvariant`/`zvariant_derive` via zbus 5,
`bincode`, `chrono`, `paste`), each naming the GUI that reaches it. A
vulnerability in either workspace is fixed in its lockfile, never ignored
(`url` 2.5.9 in `gui/Cargo.lock` for RUSTSEC-2026-0592, 2026-12).

### Secret scan of the history (T832)

The `secret-history` job in each forge's security workflow (GitHub and
Codeberg `security.yml`, the GitLab job of the same name) runs
`scripts/ci secret-history`: `scripts/secret-scan-history` with the rules of
`scripts/secret-patterns` over every line any fetched commit added, on every
push to `main`, every pull request and on the weekly schedule. A secret
pushed from a clone without the opt-in hooks, or with `--no-verify`, is
found there even when a later commit deleted it. The checkout must hold the
whole history (`fetch-depth: 0`, `GIT_DEPTH: "0"`); the job refuses a
shallow clone rather than pass after scanning its tip. It needs only git,
`sh` and `awk` (about 25 s over 3,000 commits) and sits beside `cargo
deny`, outside `scripts/check`, which records it as delegated.
`scripts/test-ci` checks the three jobs and runs the job in a throwaway
repository: a clean history passes, a secret added and then deleted fails
it, and a shallow clone and a folder that is no repository are refused.

## Generated reference (T305)

`docs/reference/actions.md`, `docs/reference/settings.md`,
`docs/reference/keybindings-shared.md`, `docs/reference/crate-layers.md`,
`docs/reference/quality-metrics.md` (T833, see
[`spec/test`](../test/index.md#quality-metrics-t833)), and one
`docs/reference/keybindings-<keymap>.md` and one
`docs/reference/cheat-sheet-<keymap>.md` (T828, see
[`spec/test`](../test/index.md#cheat-sheets-t828)) per keymap are generated, not
hand-maintained: `cargo run --example list_commands -- --write`
(`tui/examples/list_commands.rs`, grown from a plain command lister into this
generator) reads the real data — `vix_menu::menus()`, `vix_palette::COMMANDS`,
`vix_action_catalog::CATALOG` (and its
`dispatch_scan::every_dispatchable_action_id`, shared with
`tui/tests/action_catalog.rs` so both tools' notion of "every action id" can
never drift apart), `vix_settings::Settings::default()` plus a parse of its
own struct's doc comments, and `vix_keybindings::TABLES`/`SHARED` — and
writes the pages fresh every time. All three forges regenerate and
`git diff --exit-code -- docs/reference/`: a stale page (someone edited the
generated file directly, or changed the underlying data without
regenerating) fails the same way a broken link does. The generator fixes its
own locale (`vix_i18n::set_locale("en")`) before writing, so the output is
byte-identical run to run regardless of the environment's locale — required
for the diff check to be meaningful. Plain `cargo run --example
list_commands` (no `--write`) keeps its original, side-effect-free behavior:
print the command-palette list to stdout.

## Man page (T307)

`tui/man/vix.1` is generated too: `cargo run --example generate_man`
(`tui/examples/generate_man.rs`) builds it with `clap_mangen` from
`vix::cli::Cli` — the same `Cli` `tui/src/main.rs` parses, moved into the
library crate (`tui/src/cli.rs`) specifically so the two can't drift apart.
All three forges (and `scripts/check`) regenerate and
`git diff --exit-code -- tui/man/`, same pattern as `docs/reference/`
above. `dist-workspace.toml`'s `include = ["tui/man/vix.1"]` bundles the
committed (and therefore always-current, by the gate above) file into
every release archive and installer, alongside the auto-included
README/CHANGELOG/LICENSE — confirmed with `dist generate --mode ci
--check` that adding `include` doesn't itself change the generated
`release.yml`.

## Binary licenses (T648)

`scripts/check-binary-licenses` runs in `scripts/check` and on all three
forges (GitHub and Codeberg in the lint job beside `check-docs`, GitLab as
the `binary-licenses` job). It reads `cargo metadata --locked` for the root
workspace and for `gui/` (no build), walks each binary package's linked
dependency graph, and fails when a package's declared `license` is not
exactly the subset of Vix's five software licenses that graph permits. The rule and
the current results are in `spec/license/index.md` ("Binary licenses").

## Docs links

**Book includes (T872).** A page that pulls a repo-root file into the mdBook
site with `{{#include ../X.md}}` (`docs/contributing-security.md` takes
`SECURITY.md`) gets that file's relative links unchanged, and mdBook resolves
them from the including page, so a link written for the forge
(`docs/threat-model.md`) points at `docs/docs/…` in the book. `check-docs`
fails on any relative link in an included file that does not reach the same
file from both places; such links go to the repository on GitHub
(`https://github.com/vixide/vix/blob/main/…`, which must name a real file) or
to the published book (`https://vixide.github.io/vix/….html`, which must be a
page `docs/SUMMARY.md` lists). `AGENTS.md`, `AI_STATEMENT.md`, `CHANGELOG.md`
and `spec/index/index.md` still have such links and are listed as pending in
the script, to be fixed and removed from that list, never added to.

`lychee` link-checks every `*.md` on every push and pull request, on all three
forges, as two passes:

- **Offline** — local file links only (`--offline`, no network calls), so it
  is deterministic and part of the gate: a broken relative link fails the
  build. `CHANGELOG.md` is excluded, matching `check-docs`'s exemption above —
  its entries pin paths that were current when written and may not exist
  today.
- **External** (`--scheme https --scheme http`) — the `http(s)` links, which
  go stale independently of any change in this tree, so it reports without
  failing the build (`continue-on-error` on GitHub/Codeberg, `allow_failure`
  on GitLab). `CHANGELOG.md` is included here: a URL it names should still
  resolve even though a local path it names may not.

Like `cargo-deny`, `lychee` is pinned and checksummed rather than installed
from a marketplace action or `cargo install`ed, so a docs gate does not itself
pull an unverified binary. Bump `LYCHEE_VERSION`/`LYCHEE_SHA256` together on
all three forges when upgrading. It sits outside `scripts/check` — the offline
pass is reproducible offline, but requires a tool `scripts/check` cannot
assume every contributor has installed; run
`lychee --offline --exclude-path target --exclude-path CHANGELOG.md '**/*.md'`
locally for the same signal `cargo doc` and `check-docs` don't already give you
(lychee also validates in-page anchors and the external check).

GitHub's `docs (lychee)` job once failed downloading the pinned tarball from
GitHub Releases (`curl: (35) Recv failure: Connection reset by peer`,
2026-09-03; T010, `tasks.md`) — a transient network blip, not a code or repo
problem, but avoidable: the job now caches the verified binary keyed on
`LYCHEE_VERSION`+`LYCHEE_SHA256` (`actions/cache@v4`), so only the *first* run
after a version/checksum bump ever hits the network at all; the download
step itself also retries (`curl --retry 3 --retry-all-errors`) for that
first-run case. Every other pinned download from GitHub Releases (cargo-deny
and lychee on all three forges, dist's installer) now retries the same way,
after the **dist-workflow** job failed on a `504` on 2026-11-09. That job no
longer runs dist's installer script (piped into `sh`, a failed download left
the step green with no `dist`; run from a file, its own download (with no retry) of
the tarball still hit the 504s of GitHub's anonymous-traffic incident that
day). It downloads the pinned `cargo-dist-x86_64-unknown-linux-gnu.tar.xz`
with `gh release download` under the job's token, retrying, checks it
against the release's `.sha256`, and puts `dist` on the path itself.

## Docs site (mdBook)

T301 (`tasks.md`): `book.toml` (`tui/src = "docs"`) plus `docs/SUMMARY.md`
organize the existing `docs/*/index.md` pages — and a handful of
repo-root files reached via `../` links (`AGENTS.md`, `agents/*`,
`AI_STATEMENT.md`, `SECURITY.md`, `CHANGELOG.md`) — into an mdBook site:
Getting Started / Guides / Features / Reference / Contributing.
Deliberately no file moves: `SUMMARY.md` links into the layout as it
already exists, per this task's own instruction.

GitHub-only — GitLab Pages and Codeberg Pages are separate products this
repo does not publish through, so there is no GitLab/Codeberg equivalent
(unlike the gate above, which all three forges mirror):

- **`docs-build`** — installs `mdbook` (pinned + checksummed, same
  pattern as `cargo-deny`/`lychee`), runs `mdbook build` on every push and
  pull request (a broken `SUMMARY.md` should fail the same way a broken
  link does), and uploads the built `book/` as a Pages artifact when the
  push is to `main`.
- **`docs-deploy`** — `needs: docs-build`, gated to `main`; deploys the
  artifact with `actions/deploy-pages@v4` under the `github-pages`
  environment (`pages: write`, `id-token: write` — the only job in this
  file with either permission).

Publishing requires **Settings → Pages → Source: GitHub Actions** enabled
once on `github.com/vixide/vix` — a repository setting, not something a
workflow file can turn on. Until that is set, both jobs still run (so
`mdbook build` stays part of the gate), but `docs-deploy` fails at the
deploy step rather than silently no-op-ing.

`book/` (the build output) is gitignored, same as `target/`.

## Cross-toolchain note

The musl release builds on GitLab and Codeberg override three variables:

```
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc
CC_x86_64_unknown_linux_musl=musl-gcc
AR_x86_64_unknown_linux_musl=ar
```

`.cargo/config.toml` points that target at the macOS cross-toolchain
(`x86_64-linux-musl-gcc`, installed via Homebrew) because the Makefile
cross-compiles from an Apple Silicon host; on a Debian CI image the toolchain
is Debian's `musl-tools`, which installs `musl-gcc`. Cargo lets the real
environment win over its config `[env]` table — those entries are not
`force = true` — and `CARGO_TARGET_*_LINKER` overrides the config's `linker`,
so the three variables are enough. See `spec/rust-cargo-config-toml-musl`.

## Binary size

T008 (`tasks.md`): a `cargo build --release` (default features — what a
user's build actually gets) that measures the stripped binary
(`target/release/vix`; `[profile.release]` sets `strip = true`) and makes
growth visible, so a regression is a number that moved rather than something
discovered later. Deliberately asymmetric across forges, in proportion to
what each one makes easy:

- **GitHub** — a `binary-size` job on full runs only (the weekly schedule,
  a version tag, a manual dispatch; T762), so it never runs for a pull
  request and posts no PR comment (the old sticky size comment went with the
  move; the job needs only `contents: read`). A run on `main` saves its
  size under a `binary-size-main-<sha>`-prefixed cache entry (a cache key
  can't be overwritten, so `restore-keys` prefix matching fetches the most
  recent one — the same trick `Swatinem/rust-cache` uses internally); a run
  on any other ref only *reads* that prefix, so it can never become the next
  baseline. Every run writes the size and its delta against that baseline to
  the job log and the job summary.
- **GitLab** — a lighter `binary-size` job: same measurement, reported to the
  job log rather than a merge-request note (posting one needs an API token
  this pipeline is not given). Its `binary-size-main` cache entry always
  saves — GitLab overwrites a cache key freely, so unlike GitHub's job this
  needs no prefix trick, but it also means a merge-request pipeline can
  transiently overwrite the baseline with its own speculative size until the
  next `main` pipeline corrects it. Accepted deliberately for the
  simplicity; the job log always shows the true delta at build time
  regardless. Its dependency cache is its own key
  (`binary-size-registry-$CI_COMMIT_REF_SLUG`), and it does not cache
  `target/` at all — the first version shared the default
  `$CI_COMMIT_REF_SLUG`/`target/` cache with every other job, so this job's
  `--release` (LTO-heavy) artifacts were folding into the same blob
  `fmt`/`clippy`/`test` restore, inflating what an already
  disk-constrained shared runner has to pull for jobs that have nothing to
  do with a release build.
- **Codeberg — not added.** Its runners are a donated, shared resource
  (see above), already reduced to one job specifically to avoid recompiling
  the workspace more than once; a second full `--release` build (LTO +
  strip, the slowest profile in the tree) for an informational-only metric
  GitHub already reports is not a cost this forge's CI should carry.

## Not yet wired

Nothing outstanding. Spell checking (CSpell, `cspell.json`) used to be listed
here; since 2026-10-25 it is part of `scripts/check-docs`. GitHub and Codeberg
install the pinned CSpell release and set `VIX_REQUIRE_CSPELL=1`, so an
unknown word fails the job. GitLab's `rust` image has no Node, so there the
step is skipped with a notice. Locally it runs whenever CSpell is installed.

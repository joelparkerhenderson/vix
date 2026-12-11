# Local-first CI and CD

Vix's quality bar is [`scripts/check`](../../scripts/check). Today the forges
re-run that bar on their own machines ([`spec/ci`](../ci/index.md)). This spec
describes how to make the **local machine the primary authority** and the
forges a thin, cheap second opinion, because hosted CI has proved unreliable
and costs money. It is the design for tasks T760–T768 in `tasks.md`.

Status: **proposed**, except tiers (T760), the attestation (T761), option 3
(trim hosted CI, T762), option 5 (build caching: the clean-room environment, T764), option 6 (local Linux and Windows coverage, T765) and option 8 (one entrypoint, T767), which are implemented: see "Slim hosted CI" in [`spec/ci`](../ci/index.md). Nothing here changes the gate itself; it changes where
the gate runs and who has to trust whom.

## Why

Measured or observed, not assumed:

- **GitLab CI is unusable.** Every pipeline for `vixide/vix` has failed with
  `ci_quota_exceeded` since 2026-08-29. The GitLab file still exists but
  verifies nothing.
- **GitHub is the only forge that runs the full matrix**, including macOS and
  Windows (`ci.yml` test matrix, `gui.yml`, `packaging.yml`, `release.yml`).
  Hosted macOS and Windows minutes are the expensive ones for a private
  repository; whether Vix pays depends on repository visibility and plan.
  Hosted runner prices were cut in January 2026, but a platform charge for
  self-hosted runners was announced for 2026-03-01 and then postponed by
  GitHub. Sources disagree on whether it is in force now, so treat
  self-hosted GitHub runners as *free today, not guaranteed*
  ([GitHub's pricing post](https://resources.github.com/actions/2026-pricing-changes-for-github-actions/),
  [changelog](https://github.blog/changelog/2025-12-16-coming-soon-simpler-pricing-and-a-better-experience-for-github-actions/)).
- **The gate already runs locally and is the real bar.** Every change in this
  repository lands only after a full local `scripts/check`. CI has only ever
  confirmed it, and has twice found things the piecemeal local checks missed
  (see the auto-memory note on running the whole gate before a push).
- **The gate is slow, not wrong.** A full run is dominated by
  `cargo hack check --each-feature` (39 builds), the semver step (two builds
  of every crate) and the test suite. Under heavy machine load the
  each-feature step alone took about an hour. `nextest` measured about twice
  as slow as `cargo test` on macOS (process-spawn scanning), so it is opt-in
  there and the default elsewhere.
- **Four hand-kept copies of the gate** (GitHub, GitLab, Forgejo, `Makefile`)
  drift. `spec/ci` calls this deliberate; it is also a standing maintenance
  cost.

## Gate tiers (T760, implemented)

`scripts/check --tier fast|push|full` runs a prefix-nested subset of the one
gate. The default is `full`, exactly the pre-tier behavior, so nobody who does
not opt in sees a change. An unknown tier prints usage and exits 2.

| Tier | Runs | For |
| ---- | ---- | --- |
| `fast` | the private-identifier scan of every tracked file (`scripts/identifier-scan`, T931, about a second; it runs first in every tier, [`spec/private-identifiers`](../private-identifiers/index.md)), `cargo fmt --check` and clippy (pedantic, `-D warnings`) on only the packages with files changed since the merge base with `main` (committed, staged, unstaged or untracked, mapped to the nearest `Cargo.toml`), and `cargo test` on those packages plus every workspace package that depends on them (T831, `scripts/test-impact`: a change can break a dependent's tests as well as its own). If a root `Cargo.toml`, `Cargo.lock`, toolchain, lint config, `.cargo/` file, `scripts/check` or `scripts/test-impact` changed, or there is no `main`, it uses the whole workspace; if no crate changed it skips clippy and tests. | the edit loop |
| `push` | `fast`'s checks on the whole workspace, plus `cargo build`, the full test suite, `cargo doc`, the generated reference docs and man page, `scripts/check-docs` and the `scripts/test-*` self-tests (`scripts/test-identifier-scan` among them). | before a push to a branch |
| `full` | `push` plus the feature combinations (`--no-default-features` for `vix-tui` and, as a check of every target, for the whole workspace; `syntax-all`, `cowork`, `jupyter`, `matrix`, `ai-agents`, and the whole `vix-tui` lib suite once with all four opt-in features on; each-feature with tests and examples), the headless examples and chaos smoke (once with outside file changes, `--churn 1`), semver, packaging templates and the per-binary license check. | the landing bar |

Every step prints its wall-clock time and the run ends with a summary table
(also printed when a step fails), so slow steps are measured rather than
guessed. The final line is distinct per tier: `full` ends with exactly
`OK: build + clippy + tests + doc + docs all passed`; `push` and `fast` end in
`OK (tier push): …` and `OK (tier fast): …`, which say they are not a full pass
so they cannot be mistaken for one. A signed attestation (T761) must accept
only `full`.


## Faster gate (concurrent groups, scoping, caches)

The landing bar is unchanged; these make the same checks wait less.

- **Concurrent groups.** After the build, clippy and tests, the independent slow
  steps run at the same time: the feature combinations, headless examples and
  generated reference docs (one group, in the main target), `cargo doc` (its own
  target, `<target>.par-doc`, cloned copy-on-write from the main one on first
  use and kept warm after), and semver. Each group's output is captured and
  printed under a `==> group <name>` header when it ends; any failing group
  fails the run after the others have finished. `VIX_PARALLEL=0` runs them one
  after another in the main target, exactly the old order.
- **Private target directory.** `VIX_PRIVATE_TARGET=1` gates in
  `${XDG_CACHE_HOME:-~/.cache}/vix-target/<worktree name>`, seeded as a clone of
  the directory it replaces. Two gates on one target queue on cargo's build
  lock, which cost whole hours in practice; this removes the wait.
- **Semver baselines are cached per worktree.** Published releases never
  change, so `cargo semver-checks` runs in a persistent target and builds each
  baseline once: `./target.semver` in the worktree (beside `./target`, so a
  target clone never copies it; ignored by git; removed with the worktree), or
  `VIX_SEMVER_TARGET` when set. It is never shared between worktrees by
  default: a semver target shared by concurrent gates let one run's
  `cargo-semver-checks` remove or lock its scratch crates under another
  ("directory disappeared mid-run"). The crates.io sources it compares against
  come from cargo's own registry cache, which cargo shares safely under its
  lock.
- **No gate deletes a directory another run may use.** Target directories that
  are seeded (`<target>.par-doc`, the private target) are cloned under a name
  private to the run and renamed into place, so two gates seeding the same one
  at once never see or remove a half-made copy; every other scratch directory
  is the run's own `mktemp`.
- **`--scope changed` is the default for local runs** (`--scope all`, or
  `VIX_SCOPE=all`, widens it). It limits `cargo doc` and semver to the crates
  changed since the merge base with `main` plus every workspace crate that
  depends on them (the dependency closure), because a crate's doc warnings and
  public API can only change through itself or something it re-exports
  (`scripts/test-impact` computes it, the same closure the `fast` tier tests). A
  change to a root manifest, lockfile, toolchain, lint, `scripts/check` or
  `scripts/test-impact` file,
  or no `main` to compare with, widens it to the whole workspace, and the run then says so (`… ran on the whole workspace -- full pass`). Otherwise the run ends
  with `OK (scope changed, tier …)`. CI (the forge workflows and `scripts/ci`)
  runs the whole workspace and the attestation runs `--scope all` explicitly,
  so an attested tree always passed the whole-workspace doc and semver checks;
  run `--scope all` yourself before publishing a crate.
- **nextest by default off macOS.** When `cargo-nextest` is installed the gate
  runs the test suite with it on Linux (parallel across binaries, one process
  per test, no retries; documentation tests still run with
  `cargo test --doc`). On macOS it stays opt-in (`VIX_NEXTEST=1`) because every process
  spawn is scanned by the OS and it measured about twice as slow; `VIX_NEXTEST=0`
  forces `cargo test` anywhere. CI and `scripts/ci` already behaved this way.
- **Tests never touch your real config.** The tests build an `App` that
  persists settings, the session and history, and an ordinary run used to rewrite
  the developer's `~/.config/vix`. Two layers now prevent it. In code, every
  user-directory lookup goes through `vix_fileops::user_dirs`, and every crate
  whose tests can reach those directories enables its `isolated-user-dirs` feature
  as a dev-dependency, so any `cargo test` (the gate, `-p` by hand, nextest, an
  agent) reads and writes a per-process directory under the system temporary
  directory instead. And `scripts/check` also points `XDG_CONFIG_HOME`,
  `XDG_DATA_HOME` and `XDG_STATE_HOME` at a throwaway directory for the whole run
  (`VIX_HERMETIC_HOME=0` opts out), which covers anything that bypasses the first
  layer.
- **Test builds carry less debug information.** `[profile.test]` uses
  line-tables-only and no debug information for dependencies, as `[profile.dev]`
  already did; backtraces keep file and line for workspace code.

`scripts/test-check-groups` (no network, no build; part of the `push` tier)
proves the group targets, the failure propagation, the sequential mode, the
scope narrowing and the private target with a stub `cargo`.

## Principles

1. **One gate, one definition.** A tier of `scripts/check`, never a second
   hand-copied list of commands.
2. **Local is authoritative; remote is a verifier.** A forge job should check
   that the gate already passed for exactly this tree, and independently run
   only what a developer machine cannot (other operating systems).
3. **Trust is signed.** Commits are already SSH-signed. A gate result is
   recorded the same way, so a forge can tell "the maintainer's machine ran
   this" from "someone pushed a claim".
4. **Never trade away independence completely.** A self-reported pass is not
   proof. Keep one cheap, independent Linux job (fmt, clippy, test) on a forge
   that does not bill Vix (Codeberg), so a bad local environment cannot pass
   itself.
5. **Own-machine runners only for trusted code.** A self-hosted runner executes
   whatever a workflow says. It must not run jobs for fork pull requests or
   unreviewed branches.

## Options assessed

| # | Idea | Saves | Risk | Verdict |
| - | ---- | ----- | ---- | ------- |
| 1 | **Gate tiers** (`fast`, `push`, `full`) so most pushes do not pay for each-feature, semver and mutation work | local time, remote minutes | low | **Do first.** |
| 2 | **Signed gate attestation + `pre-push` hook**; forge CI verifies it instead of re-running | almost all remote minutes on trusted pushes | medium: self-reported, so needs principle 4 | **Do second.** |
| 3 | **Trim hosted CI**: macOS/Windows and `cargo hack`, mutants and chaos only on schedule or tags; path filters; cancel superseded runs | most of the paid minutes | low | **Done (T762).** |
| 4 | **Self-hosted runner** on the maintainer's Mac: a [Forgejo runner](https://forgejo.org/docs/latest/admin/actions/) (host-mode label) for Codeberg, a GitHub or GitLab runner for the others | all hosted minutes, native macOS | medium: runs code on a personal machine | **Spike** (needs the maintainer's call on hardware and always-on). |
| 5 | **Build caching** (shared `CARGO_TARGET_DIR`, `sccache`) | local time | low, but the `kache` wrappers are known to cause bogus linker and rustdoc failures in the gate | **Decided (T764)**: retire wrapper caching for the gate; the gate runs in a clean room by default. See "Build caching". |
| 6 | **Local Linux and Windows coverage** (container or VM script) | the only reasons hosted OS jobs exist | medium | **Done (T765).** A Linux container script and a documented Windows VM recipe; hosted Windows and macOS stay on tags and the weekly schedule. |
| 7 | **Local release path**: build the three targets, checksum, SSH-sign and upload from the maintainer's machine; `release.yml` remains the manual fallback | release minutes, and release depends on no hosted queue | medium: cutting a tag stays the user's decision | **Do** after 1 and 2. |
| 8 | **One entrypoint** (`scripts/ci <job>`) that every forge file calls | drift | low | **Done (T767).** `spec/ci` revised. |
| 9 | **Evaluate** `act` (run GitHub workflows locally), Dagger, the existing `flake.nix` (`nix flake check`) and a Woodpecker instance | little beyond T765 | n/a | **Spiked (T768): adopt none.** See "Tool evaluation". |

Woodpecker versus Forgejo Actions: a Forgejo runner reuses the existing
`.forgejo/workflows/` files and is lighter to deploy than a Woodpecker server
([discussion](https://45.148.62.229.sslip.io/Codeberg/Documentation/issues/743)).
Garnix and Buildbot were not verified and are not recommended on that basis.

## Local Linux and Windows coverage (option 6, T765, implemented)

**Linux.** `scripts/check-linux [--tier fast|push|full] [--shell]` runs
`scripts/check --tier <tier>` (default `push`) inside a Linux container, for
what a Mac misses: case-sensitive paths, glibc, anything that only builds with
Linux tools.

- *CLI.* It uses the `docker` command (`VIX_CONTAINER_CLI` overrides it).
  Docker Desktop, Colima, OrbStack and Podman's Docker-compatible socket all
  provide it. With no CLI, or no reachable daemon, it exits 1 and prints how
  to install or start Colima, OrbStack or Docker. It installs nothing.
- *Image.* Built locally from a generated Dockerfile on stdin (no build
  context, so nothing of the repository enters the image): the official
  `rust:<version>-bookworm`, where `<version>` is the host's
  `rustc --version`, plus clippy, rustfmt, python3, git, zip (the
  `scripts/test-release-local` step packs a real `.zip`) and a C++ compiler.
  The host toolchain, not the MSRV: the gate's clippy runs with `-D warnings`,
  and clippy's lints move between releases, so at the MSRV (1.98) it failed on
  a doc comment that the stable clippy of the local gate and hosted CI accepts.
  The MSRV is promised only to `cargo check` (ci.yml's `msrv` job), and is the
  fallback when there is no host `rustc`. `VIX_LINUX_RUST` or
  `VIX_LINUX_IMAGE` override it. A buildx builder on the `docker-container`
  driver keeps its result in its own cache, so the script passes `--load`
  whenever `build --help` lists it (Podman and the legacy builder always load
  and reject the flag); the run uses `--pull=never`, so a stale or missing
  image is never looked up on, or fetched from, a registry.
- *Mounts.* The repository is bind-mounted read-only at `/src` and copied into
  `tree/` inside the named volume `vix-check-linux-work`, where a throwaway git
  repository (no branch called `main`, so `fast` checks everything) lets the
  gate's `git diff` checks on generated docs run. The copy is a subdirectory
  because the volume's root belongs to the image's root user, which tar cannot
  restamp and git refuses as "dubious ownership". `target/` and the cargo home
  are the named volumes `vix-check-linux-target` and `vix-check-linux-cargo`,
  so reruns are incremental. There is exactly one host bind mount.
- *Jobs.* Cargo gets one job per 3 GiB of the engine's memory, at most one
  per CPU (`VIX_LINUX_JOBS` overrides it). A Mac engine is a VM with no swap,
  and on `aarch64` Linux GNU ld peaked at 2.5 GiB linking one test binary, so
  one job per CPU had the linker OOM-killed.
- *Disk.* The target volume for the `push` tier holds about 45 GB; the
  engine's VM disk must have room for it, and a build for an older toolchain
  stays in it until the volume is emptied.
- *Isolation.* Runs as the caller's uid and gid, never root, with all
  capabilities dropped and `no-new-privileges`. It never mounts `~/.ssh`, git
  or other credentials, or the container socket, and passes no secret
  environment. The only run-time network use is cargo fetching crates; the
  one-time image build also reaches apt and rustup.
- *Dry run.* `VIX_CI_DRY_RUN=1` prints the Dockerfile and the `docker run`
  command.
- *Not an attestation.* A pass is a Linux confidence check. `scripts/attest`
  still requires a full run on the maintainer's machine, and an `aarch64`
  container on Apple Silicon is not the `x86_64` that hosted CI runs.

`scripts/test-check-linux` (part of the `push` tier and above) needs no
Docker: it checks argument handling and the generated command (the host
toolchain's image, the MSRV fallback, non-root user, `--pull=never`, named
volumes, a single read-only bind mount, no credential paths, the job count,
`VIX_*` overrides) in dry-run mode, and with a stub CLI the two failure
messages, `--load` for a buildx builder (even over a stale image), none for
a builder without it, and the missing-image failure. The container itself is
exercised only when someone runs the script with a real daemon; that was done
on 2026-11-09 (see "Verified" below).

**Verified (2026-11-09).** `scripts/check-linux` (the `push` tier) passed end
to end on an Apple Silicon Mac against Podman 5.8.2 (rootless, `applehv`
machine, 8 CPUs, 12 GiB, `linux/arm64`, a Fedora 43 VM), both through the
Docker 27.5 CLI on Podman's Docker socket (buildx, `docker-container` driver)
and with `VIX_CONTAINER_CLI=podman`, in `rust:1.99.1-bookworm`. The first real
runs found the bugs fixed above: no `--load`, so `run` went to a registry, and
then ran a stale image; tar and git refused the root-owned volume root; the
linker was OOM-killed at one job per CPU; MSRV clippy failed `-D warnings`;
`zip` was missing from the image. They also found one outside the script:
`scripts/build-linux-packages` passed `filter="data"` to `extractall`, which
Debian 12's Python 3.11.2 rejects, so it now does the same checks by hand on a
Python without extraction filters. A cold run with 3 jobs took 745 s (build
313 s, clippy 62 s, tests 278 s); a warm rerun about 80 s. Not verified:
Docker Desktop, Colima and OrbStack themselves, an `x86_64` host, the `fast`
and `full` tiers, and `--shell`.

**Windows.** There is no Windows script, by design: a Windows VM cannot be
driven from `sh` portably. [`docs/local-ci`](../../docs/local-ci/index.md)
gives the recipe: a Windows 11 VM (UTM, Parallels or VMware Fusion on Apple
Silicon, which tests the `aarch64` target; or a cloud `x86_64` VM, which
matches the hosted job), install Git, Python, the MSVC build tools and rustup
with `winget`, set `core.autocrlf false`, and run `scripts/ci build`,
`scripts/ci test` and `scripts/ci examples` in Git Bash, the same three steps
as the hosted Windows job. **The recipe has not been run by its author on real
Windows hardware** and says so.

**What stays hosted.** Hosted Windows and macOS keep running, but only on
version tags, the weekly schedule and manual dispatch (T762,
[`spec/ci`](../ci/index.md), "Slim hosted CI"), never on every push. These two
local routes are how an OS-specific failure is found before a tag does.

## The attestation (option 2, T761, implemented)

`scripts/attest` runs `scripts/check --tier full` and, only if it passes,
records a signed note bound to the **tree** of `HEAD`, not the commit, so a
signed merge, rebase or fast-forward of identical content stays valid:

```text
vix-gate-attestation v2
tree=<git tree hash>
tier=full
scope=all
gate-version=<git blob hash of scripts/check>
toolchain=<rustc -V>
cargo=<cargo -V>
os=<uname -sm>
result=pass
check=<id> <run|skipped|delegated> [<detail, such as the tool and its version>]
... (one check= line per check the gate reported)
duration-secs=<seconds>
finished=<UTC timestamp>
-----BEGIN SSH SIGNATURE-----
```

The `check=` lines (T866) are the gate's own check report, so the signed
record says which checks ran, which were skipped and which a forge job runs
instead; see "Check report" below. A `v1` record (before T866) has no check
lines: it still passes the plain `--verify` but never `--verify --release`.

It is stored as a git note under `refs/notes/vix-gate`, keyed by the tree
hash. It refuses to run on a dirty working tree and refuses to record if the
tree changed while the gate ran. The tier is always `full`; `fast` and `push`
runs never produce a record, and a record whose `tier` is not `full` or whose
`result` is not `pass` never verifies.

**Signing.** The note is signed with `ssh-keygen -Y sign -n vix-gate` over the
exact payload text, using `$VIX_ATTEST_KEY` or, by default, the key named by
`git config user.signingkey` (the key that already signs commits; a key file,
or a public key when an SSH agent holds the private half). `git notes` writes
its own commits and cannot sign them, and a signed notes commit would vouch
for the whole notes history rather than one payload, so the payload is signed
directly. The separate namespace `vix-gate` means the signature cannot be
replayed as a commit signature (or the reverse). Commit signing itself is
never changed or bypassed.

**Verifying.** `scripts/attest --verify [rev]` (default `HEAD`) is read-only,
needs only git and `ssh-keygen`, and makes no network call. It exits 0 only if
all of these hold, and otherwise exits 1 with a one-line `VERIFY FAILED: ...`
reason:

1. a note exists for the tree of `rev`;
2. its signature is valid and from a key in the allowed-signers file
   (`$VIX_ALLOWED_SIGNERS`, else `gpg.ssh.allowedSignersFile`, else
   `.allowed_signers` in the repository root);
3. the `tree` field equals the tree of `rev`;
4. `tier=full` and `result=pass`;
5. `gate-version` equals the hash of `scripts/check` in `rev`. (The tree hash
   already covers the script, so this is a second, readable check that the
   record was made by the gate the tree contains.)

The plain `--verify` also prints a note naming any skipped check. It is what
the pre-push hook and the forge `verify` job use, so an offline run (no
`cargo-hack`, no `cargo-semver-checks`, no CSpell) still gives feedback and
can still be pushed.

**Release-qualifying evidence (T866).** `scripts/attest --verify --release [rev]`
adds, on top of 1–5:

6. the record is format `v2` and `scope=all`;
7. no `check=` line is `skipped`;
8. every **release check** has a `check=<id> run` line. The list is
   `scripts/attest --release-checks`: `fmt`, `build`, `clippy`, `test`,
   `feature-combos`, `each-feature` (cargo-hack), `examples`,
   `reference-docs`, `man-page`, `doc`, `semver` (cargo-semver-checks),
   `packaging`, `check-docs`, `spelling` (CSpell), every
   `scripts/test-*` step of the gate, and `licenses`. A check the gate
   stops recording therefore blocks a release instead of disappearing.

`delegated` lines are allowed: they name gate-equivalent checks that only a
forge runs (`docs-links`, lychee; `deny`, cargo-deny in `security.yml`).
Every release route requires `--release`: `scripts/release-local` and the
forge `release-verify` job ([`spec/ci`](../ci/index.md), "Release evidence").

**Check report (T866).** `scripts/check` writes one line per check,
`<id><TAB><run|skipped|delegated><TAB><detail>`, to `$VIX_CHECK_REPORT` when it
is set (else to a temporary file of its own), and clears the variable before
any step runs, so the stub and nested gates its self-test scripts start never
append to it. `scripts/attest` sets it, refuses
to sign an empty or malformed report, and copies it into the record as the
`check=` lines. A check is `skipped` when a tool is missing or too old
(`cargo-hack` for `each-feature`, `cargo-semver-checks` 0.51 or newer for
`semver`, CSpell for `spelling`) or when `--scope changed` or the fast
tier left it nothing to do; the detail says why, and a `run` line's detail
names the tool and version (`cargo-hack 0.6.x`, `cargo-semver-checks 0.51.x,
scope all`, `cspell 9.x`, nextest or `cargo test`). The gate still passes
with skipped checks, so offline developer runs keep working, but its output
names them on a `NOTE: skipped ...` line before the final `OK` line and says
that the pass is not release-qualifying.

**The pre-push hook.** `scripts/hooks/pre-push` is installed by `make hooks`,
which only runs `git config core.hooksPath scripts/hooks`. For each branch or
tag being pushed it runs `scripts/attest --verify <pushed sha>`. A push of
`refs/heads/main` or of any tag without a valid attestation is refused, and no
setting overrides that. Another branch is also refused, unless the explicit,
documented escape `VIX_ALLOW_UNATTESTED=1` is set for that push (it prints a
warning). An unattested push of a branch whose commit is `HEAD` still runs
`scripts/check --tier fast` once per push (fmt and clippy of the crates
changed since `main` and the tests of those and their dependents, on the
working tree), and a failing fast tier
refuses it (T833); an unattested push of another commit says the fast tier was
not run on it, since the working tree does not hold that commit. Deleting a ref
and pushing other refs (such as `refs/notes/vix-gate`) are not gated.
`git push --no-verify` skips every hook, which is why the forge job below also
exists.

Before the attestation check, the hook runs `scripts/secret-scan-history`
(T832) over the commits each pushed branch or tag adds: `<pushed sha> --not
--remotes`, plus the remote's current tip when this clone has it. A finding
refuses that ref, on every branch and whatever its attestation, so a secret
committed with `git commit --no-verify` (which skips the pre-commit scan) is
caught before it leaves the machine; a scan that cannot run (no pattern file,
an unknown revision: exit 2) only warns. The script is also run by hand:
with no argument it scans every ref's whole history (about 17 s for this
repository's 2,700 commits), with arguments it takes `git log` revisions. It
reads `git log -p -U0 -M --cc`, so each added line is seen once (a rename is
not a new addition, and a merge contributes only the lines its conflict
resolution added), applies the rules and the allowlist of
`scripts/secret-patterns` exactly as the pre-commit hook does (an allowlisted
path is skipped in every commit), prints `COMMIT PATH:LINE: RULE` and never
the secret, and exits 1 on a finding. It never rewrites history: what to do
about a real finding is in `docs/incident-response.md`.
`scripts/test-secret-scan-history` tests the script and the hook's use of it
in a throwaway repository with fakes built at run time (a removed secret is
still found, a range that skips its commit is clean, renames, allowlist,
merge resolutions, line numbers, the pre-push refusal), in the `push` tier
and above.

Then the same commits go through `scripts/identifier-scan --history` (T931,
[`spec/private-identifiers`](../private-identifiers/index.md)): a home path,
a personal address, a machine name, a scratch path or an entry of the private
list kept outside the repository, in an added line or a commit message,
refuses that ref the same way; a scan that cannot run (exit 2, or no
`python3`) only warns. `scripts/test-identifier-scan` tests the hook's use
of it.

**The pre-commit hook (T760, T833).** `make hooks` installs
`scripts/hooks/pre-commit` too. It checks what is staged, takes seconds, and
never changes the index or the working tree (it used to run `cargo fmt` on the
whole tree and `git add -u`, which staged changes the user had left out). It
refuses the commit, naming each file, when:

1. a staged `.rs` file, as staged, does not come out of `rustfmt` unchanged
   (with the edition of its nearest `Cargo.toml`, as `cargo fmt --check`
   would), or `rustfmt` cannot parse it. `VIX_SKIP_PRECOMMIT_FMT=1` skips
   this check;
2. a staged text file, as staged, matches a rule of `scripts/secret-patterns`
   and is not on an `allow` line there. That file is the one
   `tui/tests/secret_scan.rs` reads ([`spec/security`](../security/index.md)),
   so the hook and the test cannot drift; the report names the file, line and
   rule, never the secret. Binary files and files over 16 MiB are skipped, as
   in the test;
3. a newly added file (a rename counts) is larger than `VIX_MAX_ADD_BYTES`
   bytes, 1 MiB by default (the largest tracked file, a locale catalog, is
   about 1.4 MiB and may keep growing; only new files are limited). Setting
   the variable for one commit lets a file in;
4. a staged `.rs` file is under `src/` or `tests/` of `tui/`, `crates/*/`
   or `gui/*/` (`tests/` because the lint test checks every `#[ignore]`
   reason, T831), is a pull-request template or is
   `tui/tests/code_lints.rs`, and that lint test fails. The
   hook compiles it alone with `rustc --test` (it uses no crate, so this takes
   well under a second, against minutes for a cold `cargo test -p vix-tui`)
   and runs it; it reads the working tree, not the index.
   `VIX_SKIP_PRECOMMIT_LINTS=1` skips it;
5. a staged file, as staged, holds a private identifier
   (`scripts/identifier-scan --staged`, T931,
   [`spec/private-identifiers`](../private-identifiers/index.md)); the report
   names the file, line and rule, never the value. Without `python3` it is
   skipped with a note.

The secret scan runs in the hook as `grep -E` rather than as the cargo test,
because the test needs `vix-tui`'s test build and the `regex` crate. The hook
no longer runs `prettier` on Markdown: it rewrote files and staged them, and
the gate's Markdown checks are `scripts/check-docs`. `git commit --no-verify`
skips the hook; the gate and CI run every one of these checks on the whole
tree. `scripts/test-attest` tests the hook in a throwaway repository.

**Sharing the notes.** Notes are not pushed or fetched by default. Push them
beside `main` with `git push origin refs/notes/vix-gate`, and fetch them with
`git fetch origin refs/notes/vix-gate:refs/notes/vix-gate`. To fetch them on
every `git fetch`, add `fetch = +refs/notes/vix-gate:refs/notes/vix-gate` under
the remote in `.git/config`. `scripts/attest` itself never pushes.

**The forge `verify` job.** After fetching `refs/notes/vix-gate`, a forge job
runs `VIX_ALLOWED_SIGNERS=<file> scripts/attest --verify "$SHA"`. It is
read-only, takes seconds and needs no toolchain, only git and OpenSSH. The
allowed-signers file must come from a trusted place, not from the pushed
content under test. T767 wired the job in as `scripts/ci verify`: it takes the
allowed signers from a repository secret or variable (`VIX_ALLOWED_SIGNERS_DATA`)
and never reads a committed `.allowed_signers`. A committed file was rejected as
the source because on a push to `main` the file under test is the pushed tip
itself; trusting it only from the protected default branch would need the
pre-push state, which a forge job does not reliably have. The job is advisory
until the variable `VIX_VERIFY_REQUIRED=1`. See "One entrypoint" below.

What the attestation does **not** prove: that the machine was clean, or that a
different operating system passes. That is what the independent Codeberg job
and the scheduled cross-OS jobs are for. It is also self-reported: whoever
holds the signing key can attest without running the gate, so the key is the
trust root, and it is the same key that signs commits.

`scripts/test-attest` tests all of this, and the pre-commit hook, against
throwaway repositories with a generated ed25519 key and a stub gate (it never
touches real keys, the real repository or its hooks), and runs in the `push`
tier and above. Its stub gate writes a check report, so it also shows (T866)
that an offline run with skipped checks still attests and passes the plain
`--verify` while `--verify --release` refuses it, and that a missing release
check, an empty or malformed report, a `v1` record, `scope=changed`, an absent
record and another tree's record are all refused for a release.
`scripts/test-check-groups` checks the real gate's report: each step's line,
tool versions, and a missing `cargo-hack` or an old `cargo-semver-checks`
recorded as `skipped` while the run still passes.

## Publishing a crate (T971, implemented)

A crates.io version can be yanked but never replaced, and `scripts/check`
passes with checks skipped. So a crate is published only from a commit with
release-qualifying evidence (above), with `scripts/publish`:

```sh
scripts/attest                      # once for the release commit
scripts/publish -p <crate>          # for each crate, in dependency order
```

It runs `cargo publish` with the same arguments, in the directory it was
called from, only when that directory is inside the script's own checkout, the
working tree is clean (untracked files count) and
`scripts/attest --verify --release HEAD` passes. It accepts `-p`/`--package`,
`--workspace`, `--dry-run` and `--locked` and refuses everything else, so
`--allow-dirty`, `--no-verify`, `--manifest-path` and `--config` cannot
publish something other than what was checked.

**CI (T975).** Except with `--dry-run`, it also asks GitHub, with `gh`, for the
latest run of `ci.yml` and of `security.yml` on HEAD, and refuses unless both
completed with success. No run, a running, failed or cancelled one, and an
unreachable GitHub all refuse. So push the release commit first, as the head of
its push (a commit in the middle of a push gets no run).

**Full CI (T982).** A push run is slim: it skips the Windows and macOS builds,
feature combinations, MSRV and more, so it can pass where a release would not.
`scripts/publish` therefore also asks for the latest `workflow_dispatch` run of
`ci.yml` on HEAD, and refuses unless it completed with success. Start one with
`gh workflow run ci.yml --ref main` after the push run has finished
(dispatching sooner cancels it).

**A bare `cargo publish` (T975)** is refused: `.cargo/config.toml` gives
crates.io a credential provider that fails, and `scripts/publish` replaces it,
for its one run, with `cargo:token` (or `VIX_CARGO_CREDENTIAL_PROVIDER`). Cargo
asks for the token only to publish, yank, change owners or log in, so `add`,
`search`, `package` and dry runs work as before. For the other three, set
`CARGO_REGISTRY_CREDENTIAL_PROVIDER=cargo:token`.

Limits: this stops a mistake, not intent. Setting that variable, or running
cargo from outside the checkout with `--manifest-path`, goes around the guard.
Only GitHub's CI is asked, not the other forges'. The weekly workflows
(`gui.yml`, the full CI matrix) are not required.

`scripts/test-publish` (no network, no build; part of the `push` tier) checks
this with a stub `cargo` and `gh` and, for the missing record, the real
`scripts/attest`.

## The GUI workspace (T974, implemented)

`gui/` is a separate Cargo workspace, so the root commands never build it. In
the `full` tier `scripts/check` runs `scripts/check-gui`: `cargo fmt --check`,
pedantic Clippy with warnings denied over all features, and the tests, all with
`--manifest-path gui/Cargo.toml` and `--locked`. It does not open a window
(`gui.yml` does). It covers only the platform the gate runs on.

It is recorded as `skipped`, so the run is not release-qualifying, with
`VIX_GUI=0` (a quick gate), on Linux without the GUI libraries
(`scripts/gui-build-deps`), where GTK 4 is missing (then `vix-gtk4` and the
umbrella crate `vix` are left out and the others are still checked), and
where `cmake` (or `$CMAKE`) is not found (then `vix-bui`, whose
`blenderui-sys` builds C with CMake, and `vix` are left out). The last line
of its output names each reason and each crate left out. A cold
build took about 4 minutes and 10 GB on an Apple silicon Mac.
`scripts/test-check-gui` tests it with stub commands.

## One entrypoint (option 8, T767, implemented)

`scripts/ci <job>` is the only place a CI job's commands are written; the GitHub,
Codeberg and GitLab files call it and keep only forge-specific glue (triggers,
path filters, concurrency, runners, tool installation, caching). T762's slim
triggers and path filters are unchanged. The job table, the `verify` trust model
(secret, advisory then required) and what is and is not tested are in
[`spec/ci`](../ci/index.md), "One CI entrypoint". `scripts/test-ci` covers the
job table, the forge-file no-drift check and `verify`; the workflow files
themselves cannot be run locally.

## The local release path (option 7, T766, implemented)

`scripts/release-local VERSION` builds the three Makefile targets (it calls `make
build-macos build-windows build-linux`, nothing is duplicated), packs each as the
asset name the packaging templates use, writes a `.sha256` per asset and one
`SHA256SUMS`, and SSH-signs it (`ssh-keygen -Y sign -n vix-release`, the key and
allowed-signers handling of `scripts/attest`) into `SHA256SUMS.sig`;
`--verify-dir DIR` verifies a downloaded release (signature, then every hash).

It refuses unless: the tree is clean and on `main`; `scripts/attest --verify
--release` passes for HEAD (T866: every release check run, none skipped, for
this tree; this also guards `--tag`); VERSION is the workspace version with a `## [VERSION]`
changelog section; and every build tool and cross linker exists. The default and
`--dry-run` do all of that and print the exact `gh`/`tea` commands, but upload and
tag nothing. Uploading needs `--publish` and a typed line, `publish VERSION to
github codeberg`, and requires the tag to exist already on both forges (`gh
release create --verify-tag`), so an upload can never create one. A tag is made
only by the separate `--tag` flag: a signed local tag, never pushed. The normal
release path is the tag-triggered `release.yml` (2.0.1 and 2.0.2 shipped through
it, see [`spec/ci`](../ci/index.md)); this script is the local alternative, and
pushing a tag starts `release.yml` either way, so the maintainer decides which
path is the release. `scripts/packaging render VERSION --sums SHA256SUMS`
consumes the checksums (nothing is published); the templates name the `dist`
targets, which the Makefile does not build, so the handoff is partial. How-to:
[`docs/release`](../../docs/release/index.md).

`scripts/test-release-local` tests the refusal paths (T866: a record with
skipped release checks and evidence for another tree are refused before
anything is built or tagged), the dry run, signing and
`--verify-dir`, the confirmation, and that no tag appears without `--tag`, in a
throwaway repository with a generated key and stub `make`, `gh` and `tea` (no
network); it runs in the `push` tier and above. It also runs
`scripts/verify-release` (T870, [`spec/packaging`](../packaging/index.md),
"Verifying a download") on the signed output with `--require-signature` and on
a tampered copy; `scripts/test-verify-release` tests the verifier itself on
fixtures, in the same tier. It was used for real once, to
build and sign 2.0.0's three archives. Honest limit: the `tea` flags are from its
documentation, not exercised against Codeberg.

## Build caching (option 5, T764, implemented)

**Decision: the gate runs with no compiler-cache wrapper.** `scripts/check`
sources `scripts/clean-room.sh` and, unless `VIX_CLEAN_ROOM=0`, strips `kache`
and `sccache` from the build environment, then prints one line saying which
environment it ran in (`==> environment: clean room (...)` or `inherited`). It
is one definition in code, so every agent and every human gets the same one.
Nothing outside the repository is edited: `~/.cargo/config.toml`, the shims and
shell profiles stay as the user left them.

What the clean room does (all of it is needed, found by trying):

- drops PATH directories that name `kache` or `sccache` (the `cargo`, `rustdoc`
  and `cc` shim directory);
- sets `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER` and
  `CARGO_BUILD_RUSTC_WRAPPER` to empty, which overrides config
  `build.rustc-wrapper`;
- sets `RUSTDOC=rustdoc`, because stripping PATH alone does **not** help: config
  `build.rustdoc` pins an absolute path to the rustdoc shim, and only the
  `RUSTDOC` environment variable overrides it (verified with `cargo doc -v`:
  without it cargo still runs `.../kache/shims/rustdoc`);
- **removes** (never empties) any `CARGO_TARGET_*_RUNNER` that names a wrapper:
  an empty runner makes cargo fail with `invalid length 0, expected at least
  one element`;
- sets `HOST_CC=cc` and `HOST_CXX=c++` (config `[env]` `HOST_CC="kache cc"`
  never overrides a variable already set) and removes `CC_KNOWN_WRAPPER_CUSTOM`.

It never changes `CARGO_TARGET_DIR`.

### Why the wrappers fail

Evidence, and what is not known:

- The wrapper is on every path of a build, not only `rustc`: the user's
  environment sets `RUSTC_WRAPPER=kache`, config sets `build.rustdoc` to a shim
  and `HOST_CC`/`HOST_CXX` to `kache cc` / `kache c++`, the shim directory is
  first on PATH, and a `kache test-runner` is the `aarch64-apple-darwin` test
  runner. A fault in any of them can fail the gate.
- The installed `kache` is `2.0.0-rc.3`, a release candidate, talking to a
  background daemon (`kache daemon`). The reported rustdoc errors, "daemon
  compilation did not complete" and "cannot read compiler process identity",
  are daemon-protocol failures: they name the wrapper's daemon, not rustc or
  the tree. The bogus linker errors are consistent with a cached object, a C
  compiler wrapped as `kache cc`, or a linker input restored for a different
  build.
- A small crate builds and documents fine through the wrapper
  (`kache doctor` reports all checks passed), so this is **not** a plain
  misconfiguration that can be fixed once on the Vix side. The failures appear
  with this workspace's size and under concurrent builds (several agents and
  worktrees sharing one store and one daemon, and in the user's shell one
  shared `CARGO_TARGET_DIR`).
- **Not reproduced here.** A cheap reproduction of the daemon failures was not
  possible without a long concurrent build, so the root cause inside `kache` is
  unverified. What is verified is that the clean room removes every wrapper
  from the commands cargo runs, and that `scripts/test-clean-room` proves it.

### Options weighed

Correctness first, then speed, then concurrency.

| Option | Correctness | Speed | Concurrency | Verdict |
| ------ | ----------- | ----- | ----------- | ------- |
| Fix or keep `kache` for the gate | A cache hit restores a build product the gate then trusts; a daemon fault fails a step for a reason unrelated to the tree. Cannot be fixed from this repository (a release-candidate tool and the user's machine config). | fastest warm | the daemon and store are shared by every agent: where the faults appear | **Rejected for the gate.** Fine for the user's own interactive builds; not Vix's to change |
| Retire wrappers for the gate (the clean room) | A pure `cargo` and `rustc`; a failure means the tree | cold start per target dir, then incremental | independent | **Chosen** |
| A shared `CARGO_TARGET_DIR` for all agents | Same compiler, but artifacts from different worktrees and flags thrash one directory, and cargo's build lock serializes every build | warm | worst: one agent waits for another's whole gate | **Rejected** |
| `sccache` | Same class of risk as `kache` (a wrapper in front of every compile; it also disables incremental compilation for the Rust it caches); not tried | unmeasured here | shared store | **Rejected for the gate**; revisit only with measurements |

A slow gate is a cost; a gate that can pass or fail spuriously is a defect. The
clean room costs a cold build in each new target directory and nothing after.

### Target directories for concurrent agents

Cargo takes a lock on the target directory for the whole build, so two gates
sharing one directory run one after the other. Recommendation:

- **One private target directory per worktree** that is gating (the default
  `./target` in a worktree already is). Never export one shared
  `CARGO_TARGET_DIR` for several worktrees; if your shell does (the maintainer's
  currently does), override it per run with a unique path.
- Put it on the fast local disk, outside the worktree so removing the worktree
  does not delete a warm cache you may want, for example
  `CARGO_TARGET_DIR=$HOME/.cache/vix-target/<worktree-name>`, or the session
  scratch directory for a throwaway agent run.
- **How many:** one per gate that runs at the same time. A full workspace build
  takes several GiB, so budget roughly four to six concurrent target
  directories on a laptop (disk, and also CPU: more concurrent gates slow each
  other and make timing-sensitive tests flaky) and remove ones for merged
  worktrees. Gating one tree at a time is faster than eight at once.

`scripts/check` prints the `CARGO_TARGET_DIR` it uses, or says it is unset, so
the log shows which directory a result came from. It does not change it.

`scripts/test-clean-room` (no network, no build; part of the `push` tier and
above) runs `scripts/check` with a stub `cargo` in a fake `kache` directory and
a wrapper-laden environment and proves the stub in the wrapper directory is not
used, `RUSTC_WRAPPER` is empty, `RUSTDOC` is plain, the wrapper runner is unset
(and an unrelated runner is kept), and that `VIX_CLEAN_ROOM=0` opts out.
Forge runners have no wrappers, so `scripts/ci` does not use the clean room.

## Tool evaluation (option 9, T768, spike)

Tried on the maintainer's Mac (Apple silicon, 2026-11-15), one real workflow
each where the tool was available. None beats T760–T767:
`scripts/check-linux` (T765) already runs `scripts/ci` jobs in a local Linux
container, and since T767 a workflow file holds only forge glue, so running the
workflow itself adds little.

- **`act` 0.2.97** (Docker API served by a Podman machine, image
  `catthehacker/ubuntu:act-latest`, Ubuntu 26.04):
  - It lists all the workflows, and `plan` and `verify` from `ci.yml` pass
    (`verify` gives its advisory "no trusted allowed-signers" warning, as on a
    fork).
  - Every job container exited at once. act keeps the container alive with
    `tail -f /dev/null`, and Ubuntu 26.04's Rust coreutils `tail` fails that under
    Podman (`Permission denied (os error 13)`). A local image that swaps only
    that call for `sleep infinity` fixes it: two lines in a Containerfile,
    passed with `-P ubuntu-latest=<image>`.
  - On Apple silicon the amd64 image runs under qemu, and `rustc` segfaults
    there (signal 11 in `dtolnay/rust-toolchain`). So no Rust job (`check`,
    `docs-check`) runs this way. The image is also published for arm64, which
    would avoid qemu; not tried, because it means pulling a second image of
    about 1 GB.
  - Job ids are global across workflow files: `-j plan` also ran
    `release.yml`'s `plan`, which failed at its cache step. Name the file with
    `-W`.
  - act cannot run macOS or Windows jobs, which are the expensive ones.
  - Verdict: useful for debugging a workflow's glue on a job without Rust; not
    a gate or a CI replacement.
- **`nix flake check`**: Nix is not installed locally. The `verify-nix` job in
  `packaging.yml` already passes on x86_64-linux (run of 2026-11-11 for
  `57126172`: `nix flake check` in 17 s, `nix build` in 7.5 min,
  `nix run . -- --version` passes). So the flake builds, and only `flake.lock`
  and a macOS check remain (T742/T743). Verdict: keep it as that job; it
  is not a general gate.
- **Dagger 0.21.11**: not tried. Its engine image is not present locally, and
  using Dagger means rewriting jobs as a Dagger module (Go, Python or
  TypeScript SDK). That is a second definition of every job, which T767 exists
  to avoid. Verdict: no.
- **Woodpecker**: not tried. It is a separate server to operate, and a Forgejo
  runner (T763) reuses the existing `.forgejo/workflows/` files. Verdict: no;
  T763 is the better self-hosted path.

## Traps

- One `CARGO_TARGET_DIR` per checkout path, never moved or shared. Cargo
  reuses artifacts built in another worktree with that path compiled in
  (`env!("CARGO_MANIFEST_DIR")`), so tests look for a removed worktree's
  files: `vix-acp`'s `fake_agent` timed out, `vix-editor`'s PDF tests found
  no fixture. `cargo clean -p` one crate is not enough; delete the whole
  directory (landing T991, again 155ab4fc).
- The gate needs `python3` 3.11 or newer first on `PATH`. macOS's
  `/usr/bin/python3` is 3.9, has no `tomllib`, and fails
  `scripts/test-build-linux-packages` 44 times over (landing T991).
- `scripts/attest` refuses an unclean tree, and an untracked
  `.claude/worktrees/` in the main checkout is unclean. Keep worktrees and
  gate logs outside the checkout, or remove them first (landing T991).
- Leave the compiler-cache wrappers to the gate. `kache` and `sccache` gave
  bogus linker and rustdoc failures, also in C builds through `HOST_CC`;
  `scripts/check` strips them itself (T764).
- A machine without `cmake` or GTK 4 checks only some GUIs and records the
  step as skipped, so its attestation never qualifies a release (0a96819c).
- Without CSpell the gate skips spelling and CI's `docs` job fails instead.
  Run `npx -y cspell@10.4.0 --config cspell.json '**/*.md'` before pushing
  prose (`tomllib`, after T1000).

## Non-goals

- Do not weaken the gate, skip steps to save time, or disable commit signing.
- Do not retry failing tests, in `scripts/check`, `scripts/ci`, nextest's
  profiles (`.config/nextest.toml` sets `retries = 0` in both) or any forge's
  workflow: a test that passes on a second try still has its race, and a green
  run would hide it. Hunt a suspected flake with `scripts/flaky-hunt`
  (spec/test, "Flaky tests"), fix it, or quarantine it.
- Do not run untrusted pull-request code on a self-hosted runner.
- Do not cut a release tag automatically; that stays the maintainer's call
  (see `AI_STATEMENT.md`).

## Tasks

T760 gate tiers · T761 attestation and hook · T762 slim hosted CI · T763
self-hosted runner spike · T764 caching decision · T765 local Linux and
Windows coverage · T766 local release path · T767 single CI entrypoint · T768
tool evaluation spike. Each is detailed in `tasks.md`.

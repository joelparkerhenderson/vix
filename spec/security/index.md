# Security

Vix keeps a formal security policy in the repo-root
[`SECURITY.md`](../../SECURITY.md), which GitHub, GitLab and Codeberg each
show as the project's security policy. This spec says what the policy must
contain and how it stays true.

## Requirements

`SECURITY.md` has these sections:

- **Scope.** What is in scope (the `vix` command, every crate including its
  crates.io releases, the GUIs, every release channel, the CI and release
  workflows, the site) and what is not (dependencies, the external programs
  Vix runs, anything needing a trusted workspace or an already-compromised
  account, and the accepted risks).
- **Supported versions.** Only the latest release.
- **Reporting.** Two private channels: GitHub's private vulnerability
  reporting, and email, which works from all three forges and needs no
  account. What a report should include. No public issue.
- **Response targets.** Acknowledge in 7 days, triage with a CVSS v3.1
  severity in 14 days, fix critical and high within 30 days of
  confirmation, fix medium and low within 90 days. They are targets for a
  one-maintainer project, stated as such.
- **Disclosure.** Coordinated, with a 90-day default embargo; a GitHub
  security advisory (with a CVE when warranted); a RustSec advisory for a
  published crate; a **Security** entry in `CHANGELOG.md`; credit unless the
  reporter declines it.
- **Safe harbor** for good-faith research.
- **Threat model.** What is trusted, what is untrusted until the workspace is
  trusted, what is always untrusted, what Vix runs and when, what it sends on
  the network, and how it holds secrets.
- **Accepted risks**, each with the reason it is accepted.
- **Hardening**, including what is *not* done yet (release signing), so
  the policy never claims more than the project does.

"What happens next" links the incident-response playbook,
[`docs/incident-response.md`](../../docs/incident-response.md) (in the book
next to the threat model): who decides, triage into a draft GitHub advisory,
the fix in the advisory's temporary private fork, the patch release as
[`docs/release/index.md`](../../docs/release/index.md) makes it, telling users
(the GitHub advisory, RustSec, `CHANGELOG.md`, the release pages on all three
forges) and `cargo yank`. Every outward-facing step in it is marked
maintainer-only, as [`AI_STATEMENT.md`](../../AI_STATEMENT.md) requires, and
it adds no step the release process does not already have.

## Keeping it true

- Every claim in the threat model is backed by the owning crate's or topic's
  spec. A change that adds or moves a trust boundary (a new thing that runs
  project content, a new network peer, a new stored secret) updates
  `SECURITY.md` in the same change, the same way it updates its own spec.
- A reporting channel is listed only once it works. GitHub's private
  vulnerability reporting is enabled on `vixide/vix` (2026-11-17); check
  with `gh api repos/vixide/vix/private-vulnerability-reporting`. GitLab and
  Codeberg have no equivalent, so email stays the channel that works
  everywhere.
- `docs/contributing-security.md` includes `SECURITY.md` into the book, so
  `SECURITY.md` links other files by absolute URL (the repository on GitHub,
  or the published book for a book page), never repo-root-relative, which
  breaks in the book; `scripts/check-docs` enforces it (T872). And
  [`docs/security-checklist.md`](../../docs/security-checklist.md) is the
  contributor checklist the policy points to.
- [`docs/threat-model.md`](../../docs/threat-model.md) is the detailed
  threat model: for each trust boundary (workspace trust, the authority slot
  and remote agent, language servers and debug adapters, Rhai scripts, MCP
  server mode, ACP agents, AI providers, database credentials, Cowork, IM,
  Jupyter kernels, crash reports, the HTTP client, the repository itself) its
  assets, entry points, existing mitigations with the files that enforce
  them, and open risks. It ends with the checklist for a new feature that the
  pull request templates (`.github/` and `.forgejo/`, kept identical by
  `tui/tests/code_lints.rs`) link. A change that moves a boundary updates it
  together with `SECURITY.md`.
- **No committed secrets.** `tui/tests/secret_scan.rs` reads every file
  `git ls-files` lists (working tree only: no history, no network, no
  external scanner) and fails on a high-confidence credential shape: a
  private key header, an AWS access key id, a GitHub classic or fine-grained
  token, a Slack token, an Anthropic key or an OpenAI-style key, each at its
  real length. Mentions and short fakes (`sk-ant-test`) do not match. A
  fixture that needs a full-length fake is allowlisted by path with a reason,
  and an allowlist entry that no longer matches fails. Binary files and
  files over 16 MiB are skipped; without `git` the test is skipped with a
  note. It runs in under a second. The rules and the allowlist live in one
  file, `scripts/secret-patterns`, which the opt-in pre-commit hook
  (`make hooks`, [`spec/local-ci`](../local-ci/index.md)) also reads to scan
  each staged file before a commit, so the two cannot drift (T833). Its
  patterns use only the syntax a POSIX extended regular expression and the
  `regex` crate read the same way. The same file drives
  `scripts/secret-scan-history` (T832), which runs the rules over every line
  each commit added (default: all refs; or a `git log` revision range),
  reports commit, path, line and rule without the secret, and exits non-zero
  on a finding; the pre-push hook runs it over the commits a push adds
  ([`spec/local-ci`](../local-ci/index.md)). It is not part of `cargo test`
  and never rewrites history. On the forges, `scripts/ci secret-history`
  runs it over the whole fetched history on every push to `main`, every
  pull request and weekly (the `secret-history` job of each forge's security
  workflow, T832), and refuses a shallow clone, so a push from a clone
  without the hooks is still checked ([`spec/ci`](../ci/index.md)).
- **No private identifiers (T931).** A public repository holds no home
  paths, personal addresses, machine names, scratch paths or entries of the
  maintainer's private list. `scripts/identifier-scan` checks the tree at
  every tier of `scripts/check` and in CI, the staged files in the
  pre-commit hook and the commits a push adds in the pre-push hook; agents
  run it before each commit. It never prints what it matched. See
  [`spec/private-identifiers`](../private-identifiers/index.md).
- **Quarterly audit.** [`docs/threat-model.md`](../../docs/threat-model.md)
  ends with the checklist a quarterly security audit works through
  (advisories and licenses, dependency review, the history secret scan, the
  threat model and the file-system audit table, the hardening claims in
  `SECURITY.md`), and `SECURITY.md`'s Hardening section links it. The
  audit is a maintainer task, run by hand; its result is a dated line in the
  checklist's log.

## No network without the user (T891)

Vix opens no network connection, resolves no host name and listens on no
socket until the user starts a feature that does; it has no telemetry and no
update check (`SECURITY.md`, "Network"). Two checks keep that true, from
the [VSRustium lessons](../lessons/vsrustium/index.md) (lesson 6):

- **Every network site is listed.** `tui/tests/network_sites.rs` reads
  every Rust file of `tui/src` and each member's `src` in the `crates`,
  `gui` and `matrix` workspaces and fails on a file that can open a
  socket, resolve a name or use a network client (`TcpStream::connect`,
  `TcpListener::bind`, `UdpSocket::bind`, `ureq`, an `sqlx`
  `connect`, `zeromq`, `matrix_sdk`, `reqwest`, `tokio::net`,
  `to_socket_addrs`) and is not in its `ALLOWED` table, which gives each
  site what it connects to and the user action that starts it: the AI
  provider (an `ai.*` command), the HTTP and FHIR client
  (`tools.http_send`, `tools.http_fhir_request`), the database drivers and
  their SSH tunnel's loopback port (connecting a configured connection),
  HL7 (`tools.hl7_send`), IRC (`im.connect`), Cowork (`cowork.host`,
  `cowork.join`), Jupyter's loopback ports (`jupyter.start`) and the
  Matrix helper (connecting a Matrix account). Comments and `#[cfg(test)]`
  modules (inline, or a file declared as one, `#[path]` included) are
  skipped. A listed file that no longer opens anything fails too, so the
  list stays honest. Sites that reach the network through a child process
  (`ssh` for remote folders and tunnels, `git` and `jj` remotes, ACP
  agents, `kubectl`, container engines, `az`, the browser for a link) are
  spawn sites, guarded by `tui/tests/spawn_sites.rs`; its
  `THROUGH_A_PROCESS` table names each with its trigger and fails when one
  is missing from the spawn-site list. `vix --mcp` speaks MCP over stdio
  and opens no socket. A self-test runs the scanner on files in memory (a
  planted connection is found; a comment and a test module are not).
- **An idle session makes no request, measured from the outside.**
  `scripts/network-capture` (opt-in, run by hand) builds `vix` (or takes
  `--vix`), starts it in a 120 × 40 pseudo-terminal on a throwaway `HOME`
  and XDG directories, in a small git workspace, types nothing for
  `--seconds` (default 600), then quits it, and watches every process of
  the launched tree (the T887 sampler follows each fork): on macOS with
  `nettop` (every flow of every process once a second, kept for the tree's
  process ids), on Linux with `strace -f -e trace=connect,sendto,sendmsg,bind`
  (every attempt, failed ones included), or `ss -tunap` polled every 0.5 s
  when `strace` is missing or not allowed. It passes (exit 0) when no
  process of the tree connected to, sent to or listened on a non-loopback
  address, fails (exit 1) listing each attempt with its process, protocol,
  addresses and state, and gives no verdict (exit 2) when it cannot observe
  or `vix` exits early. Its limits: `nettop` and `ss` sample, so a
  connection opened and closed between two samples can be missed, and on
  macOS a host name lookup goes through `mDNSResponder`, outside the tree;
  `strace` sees every system call. `scripts/test-network-capture` runs its
  parsers and the loopback rule on canned `nettop`, `strace` and `ss`
  output in the `push` tier of `scripts/check` and in CI's
  `scripts-tests` job; the capture itself times nothing and never runs in
  the gate.

**Shown to fail.** The test-only `network-canary` feature
(`tui/src/network_canary.rs`, in no umbrella or release build) makes
`vix` try to connect to `192.0.2.1:9` (TEST-NET-1, never routed) two
seconds after start-up. With it, `network_sites.rs` counts the canary's
file as unlisted and fails
(`cargo test -p vix-tui --test main --features network-canary network_sites`),
and `scripts/network-capture --canary` reports the attempt and exits 1.

**Result**: measured 2026-12-03 on macOS 27.2.1, Apple M4 Max, 1-minute load 23–31, a debug build of this change: `scripts/network-capture` with the default 600 s saw 8 processes in the tree (`vix` and the `git` processes it started) and no socket of any kind: pass, exit 0. `scripts/network-capture --canary --seconds 30` saw one `SynSent` flow from `vix` to `192.0.2.1:9`: fail, exit 1. On Linux (Debian 12 in the `vix-check-linux` container under Podman, `strace` observer), the same 600 s saw 9 processes and no connect, send or bind beyond loopback: pass, exit 0; `--canary --seconds 30` saw `connect` to `192.0.2.1:9` (`EINPROGRESS`): fail, exit 1. The `ss` fallback has run only on canned output.

## See also

- [`spec/ci`](../ci/index.md): `cargo deny`, the mutation-testing run.
- [`spec/test`](../test/index.md): fuzzing.
- [`spec/remote-editing`](../remote-editing/index.md): remote workspace trust.
- [`crates/vix-script/spec`](../../crates/vix-script/spec/index.md): the
  workspace trust prompt and the script sandbox.

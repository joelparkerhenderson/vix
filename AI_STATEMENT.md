# AI Statement

Vix is developed with substantial AI assistance — most of its code, specs,
docs, and this file itself are written by AI coding assistants (primarily
[Claude Code](https://claude.com/claude-code)), directed by the project's
human maintainer. This file says what that means in practice: what's
disclosed, who's accountable, what bar AI-authored work has to clear, and
what an AI agent is and isn't authorized to do on its own.

## Human accountability

[Joel Parker Henderson](https://joelparkerhenderson.com) (the repository
owner) directs, reviews, and is accountable for everything that ships here,
regardless of which hand typed it. An AI agent does not merge its own work
unreviewed, tag a release, or act on the outward-facing steps below without
the standing authorization (or explicit go-ahead) to do so.

## How to identify AI-authored work

Nothing is hidden. Every AI-authored commit carries a trailer identifying
the model and, where available, a link to the full session that produced it:

```
Co-Authored-By: Claude Sonnet 5 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_...
```

`git log --grep='Co-Authored-By: Claude'` finds all of them. The exact model
varies by when the work was done (Claude Opus, Sonnet, and others appear
across the project's history); each commit records the one actually used
rather than this file trying to stay current with it.

**On "a tool shouldn't be named as an author, co-author, or signer."** Some
projects hold that line and disclose AI involvement only in the PR/commit
*description*, never in a trailer — reasoning that a `Co-Authored-By` line
puts the tool where only a person belongs. Vix disagrees, deliberately: git's
`Author`/`Committer` identity — the field with actual authorship weight,
what a `git blame` or a signed commit's signature resolves to — is **always
the human maintainer**, never a tool. That never changes here. The
`Co-Authored-By` trailer is a different, lighter thing: a standard git
convention (the same one GitHub uses for pairing) for crediting a
contributor to a change without claiming they hold that formal identity. A
tool named there is credited, not authored-as. That distinction is exactly
why Vix is comfortable using it where a stricter policy would not.

## Same bar, same process

AI-authored changes go through the same spec-driven workflow as any other
change — [`AGENTS.md`](AGENTS.md) is canonical: read or update the owning
spec first, implement, internationalize, document, and test, then pass the
same [`scripts/check`](scripts/check) gate everything else does (pedantic
Clippy with `-D warnings`, the full test suite, a warnings-denied doc build,
documentation-integrity checks) before it merges. Being AI-written earns no
exemption from any of that.

## Governance: standing authorizations

By default, an AI agent working on this repo **confirms before** a
hard-to-reverse or outward-facing action — a force-push, publishing a
release, publishing a package — rather than acting alone. That default holds
except where the maintainer has deliberately granted a standing exception,
each revocable at any time.

### Release readiness (§1–§5)

A crates.io release of a workspace crate is ready when:

1. **Version is correct** — bumped in `Cargo.toml` (`workspace.package.version`,
   and any per-crate override) in a way that matches the actual change —
   semver, not a rubber stamp. This is checked mechanically: run
   `cargo semver-checks --workspace` (CI's `semver` job runs the same
   command) against the version last published on crates.io. A breaking
   public-API change requires a major bump of every affected crate; the
   version in `Cargo.toml` must already be bumped when the check runs, since
   an unchanged version is treated as a patch release.
   Internal crates are declared once, in the root `[workspace.dependencies]`
   (T601), each with a `version = "X.Y.Z"` pin that `cargo publish` needs. So a
   bump touches `workspace.package.version` and every such pin in that one
   file — plus the few members that keep an explicit `path`/`version` line
   because they set `default-features = false` (`grep -rn 'version = "OLD"'
   Cargo.toml crates/*/Cargo.toml` finds all of them). Check with
   `cargo publish --dry-run -p <a leaf crate>`.

2. **`CHANGELOG.md` is updated** — the user-visible changes since the last
   release are recorded under the right heading, not left in `[Unreleased]`.
3. **The gate is green and recorded** — for the commit being published,
   `scripts/attest --verify --release` passes: a signed record that every
   release check of `scripts/check` ran and none was skipped
   (`scripts/attest` makes it; it includes the `gui/` workspace). A plain `scripts/check` pass is not enough,
   since it passes with checks skipped. *And* CI is confirmed actually green
   (not assumed from a local pass) on the forge(s) the release depends on.
4. **Publish order is respected** — for the crate(s) being published, every
   `path` dependency already has a matching version live on crates.io first;
   nothing publishes ahead of what it depends on.
5. **Publish** — `scripts/publish -p <crate>`, for each crate in that order.
   It runs `cargo publish` only from a clean tree that meets §3's record and
   whose CI and Security workflows succeeded on GitHub, including a full CI
   run (`gh workflow run ci.yml --ref main`; a push run skips Windows and
   macOS). An agent does not run
   `cargo publish` directly, except as a `--dry-run`, and does not override the
   token guard in `.cargo/config.toml` (spec/local-ci, "Publishing a crate").

An agent working in this repository may work through §§1–4 above, decide
the release meets them, and carry out §5 itself — the maintainer no longer
has to tick every box personally before `cargo publish` runs. That's the
full extent of it: deciding *that* a release clears §§1–4, and then running
§5. It does not, by itself, authorize cutting a version-tag release or
creating a GitHub/GitLab/Codeberg Release — those trigger `dist`'s
cross-platform builds and installers, push to the Homebrew tap, and publish
public release pages, a materially bigger blast radius than a crates.io
publish. That stays confirmed first, unless separately granted.

Everything else outward-facing — force-pushing, deleting a branch on a
forge, cutting a tagged release, editing repository settings — is **not**
pre-authorized and still gets confirmed first, change by change.

Both standing exceptions (`cargo publish`, and judging §§1–4 for yourself)
were granted 2026-09-02.

## Licensing

Vix is offered under your choice of Apache-2.0, BSD-3-Clause, MIT,
GPL-2.0-only, GPL-3.0-only, OGL-UK-3.0, or CC-BY-SA-4.0 (see [`LICENSE.md`](LICENSE.md) and
[`deny.toml`](deny.toml)). Anthropic does not claim ownership over Claude's
outputs. Whether AI-assisted contributions carry copyright, and under what
terms, is an unsettled question that varies by jurisdiction — if that matters
for how you use this project, check the law that applies to you rather than
treating anything here as legal advice.

## Questions

Open an issue, or reach the maintainer directly at
[joel@joelparkerhenderson.com](mailto:joel@joelparkerhenderson.com).

# Spec-driven workflow

Vix is developed specification-first. Each member crate's `spec/index.md`
describes that crate's intended behavior and is the source of truth; the code
implements it. Cross-cutting / app-level specs live at the repo-root `spec/`.

## The loop

1. **Read the spec.** Find the owning crate's `spec/index.md` (or the relevant
   root `spec/` topic — see the map below). `scripts/notes <paths>` prints the
   `## Traps` and `## Tests` sections of the specs that own the paths you
   mean to change, and with no argument those of the files the branch has
   changed (T1000). When something bites you that the spec did not warn of,
   add it to that spec's `## Traps`: one list item with the task or commit. If the change alters intended
   behavior, edit the spec first so it stays authoritative.
2. **Check for an existing owner** (T927) before you add a new crate, a new
   module or a new responsibility to an existing one. Search for code that
   already does the job: the crate map (`agents/share/crate-map.md`), the specs
   (`git grep -i <term> -- '*.md'`) and the code
   (`git grep -n <term> -- '*.rs'`), with two or three names for the same
   idea. Read the search
   output whole: a cut output proves no absence. If an owner exists, extend
   it, or say why it cannot take the work. Either way the commit body names
   what you found, on its own line:
   `Existing owner: crates/vix-git (extended)`, or
   `Existing owner: none found (searched "frecency", "recent files")`. A fix inside one function needs no
   such line.
3. **Implement** in the smallest fitting module. Keep editing/state logic in the
   library; keep rendering in `tui/src/ui.rs`.
4. **Internationalize** any new user-facing text: add the key(s) to
   the right `crates/vix-i18n/locales/*.yml` file (English at minimum; other locales fall back to English)
   and render with `t!`.
5. **Document** every new public item (the build denies missing docs).
6. **Test**: extend `tui/tests/integration/main.rs` (its `mod`s: `common.rs` for
   shared fixtures, plus one file per area — `ai`, `catalog`, `compare`,
   `cowork`, `db`, `editing`, `find`, `git`, `ide_parity`, `im`,
   `keybindings`, `keymaps`, `large_file`, `lsp`, `mcp`, `menu`, `modal`,
   `org`, `palette`, `panels`, `save`, `scripting`, `themes`, `workspace`,
   and others; `ls tui/tests/integration/`) or a module's unit tests. Remote
   editing has its own top-level suites (`tui/tests/authority_*.rs`,
   `remote_agent.rs`, `remote_ui.rs`). A pure
   transform gets unit tests next to it; a fuzz target if it parses untrusted
   text; a Criterion benchmark if it runs per keystroke or per frame.
7. **Verify**: run the whole `scripts/check` gate (fmt, build, clippy at
   pedantic with `-D warnings`, tests, feature combinations, headless
   examples, `cargo doc` with warnings denied, generated reference docs and
   man page current, the code-smell ratchet (T995: no long file grows, no
   new `unwrap()`, `#[allow]` or untracked `TODO` outside tests, or a
   `SMELL(reason)` on the line; [`spec/test`](../spec/test/index.md#the-smell-ratchet-t995)),
   semver, `scripts/check-docs` with CSpell, per-binary
   licenses). It ends with `OK (scope changed, …)` by default, because locally
   `cargo doc` and semver cover only the crates changed since `main` plus their
   dependents (a root, toolchain or lint file change widens this to the whole
   workspace; `--scope all` forces it, and CI and the attestation use it), or
   with `OK: … all passed` for the whole workspace. It runs in a **clean room**
   (T764): no `kache`/`sccache` wrapper on PATH or in `RUSTC_WRAPPER`,
   `HOST_CC=cc`, `HOST_CXX=c++`, set by `scripts/check` itself (opt out with
   `VIX_CLEAN_ROOM=0`), so do not strip them by hand. Give every gate that runs
   at the same time its own `CARGO_TARGET_DIR` (one per worktree, never one
   shared; cargo's lock serializes a shared directory), and read the
   `==> environment:` line in the log to see what it ran in. While iterating,
`scripts/check --tier fast` (fmt and clippy of the crates changed since
`main`, tests of those and their dependents) or `--tier push` is quicker, but only the default `full` tier
counts as the landing gate; the shorter tiers end in `OK (tier …)`, never
the full pass line. Run all of it right before
   every commit you intend to land, not a hand-picked subset: `cargo doc`,
   the reference-docs diff and `check-docs` catch things clippy and the tests
   never see.
8. **Record** user-visible changes in `CHANGELOG.md`.
9. **Scan for private identifiers before each commit** (T931): run
   `scripts/identifier-scan` (the tracked tree) and, when only part of the
   work is staged, `scripts/identifier-scan --staged`. A public repository
   holds no home paths (`/Users/<name>/`, `/home/<name>/`), personal
   addresses, machine names, scratch paths (an agent's `/private/tmp/claude-…`
   directory) or entries of the maintainer's private list. Write `~/`, a
   relative path or an address at `example.com` instead; a legitimate
   occurrence goes on an `allow` line in `scripts/identifier-patterns` with
   its reason. The gate, the hooks and CI run it too, but an agent runs it
   itself, hooks or not. See
   [`spec/private-identifiers`](../spec/private-identifiers/index.md).

## Landing a change

- **One branch per change**, off `main`; merge with `git merge --no-ff` so
  the feature boundary stays in history, then delete the branch. Push only
  when the maintainer asks (`git push origin main` reaches GitHub, GitLab
  and Codeberg at once).
- **Attest before pushing (T761).** `scripts/attest` runs the `full` gate on a
  clean checkout and records a signed note (`refs/notes/vix-gate`) bound to the
  tree. `make hooks` installs a `pre-push` hook that refuses to push `main` or
  a tag without a valid attestation (`scripts/attest --verify`); a non-main
  branch may use `VIX_ALLOW_UNATTESTED=1` (the hook then runs the `fast` tier),
  `main` and tags never. Its `pre-commit` hook checks staged files only
  (format, secrets, new files over 1 MiB, code lints; T833). Push the
  notes beside `main` with `git push origin refs/notes/vix-gate`. Commit
  signing is never bypassed. See [`spec/local-ci`](../spec/local-ci/index.md).
- **Several agents share one checkout.** Work in your own git worktree
  (`.claude/worktrees/<name>`), and merge large branches in a separate
  worktree rather than switching the shared checkout's branch under another
  session. Check `git status` and `git log` fresh before starting: another
  session may already have landed the task.
- **Never use a bare `git stash`/`git stash pop`**: the stash stack is
  shared by every worktree. Prefer a temporary WIP commit.
- **Commits are SSH-signed** (`commit.gpgsign`). The first signature in a
  session can wait on the key's passphrase; run `git commit` under a timeout
  (for example `timeout 90 git commit …`) and stop to ask if it hangs,
  rather than disabling signing.
- **AI-assisted commits** end with a `Co-Authored-By:` trailer naming the
  model; the git author and committer stay human. See
  [`AI_STATEMENT.md`](../AI_STATEMENT.md) for what an agent may do without
  asking (it may publish crates, with `scripts/publish`; it may not tag or cut a
  release).

## Briefing a worktree agent

When one session hands a task to another agent in its own worktree, the
brief is the task, then a fixed contract (T889, after the "port crew" brief of
[VSRustium](../spec/lessons/vsrustium/index.md)). The task part names each
task id with its acceptance criteria as `tasks.md` gives them, the owning
specs, the narrowest checks that prove the work, the files or crates
other agents are changing at the same time, and the traps of the code it
will touch: the output of `scripts/notes <paths>` (T1000), which prints the
`## Traps` and `## Tests` sections of the specs that own those paths. Then the contract, verbatim, with
every placeholder filled:

```text
Read AGENTS.md first and follow it. Work only in this worktree (<path>, branch
<branch>, made from main). Other agents work in <worktrees>: leave those
checkouts and the main checkout alone, and keep your diff to the files this
task needs, so the merges stay clean. Never use git stash. Commit in small
signed commits ending with the Co-Authored-By trailer; do not push, merge or
open a pull request. Tick the task in tasks.md with its (Done: …) note and
add the CHANGELOG line in the commit that finishes it. Done when every
acceptance item above passes its check and the full scripts/check gate ends
with exit 0 on a clean worktree, or when an item is written back to tasks.md
with why it stays open. Final answer: per acceptance item, the command you
ran and its real result, or open and why; then the gate's last lines, the
branch and its commits.
```

A brief with a placeholder left, or without a check per acceptance item, is
not ready to send. The final answer is checked like a review: rerun one of
the named commands before merging.

## Reviewing a change

Review against the same rules the change had to follow; the pull-request
template (`.github/pull_request_template.md`, with an identical
`.forgejo/pull_request_template.md` that `tui/tests/code_lints.rs` keeps in
step) is the author's half of this list.

1. **Read the spec diff first.** The owning spec should say what the code now
   does. A behavior change with no spec change, or a spec that describes
   something the code does not do, is drift: ask for the missing half rather
   than approving one side.
2. **Read the whole diff, tests included.** `git diff main...<branch>` (three
   dots: only what the branch added). A changed snapshot under
   `tui/tests/snapshots/` is read line by line; an unexplained moved line is a
   regression until shown otherwise.
3. **Check what the tools cannot.** clippy, the tests and `scripts/check-docs`
   catch most mechanical slips. A reviewer looks for what they miss: a
   user-facing string outside `t!`, or a key missing from a locale its
   neighbors have; a new action id without exactly one `run_action` arm and a
   menu leaf, palette entry or `vix-action-catalog` row; an `#[allow]` without
   a `reason`; `unwrap`/`expect` on a runtime path; unchecked arithmetic in
   new code (`spec/rust-checked-arithmetic`); a new child process or print
   that went into an allowlist without a convincing reason
   (`tui/tests/spawn_sites.rs`, `tui/tests/code_lints.rs`); a public API break
   in a published crate (`cargo semver-checks`, run by the full gate).
4. **Check the bookkeeping.** A user-visible change has a `CHANGELOG.md` line
   under `[Unreleased]`; a task is ticked in `tasks.md` with its `(Done: …)`
   note; regenerated files (`docs/reference/`, the run status block in
   `tasks.md`) match their generator.
5. **Check provenance.** `git log --show-signature main..<branch>` shows every
   commit signed, and an AI-assisted commit ends with its `Co-Authored-By:`
   trailer. `scripts/attest --verify <rev>` says whether that tree passed the
   full gate; without an attestation, run `scripts/check` yourself before
   merging.
6. **Prefer a question to a guess.** Comment on the line, say what you expected
   and why (a spec section, a rule, a failing case). Approving means you would
   be willing to land it yourself; merging is `git merge --no-ff`, as above.

## Writing a spec

A spec says what the feature *is*, not how the code happens to be arranged
today. Keep them in this shape:

- **One page per crate** at `crates/<crate>/spec/index.md`; a crate with several
  distinct features adds `spec/<topic>/index.md` sub-specs and links them.
- **Open with the contract**: the action ids, the menu path, and the one-sentence
  behavior. A reader should be able to stop after the first paragraph.
- **Tables for enumerable things** — items, actions, keys, settings, formats.
  Prose for the rules that are not a list.
- **Say why, where it is surprising.** A spec that records the reason for a
  decision survives the next refactor; one that restates the code does not.
- **Name the code that implements it** (module, function, host method) at the
  end, so drift is visible from either side. Cite it as `<path>::<symbol>`
  (`tui/src/app/keymap.rs::on_key`), never by line number; `scripts/check-docs`
  checks the symbol (T894). Name the test that keeps each requirement
  (`module::test_name`, T920), or say `Untested:` and what is missing.
- **Point at neighbors** with relative links, and keep them resolvable —
  `scripts/check-docs` fails on a broken one.

Some documentation directories carry `index.md` *and* a byte-identical
`README.md` — the doc map links the first, a forge renders the second when you
browse to the directory. Where both exist they must match: make `README.md` a
symlink (`ln -s index.md README.md`) and edit only `index.md`.
`scripts/check-docs` fails if they drift.

## Auditing for drift

Drift is when code, spec, and docs disagree. `scripts/check-docs` catches the
mechanical half — broken links and paths, a crate with no spec, a crate missing
from the crate map, a `README.md` that no longer matches its twin. The rest is a
reading job:

- Compare each crate's `spec/index.md` against the crate it describes (and the
  root `spec/` topics against the app shell).
- Compare `README.md` / `index.md` / `docs/*` against current features, crate
  names, and key bindings — bindings rot fastest.
- Check that every action id used by a menu or the palette has a `run_action`
  arm and an i18n label key, and that no `run_action` arm is unreachable.
- Check that user-facing strings go through `t!`, that every `t!` key exists in
  `crates/vix-i18n/locales/`, and that each call fills exactly the `%{name}` placeholders
  its string declares — `tui/tests/i18n_keys.rs` now gates all three, because all
  three shipped broken at least once. (`locale` is reserved by `t!`: it selects
  the target locale, so it can never be a placeholder name.)
- Check that every menu item has a `<label>.help` tooltip key; `show_menu_tooltips`
  is on by default, so a missing one is a blank hover.
- Run `scripts/docs-coverage` after adding a user-facing crate: it lists crates
  with no `docs/` page (`docs/coverage.md`); give the crate a page or add a
  reasoned `EXCLUDE` entry.
- Watch for counts and versions in prose (crate count, keymap count, language
  count, toolchain floor) — they are the first thing to go stale.

Fix drift by aligning all three (code, spec, docs).

## Spec map

Feature specs live at `crates/<crate>/spec/index.md`; cross-cutting ones stay at
the repo-root `spec/`. Notable ones:

| Spec                                    | Covers                                        |
| --------------------------------------- | --------------------------------------------- |
| `spec/index`                            | Overview, dependencies, architecture, status  |
| `spec/navigation`                       | Position history, go-to-definition/symbol     |
| `spec/overlay-priority`                 | One table orders overlay drawing and keys     |
| `spec/tools`                            | The Tools menu and which crate owns each item |
| `spec/test`                             | Test strategy: unit, integration, fuzz, bench |
| `spec/acceptance`                       | One App acceptance test per cross-feature promise |
| `spec/ci`                               | The gate, and the three forges that run it    |
| `spec/rust-clippy-pedantic`             | `clippy::pedantic` on all targets             |
| `spec/rust-msrv-n-minus-2`              | The MSRV policy: current stable minus two   |
| `spec/agents-directory-name-is-lowercase` | Why the guidance lives in `agents/`, lowercase |
| `spec/dependabot`                       | Dependabot: security updates + scheduled PRs  |
| `spec/comparisons`, `spec/emacs-menus`  | Editor comparisons; Emacs menu parity         |
| `spec/cargo-features`                   | Capability features (`full`, `net`, opt-in `cowork`) |
| `spec/external-programs`               | The contract for every outside program Vix starts, one row per family (T997) |
| `spec/remote-editing`, `crates/vix-authority/spec` | Remote editing over SSH; the authority slot |
| `spec/cowork`, `spec/instant-message`   | Real-time co-editing; the IM menu             |
| `spec/mcp-server`, `spec/jupyter`       | `vix --mcp`; the Jupyter design (spike only)  |
| `spec/ide-parity`, `spec/open-container` | IDE-parity features; the OC container menu   |
| `spec/worldwide`                        | No feature may favor one country or region    |
| `spec/security`, `spec/private-identifiers` | The security policy; no private identifiers in the repository |
| `spec/accessibility`                    | Cursor follows focus, no color-only state, contrast, keyboard |
| `spec/llms-json-and-llms-txt`, `spec/monorepo-github-pages` | AI maps; the website subproject |
| `crates/vix-menu/spec`                  | Menu bar structure and every item             |
| `crates/vix-keymap-model/spec`          | The fourteen keymaps and how keys dispatch         |
| `crates/vix-palette/spec`               | Palette modes and behavior                    |
| `crates/vix-editor/spec`                | The editor host: tabs, splits, per-action specs |
| `crates/vix-editor-core/spec`           | The editor widget: buffer, wrap, brackets, history |
| `spec/find-and-replace`, `crates/vix-find-panel/spec` | Find/replace, workspace search, query-replace |
| `crates/vix-fileops/spec`, `crates/vix-left-dock/spec` | Explorer tree and file operations |
| `crates/vix-lsp/spec`, `crates/vix-dap/spec` | Language Server Protocol; DAP debugger   |
| `crates/vix-git/spec`                   | Git status/diff/staging/conflicts             |
| `spec/git-monorepos`                    | Large-repository costs, measured (T800)       |
| `spec/lessons`                          | Studies of other projects: adopt, don't copy  |
| `crates/vix-db/spec`                    | The database workbench                        |
| `crates/vix-org/spec`, `crates/vix-org-table/spec`, `crates/vix-org-capture/spec` | Org editing, tables, capture |
| `crates/vix-theme/spec`, `crates/vix-i18n/spec` | Themes; internationalization          |
| `crates/vix-settings/spec`, `crates/vix-session/spec` | Settings keys; session/workspace restore |
| `crates/vix-clipboard/spec`             | Clipboard access and its test isolation       |

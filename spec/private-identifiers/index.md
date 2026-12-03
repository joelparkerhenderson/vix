# Private identifiers

Rule (maintainer, 2026-12-02): **a public repository holds no private
identifiers.** Search before each commit; a scan for identifiers does it.

A private identifier is anything that points at a person or a machine rather
than at the project: someone's home directory, a personal email address, a
machine's own name, a per-user or per-session scratch path, an address on
someone's home or office network, and whatever the maintainer keeps on a
private list. They reach a repository by accident: a pasted log, a generated
file, a terminal recording, an absolute path an agent wrote into a document.
Once pushed to three forges they cannot be taken back, so they are caught
before the commit.

## The scan

`scripts/identifier-scan` (Python, run as `python3 -I`) checks text against
generic rules. The rules describe shapes, never a person, so no real
identifier has to be written into the repository to find it:

| Rule | Finds | Not a finding |
| --- | --- | --- |
| `home-path` | `/Users/<name>/`, `/home/<name>/`, `C:\Users\<name>\` (also with `/` or doubled backslashes) | a name on an `allow-home` line: placeholders (`you`, `me`, `user`, `name`), the demo recordings' `demo`, CI accounts (`runner`, `runneradmin`), `Shared`, `linuxbrew` |
| `email` | an email address | an address an `allow-email` glob matches (RFC 2606 documentation domains and reserved top-level domains, forge and vendor no-reply addresses, a forge's SSH user), an address in a file an `allow-email-from` line names (the workspace `Cargo.toml`'s authors, published with every crate), and URL user names (`postgres://user@host`), which are not addresses |
| `hostname` | a default machine name: `<name>s-MacBook…`, `<name>s-iMac…`, `<name>s-Mac-mini…`, `<name>s-Mac-Studio…`, `<name>s-Mac-Pro…`, Windows' `DESKTOP-` and seven letters or digits | |
| `scratch-path` | `/tmp/claude-<uid>/` and `/private/tmp/claude-<uid>/` (an agent session's scratch directory), `/var/folders/<xx>/<id>/` (macOS's per-user temporary directory) | |
| `private-ip` | an RFC 1918 address with a port (`10.…`, `172.16–31.…`, `192.168.…`, then `:port`): a real machine on someone's network | the RFC 5737 documentation ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`) |
| `private-list` | an entry of the private list (below), without regard to case, not inside a longer word | |

It reads every tracked file in the working tree by default, binary files
included (their printable text: a GIF or PNG can carry a path in its
metadata), and skips files over 16 MiB. `--staged` reads each staged file as
staged; `--history [REVISION…]` reads every line each commit added (as `git
log -p -U0 -M --cc` shows it, so a rename or a merge repeats nothing) and
every commit message, over all refs by default or over `git log` revisions;
`--paths` reads named files. Commit author and committer addresses are not
scanned: git needs them, and a forge's no-reply address keeps one private.

A finding prints as `PATH:LINE: RULE` (`COMMIT PATH:LINE: RULE` or `COMMIT
(message): RULE` in history, `PATH: RULE (binary)` for a binary file). **The
matched text is never printed**, so the scan's own output, a CI log or a
pasted report cannot leak what it found. Exit status: 0 clean, 1 found,
2 an error (a malformed allowlist, an unknown revision, a private list inside
the repository).

### The private list

Generic rules cannot know a name, a user name, a personal domain or an
employer. Those go on a private list that lives **outside the repository**
and is never committed: the file named by `$VIX_PRIVATE_IDENTIFIERS`, else
`$XDG_CONFIG_HOME/vix-dev/private-identifiers` (`~/.config/vix-dev/…` by
default). One literal per line; blank lines and `#` comments are ignored. A
missing default list is not an error (contributors without one still get the
generic rules); a named list that does not exist is, and so is a list inside
the repository. A hit is reported as `private-list #N`, where N is the line
of the list, never the value. The maintainer's own public identity (the name
in `LICENSE` and the `Cargo.toml` authors) belongs on the list only if it
should not appear at all; otherwise an `allow` line per file excuses it.

### The allowlist

`scripts/identifier-patterns` holds the exceptions, each with its reason:
`allow-email` (a glob), `allow-email-from` (a tracked file whose addresses
are published on purpose), `allow-home` (a user name in a home path) and
`allow` (one rule, or `*`, excused in the paths a glob matches: synthetic
test fixtures, such as the crash-report scrub test's made-up home). The
default scan fails on an `allow` line that no longer excuses anything, so the
list cannot go stale. Never put a real private identifier on it: that is
what the private list is for.

## Where it runs

- **Before each commit, by every agent.** [`AGENTS.md`](../../AGENTS.md) and
  [`agents/workflow.md`](../../agents/workflow.md) require
  `scripts/identifier-scan` (and the `--staged` form when only some changes
  are staged) before every commit, with the hooks installed or not.
- **`scripts/check`, at every tier** (`fast` included): the default scan,
  first, in about a second ([`spec/local-ci`](../local-ci/index.md)).
  `scripts/test-identifier-scan` runs in the `push` tier and above.
- **The pre-commit hook** (`make hooks`): `--staged`.
- **The pre-push hook**: `--history <pushed sha> --not --remotes`, the
  commits a push adds; a finding refuses that ref like a secret does.
- **CI**: `scripts/ci identifiers`, part of `scripts/ci check`, so every
  forge runs it on every push ([`spec/ci`](../ci/index.md)).

## History

A finding in history is never fixed by rewriting history here: published
commits are on three forges and in every clone. The scan reports commit,
path, line and rule, and the maintainer decides (leave it, or rewrite and
force-push everywhere, which [`docs/incident-response.md`](../../docs/incident-response.md)
treats like a leaked secret). Terminal recordings rendered as images (the
demo GIFs) show text the scan cannot read; their sources (`.tape`, `.cast`)
are scanned, and `scripts/render-demos.sh` records them with a made-up
`/home/demo` home.

## Tests

`scripts/test-identifier-scan` builds a throwaway repository with synthetic
identifiers assembled at run time (`jdoe`, `corp.invalid`, an invented
name on a private list in a temporary directory), so the test file holds
none: each rule found and its text never printed, placeholders and
documentation domains passing, `allow-email-from`, path allow lines and a
stale one, binary files, the private list (case, word boundaries, the XDG
default, a missing or in-repository list), `--staged` reading the index,
`--history` finding a removed line and a commit message, and both hooks
refusing.

## Code

`scripts/identifier-scan`, `scripts/identifier-patterns`,
`scripts/test-identifier-scan`, `scripts/hooks/pre-commit` (step 5),
`scripts/hooks/pre-push`, `scripts/check` (the `identifiers` step),
`scripts/ci` (`job_identifiers`). Task T931. See also
[`spec/security`](../security/index.md) for the secret scan it sits beside.

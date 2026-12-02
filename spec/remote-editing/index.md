# Remote editing

**Status:** in progress (proposed 2026-10-28; T710–T717 and T719 done; T718
containers, Kubernetes, WSL and dev containers done 2026-10-30, with real
Kubernetes/WSL runs left as T718a/T718b; T798 dev containers on an SSH host
done 2026-12-02). User guide:
[`docs/remote-editing`](../../docs/remote-editing/index.md). Tasks T710–T719 in
[`tasks.md`](../../tasks.md). Promotes the "Remote/SSH editing" Ideas-backlog
entry, which already names Fresh's *authority* design as the model.

*Sources: the author's knowledge of Emacs TRAMP, VS Code Remote-SSH, JetBrains
Gateway, Zed remote and Fresh; no live web research for this draft.*

## Goal

Open a folder on a trusted remote machine and work on it as if it were local:
browse, edit, search, run the language server, use git, and open a terminal.
It matters when the code, data, toolchain or infrastructure can't be
reproduced locally.

## Prior art

| Tool | How it works | Trade-off |
| ---- | ------------ | --------- |
| Emacs TRAMP | Virtual file names (`/ssh:user@host:/path`); every file operation runs a remote shell command (`ssh`, `scp`, `rsync`, plus `sudo`, `docker`, `podman`, `kubernetes` methods); aggressive caching; ControlMaster | Works anywhere with a shell and nothing to install, but is slow for many small operations and fragile on odd prompts. |
| VS Code Remote-SSH | Installs a server on the remote; local UI, remote extension host; port forwarding | Fast and complete, but needs a compatible remote and a download. |
| JetBrains Gateway | Thin client plus a full remote IDE backend | Heavy; needs remote resources. |
| Zed remote | Uploads a small server binary over SSH and talks to it over stdio | Close to what a terminal editor needs. |
| Fresh | One *authority* slot owning file access and process spawn; SSH, devcontainers and Kubernetes plug in | The abstraction that makes everything else fall out. |
| `sshfs` / mounts | Kernel mount; the editor is unaware | Zero editor work, but latency hits search and LSP, and it's not portable to Windows. |

**Simplest honest answer for a terminal editor:** if the remote has Vix, `ssh
host vix` already works. This feature is for when you want your *local*
config, themes, keybindings and clipboard, with the remote's files and tools.

## Recommended design (phased)

An `Authority` trait owns every side effect: read, write, stat, list, rename,
remove, watch, spawn, and the terminal. `LocalAuthority` is today's behavior.

1. **Phase 1, shell-based SSH authority (TRAMP-style).** No remote install.
   Uses the system `ssh` with ControlMaster multiplexing and `ssh_config`
   (so ProxyJump, keys and agents just work). File ops via `cat`, `stat`,
   `find`, atomic write via temp file plus `mv`. Good enough to open and edit.
2. **Phase 2, remote agent.** `vix --remote-agent` speaks a framed protocol
   over the SSH stdio pipe (the Zed approach): batched file ops, remote
   `rg`/walk search, git, file watching, and spawning LSP servers and tasks
   on the remote with the LSP stream proxied. The agent is the same binary,
   found on the remote's `PATH` or uploaded on request (checksum-verified).
3. **Phase 3, other authorities.** Dev containers, `docker exec`, `podman`
   (links to [`../open-container/index.md`](../open-container/index.md)),
   Kubernetes, WSL. Done (T718, below).

**Remote agent (T717, done 2026-10-30).** Phase 2's file side:
`vix --remote-agent` answers a length-prefixed binary protocol on the SSH
channel (versioned handshake that requires the exact same Vix version,
request ids, batches, file watches, size limits on every frame), backed by
`LocalAuthority` on the remote and starting no process. `SshAuthority`
starts it when the `remote_agent` setting allows (`"installed"` by default:
use a same-version `vix` already there; `"upload"`: also upload this one,
same OS and architecture only, SHA-256 checked remotely before it is made
executable; `"off"`), routes every file operation through it and falls back
to its shell scripts otherwise. The App's change poll is now one batch per
second (`Authority::metadata_batch`), one round trip with or without the
agent. Processes, remote `rg`, LSP and DAP still run as their own `ssh`
commands. Details:
[`crates/vix-authority/spec/agent`](../../crates/vix-authority/spec/agent/index.md).

**Search and git (T715, done 2026-10-30).** Under a non-local authority
(`Authority::is_local` is `false`) the App's project-wide scans run one
`rg --json` (else, for a literal query, `grep -rnF`) on the remote through
`Authority::command` instead of a read per file, re-check every line with
the local regex and keep only indexed files, so results match the local
search; a regex without `rg` falls back to per-file reads. Every git and jj
invocation already ran through the authority (T710); `vix-git` now derives
the repository top level from `--show-cdup` rather than git's own absolute
`--show-toplevel`, so it stays an authority path. Details:
[`vix-workspace-search`](../../crates/vix-workspace-search/spec/index.md#remote-search-t715),
[`vix-git`](../../crates/vix-git/spec/index.md#where-git-runs-t710-t715).

**Language servers, debug adapters, tasks and the terminal (T716, done
2026-10-30).** Language servers and debug adapters already started through
`Authority::command` (T710); now they work remotely. Their stdio is the `ssh`
channel, so phase 1 needs no LSP proxy. Paths are the authority's: document,
root and workspace-folder URIs are `file://` URIs of the remote paths, and every
reply path (definitions, references, call hierarchy, symbols, workspace edits,
diagnostics, code actions; DAP stack frames) is an authority path the App opens
or writes through the authority. Under a non-local authority a server or adapter
is looked up on the remote side first (`vix_authority::can_run`), starts in the
workspace root, gets `processId: null` (a server may exit when the client's pid
disappears, and this machine's pid means nothing there), and diagnostic paths
are not canonicalized (a round trip per lookup). Tasks, project commands, test
lenses, run configurations and **Run Command…** already ran through the
authority in the workspace (T710); their shell is now the authority's
(`Authority::shell_is_posix`: `sh -c` on a POSIX remote even from Windows).
The integrated terminal asks the authority what to put on the local PTY
(`Authority::terminal`): locally the user's shell, as before; over SSH, `ssh -t`
over the same shared connection into the remote login shell in the workspace
directory. Trust (T714) stays: servers, the debugger and tasks wait for it, and
an untrusted workspace's terminal opens in the remote home directory. Details:
[`vix-lsp`](../../crates/vix-lsp/spec/index.md#remote-workspaces-t710-t716),
[`vix-dap`](../../crates/vix-dap/spec/index.md#remote-workspaces-t710-t716),
[`vix-terminal`](../../crates/vix-terminal/spec/index.md#remote-workspaces-t716),
[`vix-authority/spec/ssh`](../../crates/vix-authority/spec/ssh/index.md#the-terminal-t716).

Path form: `ssh://user@host[:port]/abs/path` on the command line and in the
UI; TRAMP-style `/ssh:host:/path` accepted as an alias. Containers (T718):
`docker://[user@]container/path`, `podman://…`, `nerdctl://…` (T718c),
`k8s://namespace/pod/container/path`, `wsl://[user@]distro/path`.

## Containers (T718)

Done 2026-10-30. Details:
[`crates/vix-authority/spec/container`](../../crates/vix-authority/spec/container/index.md).

- **One shell authority, two transports.** T712's script layer became
  `ShellAuthority<T: Transport>`; `SshAuthority` is it over `ssh`,
  `ContainerAuthority` over `docker exec -i`, `podman exec -i`, `nerdctl exec
  -i` (T718c), `kubectl exec -i … --` or `wsl.exe -d … --exec`. The scripts, their quoting, the error
  codes, `metadata_batch`, the walk, conflict-checked saves and the remote
  agent are the same code; only how a script reaches `/bin/sh` differs. The
  agent is found, uploaded (over `exec -i`'s stdin, SHA-256 checked inside,
  same OS/architecture only, opt-in) and started exactly as over SSH.
- **Names.** `vix_authority::remote::RemoteTarget` is any remote name; the
  App (`remote_session.rs`, `tui/src/remote.rs`) holds one instead of an
  `SshTarget`, so `vix docker://web/srv`, **File → Open Remote…**, the
  status bar (`⇄ docker:web`), the session key (`docker://web/srv`), the
  recent remotes, connection lost/reconnect and trust work unchanged for
  every form. A container connect never prompts; its failure says to check
  that the container runs and the engine is installed
  (`msg.remote_container_failed`).
- **Processes.** `command()` is `ENGINE exec -i [-u U] [-e NAME]… CTR
  /bin/sh -c <decoder> vix <digits>`: Docker, Podman and nerdctl get
  environment variables by name, their values in the engine's own environment, never on
  argv. `terminal()` adds `-t`. Tasks, git, search, LSP and DAP run inside
  the container as they run on an SSH host (T715, T716).
- **OC menu.** **Open Workspace in Container…** (`oc.open_workspace`) opens
  the container list; `w` on a running Docker, Podman or nerdctl container
  fills the Open Remote prompt with `docker://name/` (`podman://`,
  `nerdctl://`). The panel answers `w` in
  read-only mode too (it changes nothing in the engine).
- **Dev containers.** **OC → Reopen in Dev Container**
  (`oc.devcontainer_reopen`): with a `devcontainer.json` in `.devcontainer/` (or
  `.devcontainer.json`) in a local workspace and the `devcontainer` CLI on
  `PATH` (else `msg.devcontainer_cli_missing`, with the `npm` command), it
  asks first (`ConfirmKind::DevcontainerUp`: building runs the project's
  Dockerfile, features and lifecycle commands, so this is the T714 trust gate
  for a workspace that is still local; keys within 250 ms are ignored, as
  T655), then runs `devcontainer up --workspace-folder <root>` (plus
  `--docker-path podman` when the `oc_engine` setting, else detection, says
  Podman) in the background and connects to the container id it reports, as
  `remoteUser` (from the CLI, else `devcontainer.json`), at
  `remoteWorkspaceFolder` (else `workspaceFolder`, else
  `/workspaces/<name>`). Because the user just agreed to run its code, that
  workspace is trusted at once. Vix does not implement the Dev Container
  specification; `vix-oci::devcontainer` reads only those fields (JSONC).
  In an SSH workspace it builds on the host instead (T798, below).
- **Trust.** Every container workspace is untrusted until trusted, keyed by
  its name and path, exactly as an SSH one (except the dev container case
  above).
- **Kubernetes and WSL** fall out of the same transport (`kubectl exec` has
  no `-e`, so their environment values are exported by the script, on argv
  as over SSH). Kubernetes passes `conformance::run` against a real `kind`
  cluster (`VIX_TEST_K8S`, T718a; `lost` matches the messages `kubectl exec`
  actually prints, recorded in the container spec) and has a GitHub-only CI
  job that has not run yet; WSL is tested against the fake engine only, and
  T718b (a real WSL host) remains.

## Dev containers on an SSH host (T798)

Done 2026-12-02. The VS Code combination: connect to a host over SSH, find
the `devcontainer.json` in the remote workspace, and work inside that
host's container. Details:
[`crates/vix-authority/spec/container`](../../crates/vix-authority/spec/container/index.md#containers-on-an-ssh-host-t798).

- **Where it runs.** In an `ssh://` workspace, **OC → Reopen in Dev
  Container** (`oc.devcontainer_reopen`) looks for the configuration through
  the SSH authority (the host's files) and runs `devcontainer up
  --workspace-folder <remote root>` **on the host**, through
  `Authority::command` in the workspace root, because the workspace is
  bind-mounted from the host's disk and the engine is the host's. Nothing
  runs on this machine but `ssh`.
- **Checks first, on the host.** The `devcontainer` CLI must be on the
  host's `PATH` (`Authority::which`); otherwise
  `msg.devcontainer_cli_missing_host` names the host and the `npm install
  -g @devcontainers/cli` command to run there. The engine is the
  `oc_engine` setting when it names Docker or Podman, else `docker` if the
  host has it, else `podman`; none there is
  `msg.devcontainer_engine_missing_host`, with the install commands. Podman
  adds `--docker-path podman`.
- **The same rules.** It asks first (`ConfirmKind::DevcontainerUp`, keys
  within 250 ms ignored, T655), since building runs the project's
  Dockerfile, features and lifecycle commands; the workspace that results is
  trusted at once, as locally. A workspace whose connection is lost, or one
  that is already a container, refuses (`status.devcontainer_remote`).
- **The workspace.** The App connects to `ssh+docker://host/[user@]id/folder`
  (`RemoteTarget::SshContainer`): one `SshContainerAuthority` whose transport
  chains `ssh … HOST ENGINE exec -i [-u U] CTR /bin/sh -c …`. The scripts,
  the remote agent, conflict-checked saves, tasks, git, search, LSP, DAP and
  the terminal all go through it with no second copy. Trust and the session
  are keyed by host, container and path (the whole name); the status bar
  names both hops (`⇄ me@box → docker:dev@abc123`).
- **A lost connection, by hop.** An operation that fails `NotConnected`
  carries the hop (`vix_authority::ConnectionLost`). `ssh`'s 255 is the
  host: `msg.remote_host_lost` says the SSH connection dropped and the
  container is still running on the host. The engine's "no such container"
  / "not running" is the container: `msg.remote_container_stopped`. Saves
  wait either way (as T713).
- **Reconnected separately.** **File → Reconnect Remote** always checks the
  SSH hop alone first; while the host is unreachable nothing is attempted in
  the container. Once SSH answers, the container is probed; if it stopped,
  and the workspace is trusted, `ENGINE start <id>` runs on the host (no
  rebuild: the same container and id, so the session key holds) and the
  probe runs again. An untrusted workspace's stopped container is reported,
  not started (starting runs the image's entrypoint). A host loss alone
  never restarts the container.
- **Tests.** The fake engine sits behind the fake `ssh` of the SSH suite,
  so the whole path runs with no network; `VIX_TEST_SSH_DOCKER` runs the
  conformance suite against a real SSH host with Docker.

## The hard part: the local-only model

A grep finds **428** `std::fs` call sites across **38** files, plus
`Command::new` in many crates. All of them must go through an authority, or be
explicitly marked local-only (settings, themes, session, undo store, which
always live on the machine running the UI). This is the bulk of the work and
should land first, on its own, with no behavior change (T710).

Done 2026-10-29 (T710, T711): the `vix-authority` crate owns the slot, and its
spec lists every routed area and every local-only exception with its reason.
(The 428/38 count above included test code; outside tests it was 146 call
sites in 37 files.)

Done 2026-10-30 (T712): phase 1's `SshAuthority`
([`crates/vix-authority/spec/ssh`](../../crates/vix-authority/spec/ssh/index.md)),
with an experimental `vix ssh://user@host/path` command line. It is tested
against a fake `ssh` script named by path, rather than one on `PATH`, since
changing the environment in-process is `unsafe` under edition 2024.

## The user surface (T713, T714)

Done 2026-10-30. The App side lives in `tui/src/app/remote_session.rs`.

- **File → Open Remote…** (`file.open_remote`, menu and palette) shows the
  recent remote names (`vix_session::Session::recent_remotes`, newest first,
  at most 10) under a *New connection…* row, which opens a prompt
  (`PromptKind::OpenRemote`) for an `ssh://…` or `/ssh:…` name. The connect
  runs on a background thread; `App::poll_remote` (every tick) installs the
  authority and re-roots the workspace (the old session is saved first,
  under its own key). It is refused while a buffer has unsaved edits or
  another connect is running.
- **Prompting, decided:** the TUI owns the terminal, so the dialog connects
  with `BatchMode=yes` (`SshAuthority::connect(false)`) and never prompts.
  Suspending the TUI for an interactive `ssh` was rejected: a passphrase or
  host-key prompt in the middle of a session, on a terminal the editor had
  to give up and take back, is fragile and easy to answer by accident. A
  failure says how to fix it: run `ssh host` once (accept the key into
  `known_hosts`) or `ssh-add`, or start with `vix ssh://…`, the one path that
  can prompt, because it connects before the UI starts.
- **Status bar:** `⇄ user@host:port`, with *(restricted)* while untrusted,
  `⟳ host` while connecting, and `⚠ host: connection lost — File → Reconnect
  Remote` after a loss.
- **Connection lost:** an operation that fails with `NotConnected` (`ssh`'s
  exit 255) during an open, a save or the external-change poll marks the
  connection lost once (a warning in Messages and the status segment). Then
  saves are refused before any `ssh` runs, the change poll stops (each try
  would wait for the connect timeout), and buffers stay as they are.
  **File → Reconnect Remote** (`file.reconnect_remote`) connects again in the
  background and installs a fresh authority; nothing is reloaded or lost.
- **Conflict-checked saves:** the App turns on `vix_editor`'s
  `Flags::CHECK_CONFLICTS` for a remote workspace. Each tab then keeps a
  `DiskStamp` (the file's stat before it was read, and after each save or
  reload), and a save goes through `Authority::write_atomic_if_unchanged`.
  A `WriteConflict` opens a confirmation (`ConfirmKind::SaveConflict`): `o`
  overwrites (`Editor::save_active_overwriting`), `c` opens a diff of the
  file on disk against the buffer, `n`/Esc keeps both. **Local files are not
  checked** (the flag stays off): a prompt where a save used to just work is
  a behavior change, and the external-change poll already warns about a
  dirty buffer whose file changed locally.
- **Session key:** a remote workspace's session, project state and trust
  are keyed by its canonical `ssh://` name, never its bare path.

**Trust (T714).** A remote workspace is untrusted until the user trusts it.
T627 (per-project settings and general workspace trust) is not done, so this
is the minimal version, for remote workspaces only:

- `App::adopt_remote` (shared by the dialog and `vix ssh://…`) reads
  `WorkspaceSession::remote_trusted` for the `ssh://` name; when unset it asks
  (`ConfirmKind::TrustRemote`: `y` trusts, `n`/Esc is restricted mode; keys
  within 250 ms of the prompt opening are ignored, as T655 does for scripts).
  The answer is persisted per host and path in the local session file.
  **File → Trust Remote Workspace…** (`file.trust_remote`) asks again.
- Until trusted: the `project.*` task and command actions (not the cache or
  run-configuration *edit* actions), `run.start` and `run.attach` (the debugger),
  `lsp.code_lens_run` and every test lens, `lsp.restart` and `script.run` are
  refused with a status message (one check in `App::run_action`); language
  servers are off (`Lsp` is rebuilt with `enabled = false`, and rebuilt again
  when trusted); and Prettier ignores the project's `node_modules/.bin`.
  Project scripts (`.vix/scripts`) never load for a remote workspace, trusted
  or not, since their discovery reads this machine's files (later work).
  There is no automatic environment activation in Vix to gate.
- Git, search and user-typed commands (**Run Command…**, pipe through a
  command) still run: the user starts each one. Git on the remote side
  applies its own `safe.directory` ownership check.
- The integrated terminal (T716) opens, but its remote shell starts in the
  remote home directory rather than the workspace, so no workspace-defined
  shell hook or `.envrc` runs by itself; the status line says why. Once
  trusted it starts in the workspace.

## Safety

- Host keys are verified by `ssh` (never `StrictHostKeyChecking=no`). Vix
  passes no host-key option at all, so `ssh_config` and `known_hosts` decide;
  every connection after the first runs with `BatchMode=yes`, so an unknown
  or changed key fails rather than being accepted, and Vix never writes
  `known_hosts` (T714).
- No passwords on argv or in logs; rely on keys/agent, or `SSH_ASKPASS`.
  `tui/tests/remote_ui.rs` plants password-like values in the settings (the
  AI key command, a DB connection's password command) and checks that none
  appears in any `ssh` argv during an open, saves, a lost connection and a
  reconnect (T714).
- A remote workspace is untrusted until the user trusts it (T714, above;
  general workspace trust is T627): no task execution, language servers or
  project tools.
- Writes are atomic and detect remote change by mtime+size before saving,
  reusing the external-change guard.
- A "connection lost" state is visible, buffers stay dirty-safe, and
  reconnect doesn't lose edits.
- All user text via `t!`.

## What stays local

Config, themes, keybindings, clipboard (OSC 52 or local), UI, undo store,
session. What goes remote: files, search, git, LSP, DAP, tasks, terminal.

## Testing

A fake authority backed by a temp dir proves the trait. The container
authorities run the conformance suite against a fake engine script (named by
path) and, with `VIX_TEST_DOCKER`, against a real Docker or Podman container
(T718). The SSH authority is
tested against a local `sshd` only in an opt-in CI job; unit tests use a fake
`ssh` script on `PATH` (the same technique as the DAP mock).

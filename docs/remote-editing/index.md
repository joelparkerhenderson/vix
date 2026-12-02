# Remote editing

**Experimental.** Vix can work on a folder on another machine over SSH, or
inside a running container, Kubernetes pod or WSL distribution (see
[Containers](#containers)), with your own settings, themes and keybindings,
and the remote side's files and tools. Nothing needs to be installed on the remote side; if Vix is there, it
is used to go faster (see [The remote agent](#the-remote-agent)).

```sh
vix ssh://me@build-box/srv/app        # a folder: it becomes the workspace
vix ssh://build-box:2222/~/src/app    # relative to the remote home
vix /ssh:me@build-box:/srv/app/main.rs  # TRAMP's form; a file opens in its folder
```

Or, from inside Vix, **File → Open Remote…** (also in the command palette):
pick a recent remote or choose *New connection…* and type a name in either
form. Vix connects in the background (the status bar shows `⟳ host`) and then
opens the folder as the workspace. Save or close modified buffers first,
since switching workspaces closes them.

### Opening from the dialog never prompts

The editor owns the terminal, so the dialog runs `ssh` in `BatchMode`: it
cannot ask for a password, a passphrase or whether to trust a new host key.
If the host needs one of those, the connection fails with a message that
says what to do:

- run `ssh build-box` once in a terminal to accept its host key (it is saved
  in `~/.ssh/known_hosts`), or `ssh-add` to load your key into the agent; or
- start Vix with `vix ssh://…` instead, which connects before the editor
  takes over the screen and so can prompt normally.

Keys in an agent, `ssh_config` and an existing shared connection all work
from the dialog.

## Containers

The same works inside a running container, a container in a Kubernetes pod,
or a WSL distribution: Vix runs each command through the engine's `exec`
instead of `ssh`, so nothing needs to be installed inside but a POSIX `sh`
and the usual commands.

```sh
vix docker://web/srv/app              # a running Docker container (name or id)
vix podman://node@api/~/src           # Podman, as user node, under its home
vix nerdctl://web/srv/app             # a containerd container, through nerdctl
vix k8s://dev/web-7f9c/app/srv        # namespace/pod/container in Kubernetes
vix wsl://Ubuntu/home/me/src          # a WSL distribution (from Windows)
```

**File → Open Remote…** takes these names too. From the **OC** menu,
**Open Workspace in Container…** lists the containers: select a running one
and press `w`, and the Open Remote prompt is filled in with its name (for a
Docker, Podman or nerdctl container); finish
the path inside and press Enter.

**File → Open Remote…** also lists the containers of running Kubernetes pods
when `kubectl` is installed (**Kubernetes container…**: the pods of the current
context's namespace) and the installed WSL distributions when `wsl.exe` is
(**WSL distribution…**). Pick one and the prompt is filled in with its name
and `~`; change the path if you like and press Enter.

Everything in this page applies: the status bar shows `⇄ docker:web`,
saves are atomic and checked for changes inside, a stopped container shows
as a lost connection (**File → Reconnect Remote** once it runs again), a new
container workspace is untrusted until you trust it, and **Tools →
Terminal** opens a login shell inside (`$SHELL`, else `bash`, else `sh`).
Language servers, tasks and git run inside the container. The `remote_agent`
setting applies too: with `"upload"`, Vix copies itself in, or the static
Linux build from your agent store, by the same rules as over SSH (below).

Environment variables for tasks and servers reach Docker, Podman and nerdctl by name
(`-e NAME`, the value read from Vix's side), never on the command line.
`kubectl` and `wsl.exe` have no such option, so for those they are part of
the command line, as over SSH.

### Dev containers

**OC → Reopen in Dev Container** opens the current project in its dev
container (`devcontainer.json` in the `.devcontainer` folder, or `.devcontainer.json`). It
needs the [`devcontainer` CLI](https://github.com/devcontainers/cli)
(`npm install -g @devcontainers/cli`); Vix says so if it isn't installed.
Building a dev container runs the project's own Dockerfile, features and
lifecycle commands, so Vix asks first; then it runs `devcontainer up
--workspace-folder .` in the background (with `--docker-path podman` when
the `oc_engine` setting, or what is installed, is Podman) and opens the
workspace folder the CLI reports, as the `remoteUser` the configuration
names, as a trusted workspace. Vix reads `devcontainer.json` (comments
allowed) only for `workspaceFolder` and `remoteUser` as fallbacks; the CLI
does everything else.

### Dev containers on an SSH host

The same menu item works in an SSH workspace: open the project on the host
(`vix ssh://me@build-box/src/app`, or **File → Open Remote…**), then choose
**OC → Reopen in Dev Container**. Vix runs `devcontainer up` **on that
host**, in the project's folder there, because the container's engine and
the project's files are the host's; then it works inside that container
through the same SSH connection. The status bar names both:
`⇄ me@build-box → docker:dev@3f9c…`.

The host needs the `devcontainer` CLI and Docker or Podman. Vix checks
before asking and says what to install there:

```sh
npm install -g @devcontainers/cli     # on the host
```

The engine is the `oc_engine` setting when it names `docker` or
`podman`, else `docker` when the host has it, else `podman`. Both are
looked up on the `PATH` of a non-interactive shell there (see Limits).

The workspace's name is `ssh+docker://me@build-box/dev@<id>/workspaces/app`
(`ssh+podman://` for Podman); you can open such a name directly too, for
any running container on a host. Trust and the session are remembered per
host, container and folder. Everything else in this page applies: tasks,
git, search, language servers, the debugger and the terminal run inside the
container on the host.

Two things can go wrong, and Vix tells them apart:

- **The SSH connection drops.** The warning says so, and that the container
  is still running on the host. **File → Reconnect Remote** connects to the
  host again and does nothing to the container; while the host can't be
  reached it doesn't try.
- **The container stops** (someone ran `docker stop`, or the host
  rebooted). The warning says the SSH connection is fine. **File →
  Reconnect Remote** starts the same container again (`docker start`, no
  rebuild) and carries on, in a workspace you trust; in a restricted one it
  only reports that the container is stopped.

## While you work

- The status bar shows the host: `⇄ me@build-box`, or `⇄ me@build-box
  (restricted)` until you trust the workspace (below).
- **Saves check for changes on the remote side.** Each buffer remembers the
  file's size and modification time from when it was read or last saved.
  If the file changed since (someone else saved it, or a pull or checkout
  rewrote it), the save doesn't overwrite it; Vix asks instead: `o`
  overwrites, `c` shows the file on disk against your buffer so you can merge
  by hand and save again, `n` (or Esc) leaves both alone. Local files are
  saved as before, without this check.
- **Connection lost.** If the connection drops, the status bar shows `⚠
  host: connection lost` and a warning explains it. Your buffers stay open
  with their edits; saving is refused (not attempted and failed) and the
  check for files changed on disk pauses. **File → Reconnect Remote**
  connects again in the background; then save as usual. A file that changed
  remotely while you were away is caught by the check above.

## Trust

A remote workspace is untrusted until you say otherwise. The first time you
open one, Vix asks whether to trust it (press `y` to trust, `n` for
restricted mode; keys typed before the question appears are ignored). The
answer is remembered on your machine for that host and folder; **File →
Trust Remote Workspace…** asks again.

In restricted mode you can browse, edit, search and save, but nothing the
workspace itself defines runs: no tasks or project commands (**Project**
menu), run configurations, test lenses, debugger, language servers, project
scripts (`.vix/scripts`) or project-local Prettier (`node_modules/.bin`).
Vix has no automatic environment activation to switch off. The terminal
still opens, but in your remote home folder rather than the workspace, so
nothing in the workspace (a shell hook, an `.envrc`) runs until you `cd`
there yourself.

## How it works

Vix runs your system `ssh` for every file operation and process, so your
`~/.ssh/config` applies as usual: host aliases, `User`, `Port`, `ProxyJump`,
keys, the SSH agent and host-key checking. Vix connects once before the
editor starts, so `ssh` can ask for a password, passphrase or host-key
confirmation on the terminal; after that, every command shares that one
connection (OpenSSH's `ControlMaster`), and none of them can prompt.

On the remote side it needs only a POSIX `sh` and the usual commands: `cat`,
`head`, `stat`, `find`, `mv`, `cp`, `mkdir`, `rm`. GNU, BusyBox, BSD and macOS
versions all work, and so does a `fish` or `csh` login shell.

- **Saves are atomic**: Vix writes a temporary file next to the original and
  renames it into place, keeping the file's permissions and writing through a
  symbolic link.
- **Explorer, File → Open, the file finder, search, git and tasks** work on
  the remote machine, in the workspace. Find in Workspace, Search in
  Workspace (to dock), the TODO finder and Todo Tree, and go to definition
  run one `rg` on the remote machine (or `grep` for a plain-text search when
  `rg` isn't installed there), so a search is one round trip, not one per
  file. The file finder honors `.gitignore`
  when the folder is a git work tree.
- **Language servers and debuggers** run on the remote machine, where the
  code and toolchain are, once you trust the workspace. Install them there
  (Vix looks each one up on the remote machine's `PATH`, or at the path you
  configured); a server that isn't installed there shows as failed in **View
  → LSP Status…**. Go to definition, references, rename, code actions,
  diagnostics and the debugger's stops all use the remote paths.
- **Tasks, project commands, test lenses and run configurations** run on the
  remote machine in the workspace folder, with its `sh` (also from a Windows
  machine).
- **Tools → Terminal → Show/Hide Terminal** opens a shell on the remote machine, in the workspace
  folder: Vix runs `ssh -t` over the same shared connection, and the remote
  side starts your login shell (`$SHELL`). It shows inside Vix like the
  local terminal; `Ctrl+]` closes it.
- **Settings, themes, keybindings, snippets, session and undo history** stay
  on your machine. So does the AI command-line provider, which runs where
  you are signed in to it.

## The remote agent

When the remote machine has `vix` of **exactly the same version** as yours,
Vix starts it there as a helper (`vix --remote-agent`) over the same SSH
connection, and file operations go through it instead of one shell command
each: opening, saving, listing, the file finder's walk, and the
once-a-second check for files changed on disk (all open files in one
request). Anything it can't do (a file over 64 MiB, running a program)
still uses the shell commands, and if it stops, Vix carries on with them.
The Messages drawer says when the agent is in use, or why it isn't, and the
status bar shows the mode: `⇄ host · agent` or `⇄ host · shell`.

Vix looks for it in `~/.cache/vix/agent/<version>/vix` (or under
`$XDG_CACHE_HOME`) and on the remote `PATH`. The `remote_agent` setting
decides the rest:

```toml
remote_agent = "installed"   # default: use one that is already there
remote_agent = "upload"      # ...and copy this vix there if there is none
remote_agent = "off"         # shell commands only
```

With `"upload"`, Vix copies a binary that runs there into that cache
folder (private to you, mode 0700): its own when the remote machine runs
the same operating system on the same processor architecture (and, on
Linux, a C library it runs on); otherwise, for a Linux machine, the
**statically linked musl build** of the same Vix version, which runs on
Alpine and every other Linux of its architecture. Vix does not download
that build: put it in your local agent store, at
`~/.local/share/vix/agents/<version>/<target>/vix` (for example
`x86_64-unknown-linux-musl/vix`, unpacked from the release's
`vix-tui-x86_64-unknown-linux-musl.tar.xz` after you have checked that
archive). With nothing that runs there, the shell commands are used; the
Messages drawer says which file was missing. The remote side computes the
copy's SHA-256 (`sha256sum`, `shasum` or `openssl`) and compares it with
yours before the file is made executable, then runs it once to check its
version; on any mismatch the copy is deleted and nothing is installed. The
upload is off by default because it writes a large executable into your
remote home over what may be a slow link, which some hosts' policies don't
allow; turn it on for machines where that's fine.

## Limits

This is the first phase ([`spec/remote-editing`](../../spec/remote-editing/index.md)).

- Opening from the dialog can't answer a password, passphrase or host-key
  question (see above). There is no **Disconnect**: open another folder or
  quit.
- A dropped connection is noticed when an open, a save or the change check
  fails; until then an operation may wait for `ssh`'s 15-second connect
  timeout. Other failures (the explorer listing, search) show as ordinary
  errors.
- Trust is per remote workspace only; local workspaces keep the existing
  script-trust prompt (a general workspace-trust setting is T627).
- Without the remote agent each operation is a round trip (the
  once-a-second check for files changed on disk is one round trip for all
  open files either way). A regular-expression search on a machine
  without `rg` reads every file, one round trip each; install `ripgrep`
  there for fast search. Workspace symbol search (`@@` in the
  palette), structural replace and the Org agenda still read every file.
- Moving a file to the trash needs `gio` or `trash-put` on the remote
  machine; without one, use delete (or set `explorer_delete = "hard"`).
- Language servers, debug adapters and tasks see the `PATH` of a
  non-interactive `sh` on the remote machine, which doesn't read your shell
  profile: a tool installed under, say, `~/.cargo/bin` may not be found.
  Configure its full path (for example `command = ["/home/me/.cargo/bin/rust-analyzer"]`)
  in that case. The terminal is a login shell and has your usual `PATH`.
- Debug adapters that talk over a TCP port rather than standard input and
  output aren't supported (locally or remotely).
- Stopping a task or closing the terminal ends the local `ssh`; a remote
  program that ignores the closed connection may keep running there.
- Containers: a container without `/bin/sh` (a "distroless" image) can't
  be opened. On an SSH host, the `devcontainer` CLI and the engine are
  found on a non-interactive shell's `PATH`; a CLI installed by `npm` under
  your home directory may need a link in `/usr/local/bin`. In a nerdctl
  container a failing task or server reports exit status 1 rather than its
  own (nerdctl doesn't pass it on; Vix's own file operations recover it),
  and dev containers and containers on an SSH host use Docker or Podman
  only. Kubernetes has run against one local cluster; WSL has been
  tested only against a stand-in for `wsl.exe`. Containers on an SSH host
  have been tested only against stand-ins for `ssh` and the engine.

## Safety

- Vix never puts a password or other secret on the command line (a test
  checks that none from your settings reaches `ssh`'s arguments), and never
  turns host-key checking off: it passes no `StrictHostKeyChecking` or
  `UserKnownHostsFile` option, so your `ssh_config` and `known_hosts` decide,
  and it never accepts a new or changed host key for you. Authentication is
  `ssh`'s own (keys, the agent, `SSH_ASKPASS`).
- Every path and argument is quoted before it reaches the remote shell.
- The connection's control socket lives in a private directory
  (`$XDG_RUNTIME_DIR/vix-ssh`, or `/tmp/vix-ssh-<uid>`), which Vix refuses to
  use if anyone else can reach it.

## Testing against a real host

Vix's own tests drive the SSH support through a stand-in for `ssh`. To run
the shared file-system conformance suite against a real OpenSSH server on
your machine:

```sh
scripts/test-ssh-local
```

It needs `sshd` (on Debian or Ubuntu, `sudo apt-get install openssh-server`;
macOS ships it). The script starts a temporary `sshd` as you, not as root, on
`127.0.0.1:22022` (set `VIX_TEST_SSH_PORT` to change it), with freshly
generated keys and its own client configuration, so host-key checking stays
on and your `~/.ssh`, your SSH agent and any system `sshd` are left alone.
Everything lives in one temporary directory that is removed afterwards
(`VIX_TEST_SSH_KEEP=1` keeps it, with the server's log). The same script runs
in GitHub Actions whenever the SSH code changes.

For containers, `VIX_TEST_DOCKER=1 cargo test -p vix-authority --features ssh
--test container a_real_docker_container_conforms` starts a throwaway
`alpine` container with your `docker` (Podman's `docker` works too), runs
the same suite inside it, and removes it; `VIX_TEST_DOCKER=<name>` uses a
running container instead.

For a container on an SSH host, set `VIX_TEST_SSH_DOCKER` to a host your
`ssh` reaches without a prompt and whose `docker` works for that user, and
run `cargo test -p vix-authority --features ssh --test container
an_ssh_hosted_docker_container_conforms`: it starts a throwaway `alpine`
container there, runs the suite in it through both hops, and removes it.

To test against another machine instead, set `VIX_TEST_SSH_HOST` to a host
your `ssh` can reach without a prompt (`user@host` or `ssh://host:port`) and
run `cargo test -p vix-authority --features ssh --test ssh a_real_host_conforms`.
The suite creates and removes a scratch folder under `/tmp` there.

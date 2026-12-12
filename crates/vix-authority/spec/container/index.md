# Container authorities

`ContainerAuthority` (T718): the workspace inside a running Docker, Podman or
nerdctl (T718c) container, a container in a Kubernetes pod, or a WSL distribution. Phase 3
of [`spec/remote-editing`](../../../../spec/remote-editing/index.md). It is
the SSH authority ([`spec/ssh`](../ssh/index.md)) with a different
transport: the same POSIX `sh` scripts, quoting, error codes and remote
agent ([`spec/agent`](../agent/index.md)), run through the engine's `exec`
instead of `ssh`.

**Status:** Shipped 2026-10-30 behind the crate's `ssh` feature (on in the
root `tasks` feature). Docker, Podman and nerdctl are tested against a fake
engine and, opt-in, a real one; Kubernetes against a fake and, opt-in, a
real cluster (T718a); WSL against the fake engine only.
User surface: [`docs/remote-editing`](../../../../docs/remote-editing/index.md#containers).

## Design: one shell authority, two transports

`ShellAuthority<T: Transport>` holds everything that was `SshAuthority`
(T712, T717): every `Authority` method as a short `sh` script, the
`metadata_batch` script, the `git ls-files`/`find` walk, the `stat` flavor
probe, conflict-checked atomic saves, and the remote agent (find, upload,
start, route). A `Transport` says only how a script gets to `/bin/sh` on the
other side:

| Method | `SshTransport` | `ExecTransport` |
| --- | --- | --- |
| `name` | `ssh` | `docker`, `podman`, `nerdctl`, `kubernetes`, `wsl` |
| `label` (error messages) | the host | `docker:user@name`, `nerdctl:name`, `k8s:ns/pod/ctr`, `wsl:distro` |
| `shell(script, tty, env_names)` | `ssh -T`/`-t … HOST <envelope>` | the engine prefix, then `/bin/sh -c <decoder> vix <octal digits>` |
| `lost(status, stderr)` | status 255 | 125 (Docker, Podman), -1 (WSL), or an engine "no such container / can't connect" message (for `kubectl`, its message only: see below) |
| `script_status` | as is | as is, except nerdctl: its last stderr line's `exec failed with exit code N` (below) |
| `passes_env_by_name` | no | Docker, Podman and nerdctl |
| `login_shell` (terminal) | `exec "${SHELL:-/bin/sh}" -l` | `$SHELL`, else `bash` if present, else `/bin/sh`, with `-l` |
| agent mode, agent binary | `SshOptions` | `ExecOptions` |

`SshAuthority` is `ShellAuthority<SshTransport>` and keeps its whole public
surface (`new`, `with_options`, `connect(interactive)`, `disconnect`,
`target`, `options`, `base_command`, `multiplexed`, `start_agent`,
`upload_agent`, `agent_status`, `watch`, …); `ContainerAuthority` is
`ShellAuthority<ExecTransport>` with `new(target, options)`, `connect()`
(probe, then the agent), `disconnect()` (stops the agent) and `target()`.
The script layer was not copied: the refactor moved the SSH specifics into
`SshTransport` and made the rest generic, so a fix to a script fixes every
transport.

The script travels the same way on every transport: three octal digits per
byte behind the fixed `DECODER` (`ssh::quote::sh_argv`). Over `ssh` a login
shell parses the envelope; through `exec` nothing parses the command line,
so `/bin/sh -c DECODER vix DIGITS` is passed as five arguments. Either way
no platform's argv quoting (Windows' for `wsl.exe` included) ever sees the
script itself, only fixed text and digits.

## Names (`container::ContainerTarget`, always built)

| Form | Meaning |
| --- | --- |
| `docker://[user@]container[/path]` | `docker exec` into a running container (name or id) |
| `podman://[user@]container[/path]` | `podman exec` |
| `nerdctl://[user@]container[/path]` | `nerdctl exec` into a running containerd container (T718c) |
| `k8s://namespace/pod/container[/path]` | `kubectl exec` into a pod's container (all three required; no user) |
| `wsl://[user@]distribution[/path]` | `wsl.exe -d` a WSL distribution |

The path is `%`-decoded; no path, or `/~`, is the home directory of the user
the commands run as (`~/…` below it). Names are checked when parsed, so
nothing option-shaped or shell-active ever reaches a command line: Docker,
Podman, nerdctl and WSL names `[A-Za-z0-9][A-Za-z0-9_.-]*`; Kubernetes names
lowercase `[a-z0-9][a-z0-9.-]*`; users (a name, a uid, `uid:gid`)
`[A-Za-z0-9_][A-Za-z0-9_.:-]*`. A bad name is `TargetError::BadName`
(`BadUser`, `BadPath`); `to_url()` round-trips.

`remote::RemoteTarget` is either an `SshTarget` or a `ContainerTarget`:
`parse`, `is_remote`, `to_url` (the session key), `label` (the status bar),
`path`/`set_path`, and, with the `ssh` feature, `connect(&ConnectOptions,
interactive)`, which builds and connects the right authority and returns it
with its agent status. The App's Open Remote dialog, `vix <name>`, the
status bar, reconnect and trust all go through it.

## Command lines

- Docker, Podman, nerdctl: `ENGINE exec -i [-t] [-u USER] [-e NAME]… CONTAINER
  /bin/sh -c …`.
- Kubernetes: `kubectl exec -i [-t] -n NS -c CTR POD -- /bin/sh -c …`.
- WSL: `wsl.exe -d DISTRO [-u USER] --exec /bin/sh -c …`.

`ExecOptions::program` overrides the engine (an explicit path; tests point
it at a fake). Engine context (`DOCKER_HOST`, `CONTAINER_HOST`,
`KUBECONFIG`, the current context) is inherited, never set.

`command(spec)` runs `cd -P -- <cwd> || exit 1`, the environment changes,
then `exec <program> <args…>`, every word quoted, as over SSH. **Secrets
stay off argv where the engine allows it:** Docker, Podman and nerdctl get `-e NAME`
for each variable whose last change sets it, with the value in the local
engine process's environment (the engine reads it from there); a variable
whose last change removes it is `unset` by the script. `kubectl exec` has
no environment option and `wsl.exe` passes only `WSLENV`-listed variables,
so for those the script exports the values, which then travel on the local
argv (as with `ssh`). `terminal(_, cwd)` is the same prefix with `-t`
(Docker, Podman, nerdctl, Kubernetes; `wsl.exe` uses the console it is on), its
script `cd -P -- <cwd>` then the login shell.

## nerdctl (T718c)

`nerdctl://` is the Docker form for containerd's CLI: the same name rules,
command line and by-name environment. Two of its behaviors differ from
Docker's and were checked against a real nerdctl (2.3.1 on containerd
2.3.1, in a `colima --runtime containerd` VM, 2026-12-02; the code read is
nerdctl 2.4.2's `pkg/flagutil.MergeEnvFileAndOSEnv` and
`pkg/cmd/container/exec.go`):

- **`-e NAME`** takes the value from nerdctl's own environment, like
  Docker; a name that is unset there is left unset inside (nerdctl turns a
  bare `NAME` into a removal). So values stay off argv, as for Docker.
- **The exit status is lost.** `nerdctl exec` exits 1 whenever the command
  fails, whatever its status, and prints a last stderr line `time="…"
  level=fatal msg="exec failed with exit code N"` (on a terminal, logrus prints
  `FATA[0000] exec failed with exit code N` instead). `ExecTransport::script_status`
  reads N back from that line and drops the line, so the scripts' 100–112
  codes (not found, exists, write conflict, …) work; without it the
  conformance suite's conflict checks fail against the real engine.
  nerdctl's own failures keep status 1 and their text.

`nerdctl exec`'s own failures, every one status 1 on a `level=fatal` line:

| Case | `msg=` |
| --- | --- |
| missing container, or one in another `--namespace` | `no such container NAME` |
| created, never started | `no running task found: task ID not found` |
| stopped | `cannot exec in a stopped state` |
| containerd not running | `cannot access containerd socket "…": no such file or directory` |
| rootless, no rootless containerd | `rootless containerd not running? …` |
| unknown `-u` user | `no users found` (not matched: a failure of the command) |
| program missing inside | `OCI runtime exec failed: … no such file or directory` (not matched) |

`lost` matches the first five, by their `msg="` prefix; nerdctl has no
engine status of its own. A command killed during an exec (`kill -9`)
reads back as 137, not lost, as for `kubectl`.

**Not covered:** `ssh+nerdctl://` (containers on an SSH host stay Docker and
Podman), dev containers (the `devcontainer` CLI drives Docker or Podman),
and process exit statuses: `command()` hands back nerdctl's own process,
so a task or server that fails in a nerdctl container reports status 1,
not its own (success is still 0).

## The remote agent in a container

Exactly the SSH rules ([`spec/agent`](../agent/index.md)), through the
same code: the `remote_agent` setting picks the mode; `"installed"` uses a
`vix` of this exact version already in the container (its cache or
`PATH`); `"upload"` copies this binary in only when the container's `uname
-sm` matches this machine, and the container computes the SHA-256 before
the file is made executable. The upload goes over `exec -i`'s standard
input, not `docker cp`: one code path with SSH, the same exclusive
temporary name and 0700 checks, and it works the same for `kubectl` and
`wsl.exe` (which have no `cp` with those guarantees).

## Dev containers (App side)

`vix-oci`'s `devcontainer` module ([spec](../../../vix-oci/spec/index.md))
reads `devcontainer.json` (JSONC) and the CLI's result; the App runs
`devcontainer up --workspace-folder <root>` and opens the container it
reports as a `ContainerAuthority`. In an SSH workspace (T798) it runs the
same command **on the host**, through the SSH authority's `command()`, and
opens the container as an `SshContainerAuthority` (below). See
[`spec/remote-editing`](../../../../spec/remote-editing/index.md#containers-t718).

## Containers on an SSH host (T798)

The VS Code combination: a dev container (or any running Docker or Podman
container) on a machine reached over SSH. The container's engine and its
bind-mounted workspace are on *that* host's disk, so every command has to
run there; Vix chains the two hops in one transport instead of copying the
script layer a third time.

**Names** (`container::SshContainerTarget`, always built):
`ssh+docker://[login@]host[:port]/[user@]container[/path]` and
`ssh+podman://…`. The part before the first `/` is an `ssh://` login
(`SshTarget`, its path unused), the rest a `docker://` (`podman://`)
name (`ContainerTarget`); each part is checked by its own parser, so the
same hostile-name rules hold. Only Docker and Podman: `kubectl` and
`wsl.exe` already reach their own remote ends. `to_url()` round-trips and
is the session key, so trust and session state are keyed by host, container
and path together. `label()` names both hops: `me@box → docker:dev@abc123`
(the status bar shows `⇄ me@box → docker:dev@abc123`).
`RemoteTarget::SshContainer` carries it, so `vix ssh+docker://…`, **File →
Open Remote…**, recent remotes, reconnect and trust take it like any name.

**Transport** (`container::SshExecTransport`,
`SshContainerAuthority = ShellAuthority<SshExecTransport>`):

| Method | `SshExecTransport` |
| --- | --- |
| `name` | the engine's (`docker`, `podman`): the files and processes are the container's |
| `label` | `host → docker:user@ctr` |
| `shell(script, tty, _)` | `ssh -T`/`-t … HOST` with the remote command `exec ENGINE exec -i [-t] [-u U] CTR /bin/sh -c '<DECODER>' vix <digits>` |
| `lost` | `ssh`'s 255, or the engine's own failure (as `ExecTransport`) |
| `lost_hop` | 255 is the SSH hop (`LostHop::Host`); anything else lost is the container hop (`LostHop::Container`) |
| `passes_env_by_name` | no: the values are exported by the script, as over `ssh` |
| `login_shell` | the container rule (`$SHELL`, else `bash`, else `/bin/sh`) |
| agent mode, agent binary | `ExecOptions` (the agent runs in the container) |

The remote command is parsed by the host user's login shell, like
`envelope`'s, and holds only fixed text, names that were validated when
parsed, the fixed `DECODER` and octal digits, so a `fish` or `csh` login
shell reads it the same way. The script is encoded once, not wrapped in a
second envelope: that would triple an already tripled command line, and a
long `metadata_batch` would pass the 128 KiB single-argument limit of a
Linux host. `ExecOptions::program` names the engine *on the host* here (a
name on the host's `PATH`, or a path there; tests give a fake's path); a
program containing `'`, `\`, `!` or a control character could not be
quoted for every login shell, so the kind's own name is used instead. The
`ssh` side is `SshTransport`'s own command line (`SshOptions`), so the
`ControlMaster` connection is the same one the plain SSH workspace on that
host already holds.

**Two hops, told apart.** Every `NotConnected` error a shell authority
returns carries a `ConnectionLost` naming the hop that failed
(`ConnectionLost::hop_of(&io::Error)`): `ssh`'s exit 255 is the host
(the network, the login, the shared connection); the engine's status and
messages (no such container, not running, cannot reach the daemon) are the
container. The SSH authority reports `Host`, the container authorities
`Container`. An agent whose stream breaks has no exit status to read and
carries no hop; the App then reconnects as for a host loss.

**Reconnected separately.** `SshContainerAuthority::connect(interactive)`
checks the SSH hop alone first (`ssh … exit 0`); if that fails the error is
`Host` and nothing is tried inside the container. Only then does it probe
through both hops (and start the agent). With
`ConnectOptions::start_container`, a probe that finds the container hop
lost runs `ENGINE start CTR` on the host, over the SSH hop, and probes
again; without it the error stays `Container`. So a dropped SSH connection
is re-established without touching the container (which kept running on
the host), and a stopped container is started again without a new build.
The App sets `start_container` only for a trusted workspace, since starting
a container runs its image's entrypoint. `disconnect()` stops the agent and
closes the shared `ssh` connection.

## Pickers (`container::pick`, T718c)

**File → Open Remote…** adds a row per picker whose program is found
(`kubectl` on `PATH`; `wsl.exe`, or `wsl` with `PATHEXT`, on `PATH`), between
"New connection…" and the recent names. Choosing one runs its listing and
shows one row per result (its `label()`); Enter fills in the Open Remote
prompt with its `to_url()` (the home directory, `~`), so the user finishes
the path. Nothing connects until that prompt is accepted.

- **Kubernetes:** `kubectl get pods --request-timeout=5s -o
  jsonpath=<template>`, with a template printing `namespace TAB pod TAB phase
  TAB container container …` per pod. JSONPath rather than `-o json` keeps
  this crate free of a JSON dependency, and Kubernetes names hold no tab,
  space or newline. Only `Running` pods are listed, one row per container,
  from the current context's namespace (`-A` would fail for users whose role
  cannot list every namespace).
- **WSL:** `wsl.exe --list --quiet`. It writes UTF-16LE to a pipe (with or
  without a byte-order mark); that is decoded, and UTF-8 (`WSL_UTF8=1`) is
  accepted. Blank lines and repeats are dropped.
- Every name goes through `ContainerTarget::kubernetes` / `::new`; a row that
  fails is dropped, so a hostile pod or distribution name cannot reach an
  engine command line.
- The App runs the listing with no stdin, both pipes drained on threads, and
  an 8-second deadline after which the child is killed. At most 4 MiB of the
  listing and 64 KiB of its error output are read, the rest drained; a longer
  listing is a failure (`msg.remote_pick_too_long`, T1004). A failure shows the
  first line of its stderr in Messages; an empty result says so on the status
  line. A build without process spawning (no `tasks` feature) shows no
  pickers.

Verified: the parsers' unit tests; the App flow against fake `kubectl` and
`wsl.exe` scripts (`tui/src/app/remote_pick.rs`); the real `kubectl` 1.37
prints the per-pod template as expected (`kubectl annotate --local -o
jsonpath=…` on a pod). Not verified: the listing against a live cluster, and
`wsl.exe` on a real Windows host (T718b).

## Testing

`crates/vix-authority/tests/container.rs` (Unix): a fake engine script,
named by explicit path (no `PATH` or environment edits in-process; `unsafe`
is forbidden), logs its arguments, skips everything up to `/bin/sh` and runs
the rest locally, in a scratch directory standing in for the container (its
own `HOME`, `XDG_CACHE_HOME` and a `PATH` without `vix` set *in the
script*). Against it: `conformance::run` passes for all four kinds; each
engine's exact prefix; environment values passed by name and never on argv
(and exported for Kubernetes); the terminal's `-t` and working directory; a
missing container is `NotConnected` while a script's own error is not; the
agent stays off without a `vix` inside, and an upload lands verified (0700)
through `exec -i`; `RemoteTarget::connect` picks the right authority.
`a_real_docker_container_conforms` runs the suite against a real container
only when `VIX_TEST_DOCKER` is set (a running container's name, or `1` to
start and remove a throwaway `alpine`); it passed on 2026-10-30 against
Podman 5.8 behind the `docker` CLI. Unit tests cover the names (round
trips, hostile names). `tui/tests/remote_container.rs` drives the App:
Open Remote with a `docker://` name, and Reopen in Dev Container with a
fake `devcontainer` CLI.

nerdctl (T718c) has its own fake (`fake_nerdctl`: runs the command
rather than exec'ing it, and turns any failure into status 1 and a
`level=fatal` last line, as the real one does); `conformance::run` passes
through it, environment values go by name, and a missing container is
`NotConnected`. `a_real_nerdctl_container_conforms` runs the suite against
a real container only when `VIX_TEST_NERDCTL` names one, with the program
`VIX_TEST_NERDCTL_PROGRAM` names (default `nerdctl`); it passed on
2026-12-02 against nerdctl 2.3.1 in a `colima --runtime containerd` VM,
through a wrapper that runs `limactl shell <vm> sudo [NAME=value]… nerdctl
"$@"` (the values of `-e` names handed to `sudo` inside the VM, so nerdctl
still reads them by name). With `script_status` disabled the same run
fails the suite's three write-conflict checks.

Containers on an SSH host (T798) put the fake engine behind the fake `ssh`
of the SSH suite (a script that runs the remote command with `/bin/sh -c`,
as `sshd` does), so the whole two-hop path runs with no network:
`conformance::run` passes through it; the command line is checked hop by
hop; `ssh`'s 255 is a `Host` loss and a stopped container a `Container`
one; `start_container` restarts a stopped container and only then;
`RemoteTarget::connect` picks the authority. The App test reopens an
`ssh://` workspace in its dev container (the CLI and the engine checked on
the host, the question, `devcontainer up` run there, trusted), then loses
the container and the SSH connection in turn and reconnects each.
`an_ssh_hosted_docker_container_conforms` runs the suite against a real
host only when `VIX_TEST_SSH_DOCKER` names an SSH host (`user@host` or
`ssh://host:port`) whose `docker` works without a prompt: it starts a
throwaway `alpine` container there and removes it afterwards.

## Kubernetes against a real cluster (T718a)

`conformance::run` passes through `kubectl exec` against a real `kind`
cluster (v0.33, Kubernetes 1.37, a pod of `alpine:3`), with
`VIX_TEST_K8S=namespace/pod/container cargo test -p vix-authority --features
ssh --test container a_real_kubernetes_container_conforms` (it starts and
removes nothing; the cluster and pod are the caller's), and in CI by the
GitHub-only `.github/workflows/k8s.yml`.

What `kubectl exec` printed and exited with (all on stderr, stdout empty),
recorded against that cluster. These are what `ExecTransport::lost` matches
(substring of stderr; `kubectl` exits 1 for all of them, so the status says
nothing and the message decides):

| Situation | Status | stderr |
| --- | --- | --- |
| missing pod | 1 | `Error from server (NotFound): pods "nopod" not found` |
| missing namespace | 1 | `Error from server (NotFound): namespaces "nons" not found` |
| missing container | 1 | `error: container nocontainer is not valid for pod vixpod out of: vixpod` |
| API server stopped | 1 | `The connection to the server 127.0.0.1:62793 was refused - did you specify the right host or port?` |
| no kubeconfig | 1 | `The connection to the server localhost:8080 was refused - ...` |
| unresolvable API host | 1 | `Unable to connect to the server: dial tcp: lookup nosuch.invalid: no such host` |
| unreachable API host, `--request-timeout` | 1 | `Unable to connect to the server: net/http: request canceled while waiting for connection (Client.Timeout exceeded while awaiting headers)` |
| unknown context | 1 | `error: context "nosuchctx" does not exist` |
| script `exit 7` | 7 | `command terminated with exit code 7` (not lost) |
| command not found in the container | 1 | `error: Internal error occurred: ... OCI runtime exec failed: ... exec: "/nonexistent": stat /nonexistent: no such file or directory` (not matched: a script failure) |

A session cut off in flight (the pod deleted, with or without a grace
period, or the node stopped, while an `exec` ran) is **not** reported by
`kubectl` as a connection error: it ends with status 137 (pod deleted) or 143
(node stopped) and only `command terminated with exit code N`, the same as
a script killed from inside. `lost` deliberately does not match those; the
next operation fails with the NotFound / connection refused texts above and
is reported lost then. The first line `kubectl` prints is not stable across
versions or locales, so the match list is best-effort, as for the other
engines.

## Not done

- WSL has only been run against the fake engine (T718b). Kubernetes ran on
  one local `kind` cluster (Podman provider, macOS arm64) and not yet on a
  CI runner, nor on a managed cluster, a non-root container user, or a pod
  with several containers.
- The pickers list one Kubernetes namespace (the current context's) and
  have no picker for Docker or Podman containers (the OC panel's
  **Open Workspace in Container…** is that).
- Kubernetes and WSL environment values travel on argv (no by-name
  option); `kubectl exec`'s argv also reaches the API server's audit log.
- A container without `/bin/sh` (distroless images) can't be opened; there
  is no fallback to `docker cp` for files.
- Containers on an SSH host: Docker and Podman only; verified against the
  fakes, not yet against a real host (`VIX_TEST_SSH_DOCKER`). Podman on
  the host is chosen by the `oc_engine` setting or by finding no `docker`
  there.
- A dev container's workspace is keyed (session, trust) by its container
  id, so a rebuilt container starts a fresh session (Reopen in Dev
  Container trusts it again). The OC panel opens by container name, which
  survives a recreate.

# Outside programs

Vix starts other programs: git, language servers, debug adapters, agents,
formatters, converters, ssh, container engines and more. This page is the one
contract they all follow, and one row per family saying how far each follows
it today (T997, after the `CONTRACT.md` of
[Romacs](../lessons/romacs/index.md)). Which files may start a process at all,
and behind which Cargo feature, is
[`spec/cargo-features`](../cargo-features/index.md) and
`tui/tests/spawn_sites.rs`; what may block the input thread is
[`spec/test`](../test/index.md#blocking-work-on-the-input-thread-t922).

## The contract

1. **Optional.** Vix starts and edits without any of them. A feature that
   needs a program says so when it is used, not at startup.
2. **Found at run time, in a stated order.** The *Found* column is that
   order. A setting comes first when there is one; the current directory is
   never searched.
3. **A missing program is named, with how to get it.** The user sees a
   message from the catalog (`crates/vix-i18n/locales/`) that names the
   program and, where there is one, the install command or URL. A raw OS
   error ("No such file or directory") is not enough, and neither is silence
   when the user asked for something that needs the program.
4. **Bounded in time.** Every run has a deadline, or a user action (Esc, a
   stop or cancel command) that ends it. A program that hangs never stalls
   typing.
5. **Bounded in size.** What Vix reads from a program has a cap: on one line
   or frame, and on the whole of what is kept.
6. **Errors are data.** A failure to start, a crash or a bad reply becomes a
   message or a state, never a panic.

A new family gets a row here in the change that adds its spawn site.
`tui/tests/spawn_sites.rs` fails when a file in its allowlist is named by no
row below, and when a message key a row cites is not in the catalog.

## Families

*Found*: how the program is found, in order. *Missing*: the catalog key the
user sees when it is not installed. *Time*: the deadline and how to stop it.
*Size*: the caps on what is read. *Tested*: a test that runs the family with
the program missing. "None" means none was found in the code on 2026-12-11.

| Family | Spawn sites | Found | Missing | Time | Size | Tested |
| ------ | ----------- | ----- | ------- | ---- | ---- | ------ |
| git | `crates/vix-git/src/lib.rs`, `crates/vix-doctor/src/lib.rs` | `git_program`: `git` on `PATH`, empty entries skipped; remote: the remote `PATH` | `msg.git_not_installed`; doctor: `doctor.not_found_on_path` | None in the runners; a dock command stops with `tools.cancel_command` | None | The error mapping only (`a_missing_git_is_not_installed_rather_than_a_failure`) |
| jj, tasks and shell commands | `tui/src/app.rs`, `tui/src/app/argv.rs`, `tui/src/app/pipe.rs` | jj and menu commands: the authority's `which`, else the bare name; tasks: `sh -c` or `cmd /C` | jj and the git and container commands of the menus (`run_argv`): `msg.jj_not_installed`, `msg.git_not_installed`, `msg.oc_not_installed`, else `msg.program_not_installed`; a found program that cannot start: `msg.command_failed`; tasks: the shell's own text, then `msg.command_not_found_exit` for exit 127 (POSIX) or 9009 (`cmd.exe`) | None; `tools.cancel_command`; a pipe filter times out with `msg.pipe_timed_out` | Dock scrollback and 512 messages a tick; each line cut at 64 KiB (`shell::MAX_DOCK_LINE`) and decoded lossily; a pipe filter's output: twice the input, at least 64 MiB, else `msg.pipe_too_much_output`, and 64 KiB of error text | None |
| Language servers | `crates/vix-lsp/src/lib.rs` | `lsp_servers` setting, then the built-in list with `lsp_preferred` first; remote: `can_run` | `msg.lsp_builtin_missing`; configured in `lsp_servers` for a language with a built-in server, in a trusted local workspace: `msg.lsp_configured_missing`, otherwise `ui.lsp_error_spawn_failed` (status panel only); rustup proxy: `msg.lsp_server_not_installed` | No request deadline; 3 restarts; `lsp.restart` | 64 MiB frame, 8 KiB header, 2,000 stderr lines | `a_missing_builtin_server_says_how_to_install_it` |
| Debug adapters | `crates/vix-dap/src/lib.rs` | `debug_adapters` setting, first word on `PATH`; remote: `can_run` | `status.debug_failed_command`, `status.debug_no_adapter` | No request deadline; `run.stop` kills it | 64 MiB frame; stderr dropped | `starting_the_debugger_reports_what_is_missing` |
| ACP agents and their terminal commands | `crates/vix-acp/src/process.rs`, `crates/vix-acp/src/terminal.rs` | The configured command's first word on `PATH`; native `codex` or `claude`; terminals: the agent's argv | `status.acp_spawn_failed`, `status.agent_not_installed`; a terminal's failure goes to the agent only | No request deadline; `ai.agent_stop`, Esc twice for a native turn | 16 MiB line, 8 KiB stderr tail, 1 to 8 MiB terminal output | `a_missing_provider_is_named` |
| Prettier | `crates/vix-format-tool/src/run.rs` | Trusted workspace: the nearest `node_modules/.bin/prettier`; then `PATH` | `status.prettier_missing`, `status.prettier_missing_untrusted` | 10 s, then killed (`status.prettier_timeout`) | Output: twice the input, at least 64 MiB, else `TooMuchOutput`; error text: 64 KiB | The lookup only |
| Poppler (PDF) | `crates/vix-editor/src/pdf/run.rs` | `pdfinfo`, `pdftoppm`, `pdftotext` on the local `PATH` | `msg.pdf_no_renderer` | 20 s a run, then killed | 16 MiB info and text, 128 MiB image, 64 KiB stderr | `without_poppler_opening_a_pdf_shows_the_install_hint` (a forced state, not an empty `PATH`) |
| Hunspell | `crates/vix-spellcheck/src/probe.rs` | `hunspell` on `PATH`, only for `-D`'s search directories | None: a missing program is ignored; a missing dictionary is `status.spell_unavailable` | 5 s, then stopped (no directories) | 64 KiB of stderr; past it the pipe is closed | `the_probe_is_bounded_in_time_and_size` (time and size; not a missing program) |
| Keyring helpers | `crates/vix-db/src/secret.rs`, `crates/vix-ai-core/src/secret.rs`, `matrix/vix-matrix/src/secrets.rs` | `secret-tool` on Linux (macOS and Windows start no process); `password_command` and `api_key_command` through `sh -c` | Database: none, it asks for the password; `msg.db_keyring_save_failed`; AI: `msg.ai_no_api_key`; Matrix: `msg.im_matrix_error_keyring` | 120 s, then stopped (AI, database: no secret; Matrix: `msg.im_matrix_error_keyring`) | 64 KiB, past which the pipe is closed | `a_hanging_or_flooding_key_command_is_stopped`, `a_hanging_or_flooding_helper_is_stopped` (database and Matrix) for time and size; none for the message |
| ssh (remote workspace and agent, database tunnels) | `crates/vix-authority/src/ssh/authority.rs`, `crates/vix-authority/src/ssh/agent_boot.rs`, `crates/vix-authority/src/agent/client.rs`, `crates/vix-authority/src/agent/authority.rs`, `crates/vix-db/src/tunnel.rs` | `ssh` on `PATH` (`SshOptions` can name another) | Remote: `msg.remote_program_missing` when `ssh` is not on `PATH` (`RemoteTarget::local_program`), else `msg.remote_connect_failed` with the error; tunnel: `msg.db_tunnel_ssh_missing` | `ConnectTimeout=15`; no command deadline; tunnel ready in 10 s (`msg.db_tunnel_timeout`) | Remote agent frames 64 MiB; file reads guarded; scripts not capped | Tunnel: a built error only; remote: none |
| Container engines | `crates/vix-authority/src/container/exec.rs`, `crates/vix-authority/src/container/ssh_exec.rs`, `crates/vix-oci/src/lib.rs`, `tui/src/app/remote_pick.rs` | `oc_engine` setting, then docker, podman, nerdctl; pickers: `kubectl`, `wsl.exe` | `msg.oc_not_installed`; opening a container workspace: `msg.remote_program_missing`; pickers: none (not offered), `msg.remote_pick_failed` | Engine runs: none (they run on the input thread, so a stop needs them moved to a job first); pickers 8 s (`msg.remote_pick_timeout`) | Engine runs: 64 MiB of output (else `OciError::TooMuchOutput`) and 64 KiB of stderr; pickers: 4 MiB (else `msg.remote_pick_too_long`) and 64 KiB | The error kind only; `output_and_error_text_are_capped` |
| Remote search | `tui/src/app/remote_search/remote_tool.rs` | `rg`, else `grep` (fixed strings), on the remote `PATH` | None: falls back to the in-process scan | No deadline; a cancelled search (Esc) stops the tool at once, even while it prints nothing | 50,000 lines, then killed; a line cut at 64 KiB | `a_silent_tool_is_stopped_when_the_search_is_cancelled`, `a_huge_line_is_cut` (time and size) |
| direnv and mise | `crates/vix-project-env/src/run.rs` | `direnv` or `mise`, or the detector in `.vix/env.toml`; trusted workspaces only | None; an explicit reload says `status.project_env_none` | 5 s; a detector may set 1 to 60 s | 4 MiB of output, past which the run fails (the rest drained) | Returns nothing; no message checked |
| Azure CLI | `crates/vix-http-client/src/aad.rs` | `az` (`az.cmd` on Windows) on `PATH` | `msg.http_az_missing` | 60 s, then stopped (a failure); on the UI thread, so that long a freeze is still possible | 64 KiB of output; past it the pipe is closed | The error kind only; `a_hanging_or_flooding_cli_is_stopped` |
| Jupyter kernels | `crates/vix-jupyter/src/kernel.rs`, `crates/vix-jupyter/src/worker.rs` | The kernelspec's `argv[0]` on `PATH` | `msg.jupyter_start_failed`, `msg.jupyter_kernel_died` | 30 s to start, 2 s to shut down; `jupyter.interrupt`, `jupyter.restart` | 64 frames, 64 MiB | `a_missing_kernel_program_is_reported_not_run` (counts the message, not its text) |
| Matrix helper | `crates/vix-matrix-protocol/src/net.rs` | `im.matrix_helper`, then `vix-matrix` beside `vix`, then `PATH` | `msg.im_matrix_error_helper_missing`, `msg.im_matrix_error_helper_exited` | No request deadline; 3 s to close | 1 MiB line; longer ones skipped | `a_missing_helper_says_so_and_the_link_ends` (counts lines) |
| Opening a link | `tui/src/app/doc_links.rs` | `open` (macOS), `rundll32 url.dll` (Windows), else `xdg-open` | `status.link_open_failed` | Not waited for | Output dropped | The argv only |
| Integrated terminal | `crates/vix-terminal/src/lib.rs` | `$SHELL`, else `/bin/sh` (`cmd.exe` on Windows); `ssh -t` for a remote workspace | Unix, local: `msg.terminal_shell_missing` before the PTY is opened; otherwise generic `msg.command_failed` | Interactive; closing the tab ends it | 50,000 lines of scrollback | None |
| Dev containers | `tui/src/app/oc/workspace.rs` (through `vix-oci`) | `devcontainer` on `PATH`; on an ssh host, checked with `can_run` | `msg.devcontainer_cli_missing`, `msg.devcontainer_cli_missing_host`, `msg.devcontainer_engine_missing_host` | None; Esc only at the question before it starts | Through `vix-oci`: 64 MiB of output, 64 KiB of stderr; the message is cut to 300 characters | `building_the_dev_container_reports_every_kind_of_failure` |
| Plumbing (starts no program of its own) | `crates/vix-authority/src/lib.rs`, `crates/vix-authority/src/process.rs`, `crates/vix-authority/src/local.rs`, `crates/vix-authority/src/fake.rs`, `crates/vix-authority/src/ssh/transport.rs` | The caller's | The caller's | The caller's | The caller's | Not applicable |
| Tests and harnesses (never in a built `vix`) | `crates/vix-lsp/src/rig_tests.rs`, `gui/vix-egui/src/qualification.rs` | Not applicable | Not applicable | Not applicable | Not applicable | Not applicable |

## Where Vix falls short

The table's "None" cells are the work left, each a task:

- **Silent or generic when the program is missing** (rule 3), T1002: remote search, direnv and mise, Hunspell, the database keyring, an ACP terminal
  command, and a language server configured for a language Vix has no
  built-in server for, or in an untrusted or remote workspace (named only in
  the status panel).
- **No deadline and no way to stop it** (rule 4), T1003: the git runners,
  language-server and debug-adapter requests, ACP requests and terminals,
  container-engine runs and `devcontainer up`, the Matrix helper's
  requests, and ssh commands after the connection.
- **Nothing caps what is read** (rule 5), T1004: git and ssh scripts.
- **No test runs the family with the program missing and checks the
  message**: the rest of T997, one test per family with `PATH` emptied.

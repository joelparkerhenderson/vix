//! Guard for the minimal build's security goal (T595, `spec/cargo-features`): the
//! only places that may start a child process are listed here, each behind a
//! capability feature or a Cargo feature that `--no-default-features` drops.
//! A new spawn site fails this test until it is added with a reason, which is the
//! moment to ask whether it belongs behind a feature.
//!
//! T997: every allowlisted file is also named by a row of the family table in
//! `spec/external-programs/index.md`, which says how that program is found,
//! what the user sees when it is missing, and how it is bounded; and every
//! message key a row cites is in the catalog.

use std::path::{Path, PathBuf};

/// `(file, why it may spawn, what gates it out of the minimal build)`.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "tui/src/app.rs",
        "shell/argv runner for tasks, git and jj",
        "`tasks` / `git` / `jj` features (runtime-filtered by `src/capability.rs`)",
    ),
    (
        "tui/src/app/argv.rs",
        "`spawn_argv`: the menus' git, jj and container-engine commands, run without a shell (T569), naming a program that is not installed (T1002)",
        "`git` / `jj` / `oc` features (runtime-filtered by `src/capability.rs`)",
    ),
    (
        "tui/src/app/pipe.rs",
        "`run_shell_filter`: Pipe Selection Through Command and Insert Command Output (T659), the user's own command line in the platform shell, killed after 10 s, output capped (T1004)",
        "`tasks` feature (without it the filter reports the capability missing)",
    ),
    (
        "tui/src/app/doc_links.rs",
        "`open`/`xdg-open` for an LSP document link to a web or mail URL (T621; argv only, no shell)",
        "`tasks` feature (without it external links report that they could not be opened)",
    ),
    (
        "tui/src/app/remote_search/remote_tool.rs",
        "`rg`/`grep` for project-wide search under a non-local authority (T715; argv only, no shell; stopped on cancel, lines cut at 64 KiB, T1003, T1004)",
        "`tasks` feature (without it the scan stays in-process)",
    ),
    (
        "tui/src/app/remote_pick.rs",
        "`kubectl get pods` / `wsl.exe --list --quiet` for the Open Remote pickers (T718c; argv only, no shell, killed after a deadline)",
        "`tasks` feature (without it the dialog offers no pickers)",
    ),
    (
        "crates/vix-authority/src/lib.rs",
        "the `Authority::command` signature (T710): builds no process itself",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/process.rs",
        "`ProcessSpec::to_local_command`, the one place an authority builds a local `Command`",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/local.rs",
        "`LocalAuthority::command` (returns `Unsupported` without `process`)",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/fake.rs",
        "`FakeAuthority::command` (T711): defers to `LocalAuthority::command`",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/ssh/authority.rs",
        "`SshAuthority` (T712): every remote operation runs the system `ssh` (argv only, no local shell)",
        "`ssh` feature (implies `process`), enabled only by root `tasks`",
    ),
    (
        "crates/vix-authority/src/ssh/transport.rs",
        "the `Transport::shell` signature (T718): builds no process itself",
        "`ssh` feature (implies `process`), enabled only by root `tasks`",
    ),
    (
        "crates/vix-authority/src/container/exec.rs",
        "`ContainerAuthority` (T718): every operation runs `docker`/`podman`/`kubectl exec` or `wsl.exe --exec` (argv only, no local shell)",
        "`ssh` feature (implies `process`), enabled only by root `tasks`",
    ),
    (
        "crates/vix-authority/src/container/ssh_exec.rs",
        "`SshContainerAuthority` (T798): every operation runs `ssh … HOST ENGINE exec` (argv only, no local shell), and `ENGINE start` on the host to restart a stopped container on reconnect",
        "`ssh` feature (implies `process`), enabled only by root `tasks`",
    ),
    (
        "crates/vix-authority/src/agent/client.rs",
        "`AgentClient::spawn` (T717): starts the remote agent's transport (`ssh … vix --remote-agent`) from a caller-built `Command`",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/agent/authority.rs",
        "`AgentAuthority::spawn` (T717, `process` only) and `command`, which defers to the authority given to `with_commands`",
        "`process` feature, enabled only by root `tasks` and each spawning crate's `process`",
    ),
    (
        "crates/vix-authority/src/ssh/agent_boot.rs",
        "`SshAuthority::start_agent` (T717): starts `vix --remote-agent` over the same `ssh` command line (argv only)",
        "`ssh` feature (implies `process`), enabled only by root `tasks`",
    ),
    (
        "crates/vix-http-client/src/aad.rs",
        "`az account get-access-token` for {{$aadToken}} (argv array, no shell)",
        "`http` feature (vix-http-client is an optional dependency of the root)",
    ),
    (
        "crates/vix-git/src/lib.rs",
        "git process runners",
        "`process` feature, enabled only by root `git`",
    ),
    (
        "crates/vix-oci/src/lib.rs",
        "container-engine CLI runner for the OC menu (argv only, no shell)",
        "`process` feature, enabled only by root `oc`",
    ),
    (
        "crates/vix-project-env/src/run.rs",
        "direnv/mise, only ever for a trusted workspace (T667)",
        "`process` feature, enabled only by root `tasks`",
    ),
    (
        "crates/vix-acp/src/process.rs",
        "configured ACP agents and, with ai-agents, native Codex and Claude Code (trusted workspace, argv, stdio)",
        "`process` feature, enabled only by root `ai`",
    ),
    (
        "crates/vix-acp/src/terminal.rs",
        "an ACP agent's terminal command (T635), started only after the user answered yes to a prompt naming the full command line, in a trusted workspace (argv, no shell)",
        "`process` feature, enabled only by root `ai`",
    ),
    (
        "crates/vix-lsp/src/lib.rs",
        "language-server process",
        "`process` feature, enabled only by root `lsp`",
    ),
    (
        "crates/vix-lsp/src/rig_tests.rs",
        "an idle `sleep` standing in for a language-server process in unit tests",
        "`#[cfg(test)]` only; the module is never compiled into a built binary",
    ),
    (
        "crates/vix-dap/src/lib.rs",
        "debug-adapter process",
        "`process` feature, enabled only by root `dap`",
    ),
    (
        "crates/vix-format-tool/src/run.rs",
        "the user's own Prettier (format document / on save)",
        "`process` feature, enabled only by root `tasks`",
    ),
    (
        "crates/vix-editor/src/pdf/run.rs",
        "Poppler's `pdfinfo`/`pdftoppm`/`pdftotext` for the PDF tab (T803; argv only, the document on stdin, killed after a deadline)",
        "`pdf` feature, enabled only by root `image`",
    ),
    (
        "crates/vix-doctor/src/lib.rs",
        "git and language-server probes",
        "`probe-git` / `probe-lsp`, enabled by `git` / `lsp`",
    ),
    (
        "crates/vix-spellcheck/src/probe.rs",
        "`hunspell -D` dictionary directory lookup (5 s, 64 KiB of stderr; T1003, T1004)",
        "`hunspell` feature",
    ),
    (
        "crates/vix-terminal/src/lib.rs",
        "integrated terminal PTY",
        "optional dep of root `terminal` feature",
    ),
    (
        "crates/vix-db/src/secret.rs",
        "OS keychain helper (SQL passwords)",
        "optional dep of root `sql` feature",
    ),
    (
        "crates/vix-db/src/tunnel.rs",
        "ssh tunnel for DB connections",
        "optional dep of root `sql` feature",
    ),
    (
        "crates/vix-ai-core/src/secret.rs",
        "OS keychain helper (AI keys)",
        "optional dep of root `ai` feature",
    ),
    (
        "crates/vix-jupyter/src/kernel.rs",
        "launches a Jupyter kernel from its kernelspec argv (T734b; key only in the 0600 connection file)",
        "`process` feature, enabled only by root `jupyter` (opt-in, not in `full`)",
    ),
    (
        "crates/vix-jupyter/src/worker.rs",
        "relaunches the kernel on restart and kills it on shutdown (T734b)",
        "`process` feature, enabled only by root `jupyter` (opt-in, not in `full`)",
    ),
    (
        "crates/vix-matrix-protocol/src/net.rs",
        "the `vix-matrix` helper for Matrix accounts (T793): no arguments, no extra environment, the password only over stdin",
        "`net` feature, enabled only by root `matrix` (opt-in, not in `full`)",
    ),
    (
        "gui/vix-egui/src/qualification.rs",
        "GUI qualification harness running `vix-egui` in a child process under a synthetic panic",
        "separate `gui/` workspace (never linked into `vix-tui`)",
    ),
    (
        "matrix/vix-matrix/src/secrets.rs",
        "`secret-tool` lookup/store for Matrix session credentials on Linux",
        "separate `matrix/` helper workspace (opt-in `matrix` capability only)",
    ),
];

/// Text that means "this file can start a process". Thread builders
/// (`thread::Builder::spawn`) are deliberately not matched.
const MARKERS: &[&str] = &[
    "Command::new",
    "process::Command",
    "use std::process",
    "portable_pty",
    "Stdio::",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn only_allowlisted_files_can_start_a_child_process() {
    // Paths are repository-relative (this test's package lives in `tui/`).
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let mut files = Vec::new();
    rust_files(&root.join("tui/src"), &mut files);
    for workspace in ["crates", "gui", "matrix"] {
        if let Ok(entries) = std::fs::read_dir(root.join(workspace)) {
            for e in entries.flatten() {
                rust_files(&e.path().join("src"), &mut files);
            }
        }
    }
    let mut offenders = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&f).unwrap();
        let spawns = text.lines().any(|l| {
            let l = l.trim_start();
            !l.starts_with("//")
                && l != "use std::process::ExitCode;"
                && MARKERS.iter().any(|m| l.contains(m))
        });
        if spawns && !ALLOWED.iter().any(|(a, _, _)| *a == rel) {
            offenders.push(rel);
        }
    }
    assert!(
        offenders.is_empty(),
        "new child-process spawn site(s): {offenders:?}. Gate each behind a capability \
         feature, then add it to ALLOWED in tui/tests/spawn_sites.rs with the reason \
         (and, if the process reaches the network, to THROUGH_A_PROCESS in \
         tui/tests/network_sites.rs with the user action that starts it)."
    );
}

#[test]
fn every_allowlisted_file_still_spawns() {
    // Paths are repository-relative (this test's package lives in `tui/`).
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    for (rel, _, _) in ALLOWED {
        let text = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|_| panic!("{rel} is allowlisted but missing"));
        assert!(
            MARKERS.iter().any(|m| text.contains(m)),
            "{rel} no longer spawns; drop it from ALLOWED so the list stays honest"
        );
    }
}

/// The family table of `spec/external-programs/index.md`: for each row, the
/// paths in its "Spawn sites" cell and the catalog keys in its "Missing" cell
/// (T997). Rows are the `|` lines after the `## Families` heading.
fn family_rows(spec: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let mut rows = Vec::new();
    let mut in_families = false;
    for line in spec.lines() {
        if line.starts_with("## ") {
            in_families = line == "## Families";
            continue;
        }
        if !in_families || !line.starts_with('|') || line.starts_with("| ---") {
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        // cells[0] is empty (before the first `|`); then Family, Spawn
        // sites, Found, Missing, Time, Size, Tested.
        let (Some(sites), Some(missing)) = (cells.get(2), cells.get(4)) else {
            continue;
        };
        if *sites == "Spawn sites" {
            continue;
        }
        let spans = |cell: &str| -> Vec<String> {
            cell.split('`')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect()
        };
        let paths = spans(sites)
            .into_iter()
            .filter(|s| Path::new(s).extension().is_some_and(|x| x == "rs"))
            .collect();
        let keys = spans(missing)
            .into_iter()
            .filter(|s| {
                s.split_once('.').is_some_and(|(ns, name)| {
                    ["msg", "status", "ui", "doctor"].contains(&ns)
                        && !name.is_empty()
                        && name
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                })
            })
            .collect();
        rows.push((paths, keys));
    }
    rows
}

/// The top-level keys of every `crates/vix-i18n/locales/*.yml` file.
fn catalog_keys(root: &Path) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    for e in std::fs::read_dir(root.join("crates/vix-i18n/locales"))
        .unwrap()
        .flatten()
    {
        if e.path().extension().is_some_and(|x| x == "yml") {
            let text = std::fs::read_to_string(e.path()).unwrap();
            for line in text.lines() {
                if let Some(key) = line.strip_suffix(':')
                    && !key.starts_with([' ', '#', '_'])
                {
                    keys.insert(key.to_owned());
                }
            }
        }
    }
    keys
}

#[test]
fn every_spawn_site_has_a_row_in_the_external_programs_table() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let spec = std::fs::read_to_string(root.join("spec/external-programs/index.md")).unwrap();
    let rows = family_rows(&spec);
    assert!(
        rows.len() >= 10,
        "the family table was not found: {} rows",
        rows.len()
    );
    let named: Vec<&String> = rows.iter().flat_map(|(paths, _)| paths).collect();
    let unnamed: Vec<&str> = ALLOWED
        .iter()
        .map(|(rel, _, _)| *rel)
        .filter(|rel| !named.iter().any(|n| n.as_str() == *rel))
        .collect();
    assert!(
        unnamed.is_empty(),
        "spawn site(s) {unnamed:?} have no row in spec/external-programs/index.md: add the \
         program's family there (how it is found, its missing-program message, its time \
         and size bounds, its test), or name the file in an existing row"
    );
    let keys = catalog_keys(root);
    let missing: Vec<&String> = rows
        .iter()
        .flat_map(|(_, k)| k)
        .filter(|k| !keys.contains(k.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "spec/external-programs/index.md cites message key(s) {missing:?} that are not in \
         crates/vix-i18n/locales/"
    );
    assert!(
        rows.iter().map(|(_, k)| k.len()).sum::<usize>() >= 10,
        "the Missing column yielded almost no keys; has its position changed?"
    );
}

/// The parser above on a planted table: a row's paths and keys are read, a
/// path or key in another column is not, and a table under another heading is
/// ignored.
#[test]
fn the_family_table_parser_reads_sites_and_missing_keys_only() {
    let spec = "\
## Other

| Family | Spawn sites | Found | Missing |
| a | `x/ignored.rs` | f | `msg.ignored` |

## Families

| Family | Spawn sites | Found | Missing | Time |
| ------ | ----------- | ----- | ------- | ---- |
| git | `a/lib.rs`, `b/main.rs` and `notes.md` | `c/found.rs` | `msg.git_x`; doctor: `doctor.y_1`; not a key: `git`, `Msg.Upper` | `status.in_time` |
| none | none | none | None | None |

## After

| z | `z/after.rs` | z | `msg.after` |
";
    let rows = family_rows(spec);
    assert_eq!(
        rows,
        vec![
            (
                vec!["a/lib.rs".to_owned(), "b/main.rs".to_owned()],
                vec!["msg.git_x".to_owned(), "doctor.y_1".to_owned()]
            ),
            (vec![], vec![]),
        ]
    );
}

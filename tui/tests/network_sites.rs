//! No network without the user, checked (T891, `spec/security`): the only
//! places that may open a network connection are listed here, each with the
//! user action that starts it. A new site fails this test until it is listed
//! with its trigger, which is the moment to ask whether anything opens it
//! without the user. Sites that reach the network through a child process
//! (`ssh`, `git`, an agent) are child-process spawn sites, guarded by
//! `tui/tests/spawn_sites.rs`; [`THROUGH_A_PROCESS`] names the ones that do.
//!
//! The scan reads every Rust file of `tui/src` and each member's `src` in the
//! `crates`, `gui` and `matrix` workspaces, skips comments, `#[cfg(test)]`
//! modules (inline, or a file declared as one) and flags a line that opens a
//! socket, resolves a host name, or uses a network client. The opt-in
//! `network-canary` feature plants an unprompted connection (T891); with it
//! on, the canary's file counts as unlisted and this test fails.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `(file, what it connects to, the user action that starts it)`.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "crates/vix-ai-core/src/lib.rs",
        "the configured AI provider's endpoint over HTTPS, or plain HTTP to a local model (`ureq`)",
        "an AI command the user runs (`ai.summarize`, `ai.explain`, `ai.define`, `ai.annotate`, `ai.improve`, `ai.edit_with_instruction`, `ai.generate_doc_comment`, a prompt sent from the AI panel); `ai` feature",
    ),
    (
        "crates/vix-cowork-net/src/handshake.rs",
        "the host named in a Cowork invite (Noise `NKpsk0`)",
        "`cowork.join` with an invite the user pasted; opt-in `cowork` feature",
    ),
    (
        "crates/vix-cowork-net/src/server.rs",
        "a listening socket for Cowork guests, on the address the user chose",
        "`cowork.host`; opt-in `cowork` feature",
    ),
    (
        "crates/vix-db/src/conn.rs",
        "the `PostgreSQL` or `MySQL` server of a connection (`sqlx` over rustls); `SQLite` is a local file",
        "the user connects to a database connection they configured (DB menu); `sql` feature",
    ),
    (
        "crates/vix-db/src/tunnel.rs",
        "a loopback port for the `ssh -L` tunnel and a loopback probe of it",
        "connecting to a database connection configured with an SSH tunnel; `sql` feature",
    ),
    (
        "crates/vix-hl7/src/net.rs",
        "MLLP over TCP (TLS in `tls.rs`) to the endpoint the user typed",
        "`tools.hl7_send`; `http` feature",
    ),
    (
        "crates/vix-http-client/src/lib.rs",
        "the URL of the request the user wrote (`ureq`), also for the FHIR client",
        "`tools.http_send` on a `.http` request, `tools.http_fhir_request`; `http` feature",
    ),
    (
        "crates/vix-im-irc/src/net.rs",
        "the IRC server of an account (TLS by default)",
        "`im.connect` (IM menu); `im` feature",
    ),
    (
        "crates/vix-jupyter/src/runtime_dir.rs",
        "loopback-only port picks (`127.0.0.1:0`) for a kernel's connection file",
        "`jupyter.start`; opt-in `jupyter` feature",
    ),
    (
        "crates/vix-jupyter/src/worker.rs",
        "ZeroMQ to the kernel's loopback ports",
        "`jupyter.start`; opt-in `jupyter` feature",
    ),
    (
        "matrix/vix-matrix/src/session.rs",
        "the Matrix homeserver of an account (`matrix-sdk`), in the separate `vix-matrix` helper",
        "connecting a Matrix account (`im.connect`); opt-in `matrix` feature",
    ),
];

/// Files that reach the network only through a child process they start,
/// each also listed in `tui/tests/spawn_sites.rs`: `(file, what, trigger)`.
const THROUGH_A_PROCESS: &[(&str, &str, &str)] = &[
    (
        "tui/src/app.rs",
        "`git fetch`/`pull`/`push`/`clone` and `jj` to the repository's remotes, and the user's own commands",
        "a Git, Jujutsu, task or Run Command action the user runs; Vix never fetches on its own",
    ),
    (
        "tui/src/app/doc_links.rs",
        "the browser, for a web or mail link",
        "the user opens an LSP document link",
    ),
    (
        "crates/vix-acp/src/process.rs",
        "an ACP agent (Codex, Claude Code, a configured agent), which talks to its own service",
        "`ai.agent_start` / `ai.agent_resume` in a trusted workspace",
    ),
    (
        "crates/vix-authority/src/ssh/authority.rs",
        "`ssh` to the remote host",
        "the user opens a remote folder (Open Remote)",
    ),
    (
        "crates/vix-authority/src/ssh/agent_boot.rs",
        "`vix --remote-agent` over the same `ssh`",
        "the user opens a remote folder (Open Remote)",
    ),
    (
        "crates/vix-authority/src/container/exec.rs",
        "`kubectl exec` to the cluster (and `docker`/`podman`, which may be remote)",
        "the user opens a container or pod (Open Remote)",
    ),
    (
        "crates/vix-authority/src/container/ssh_exec.rs",
        "`ssh` to a container host",
        "the user opens a container on an SSH host (Open Remote)",
    ),
    (
        "crates/vix-db/src/tunnel.rs",
        "`ssh -L` to the tunnel host",
        "connecting to a database connection configured with an SSH tunnel",
    ),
    (
        "crates/vix-git/src/lib.rs",
        "`git` to the repository's remotes for fetch, pull, push and clone",
        "the Git command the user runs",
    ),
    (
        "crates/vix-http-client/src/aad.rs",
        "`az account get-access-token`",
        "the user sends a request that uses `{{$aadToken}}`",
    ),
    (
        "crates/vix-matrix-protocol/src/net.rs",
        "the `vix-matrix` helper, which talks to the homeserver",
        "connecting a Matrix account (`im.connect`)",
    ),
    (
        "crates/vix-oci/src/lib.rs",
        "`docker`/`podman`/`nerdctl` pulls, pushes and registry calls",
        "an OC menu command the user runs",
    ),
];

/// The test-only planted connection (T891), compiled only with the
/// `network-canary` feature.
const CANARY: &str = "tui/src/network_canary.rs";

/// Text that means "this line can reach the network".
const MARKERS: &[&str] = &[
    "TcpStream::connect",
    "TcpListener::bind",
    "UdpSocket::bind",
    "ureq::Agent",
    "ureq::get(",
    "ureq::post(",
    "ureq::put(",
    "ureq::delete(",
    "ureq::head(",
    "ureq::run(",
    "Connection::connect(",
    "zeromq::",
    "matrix_sdk::",
    "reqwest::",
    "tokio::net::",
    "to_socket_addrs",
    "lookup_host",
    "ToSocketAddrs",
];

/// Whether `text` (one Rust file) has a network marker outside comments and
/// `#[cfg(test)]` modules.
fn opens_network(text: &str) -> bool {
    let mut test_attr = false;
    // The indentation of the `#[cfg(test)] mod … {` being skipped.
    let mut skipping: Option<usize> = None;
    for line in text.lines() {
        let body = line.trim_start();
        let indent = line.len().saturating_sub(body.len());
        if let Some(open) = skipping {
            if indent == open && body.starts_with('}') {
                skipping = None;
            }
            continue;
        }
        if body.starts_with("//") || body.is_empty() {
            continue;
        }
        if body == "#[cfg(test)]" {
            test_attr = true;
            continue;
        }
        let in_test_mod = test_attr && is_mod_decl(body);
        if !body.starts_with("#[") {
            test_attr = false;
        }
        if in_test_mod {
            if body.ends_with('{') {
                skipping = Some(indent);
            }
            continue;
        }
        if MARKERS.iter().any(|m| body.contains(m)) {
            return true;
        }
    }
    false
}

/// `mod name` or `pub(crate) mod name` (followed by `;` or ` {`).
fn is_mod_decl(body: &str) -> bool {
    let rest = body
        .strip_prefix("pub(crate) ")
        .or_else(|| body.strip_prefix("pub(super) "))
        .or_else(|| body.strip_prefix("pub "))
        .unwrap_or(body);
    rest.starts_with("mod ")
}

/// The files `text` (the file at `path`) declares as `#[cfg(test)] mod x;`.
fn test_module_files(path: &Path, text: &str) -> Vec<PathBuf> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    // `foo.rs` keeps its submodules in `foo/`; `lib.rs`, `main.rs` and
    // `mod.rs` keep theirs beside them.
    let base = if matches!(stem, "lib" | "main" | "mod") {
        dir.to_path_buf()
    } else {
        dir.join(stem)
    };
    let mut out = Vec::new();
    let mut test_attr = false;
    let mut path_attr: Option<String> = None;
    for line in text.lines() {
        let body = line.trim();
        if body == "#[cfg(test)]" {
            test_attr = true;
            continue;
        }
        // `#[path = "x.rs"]` is relative to the declaring file's directory.
        if let Some(p) = body
            .strip_prefix("#[path = \"")
            .and_then(|r| r.strip_suffix("\"]"))
        {
            path_attr = Some(p.to_string());
            continue;
        }
        if test_attr && is_mod_decl(body) && body.ends_with(';') {
            if let Some(p) = path_attr.take() {
                out.push(dir.join(p));
                test_attr = false;
                continue;
            }
            let name = body
                .trim_end_matches(';')
                .rsplit(' ')
                .next()
                .unwrap_or("")
                .to_string();
            out.push(base.join(format!("{name}.rs")));
            out.push(base.join(&name).join("mod.rs"));
        }
        if !body.starts_with("#[") {
            test_attr = false;
            path_attr = None;
        }
    }
    out
}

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

fn repo_root() -> PathBuf {
    // This test's package lives in `tui/`.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// Repository-relative paths of every file that opens the network.
fn network_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    rust_files(&root.join("tui/src"), &mut files);
    for workspace in ["crates", "gui", "matrix"] {
        if let Ok(entries) = std::fs::read_dir(root.join(workspace)) {
            for e in entries.flatten() {
                rust_files(&e.path().join("src"), &mut files);
            }
        }
    }
    let texts: Vec<(PathBuf, String)> = files
        .into_iter()
        .filter_map(|f| std::fs::read_to_string(&f).ok().map(|t| (f, t)))
        .collect();
    let test_only: HashSet<PathBuf> = texts
        .iter()
        .flat_map(|(f, t)| test_module_files(f, t))
        .collect();
    let mut out: Vec<String> = texts
        .iter()
        .filter(|(f, t)| !test_only.contains(f) && opens_network(t))
        .map(|(f, _)| {
            f.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    out.sort();
    out
}

/// The files that may open the network in this build: the canary's file
/// only while the canary is compiled out.
fn listed(rel: &str) -> bool {
    ALLOWED.iter().any(|(a, _, _)| *a == rel)
        || (rel == CANARY && !cfg!(feature = "network-canary"))
}

#[test]
fn only_listed_files_open_the_network() {
    let root = repo_root();
    let offenders: Vec<String> = network_files(&root)
        .into_iter()
        .filter(|rel| !listed(rel))
        .collect();
    assert!(
        offenders.is_empty(),
        "unlisted network site(s): {offenders:?}. Make each one start only from a \
         user action, then add it to ALLOWED in tui/tests/network_sites.rs with \
         that action (spec/security, \"No network without the user\")."
    );
}

#[test]
fn every_listed_file_still_opens_the_network() {
    let root = repo_root();
    let found = network_files(&root);
    for (rel, _, _) in ALLOWED {
        assert!(
            found.iter().any(|f| f == rel),
            "{rel} no longer opens the network (or is gone); drop it from ALLOWED \
             so the list stays honest"
        );
    }
    assert!(
        found.iter().any(|f| f == CANARY),
        "{CANARY} (the T891 canary) no longer opens the network"
    );
}

#[test]
fn every_process_site_is_a_listed_spawn_site() {
    let root = repo_root();
    let spawn = std::fs::read_to_string(root.join("tui/tests/spawn_sites.rs")).unwrap();
    for (rel, what, trigger) in THROUGH_A_PROCESS {
        assert!(
            !what.is_empty() && !trigger.is_empty(),
            "{rel}: say what and when"
        );
        assert!(
            spawn.contains(&format!("\"{rel}\"")),
            "{rel} reaches the network through a child process but is not in \
             tui/tests/spawn_sites.rs"
        );
    }
}

#[test]
fn every_entry_names_its_trigger() {
    for (rel, what, trigger) in ALLOWED {
        assert!(
            !what.is_empty() && !trigger.is_empty(),
            "{rel}: say what and when"
        );
    }
}

/// The scanner itself, on files in memory: a planted connection is found, a
/// comment and a test module are not.
#[test]
fn scanner_finds_a_planted_connection() {
    assert!(opens_network(
        "fn boot() {\n    let _ = std::net::TcpStream::connect(\"192.0.2.1:9\");\n}\n"
    ));
    assert!(opens_network(
        "let agent: ureq::Agent = cfg.build().into();\n"
    ));
    assert!(!opens_network("// TcpStream::connect(addr)\nfn f() {}\n"));
    assert!(!opens_network(
        "fn f() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() {\n        TcpListener::bind(\"127.0.0.1:0\");\n    }\n}\n"
    ));
    // Code after a test module is still scanned.
    assert!(opens_network(
        "#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn g() { UdpSocket::bind(a); }\n"
    ));
    let files = test_module_files(
        Path::new("tui/src/app.rs"),
        "#[cfg(test)]\nmod tests_http;\nmod real;\n",
    );
    assert!(files.contains(&PathBuf::from("tui/src/app/tests_http.rs")));
    assert!(!files.iter().any(|f| f.ends_with("real.rs")));
    let files = test_module_files(
        Path::new("tui/src/app/http.rs"),
        "#[cfg(test)]\n#[path = \"tests_r3_http.rs\"]\nmod tests;\n",
    );
    assert_eq!(files, vec![PathBuf::from("tui/src/app/tests_r3_http.rs")]);
}

/// With the canary compiled in, its file is unlisted (T891): the build flag
/// that plants an unprompted connection makes this invariant fail.
#[test]
fn the_canary_is_unlisted_only_when_compiled_in() {
    assert_eq!(listed(CANARY), !cfg!(feature = "network-canary"));
    assert!(!ALLOWED.iter().any(|(a, _, _)| *a == CANARY));
}

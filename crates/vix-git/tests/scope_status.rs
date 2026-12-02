//! The scoped runners against a throwaway repository: `status_in` for a
//! subdirectory workspace and a named directory, `workspace_prefix`,
//! `repo_toplevel` and `is_partial_clone`, plus their answers outside a
//! repository. No network; fixture commands ignore the developer's git config.
#![cfg(feature = "process")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use vix_git::{Change, PathScope, is_partial_clone, repo_toplevel, status_in, workspace_prefix};

fn fixture_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository with `top.txt`, `sub/a.txt` and `other/b.txt` committed and
/// then all three modified. Returns the repository's top level.
fn repo(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("vix-scope-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let dir = base.join("repo");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::create_dir_all(dir.join("other")).unwrap();
    let dir = dir.canonicalize().unwrap();
    fixture_git(&dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Vix Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
    ] {
        fixture_git(&dir, &["config", k, v]);
    }
    for f in ["top.txt", "sub/a.txt", "other/b.txt"] {
        fs::write(dir.join(f), "one\n").unwrap();
    }
    fixture_git(&dir, &["add", "."]);
    fixture_git(&dir, &["commit", "-q", "-m", "first"]);
    for f in ["top.txt", "sub/a.txt", "other/b.txt"] {
        fs::write(dir.join(f), "two\n").unwrap();
    }
    dir
}

fn plain_dir(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("vix-scope-plain-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    base.canonicalize().unwrap()
}

fn cleanup(dir: &Path) {
    if let Some(base) = dir.parent() {
        let _ = fs::remove_dir_all(base);
    }
}

fn sorted_paths(rows: &[vix_git::FileStatus]) -> Vec<String> {
    let mut paths: Vec<String> = rows.iter().map(|r| r.path.clone()).collect();
    paths.sort();
    paths
}

#[test]
fn status_in_a_subdirectory_workspace_lists_only_its_files_relative_to_it() {
    let top = repo("ws");
    let sub = top.join("sub");
    let rows = status_in(&sub, &PathScope::Workspace);
    assert_eq!(
        sorted_paths(&rows),
        ["a.txt"],
        "only the workspace's own change"
    );
    assert_eq!(rows[0].unstaged, Some(Change::Modified));
    assert_eq!(rows[0].staged, None);
    // The whole repository, asked from the same directory, reaches outside it.
    assert_eq!(
        sorted_paths(&status_in(&sub, &PathScope::Repository)),
        ["../other/b.txt", "../top.txt", "a.txt"]
    );
    cleanup(&top);
}

#[test]
fn status_in_a_named_directory_from_the_top_keeps_root_relative_paths() {
    let top = repo("dir");
    let rows = status_in(&top, &PathScope::dir("other"));
    assert_eq!(sorted_paths(&rows), ["other/b.txt"]);
    // A scope with nothing changed in it is empty, not the whole status.
    fs::create_dir_all(top.join("clean")).unwrap();
    assert_eq!(status_in(&top, &PathScope::dir("clean")), Vec::new());
    cleanup(&top);
}

#[test]
fn status_in_outside_a_repository_is_empty() {
    let plain = plain_dir("status");
    assert_eq!(status_in(&plain, &PathScope::Workspace), Vec::new());
    assert_eq!(status_in(&plain, &PathScope::dir("x")), Vec::new());
    let _ = fs::remove_dir_all(&plain);
}

#[test]
fn workspace_prefix_and_toplevel_place_a_directory_in_its_repository() {
    let top = repo("prefix");
    let sub = top.join("sub");
    assert_eq!(workspace_prefix(&top).as_deref(), Some(""));
    assert_eq!(workspace_prefix(&sub).as_deref(), Some("sub/"));
    assert_eq!(repo_toplevel(&top).unwrap().canonicalize().unwrap(), top);
    assert_eq!(repo_toplevel(&sub).unwrap().canonicalize().unwrap(), top);
    let plain = plain_dir("prefix");
    assert_eq!(workspace_prefix(&plain), None);
    assert_eq!(repo_toplevel(&plain), None);
    let _ = fs::remove_dir_all(&plain);
    cleanup(&top);
}

#[test]
fn is_partial_clone_reads_the_repository_config() {
    let top = repo("partial");
    assert!(!is_partial_clone(&top), "a plain repository is complete");
    fixture_git(&top, &["config", "remote.origin.promisor", "true"]);
    assert!(is_partial_clone(&top), "a promisor remote");
    assert!(
        is_partial_clone(&top.join("sub")),
        "from a subdirectory too"
    );
    fixture_git(&top, &["config", "remote.origin.promisor", "false"]);
    assert!(!is_partial_clone(&top), "a promisor turned off");
    fixture_git(&top, &["config", "extensions.partialClone", "origin"]);
    assert!(is_partial_clone(&top), "the partial-clone extension");
    let plain = plain_dir("partial");
    assert!(!is_partial_clone(&plain));
    let _ = fs::remove_dir_all(&plain);
    cleanup(&top);
}

#[test]
fn codeowners_without_a_usable_rule_is_empty() {
    assert!(vix_git::CodeOwners::parse("").is_empty());
    assert!(vix_git::CodeOwners::parse("# owners\n\n[Docs]\n").is_empty());
    assert!(!vix_git::CodeOwners::parse("*.rs @rust-team\n").is_empty());
}

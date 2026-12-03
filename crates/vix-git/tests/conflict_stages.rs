//! T937: the conflict stages of a file a real merge left conflicted, read
//! from a throwaway repository under the per-process scratch root. No
//! network; fixture commands ignore the developer's git config.
#![cfg(feature = "process")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Run a fixture git command; `ok` says whether it must succeed.
fn fixture_git(dir: &Path, args: &[&str], ok: bool) {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        !ok || out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository where merging `topic` into `main` conflicts on `f.txt`.
fn conflicted_repo(tag: &str) -> PathBuf {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-stages-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    fixture_git(&dir, &["init", "-q", "-b", "main"], true);
    for (k, v) in [
        ("user.name", "Vix Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "false"),
    ] {
        fixture_git(&dir, &["config", k, v], true);
    }
    let commit = |text: &str, msg: &str| {
        fs::write(dir.join("f.txt"), text).unwrap();
        fixture_git(&dir, &["commit", "-q", "-am", msg], true);
    };
    fs::write(dir.join("f.txt"), "one\ntwo\nthree\n").unwrap();
    fixture_git(&dir, &["add", "f.txt"], true);
    fixture_git(&dir, &["commit", "-q", "-m", "base"], true);
    fixture_git(&dir, &["checkout", "-q", "-b", "topic"], true);
    commit("one\nTWO (theirs)\nthree\n", "theirs");
    fixture_git(&dir, &["checkout", "-q", "main"], true);
    commit("one\nTWO (yours)\nthree\n", "yours");
    fixture_git(&dir, &["merge", "-q", "topic"], false);
    dir
}

#[test]
fn a_conflicted_merge_has_base_yours_and_theirs_stages() {
    let dir = conflicted_repo("read");
    let stages = vix_git::conflict_stages(&dir, "f.txt").expect("stages");
    assert_eq!(stages.base.as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!(stages.ours.as_deref(), Some("one\nTWO (yours)\nthree\n"));
    assert_eq!(stages.theirs.as_deref(), Some("one\nTWO (theirs)\nthree\n"));
    // Once staged, the file has no stages left.
    vix_git::stage(&dir, "f.txt").unwrap();
    assert_eq!(vix_git::conflict_stages(&dir, "f.txt"), None);
    let _ = fs::remove_dir_all(&dir);
}

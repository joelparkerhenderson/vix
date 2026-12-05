//! T933: the once-per-session refresh of a racily clean index, against
//! throwaway repositories whose index is made racy on purpose (the state of a
//! fresh clone: files no older than the index). No timing is judged.
#![cfg(feature = "process")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vix_git::{IndexRefresh, REFRESH_MIN_RACY_ENTRIES};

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

fn set_mtime(path: &Path, when: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

/// A scratch repository, removed on drop.
struct Repo {
    base: PathBuf,
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

impl Repo {
    fn index(&self) -> PathBuf {
        self.dir.join(".git/index")
    }

    fn index_state(&self) -> (SystemTime, Vec<u8>) {
        let index = self.index();
        (
            fs::metadata(&index).unwrap().modified().unwrap(),
            fs::read(&index).unwrap(),
        )
    }

    /// Whatever the refresh may have left in `.git` beside the index.
    fn leftovers(&self) -> Vec<String> {
        fs::read_dir(self.dir.join(".git"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("index.") || n.contains("vix-refresh"))
            .collect()
    }
}

/// A committed repository of `files` small files whose index is racily
/// clean: every file was written ten seconds ago and the index carries that
/// same second, so git must hash every file to trust it.
fn racy_repo(tag: &str, files: usize) -> Repo {
    let base = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-git-t933-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let dir = base.join("repo");
    fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    fixture_git(&dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Vix Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "false"),
    ] {
        fixture_git(&dir, &["config", k, v]);
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .saturating_sub(10);
    let then = UNIX_EPOCH + Duration::from_secs(secs);
    for i in 0..files {
        let path = dir.join(format!("f{i:04}.txt"));
        fs::write(&path, format!("file {i}\n")).unwrap();
        set_mtime(&path, then);
    }
    fixture_git(&dir, &["add", "-A"]);
    fixture_git(&dir, &["commit", "-q", "-m", "files"]);
    set_mtime(&dir.join(".git/index"), then);
    Repo { base, dir }
}

#[test]
fn a_racy_clean_index_is_written_once_per_session() {
    let files = REFRESH_MIN_RACY_ENTRIES.saturating_add(24);
    let repo = racy_repo("once", files);
    let racy = vix_git::racy_entries(&repo.dir).unwrap();
    assert_eq!(racy.entries, files, "every entry starts racily clean");
    // One real change, so the status after the refresh still has news.
    fs::write(repo.dir.join("f0001.txt"), "changed, longer\n").unwrap();
    let before = repo.index_state();

    let rows = vix_git::status(&repo.dir);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].path, "f0001.txt");
    let after = repo.index_state();
    assert!(after.0 > before.0, "the refreshed index was written");
    assert_eq!(
        vix_git::racy_entries(&repo.dir).unwrap().entries,
        0,
        "no entry is racily clean any more"
    );
    assert!(repo.leftovers().is_empty(), "{:?}", repo.leftovers());

    // Once per repository per session: later status runs never write again.
    assert_eq!(vix_git::status(&repo.dir).len(), 1);
    assert!(vix_git::is_dirty(&repo.dir));
    assert_eq!(repo.index_state(), after, "written once, not again");
}

#[test]
fn a_file_changed_behind_matching_stat_data_is_still_reported() {
    // The racy-git case itself: same size, same recorded time, different
    // content. A refresh that copied stat data without hashing would hide it.
    let repo = racy_repo("racygit", REFRESH_MIN_RACY_ENTRIES);
    // Rewriting a file always moves its ctime; with ctime ignored, size and
    // mtime are all git has, as on file systems without a usable ctime.
    fixture_git(&repo.dir, &["config", "core.trustctime", "false"]);
    let path = repo.dir.join("f0002.txt");
    let recorded = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "FILE 2\n").unwrap();
    set_mtime(&path, recorded);

    assert!(matches!(
        vix_git::refresh_racy_index(&repo.dir),
        IndexRefresh::Written(_)
    ));
    for _ in 0..2 {
        let rows = vix_git::status(&repo.dir);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].path, "f0002.txt");
    }
}

#[test]
fn a_held_index_lock_is_left_alone_and_status_still_works() {
    let repo = racy_repo("locked", REFRESH_MIN_RACY_ENTRIES);
    let lock = repo.dir.join(".git/index.lock");
    fs::write(&lock, b"the user's git add").unwrap();
    let before = repo.index_state();

    assert_eq!(vix_git::refresh_racy_index(&repo.dir), IndexRefresh::Locked);
    let rows = vix_git::status(&repo.dir);
    assert_eq!(rows.len(), 0, "{rows:?}");
    assert_eq!(fs::read(&lock).unwrap(), b"the user's git add");
    assert_eq!(repo.index_state(), before, "the index is untouched");
    fs::remove_file(&lock).unwrap();
}

#[test]
fn a_small_racy_index_is_not_worth_a_lock() {
    let repo = racy_repo("small", 10);
    let before = repo.index_state();
    match vix_git::refresh_racy_index(&repo.dir) {
        IndexRefresh::NotNeeded(racy) => assert_eq!(racy.entries, 10),
        other => panic!("{other:?}"),
    }
    assert_eq!(repo.index_state(), before);
}

#[test]
fn outside_a_repository_there_is_no_index() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-git-t933-plain-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(vix_git::refresh_racy_index(&dir), IndexRefresh::NoIndex);
    assert!(vix_git::racy_entries(&dir).is_none());
    let _ = fs::remove_dir_all(&dir);
}

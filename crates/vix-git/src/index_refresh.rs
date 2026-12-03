//! The once-per-repository index refresh (T933).
//!
//! Vix's own `git status` runs take no optional locks (T800b), so they never
//! write refreshed stat data back to the index. In a fresh clone the index is
//! *racily clean*: most files are no older than the index itself, so git
//! cannot trust their stat data and every status re-hashes them, about a second
//! of CPU on a 7,450-file repository, on every launch until the user runs a
//! plain `git status`. This module refreshes such an index once per repository
//! per session, without ever holding the index lock while git hashes.
//!
//! The refresh works on a private copy: the index is copied, keeping its
//! modification time so git sees the same racy entries, git refreshes the copy
//! (`GIT_INDEX_FILE=<copy> git update-index -q --refresh --force-write-index`,
//! which hashes the racy files and smudges any it cannot vouch for), and the
//! result is installed the way git installs an index: `index.lock` created
//! exclusively, written, the real index checked to be byte-for-byte what was
//! copied, and the lock renamed over it. The lock is held only for that write
//! and compare, never for the hashing; when any git command holds it, or the
//! index changed meanwhile, the refresh gives up silently and is not retried.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

/// The fewest racily clean entries worth a refresh: below this, and below
/// [`REFRESH_MIN_RACY_BYTES`], re-hashing them costs a status a few
/// milliseconds and no lock is worth taking for it.
pub const REFRESH_MIN_RACY_ENTRIES: usize = 1000;

/// The fewest bytes of racily clean files worth a refresh (16 MiB), for a
/// repository with a few large files rather than many small ones.
pub const REFRESH_MIN_RACY_BYTES: u64 = 16_777_216;

/// The racily clean entries of an index: files whose recorded modification
/// time is not older than the index itself, by the second (git's own rule
/// when it is built without nanosecond timestamps, and a superset of the
/// rule with them), so every status must hash them to trust them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RacyEntries {
    /// How many entries are racily clean.
    pub entries: usize,
    /// Their recorded sizes, added up.
    pub bytes: u64,
}

impl RacyEntries {
    /// Whether these are enough to be worth a refresh
    /// ([`REFRESH_MIN_RACY_ENTRIES`], [`REFRESH_MIN_RACY_BYTES`]).
    #[must_use]
    pub fn worth_refreshing(self) -> bool {
        self.entries >= REFRESH_MIN_RACY_ENTRIES || self.bytes >= REFRESH_MIN_RACY_BYTES
    }
}

/// What [`refresh_racy_index`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IndexRefresh {
    /// The workspace is not on this machine (a remote authority): the index
    /// is not a local file, so it is left alone.
    NotLocal,
    /// Not in a working tree, or the repository has no index yet.
    NoIndex,
    /// The index is in split-index mode, which this refresh does not handle.
    SplitIndex,
    /// Too few racily clean entries to be worth it.
    NotNeeded(RacyEntries),
    /// `index.lock` exists: a git command is writing the index.
    Locked,
    /// The index changed while the copy was refreshed; the newer index wins.
    Changed,
    /// git or the file system failed; nothing was changed.
    Failed,
    /// The refreshed index was written.
    Written(RacyEntries),
}

/// The index file of the repository around `dir`, and whether it is in
/// split-index mode, from one `git rev-parse`.
fn index_path(dir: &Path) -> Option<(PathBuf, bool)> {
    let out = crate::git_stdout(
        dir,
        &["rev-parse", "--git-path", "index", "--shared-index-path"],
    )?;
    let mut lines = out.lines();
    let index = dir.join(lines.next()?);
    let split = lines.next().is_some_and(|l| !l.trim().is_empty());
    Some((index, split))
}

/// The racily clean entries of the index around `dir` (see [`RacyEntries`]),
/// read from `git ls-files --debug`; `None` outside a working tree or
/// without an index.
#[must_use]
pub fn racy_entries(dir: &Path) -> Option<RacyEntries> {
    let (index, _) = index_path(dir)?;
    racy_entries_of(dir, &index)
}

/// [`racy_entries`] for a known index file.
fn racy_entries_of(dir: &Path, index: &Path) -> Option<RacyEntries> {
    let index_secs = fs::metadata(index)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let debug = crate::git_stdout(dir, &["ls-files", "--debug"])?;
    Some(count_racy(&debug, index_secs))
}

/// Count the racily clean entries in `git ls-files --debug` output against
/// an index written at `index_secs` (seconds since the epoch). An entry's
/// `mtime` line comes before its `size` line.
fn count_racy(debug: &str, index_secs: u64) -> RacyEntries {
    let mut racy = RacyEntries::default();
    let mut current = false;
    for line in debug.lines() {
        if let Some(rest) = line.strip_prefix("  mtime: ") {
            let secs = rest
                .split(':')
                .next()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            current = secs != 0 && secs >= index_secs;
            if current {
                racy.entries = racy.entries.saturating_add(1);
            }
        } else if let Some(rest) = line.strip_prefix("  size: ") {
            if current {
                let size = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                racy.bytes = racy.bytes.saturating_add(size);
            }
            current = false;
        }
    }
    racy
}

/// Refresh the racily clean index of the repository around `dir`, if it is
/// worth it, without holding `index.lock` while git hashes (see the module
/// documentation). Never fails loudly: whatever stops it is the returned
/// outcome, and the index is then exactly as it was.
#[must_use]
pub fn refresh_racy_index(dir: &Path) -> IndexRefresh {
    if vix_authority::current().name() != "local" {
        return IndexRefresh::NotLocal;
    }
    let Some((index, split)) = index_path(dir) else {
        return IndexRefresh::NoIndex;
    };
    if split {
        return IndexRefresh::SplitIndex;
    }
    let lock = lock_path(&index);
    if lock.exists() {
        return IndexRefresh::Locked;
    }
    let Some(racy) = racy_entries_of(dir, &index) else {
        return IndexRefresh::NoIndex;
    };
    if !racy.worth_refreshing() {
        return IndexRefresh::NotNeeded(racy);
    }
    let Some(refreshed) = refresh_copy(dir, &index) else {
        return IndexRefresh::Failed;
    };
    match install(&index, &refreshed.snapshot, &refreshed.bytes) {
        Ok(()) => IndexRefresh::Written(racy),
        Err(outcome) => outcome,
    }
}

/// The index as it was copied, and the copy after git refreshed it.
struct Refreshed {
    snapshot: Vec<u8>,
    bytes: Vec<u8>,
}

/// `<index>.lock`, the lock git takes to write the index.
fn lock_path(index: &Path) -> PathBuf {
    let mut name = index.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Removes a file on drop: the private copy, or our `index.lock` on any
/// way out short of the final rename (a panic included).
struct RemoveOnDrop(Option<PathBuf>);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Copy the index beside itself (same modification time, so git sees the
/// same racy entries) and let git refresh the copy.
fn refresh_copy(dir: &Path, index: &Path) -> Option<Refreshed> {
    let modified = fs::metadata(index).ok()?.modified().ok()?;
    let snapshot = fs::read(index).ok()?;
    let mut name = index.as_os_str().to_owned();
    name.push(format!(".vix-refresh-{}", std::process::id()));
    let copy = PathBuf::from(name);
    let guard = RemoveOnDrop(Some(copy.clone()));
    fs::write(&copy, &snapshot).ok()?;
    fs::File::options()
        .write(true)
        .open(&copy)
        .and_then(|f| f.set_modified(modified))
        .ok()?;
    // A copy with a newer time would hide the racy entries from git, which
    // would then write their stat data unchecked: refuse rather than risk it.
    if fs::metadata(&copy).ok()?.modified().ok()? != modified {
        return None;
    }
    let out = crate::git_command_env(
        dir,
        &["update-index", "-q", "--refresh", "--force-write-index"],
        &[("GIT_INDEX_FILE", copy.to_str()?)],
    )
    .ok()?
    .output()
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let bytes = fs::read(&copy).ok()?;
    drop(guard);
    Some(Refreshed { snapshot, bytes })
}

/// Install `bytes` as the index the way git does, if the index is still
/// `snapshot`: `index.lock` created exclusively (an existing one means a
/// git command is writing: [`IndexRefresh::Locked`]), written with the
/// index's permissions, the index compared with `snapshot` under the lock
/// ([`IndexRefresh::Changed`] when it differs), then the lock renamed over
/// the index. The lock is removed on every other way out.
///
/// # Errors
///
/// The outcome that stopped it: [`IndexRefresh::Locked`],
/// [`IndexRefresh::Changed`] or [`IndexRefresh::Failed`].
fn install(index: &Path, snapshot: &[u8], bytes: &[u8]) -> Result<(), IndexRefresh> {
    let lock = lock_path(index);
    let mut file = match fs::File::options().write(true).create_new(true).open(&lock) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(IndexRefresh::Locked);
        }
        Err(_) => return Err(IndexRefresh::Failed),
    };
    let mut guard = RemoveOnDrop(Some(lock.clone()));
    let permissions = fs::metadata(index).map(|m| m.permissions());
    if file.write_all(bytes).and_then(|()| file.flush()).is_err() {
        return Err(IndexRefresh::Failed);
    }
    drop(file);
    if let Ok(p) = permissions {
        let _ = fs::set_permissions(&lock, p);
    }
    match fs::read(index) {
        Ok(now) if now == snapshot => {}
        Ok(_) => return Err(IndexRefresh::Changed),
        Err(_) => return Err(IndexRefresh::Failed),
    }
    if fs::rename(&lock, index).is_err() {
        return Err(IndexRefresh::Failed);
    }
    guard.0 = None;
    Ok(())
}

/// Run [`refresh_racy_index`] for the repository around `dir` the first
/// time any status asks this session, and never again for it, whatever the
/// outcome (a lock held by the user is not waited for or retried).
pub(crate) fn refresh_index_once(dir: &Path) {
    static DONE: OnceLock<Mutex<std::collections::HashSet<PathBuf>>> = OnceLock::new();
    if vix_authority::current().name() != "local" {
        return;
    }
    let Some(loc) = crate::locate(dir) else {
        return;
    };
    let first = DONE
        .get_or_init(Mutex::default)
        .lock()
        .is_ok_and(|mut done| done.insert(loc.top.clone()));
    if first {
        let _ = refresh_racy_index(&loc.top);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn racy_entries_are_counted_by_the_second() {
        let debug = "a\n  ctime: 1:0\n  mtime: 99:5\n  dev: 1\tino: 2\n  uid: 1\tgid: 2\n  size: 10\tflags: 0\n\
b\n  ctime: 1:0\n  mtime: 100:0\n  dev: 1\tino: 2\n  uid: 1\tgid: 2\n  size: 20\tflags: 0\n\
c\n  ctime: 1:0\n  mtime: 101:9\n  dev: 1\tino: 2\n  uid: 1\tgid: 2\n  size: 30\tflags: 0\n\
d\n  ctime: 0:0\n  mtime: 0:0\n  dev: 0\tino: 0\n  uid: 0\tgid: 0\n  size: 0\tflags: 0\n";
        assert_eq!(
            count_racy(debug, 100),
            RacyEntries {
                entries: 2,
                bytes: 50
            }
        );
        assert_eq!(count_racy(debug, 102), RacyEntries::default());
        assert_eq!(count_racy("", 1), RacyEntries::default());
    }

    #[test]
    fn worth_refreshing_takes_either_threshold() {
        let few = RacyEntries {
            entries: REFRESH_MIN_RACY_ENTRIES.saturating_sub(1),
            bytes: 0,
        };
        assert!(!few.worth_refreshing());
        assert!(
            RacyEntries {
                entries: REFRESH_MIN_RACY_ENTRIES,
                bytes: 0
            }
            .worth_refreshing()
        );
        assert!(
            RacyEntries {
                entries: 1,
                bytes: REFRESH_MIN_RACY_BYTES
            }
            .worth_refreshing()
        );
    }

    /// A fresh scratch directory for the install tests, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = vix_fileops::user_dirs::temp_dir()
                .join(format!("vix-git-index-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn install_replaces_an_unchanged_index_and_leaves_no_lock() {
        let s = Scratch::new("install");
        let index = s.0.join("index");
        fs::write(&index, b"old").unwrap();
        assert_eq!(install(&index, b"old", b"new"), Ok(()));
        assert_eq!(fs::read(&index).unwrap(), b"new");
        assert!(!lock_path(&index).exists());
    }

    #[test]
    fn install_never_overwrites_a_changed_index() {
        let s = Scratch::new("changed");
        let index = s.0.join("index");
        // The user's own git wrote the index after the copy was taken.
        fs::write(&index, b"theirs").unwrap();
        assert_eq!(install(&index, b"old", b"new"), Err(IndexRefresh::Changed));
        assert_eq!(fs::read(&index).unwrap(), b"theirs");
        assert!(!lock_path(&index).exists(), "our lock is removed");
    }

    #[test]
    fn install_leaves_a_held_lock_alone() {
        let s = Scratch::new("locked");
        let index = s.0.join("index");
        fs::write(&index, b"old").unwrap();
        fs::write(lock_path(&index), b"a git command's").unwrap();
        assert_eq!(install(&index, b"old", b"new"), Err(IndexRefresh::Locked));
        assert_eq!(fs::read(&index).unwrap(), b"old");
        assert_eq!(fs::read(lock_path(&index)).unwrap(), b"a git command's");
    }
}

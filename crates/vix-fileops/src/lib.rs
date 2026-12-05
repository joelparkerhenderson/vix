//! Filesystem helpers for the explorer's copy / cut / paste / delete, plus a
//! crash-safe atomic writer used across the app for saving files.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unreachable,
        clippy::panic
    )
)]

pub mod dir_edit;
/// Save-failure injection for tests (T865): see the `fault-injection` feature.
#[cfg(any(test, feature = "fault-injection"))]
pub mod fault;
#[cfg(not(any(test, feature = "fault-injection")))]
mod fault;
/// The freedesktop.org trash, written here so it needs no `chrono`. Built where
/// it is used (Linux and the BSDs) and, for its tests, on every Unix.
#[cfg(any(
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    ),
    all(test, unix)
))]
mod freedesktop_trash;
mod recovery_record;
pub mod user_dirs;

use fault::SaveFault;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic counter making temp-file names unique within a process without a
/// clock or RNG (both of which are unavailable in some harness contexts).
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Recursively copy a file or directory tree from `tui/src` to `dst`.
///
/// Symlinks are **copied as links**, never dereferenced: without this, a symlink
/// inside a copied directory would cause the target's contents to be duplicated
/// into the destination (data exfiltration when copying an attacker-supplied
/// tree). Uses `symlink_metadata` so the type check itself doesn't follow links.
///
/// A **destination** that is a symlink (at the top or at any level below) is
/// removed and replaced, never written through (T832): `fs::copy` and
/// `create_dir_all` would otherwise follow it, so pasting `notes.txt` over a
/// tree's `notes.txt -> ~/.bashrc` would overwrite the link's target.
///
/// # Errors
///
/// Returns an error if any read, directory creation, or copy fails.
pub fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    let ty = meta.file_type();
    if fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink()) {
        remove_symlink(dst)?;
    }
    if ty.is_symlink() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let target = fs::read_link(src)?;
        return symlink_portable(&target, dst);
    }
    if ty.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst).map(|_| ())
    }
}

/// Remove the symlink `link` itself. On Windows a link to a directory is
/// removed with `remove_dir`, which (like `remove_file` for a file link)
/// removes the link and never its target.
fn remove_symlink(link: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        match fs::remove_file(link) {
            Err(e) => fs::remove_dir(link).map_err(|_| e),
            ok => ok,
        }
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(link)
    }
}

/// Create a symlink at `link` pointing to `target`, on any platform.
#[cfg(unix)]
fn symlink_portable(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Create a symlink at `link` pointing to `target`, on any platform.
#[cfg(windows)]
fn symlink_portable(target: &Path, link: &Path) -> io::Result<()> {
    // Choose the right Windows symlink kind based on the target.
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// Create a symlink at `link` pointing to `target`, on any platform.
#[cfg(not(any(unix, windows)))]
fn symlink_portable(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlinks are not supported on this platform",
    ))
}

/// Move `tui/src` to `dst`, falling back to copy+remove across filesystems.
///
/// # Errors
///
/// Returns an error if the rename and the copy+remove fallback both fail.
pub fn move_path(src: &Path, dst: &Path) -> io::Result<()> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_recursive(src, dst)?;
    remove_path(src)
}

/// Delete a file or directory tree.
///
/// A symlink is removed as a link (never followed), so deleting an entry that is
/// a symlink-to-directory cannot recurse into and destroy the link's target.
/// The type is read with `symlink_metadata` and, because a followed `is_dir()`
/// check would be a TOCTOU window, the decision is made from that single stat.
///
/// # Errors
///
/// Returns an error if the file or directory cannot be removed.
pub fn remove_path(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        fs::remove_file(path)
    } else {
        fs::remove_dir_all(path)
    }
}

/// Resolve `name` within a `PATH`-formatted variable, using Windows `PATHEXT`
/// semantics when `windows` is true. Never consults empty segments (cwd).
fn which_on_path_with(
    name: &str,
    path: &std::ffi::OsStr,
    windows: bool,
    pathext: Option<&str>,
) -> Option<PathBuf> {
    let exts: Vec<String> = if windows {
        pathext
            .unwrap_or(".EXE")
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(path) {
        if dir.as_os_str().is_empty() {
            continue; // an empty PATH entry means the cwd: never search it
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Find `name` on `PATH` (honouring `PATHEXT` on Windows) and return its
/// absolute path. Never consults the current directory, so a repository that
/// ships its own `git.exe` cannot get it run just by being opened (Windows
/// resolves a bare program name against more than `PATH`).
#[must_use]
pub fn which_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let pathext = std::env::var("PATHEXT").ok();
    which_on_path_with(name, &path, cfg!(windows), pathext.as_deref())
}

/// Move a file or directory tree to the OS trash (Recycle Bin / Trash / etc.)
/// instead of deleting it outright (T209). macOS and Windows go through the
/// `trash` crate; Linux and the BSDs use Vix's own freedesktop.org trash. Unlike [`remove_path`], this can
/// be undone by the user through their file manager's trash/recycle view.
///
/// # Errors
///
/// Returns an error if the platform's trash mechanism rejects the move (no
/// trash available, permission denied, …). A path that does not exist is
/// [`io::ErrorKind::NotFound`] on every platform.
pub fn trash_path(path: &Path) -> io::Result<()> {
    // Look before moving anything: trashing a path that is not there is
    // `NotFound` on every platform, not whatever the OS mechanism makes of it
    // (macOS and the fallback reported `Other`). `symlink_metadata`, so a
    // dangling symlink, which is trashed rather than followed, still counts.
    fs::symlink_metadata(path)?;
    // On macOS the crate's default asks Finder through an `osascript` child
    // process; the `NSFileManager` call does the same job without starting one.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut ctx = trash::TrashContext::default();
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx.delete(path).map_err(io::Error::other)
    }
    // Linux and the BSDs: the freedesktop.org trash, written by Vix.
    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    ))]
    {
        freedesktop_trash::trash(path)
    }
    #[cfg(not(any(
        target_os = "macos",
        all(
            unix,
            not(target_os = "macos"),
            not(target_os = "ios"),
            not(target_os = "android")
        )
    )))]
    {
        trash::delete(path).map_err(io::Error::other)
    }
}

/// Atomically write `data` to `path`: write a sibling temp file, flush it to
/// disk, then rename it over the target. A crash or full disk mid-write leaves
/// the original intact rather than a truncated file, and the rename is atomic so
/// readers never observe a half-written file.
///
/// The target is canonicalized first so that when `path` is a symlink the write
/// goes *through* it (preserving an intentional symlink such as a dotfile)
/// rather than replacing the link with a regular file. The temp file is created
/// with `O_EXCL` (`create_new`), so a pre-planted symlink at the temp name
/// causes an error instead of a follow — closing the classic `/tmp`-style
/// temp-file hijack.
///
/// Permissions match a plain write: an existing file keeps its exact mode; a new
/// file gets the process umask default (`0666 & ~umask`), just as `fs::write`
/// would. Being a rename, the atomic path replaces the inode, so when the
/// target has more than one hard link, or its owner or group differs from the
/// new file's (T663), it is skipped and the write is done **in place** instead
/// (keeping the link and owner), after copying the original to the
/// [`recovery_dir`]; a leftover copy marks an interrupted save, see
/// [`pending_recoveries`]. ACLs and xattrs are still not carried over by the
/// rename path.
///
/// The atomic path needs write+execute permission on the *parent directory* (to
/// create the temp and rename it). When only the file itself is writable (a
/// writable file inside a directory you can't write), or the rename is
/// refused, this falls back to a plain in-place write — losing atomicity but
/// preserving the ability to save, as `fs::write` did before.
///
/// Only those cases fall back (T865). A failure to **write or sync the
/// replacement data** into the temp file (a full disk, an I/O error) is
/// returned as it is, with the target untouched: writing the same data in
/// place would fail the same way, after truncating the original. And an
/// in-place write of an existing file goes ahead only once a complete
/// recovery copy of the original has been written, read back and published
/// in [`recovery_dir`]; when no copy can be kept the save fails and the file
/// is left as it was.
///
/// # Errors
///
/// The temp file's write or sync error; or, when the atomic route was not
/// available, the in-place write's error (the recovery copy could not be
/// kept, the file itself is not writable, the disk is full), with the atomic
/// attempt's error in the message.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    refuse_foreign_sticky_symlink(path)?;
    write_with_fallback(path, &mut |w| w.write_all(data), false)
}

/// [`write_atomic`] for a file that must stay inside `root` (T832): an
/// edit an ACP agent proposed, saved later by the user. An agent with its
/// own write access to the workspace could swap the file, or a directory on
/// its way, for a symlink out of it after the containment check, so the
/// check and the write must not be two separate looks at the path.
///
/// The path is resolved (symlinks inside the root are followed, as
/// [`write_atomic`] does; a dangling link is refused) and must land under
/// the canonical `root`. On Unix the write then walks from the root to the
/// target's directory one component at a time with `openat` and
/// `O_NOFOLLOW | O_DIRECTORY`, holding each directory open, so a link
/// swapped in for any of them since the check is refused (`ELOOP` /
/// `ENOTDIR`) rather than followed. In that pinned directory a symlink now
/// at the file's name is refused too; otherwise the temp file is created
/// with `O_CREAT | O_EXCL | O_NOFOLLOW` and `renameat` puts it in place,
/// which replaces a name and never follows one. Modes are kept as
/// [`write_atomic`] keeps them.
///
/// When the atomic route is not available (the directory is not writable,
/// the rename is refused, or a rename would split a hard link or change the
/// owner), the path is checked again and [`write_atomic`]'s in-place
/// fallback writes it: there, as on other platforms, what is left is the
/// window of a few system calls between that check and the write.
///
/// # Errors
///
/// `PermissionDenied` when the path leads out of `root` (at the check or
/// at the write), `InvalidInput` when the name is not a regular file, or
/// the write's own error, as [`write_atomic`].
pub fn write_atomic_within(root: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    let real_root = dunce::canonicalize(root)?;
    let target = resolve_within(&real_root, path)?;
    fault::before_pinned_write();
    #[cfg(unix)]
    {
        match pinned::write(&real_root, &target, path, data)? {
            pinned::Wrote::Yes => Ok(()),
            pinned::Wrote::Unavailable => fallback_within(&real_root, &target, path, data),
        }
    }
    #[cfg(not(unix))]
    {
        fallback_within(&real_root, &target, path, data)
    }
}

/// The path-based write [`write_atomic_within`] falls back to, after
/// checking once more that `path` still resolves to `target`.
fn fallback_within(real_root: &Path, target: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    if resolve_within(real_root, path)? != target {
        return Err(outside_root(path));
    }
    write_atomic(target, data)
}

/// `path` with its symlinks resolved, which must name something strictly
/// inside `real_root` (canonical). A file that does not exist yet is
/// resolved through its parent; a name that exists but cannot be resolved
/// (a dangling link, a loop) is refused, since where a write through it
/// would land cannot be checked.
fn resolve_within(real_root: &Path, path: &Path) -> io::Result<PathBuf> {
    let target = match dunce::canonicalize(path) {
        Ok(real) => real,
        Err(e) => {
            if fs::symlink_metadata(path).is_ok() {
                return Err(outside_root(path));
            }
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(e);
            };
            dunce::canonicalize(parent)?.join(name)
        }
    };
    if target.starts_with(real_root) && target != real_root {
        Ok(target)
    } else {
        Err(outside_root(path))
    }
}

/// The error for a path that leads out of the root it must stay in.
fn outside_root(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{} leads out of the workspace; not writing through it",
            path.display()
        ),
    )
}

/// The Unix half of [`write_atomic_within`]: a write through directory
/// descriptors that never follows a symlink.
#[cfg(unix)]
mod pinned {
    use super::{SaveFault, TMP_SEQ, WRITE_BUFFER_BYTES, fault, outside_root};
    use nix::errno::Errno;
    use nix::fcntl::{AtFlags, OFlag, open, openat, renameat};
    use nix::sys::stat::{Mode, SFlag, fchmod, fstat, fstatat};
    use nix::unistd::{UnlinkatFlags, unlinkat};
    use std::fs;
    use std::io::{self, Write as _};
    use std::os::fd::OwnedFd;
    use std::path::{Component, Path};
    use std::sync::atomic::Ordering;

    /// Whether the pinned write put the file in place.
    pub(super) enum Wrote {
        /// The file is written.
        Yes,
        /// The atomic route is not available here; nothing was changed.
        Unavailable,
    }

    /// A walk error: a symlink where a directory was (`ELOOP`, or
    /// `ENOTDIR` on some systems) is the path leading out; anything else is
    /// the I/O error it is.
    fn walk_error(e: Errno, path: &Path) -> io::Error {
        if matches!(e, Errno::ELOOP | Errno::ENOTDIR) {
            outside_root(path)
        } else {
            e.into()
        }
    }

    /// Write `data` to `target` (canonical, under `real_root`) through
    /// pinned directory descriptors. `path` is the name the caller gave, for
    /// errors.
    pub(super) fn write(
        real_root: &Path,
        target: &Path,
        path: &Path,
        data: &[u8],
    ) -> io::Result<Wrote> {
        let rel = target
            .strip_prefix(real_root)
            .map_err(|_| outside_root(path))?;
        let name = rel.file_name().ok_or_else(|| outside_root(path))?;
        let dir_flags = OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
        let mut dir: OwnedFd =
            open(real_root, dir_flags, Mode::empty()).map_err(|e| walk_error(e, path))?;
        for comp in rel.parent().map(Path::components).into_iter().flatten() {
            let Component::Normal(c) = comp else {
                return Err(outside_root(path));
            };
            dir = openat(&dir, c, dir_flags, Mode::empty()).map_err(|e| walk_error(e, path))?;
        }
        let existing = match fstatat(&dir, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
            Ok(st) => {
                let kind = SFlag::from_bits_truncate(st.st_mode) & SFlag::S_IFMT;
                if kind == SFlag::S_IFLNK {
                    // Resolved to a file a moment ago; a link now was swapped in.
                    return Err(outside_root(path));
                }
                if kind != SFlag::S_IFREG {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("{} is not a regular file", path.display()),
                    ));
                }
                Some(st)
            }
            Err(Errno::ENOENT) => None,
            Err(e) => return Err(e.into()),
        };
        let base = name.to_str().unwrap_or("out");
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = format!(".{base}.vixtmp-{}-{seq}", std::process::id());
        // An existing file's data is never readable by others in the temp:
        // created 0600, its own mode restored below. A new file gets the
        // umask default, like a plain create.
        let mode = if existing.is_some() {
            Mode::S_IRUSR | Mode::S_IWUSR
        } else {
            Mode::from_bits_truncate(0o666)
        };
        let create =
            OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
        let Ok(fd) = openat(&dir, tmp.as_str(), create, mode) else {
            return Ok(Wrote::Unavailable);
        };
        let mut f = fs::File::from(fd);
        let discard = |dir: &OwnedFd| {
            let _ = unlinkat(dir, tmp.as_str(), UnlinkatFlags::NoRemoveDir);
        };
        // T663: a rename would split a hard link or change the owner/group.
        if let (Some(old), Ok(new)) = (existing, fstat(&f))
            && (old.st_nlink > 1 || old.st_uid != new.st_uid || old.st_gid != new.st_gid)
        {
            drop(f);
            discard(&dir);
            return Ok(Wrote::Unavailable);
        }
        let written = {
            let mut buffered = io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, &mut f);
            fault::hit(SaveFault::TempWrite)
                .and_then(|()| buffered.write_all(data))
                .and_then(|()| buffered.flush())
        }
        .and_then(|()| fault::hit(SaveFault::TempSync))
        .and_then(|()| f.sync_all());
        if let Err(e) = written {
            drop(f);
            discard(&dir);
            return Err(e);
        }
        if let Some(old) = existing {
            let _ = fchmod(&f, Mode::from_bits_truncate(old.st_mode));
        }
        drop(f);
        let renamed = fault::hit(SaveFault::Rename)
            .and_then(|()| renameat(&dir, tmp.as_str(), &dir, name).map_err(io::Error::from));
        if renamed.is_err() {
            discard(&dir);
            return Ok(Wrote::Unavailable);
        }
        Ok(Wrote::Yes)
    }
}

/// The shared body of the `write_atomic*` writers: the atomic attempt, and
/// the in-place fallback when (and only when) the atomic route itself was
/// unavailable. `private` narrows a file this call creates to `0600`.
fn write_with_fallback(
    path: &Path,
    fill: &mut dyn FnMut(&mut dyn io::Write) -> io::Result<()>,
    private: bool,
) -> io::Result<()> {
    let existed = path.exists();
    match write_atomic_inner_with(path, fill, private) {
        Ok(()) => Ok(()),
        Err(AtomicFailure::Data(e)) => Err(e),
        Err(AtomicFailure::Unavailable(atomic_err)) => {
            // Fall back to a truncating in-place write, which needs write
            // permission only on the file (not its directory). The original is
            // copied to the recovery directory first (T663), and that copy is
            // required (T865).
            let target = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            write_in_place(
                &target,
                fill,
                CopyPolicy::Required(recovery_dir().as_deref()),
            )
            .map_err(|fallback_err| combine_errors(&atomic_err, &fallback_err))?;
            if private && !existed {
                restrict_to_owner(&target);
            }
            Ok(())
        }
    }
}

/// Why the atomic write-temp-then-rename attempt did not replace the file.
#[derive(Debug)]
enum AtomicFailure {
    /// The atomic route is not available for this file: the temp file could
    /// not be created (an unwritable directory), the rename was refused, or
    /// a rename would change the file's hard links or owner. Writing in
    /// place may still work.
    Unavailable(io::Error),
    /// Writing or syncing the replacement data failed (or the caller's
    /// `fill` did). The target was not touched; this is the save's error.
    Data(io::Error),
}

/// Refuse a save that would follow a symlink another user planted in a
/// shared sticky directory such as `/tmp` (T832): Linux's
/// `fs.protected_symlinks` rule, applied here because the save resolves the
/// path with `canonicalize` (`readlink`, which the kernel rule does not
/// cover) and then writes the resolved target directly. Without it, another
/// user who owns `/tmp/notes` could swap it for `/tmp/notes -> ~/.bashrc`
/// between your open and your save, and the save would replace `~/.bashrc`.
///
/// # Errors
///
/// `PermissionDenied` naming the link. Always `Ok` off Unix.
fn refuse_foreign_sticky_symlink(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        refuse_foreign_sticky_symlink_for(path, nix::unistd::geteuid().as_raw())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Core check for [`refuse_foreign_sticky_symlink`] with an explicit uid `me`
/// so tests can exercise the refusal path deterministically.
#[cfg(unix)]
fn refuse_foreign_sticky_symlink_for(path: &Path, me: u32) -> io::Result<()> {
    if let Some(link) = foreign_sticky_symlink(path, me) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} is another user's symlink in a shared directory; not following it",
                link.display()
            ),
        ));
    }
    Ok(())
}

/// The first symlink on `path` (the path itself, then each ancestor) that
/// user `me` must not follow by the `fs.protected_symlinks` rule: it sits in
/// a sticky, world-writable directory, and neither `me` nor the directory's
/// owner owns it. `None` when every link on the path may be followed.
#[cfg(unix)]
fn foreign_sticky_symlink(path: &Path, me: u32) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt as _;
    /// Sticky bit plus write-for-others: a shared directory like `/tmp`.
    const STICKY_SHARED: u32 = 0o1002;
    let abs = std::path::absolute(path).ok()?;
    abs.ancestors()
        .find(|p| {
            let (Ok(link), Some(parent)) = (fs::symlink_metadata(p), p.parent()) else {
                return false;
            };
            link.file_type().is_symlink()
                && fs::metadata(parent).is_ok_and(|dir| {
                    dir.mode() & STICKY_SHARED == STICKY_SHARED
                        && link.uid() != me
                        && link.uid() != dir.uid()
                })
        })
        .map(Path::to_path_buf)
}

/// Marker error: renaming a temp file over the target would change its
/// identity (hard-link count or owner), so the caller must write in place.
#[derive(Debug)]
struct RenameWouldChangeIdentity;

impl std::fmt::Display for RenameWouldChangeIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an atomic rename would change the file's hard links or owner")
    }
}

impl std::error::Error for RenameWouldChangeIdentity {}

/// Whether a rename of `tmp` (just created by this process) over `target`
/// would split a hard link or change the owner or group. Always `false` on
/// non-Unix platforms and for a target that does not exist yet.
#[cfg(unix)]
fn rename_would_change_identity(target: &Path, tmp: &fs::File) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let (Ok(old), Ok(new)) = (fs::metadata(target), tmp.metadata()) else {
        return false;
    };
    old.nlink() > 1 || old.uid() != new.uid() || old.gid() != new.gid()
}

/// Non-Unix stub: there is no inode/owner model to preserve, so the atomic
/// rename is always acceptable.
#[cfg(not(unix))]
fn rename_would_change_identity(_target: &Path, _tmp: &fs::File) -> bool {
    false
}

/// Vix's state directory: `$XDG_STATE_HOME/vix`, else `~/.local/state/vix`.
/// `None` when no home directory is known. With the `isolated-user-dirs`
/// feature (tests only) it is under the per-process stand-in home instead,
/// so a test never writes to the real one.
#[must_use]
pub fn state_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "isolated-user-dirs"))]
    {
        Some(user_dirs::isolated_root().join("state").join("vix"))
    }
    #[cfg(not(any(test, feature = "isolated-user-dirs")))]
    {
        let base = std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| PathBuf::from(h).join(".local").join("state"))
            })?;
        Some(base.join("vix"))
    }
}

/// The directory holding pre-save copies of files that were written in place:
/// `recovery` under [`state_dir`] (`$XDG_STATE_HOME/vix/recovery`, else
/// `~/.local/state/vix/recovery`). `None` when no home directory is known.
#[must_use]
pub fn recovery_dir() -> Option<PathBuf> {
    state_dir().map(|d| d.join("recovery"))
}

/// Write `data` over `target` in place, first copying the existing contents to
/// `recovery` (when given and the target exists).
///
/// With `Some(dir)` the copy is required (T865): it is written, synced, read
/// back and checked, and only then published as a `*.vixrecover` record and
/// the target truncated. If no complete copy can be kept the target is not
/// touched and the error is returned. If the in-place write then fails, the
/// original bytes are written back; if even that fails, the record stays for
/// [`pending_recoveries`]. The record is deleted once the new data is synced.
/// `None` writes with no copy at all (what [`Recovery::restore`] does: the
/// copy it restores from is the safety net).
///
/// # Errors
///
/// The recovery copy's error (the target unchanged), or the in-place write's.
pub fn write_in_place_with_recovery(
    target: &Path,
    data: &[u8],
    recovery: Option<&Path>,
) -> io::Result<()> {
    let policy = recovery.map_or(CopyPolicy::Skip, |dir| CopyPolicy::Required(Some(dir)));
    write_in_place(target, &mut |w| w.write_all(data), policy)
}

/// Whether an in-place write keeps a recovery copy of the original.
#[derive(Debug, Clone, Copy)]
enum CopyPolicy<'a> {
    /// An existing target must be copied to this directory first; `None`
    /// (no directory is known) fails the write of an existing file.
    Required(Option<&'a Path>),
    /// Write with no copy.
    Skip,
}

/// Write the bytes `fill` produces over `target` in place, after a copy of
/// the original as `policy` asks (see [`write_in_place_with_recovery`]).
fn write_in_place(
    target: &Path,
    fill: &mut dyn FnMut(&mut dyn io::Write) -> io::Result<()>,
    policy: CopyPolicy<'_>,
) -> io::Result<()> {
    use std::io::{Seek as _, Write as _};
    let existed = fs::metadata(target).is_ok_and(|m| m.is_file());
    // Open (without truncating) before taking the copy, so a target we cannot
    // write leaves no copy behind.
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(target)?;
    let saved = match policy {
        CopyPolicy::Required(dir) if existed => {
            let kept = dir
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "no recovery directory is known")
                })
                .and_then(|dir| {
                    let original = fs::read(target)?;
                    let record = publish_recovery_record(target, &original, dir)?;
                    Ok((original, record))
                })
                .map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!(
                            "could not keep a recovery copy before writing in place, \
                             so the file was left unchanged: {e}"
                        ),
                    )
                })?;
            Some(kept)
        }
        CopyPolicy::Required(_) | CopyPolicy::Skip => None,
    };
    let written = f
        .set_len(0)
        .and_then(|()| fault::hit(SaveFault::InPlaceWrite))
        .and_then(|()| {
            let mut buffered = io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, &mut f);
            fill(&mut buffered).and_then(|()| buffered.flush())
        })
        .and_then(|()| f.sync_all());
    match (written, saved) {
        (Ok(()), saved) => {
            if let Some((_, record)) = saved {
                let _ = fs::remove_file(record);
            }
            Ok(())
        }
        (Err(e), None) => Err(e),
        (Err(e), Some((original, record))) => {
            // Put the original back; the record is the fallback if that fails too.
            let rolled_back = f
                .set_len(0)
                .and_then(|()| f.seek(io::SeekFrom::Start(0)).map(drop))
                .and_then(|()| fault::hit(SaveFault::InPlaceWrite))
                .and_then(|()| f.write_all(&original))
                .and_then(|()| f.sync_all());
            if rolled_back.is_ok() {
                let _ = fs::remove_file(record);
                Err(io::Error::new(
                    e.kind(),
                    format!("{e} (the file was put back as it was)"),
                ))
            } else {
                Err(io::Error::new(
                    e.kind(),
                    format!(
                        "{e} (the file's previous contents are kept in {})",
                        record.display()
                    ),
                ))
            }
        }
    }
}

/// Create the recovery directory `dir` (owner-only on Unix) if needed.
fn create_recovery_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Write a pre-save copy of `target` (whose bytes are `original`) into the
/// recovery directory `dir`, so an interrupted in-place save can be repaired
/// on the next launch, and return the published record's path.
///
/// The framed record (see `recovery_record`) goes first to a
/// `*.vixrecover-partial` file (`0600`, `create_new`), is synced, read back
/// and decoded, and must give back exactly this path and these bytes; only
/// then is it renamed to its `*.vixrecover` name and the directory synced.
/// So a record under the final name is always complete: a crash part-way
/// leaves only a `-partial` file, which is never offered. The name carries
/// the process id and a sequence number, so concurrent saves cannot collide.
fn publish_recovery_record(target: &Path, original: &[u8], dir: &Path) -> io::Result<PathBuf> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    publish_recovery_record_seq(target, original, dir, seq)
}

/// Core of [`publish_recovery_record`] with an explicit sequence number.
fn publish_recovery_record_seq(
    target: &Path,
    original: &[u8],
    dir: &Path,
    seq: u64,
) -> io::Result<PathBuf> {
    use std::io::Write as _;
    fault::hit(SaveFault::Backup)?;
    let absolute = std::path::absolute(target)?;
    let (kind, path_bytes) = recovery_record::native_path_field(&absolute).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the file's path cannot be recorded",
        )
    })?;
    create_recovery_dir(dir)?;
    // The name is only for people browsing the directory: the path is inside.
    let base: String = target
        .file_name()
        .map_or_default(|n| n.to_string_lossy())
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let stem = format!("{}-{seq}-{base}", std::process::id());
    let partial = dir.join(format!("{stem}.vixrecover-partial"));
    let published = dir.join(format!("{stem}.vixrecover"));
    let bytes = recovery_record::encode(kind, &path_bytes, original);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let written = opts.open(&partial).and_then(|mut f| {
        f.write_all(&bytes)?;
        f.sync_all()
    });
    let checked = written.and_then(|()| {
        let back = fs::read(&partial)?;
        let intact = recovery_record::decode(&back)
            .is_some_and(|r| r.kind == kind && r.path == path_bytes && r.data == original);
        if intact {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the recovery copy did not read back intact",
            ))
        }
    });
    let published_ok = checked.and_then(|()| {
        if fs::symlink_metadata(&published).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a recovery copy of that name already exists",
            ));
        }
        fs::rename(&partial, &published)
    });
    if let Err(e) = published_ok {
        let _ = fs::remove_file(&partial);
        return Err(e);
    }
    sync_dir(dir);
    Ok(published)
}

/// Best effort: flush a directory's entries to disk, so a rename in it
/// survives a crash. A no-op where directories cannot be opened.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// A leftover copy of a file whose in-place save was interrupted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    /// The recovery copy on disk.
    pub copy: PathBuf,
    /// The file that was being saved. When the record cannot establish it
    /// exactly (see [`RecoveryRecord::original`]) this is only the best
    /// reading of what it recorded, and [`Recovery::restore`] refuses.
    pub original: PathBuf,
}

/// The layout of a recovery record on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecoveryFormat {
    /// Before T865: a magic line, the path as text and a newline, then the
    /// bytes. A newline or non-UTF-8 byte in the path makes it ambiguous.
    Legacy,
    /// T865's version 2: the native path and the bytes, each framed by its
    /// length, then an end marker.
    Framed,
}

/// The decoded contents of a recovery record.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecoveryRecord {
    /// The record's layout.
    pub format: RecoveryFormat,
    /// The file the copy belongs to, when the record establishes it exactly:
    /// always for a framed record of this platform; for a legacy one only
    /// when its path passes the checks in the spec ("Interrupted saves").
    /// `None` means the destination must be chosen by the person
    /// ([`Recovery::restore_to`]).
    pub original: Option<PathBuf>,
    /// The recorded path for people to read (lossy where it must be).
    pub recorded: String,
    /// The file's bytes from before the save.
    pub contents: Vec<u8>,
}

/// Decode the record at `copy` from its bytes `raw`. `None` for anything
/// that is neither a complete framed record nor a legacy one.
fn decode_record(copy: &Path, raw: &[u8]) -> Option<RecoveryRecord> {
    if raw.starts_with(recovery_record::FRAMED_MAGIC) {
        let framed = recovery_record::decode(raw)?;
        let original =
            recovery_record::native_path(framed.kind, &framed.path).filter(|p| p.is_absolute());
        return Some(RecoveryRecord {
            format: RecoveryFormat::Framed,
            original,
            recorded: recovery_record::display_path(framed.kind, &framed.path),
            contents: framed.data,
        });
    }
    let (recorded, contents) = recovery_record::decode_legacy(raw)?;
    Some(RecoveryRecord {
        format: RecoveryFormat::Legacy,
        original: recovery_record::legacy_identity(copy, &recorded),
        recorded,
        contents,
    })
}

impl Recovery {
    /// Read and decode the record.
    ///
    /// # Errors
    ///
    /// The read error, or `InvalidData` for a malformed or incomplete record.
    pub fn read(&self) -> io::Result<RecoveryRecord> {
        let raw = fs::read(&self.copy)?;
        decode_record(&self.copy, &raw)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed recovery copy"))
    }

    /// The saved pre-save contents.
    ///
    /// # Errors
    ///
    /// Returns an error if the copy cannot be read or is malformed.
    pub fn contents(&self) -> io::Result<Vec<u8>> {
        self.read().map(|r| r.contents)
    }

    /// Restore: write the saved contents back over the original and delete the
    /// copy. Refused when the record does not establish its file exactly
    /// (T865): use [`Recovery::restore_to`] with a destination the person chose.
    ///
    /// # Errors
    ///
    /// `InvalidData` when the original is not established; otherwise an error
    /// if the copy cannot be read or the original written.
    pub fn restore(&self) -> io::Result<()> {
        let record = self.read()?;
        let original = record.original.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "the recovery copy cannot establish which file it belongs to \
                     (it records {}); choose where to restore it",
                    record.recorded
                ),
            )
        })?;
        write_in_place_with_recovery(&original, &record.contents, None)?;
        fs::remove_file(&self.copy)
    }

    /// Restore the saved contents to `dest` (a destination the person chose,
    /// written with [`write_atomic`]) and delete the copy.
    ///
    /// # Errors
    ///
    /// Returns an error if the copy cannot be read or `dest` written.
    pub fn restore_to(&self, dest: &Path) -> io::Result<()> {
        let record = self.read()?;
        write_atomic(dest, &record.contents)?;
        fs::remove_file(&self.copy)
    }

    /// Discard: delete the copy and keep the file as it is on disk.
    ///
    /// # Errors
    ///
    /// Returns an error if the copy cannot be deleted.
    pub fn discard(&self) -> io::Result<()> {
        fs::remove_file(&self.copy)
    }
}

/// Leftover recovery copies in `dir`, ordered by file name. Unreadable or
/// malformed entries are skipped, and so are incomplete ones: a framed record
/// that does not decode in full, and a `*.vixrecover-partial` file that was
/// never published.
#[must_use]
pub fn pending_recoveries(dir: &Path) -> Vec<Recovery> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Recovery> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "vixrecover"))
        .filter_map(|copy| {
            let raw = fs::read(&copy).ok()?;
            let record = decode_record(&copy, &raw)?;
            let original = record
                .original
                .unwrap_or_else(|| PathBuf::from(record.recorded));
            Some(Recovery { copy, original })
        })
        .collect();
    out.sort_by(|a, b| a.copy.cmp(&b.copy));
    out
}

/// Both `write_atomic`'s attempts failed (T535, Run H): report the
/// **fallback's** own error, not the earlier atomic attempt's — the atomic
/// error is almost always the parent-directory permission issue the fallback
/// exists specifically to route around, so leading with it points the user at
/// a stale, misleading cause (e.g. "permission denied creating temp file"
/// when the real, final reason is "disk full"). The atomic error is kept in
/// the message too, not discarded outright, in case it's still relevant.
fn combine_errors(atomic_err: &io::Error, fallback_err: &io::Error) -> io::Error {
    io::Error::new(
        fallback_err.kind(),
        format!("{fallback_err} (atomic write also failed: {atomic_err})"),
    )
}

/// Same as [`write_atomic`], but a **newly created** file is always 0600
/// (owner-only) regardless of umask, rather than the process default — for
/// persisted files whose content is inherently sensitive (T133), e.g.
/// `vix-undo-store`'s per-file undo histories (a full edit history can
/// carry text that no longer appears in the current buffer at all). An
/// *existing* file's own permissions are still preserved untouched, exactly
/// like [`write_atomic`] — this only changes the very first write.
///
/// # Errors
///
/// Returns an error only if both the atomic write and the in-place fallback
/// fail (e.g. the file itself is not writable, or the disk is full).
pub fn write_atomic_private(path: &Path, data: &[u8]) -> io::Result<()> {
    refuse_foreign_sticky_symlink(path)?;
    write_with_fallback(path, &mut |w| w.write_all(data), true)
}

/// [`write_atomic_private`] for data too large to hold in one buffer:
/// `fill` writes the file's bytes, in as many pieces as it likes, into a
/// buffered writer on the temp file (T859: a hot-exit backup of a 64 MiB
/// buffer is streamed from its rope instead of copied first). The same
/// guarantees hold: the temp is created `O_EXCL`, a new file is `0600`, the
/// rename is atomic, and the in-place fallback (which calls `fill` again)
/// is used only when the atomic route was unavailable.
///
/// An error `fill` returns aborts the write: the temp file is removed, the
/// target is left untouched and that error is returned, without trying the
/// in-place fallback. A caller cancels a superseded write this way.
///
/// # Errors
///
/// The error `fill` returned, or as [`write_atomic_private`].
pub fn write_atomic_private_with<F>(path: &Path, mut fill: F) -> io::Result<()>
where
    F: FnMut(&mut dyn io::Write) -> io::Result<()>,
{
    refuse_foreign_sticky_symlink(path)?;
    write_with_fallback(path, &mut fill, true)
}

/// Buffer size for the streamed writes of [`write_atomic_private_with`].
const WRITE_BUFFER_BYTES: usize = 64 * 1024;

/// Best-effort: narrow `path` to owner-only (0600) on Unix, no-op elsewhere
/// and no-op on any error (the file still exists and still holds whatever
/// permissions creation gave it; failing to tighten them further is not
/// worth surfacing to a caller that just wants "as private as we could
/// manage"). For a file `confy` or another writer already created at the
/// process's default (umask) mode — narrowing it after the fact is the only
/// hook available, since neither exposes a way to choose the mode at
/// creation time.
pub fn restrict_to_owner(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path; // no equivalent notion of "owner-only" to apply here
    }
}

/// The atomic write-temp-then-rename path, with the bytes produced by `fill`
/// into a buffered writer on the temp file. Its failure says whether the
/// atomic route was unavailable (the caller may write in place) or the data
/// could not be written ([`AtomicFailure`]). `force_private_for_new` is what
/// tells [`write_atomic`] and [`write_atomic_private`] apart for a file that
/// doesn't exist yet.
fn write_atomic_inner_with(
    path: &Path,
    fill: &mut dyn FnMut(&mut dyn io::Write) -> io::Result<()>,
    force_private_for_new: bool,
) -> Result<(), AtomicFailure> {
    use std::io::Write as _;

    let target = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let base = target.file_name().and_then(|s| s.to_str()).unwrap_or("out");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{base}.vixtmp-{}-{seq}", std::process::id()));

    // An existing file's mode is known up front so the temp can be created with
    // it (no window where private content is world-readable); a new file is
    // created at the process default so umask is respected exactly like a plain
    // create — creating at a fixed 0600 would make every new file owner-only,
    // unless the caller specifically asked for that via `force_private_for_new`.
    let existing = fs::metadata(&target).ok().map(|m| m.permissions());
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if existing.is_some() || force_private_for_new {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    // No mode bits to set elsewhere: the new file gets the directory's ACL.
    #[cfg(not(unix))]
    let _ = force_private_for_new;
    let mut f = opts.open(&tmp).map_err(AtomicFailure::Unavailable)?;

    // T663: a rename would split a hard link or change the owner/group; decline
    // so the caller writes in place (after taking a recovery copy) instead.
    if rename_would_change_identity(&target, &f) {
        drop(f);
        let _ = fs::remove_file(&tmp);
        return Err(AtomicFailure::Unavailable(io::Error::other(
            RenameWouldChangeIdentity,
        )));
    }

    // T865: the data itself failing to reach the disk is the save's error,
    // never a reason to try again by truncating the original.
    let write_result = {
        let mut buffered = io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, &mut f);
        fault::hit(SaveFault::TempWrite)
            .and_then(|()| fill(&mut buffered))
            .and_then(|()| buffered.flush())
    }
    .and_then(|()| fault::hit(SaveFault::TempSync))
    .and_then(|()| f.sync_all());
    if let Err(e) = write_result {
        drop(f);
        let _ = fs::remove_file(&tmp);
        return Err(AtomicFailure::Data(e));
    }

    // Restore the existing file's exact permission bits (the 0600 temp above may
    // have been narrower than the original, e.g. a group-writable file).
    if let Some(perms) = existing {
        let _ = f.set_permissions(perms);
    }
    drop(f);

    if let Err(e) = fault::hit(SaveFault::Rename).and_then(|()| fs::rename(&tmp, &target)) {
        let _ = fs::remove_file(&tmp);
        return Err(AtomicFailure::Unavailable(e));
    }
    Ok(())
}

/// Write `data` to a freshly created file in the OS temp directory (in a test
/// build with `isolated-user-dirs`, [`user_dirs::temp_dir`]) and return its
/// path. The file is created with `O_EXCL` (and 0600 on Unix), so if the
/// name is already present — e.g. a symlink a local attacker planted to redirect
/// the write to a victim file — creation fails and the next name is tried rather
/// than the link being followed. The caller owns the returned path and should
/// delete it when finished.
///
/// # Errors
///
/// Returns an error if no name could be created (after several attempts) or the
/// write fails.
pub fn write_private_temp(prefix: &str, data: &[u8]) -> io::Result<PathBuf> {
    write_private_temp_in(&user_dirs::temp_dir(), prefix, data, 16, || {
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    })
}

/// A [`write_private_temp`] file that deletes itself: on
/// [`PrivateTempFile::remove`], or when the last owner drops it. Hold it for
/// as long as something reads the file (a child process given its path), so
/// the file goes away when that ends, fails, or is cancelled.
#[derive(Debug)]
pub struct PrivateTempFile {
    /// The file's path.
    path: PathBuf,
    /// Set once the file has been removed, so it is removed at most once.
    removed: std::sync::atomic::AtomicBool,
}

impl PrivateTempFile {
    /// Write `data` to a new private temp file, as [`write_private_temp`] does.
    ///
    /// # Errors
    ///
    /// As [`write_private_temp`].
    pub fn create(prefix: &str, data: &[u8]) -> io::Result<Self> {
        write_private_temp(prefix, data).map(|path| Self {
            path,
            removed: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// The file's path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Delete the file now. Only the first call (or the drop, if none came
    /// first) deletes; a file already gone is not an error.
    pub fn remove(&self) {
        if !self.removed.swap(true, Ordering::SeqCst) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Drop for PrivateTempFile {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Core of [`write_private_temp`] with explicit directory, retry budget, and
/// sequence generator.
fn write_private_temp_in(
    dir: &Path,
    prefix: &str,
    data: &[u8],
    tries: usize,
    mut next_seq: impl FnMut() -> u64,
) -> io::Result<PathBuf> {
    use std::io::Write as _;
    let mut last_err = None;
    for _ in 0..tries {
        let seq = next_seq();
        let path = dir.join(format!("{prefix}-{}-{seq}.tmp", std::process::id()));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut f) => {
                f.write_all(data)?;
                f.sync_all()?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                last_err = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err
        .unwrap_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "temp name unavailable")))
}

/// `a + b`, or the declared `fallback` when the sum does not fit. The
/// fallback is a parameter so each call site names (and cites) its
/// declaration; written inline, `checked_add(..).unwrap_or(u64::MAX)` is
/// rewritten by Clippy to `saturating_add`, which the checked-arithmetic spec
/// forbids (RCA-INT-4).
fn add_or(a: u64, b: u64, fallback: u64) -> u64 {
    a.checked_add(b).unwrap_or(fallback)
}

/// A name in `dir` derived from `original` that doesn't yet exist, appending
/// " copy", " copy 2", … before the extension. Used for same-directory copies.
///
/// Returns `None` only if every one of the four billion numbered names is
/// taken: no existing name is ever handed back.
#[must_use]
pub fn unique_copy_name(dir: &Path, original: &Path) -> Option<PathBuf> {
    let stem = original
        .file_stem()
        .map_or_default(|s| s.to_string_lossy().into_owned());
    let ext = original
        .extension()
        .map(|e| e.to_string_lossy().into_owned());

    let named = |suffix: &str| match &ext {
        Some(e) => dir.join(format!("{stem}{suffix}.{e}")),
        None => dir.join(format!("{stem}{suffix}")),
    };
    // " copy", " copy 2", " copy 3", ...: the first that is free.
    (1_u32..=u32::MAX)
        .map(|n| {
            if n == 1 {
                named(" copy")
            } else {
                named(&format!(" copy {n}"))
            }
        })
        .find(|candidate| !candidate.exists())
}

/// Whether `path` exists but this user can't write it (T572). The metadata
/// flag covers Windows' read-only attribute and mode `r--`; opening for append
/// (which never changes the file) catches a root-owned `rw-r--r--` file
/// under a normal user.
#[must_use]
pub fn is_unwritable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(m) if m.is_file() => {
            m.permissions().readonly() || fs::OpenOptions::new().append(true).open(path).is_err()
        }
        _ => false,
    }
}

/// A list of path globs, such as the `read_only_paths` and `ephemeral_paths`
/// settings (T662). `~/` at the start of a pattern means the home directory
/// (`HOME`, else `USERPROFILE`), `**` spans directories, and an invalid pattern
/// is skipped rather than failing the whole list.
#[derive(Debug, Clone, Default)]
pub struct PathPatterns(globset::GlobSet);

/// Pick `$HOME`, falling back to `$USERPROFILE`.
fn home_dir_from(
    home: Option<std::ffi::OsString>,
    userprofile: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    home.or(userprofile).map(PathBuf::from)
}

impl PathPatterns {
    /// Compile `patterns`.
    #[must_use]
    pub fn new<S: AsRef<str>>(patterns: &[S]) -> Self {
        let home = home_dir_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"));
        let mut set = globset::GlobSetBuilder::new();
        for pattern in patterns {
            let pattern = pattern.as_ref();
            let expanded = match (pattern.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => format!("{}/{rest}", home.to_string_lossy()),
                _ => pattern.to_string(),
            };
            if let Ok(glob) = globset::GlobBuilder::new(&expanded)
                .literal_separator(true)
                .build()
            {
                set.add(glob);
            }
        }
        Self(set.build().unwrap_or_default())
    }

    /// Whether `path` matches any pattern.
    #[must_use]
    pub fn matches(&self, path: &Path) -> bool {
        self.0.is_match(path)
    }
}

/// Largest file [`read_text_guarded`] reads into a text buffer by default.
pub const MAX_TEXT_BYTES: u64 = 50 * 1024 * 1024;

/// The most [`read_text_guarded`] will ever read into memory, even when the user
/// confirms opening a file above their `large_file_mb` limit (T571).
pub const HARD_MAX_TEXT_BYTES: u64 = 1024 * 1024 * 1024;

/// Why [`read_text_guarded`] refused a file (T571). Carried inside an
/// [`io::Error`] of kind `InvalidData`; recover it with
/// [`TextReadError::from_io`] to pick a translated message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextReadError {
    /// A FIFO, socket, device, or directory: reading it could block forever.
    NotRegular,
    /// Larger than the byte limit.
    TooLarge,
    /// Contains NUL bytes: binary, not text.
    Binary,
}

impl std::fmt::Display for TextReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotRegular => "not a regular file",
            Self::TooLarge => "file is too large to open as text",
            Self::Binary => "binary file",
        })
    }
}

impl std::error::Error for TextReadError {}

impl TextReadError {
    /// The refusal inside `e`, if `e` came from [`read_text_guarded`].
    #[must_use]
    pub fn from_io(e: &io::Error) -> Option<Self> {
        e.get_ref()?.downcast_ref::<Self>().copied()
    }
}

/// A text file read by [`read_text_guarded`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextFile {
    /// The decoded text.
    pub text: String,
    /// The file couldn't be decoded losslessly in any encoding (T661) and was
    /// decoded as UTF-8 with replacements, so the caller should open it
    /// read-only rather than corrupt it on save.
    pub lossy: bool,
    /// The encoding and BOM it was read in, to write it back the same way
    /// (T661). UTF-8 when `lossy`.
    pub encoding: vix_encoding::TextEncoding,
}

/// Read a text file, refusing anything that would hang, exhaust memory, or
/// isn't text (T571). The encoding comes from [`vix_encoding::detect`]: a BOM,
/// then UTF-8, then a lossless legacy guess (T661). A UTF-16 BOM skips the
/// NUL-byte binary check, since UTF-16 text is full of NULs. Text no encoding
/// decodes losslessly is decoded as UTF-8 with replacements, with
/// [`TextFile::lossy`] set.
///
/// # Errors
///
/// An `InvalidData` error wrapping a [`TextReadError`] for a non-regular,
/// oversized, or binary file; otherwise the underlying I/O error.
pub fn read_text_guarded(path: &Path, max_bytes: u64) -> io::Result<TextFile> {
    use io::Read as _;
    let refuse = |why| io::Error::new(io::ErrorKind::InvalidData, why);
    // `metadata` follows symlinks, so a link to a regular file is fine.
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(refuse(TextReadError::NotRegular));
    }
    if meta.len() > max_bytes {
        return Err(refuse(TextReadError::TooLarge));
    }
    // Sized from the stat, so the read is one allocation: `Take` hides the
    // file's size from `read_to_end`, which otherwise grows the buffer by
    // doubling (a 100 MB file cost ~264 MB of allocations, T749). One spare
    // byte lets the read see EOF without growing.
    let capacity = meta
        .len()
        .checked_add(1)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0); // FOPS-F2: the capacity is only a hint
    let mut bytes = Vec::with_capacity(capacity);
    // `take` bounds the read even if the file grows after the stat.
    fs::File::open(path)?
        .take(add_or(max_bytes, 1, u64::MAX)) // FOPS-F3
        .read_to_end(&mut bytes)?;
    decode_text(bytes, max_bytes)
}

/// What [`stream_text_guarded`] produced.
#[derive(Debug)]
pub enum TextStream {
    /// The file was UTF-8 without a byte order mark — the common case — and
    /// its whole text went to the sink, in order, in chunks. Not lossy.
    Streamed,
    /// The file needed decoding (a BOM, another encoding, or invalid UTF-8):
    /// whatever the sink received is to be discarded, and this is the file,
    /// exactly as [`read_text_guarded`] returns it.
    Whole(TextFile),
}

/// [`read_text_guarded`] without holding the whole file in memory: UTF-8
/// text is handed to `sink` a block at a time as it is read, so a caller
/// building its own structure (an editor's rope) never needs a second,
/// file-sized copy. Opening a 100 MB file then peaks at the size of the
/// buffer it builds instead of that plus 100 MB (T749). The same guards
/// apply: a non-regular, oversized, or binary file is refused, the binary
/// check looks at the same first 8 KiB, and any file that is not plain UTF-8
/// is read again through [`read_text_guarded`] and returned whole.
///
/// # Errors
///
/// As [`read_text_guarded`].
pub fn stream_text_guarded(
    path: &Path,
    max_bytes: u64,
    sink: &mut dyn FnMut(&str),
) -> io::Result<TextStream> {
    use io::Read as _;
    let refuse = |why| io::Error::new(io::ErrorKind::InvalidData, why);
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(refuse(TextReadError::NotRegular));
    }
    if meta.len() > max_bytes {
        return Err(refuse(TextReadError::TooLarge));
    }
    let whole = || read_text_guarded(path, max_bytes).map(TextStream::Whole);
    // `take(max + 1)`: one byte over the cap lets us detect a file that grew
    // after the metadata check without ever reading unbounded data.
    let file = fs::File::open(path)?.take(add_or(max_bytes, 1, u64::MAX)); // FOPS-F3
    stream_reader(file, max_bytes, sink, whole)
}

/// Inner streaming loop of [`stream_text_guarded`], generic over the reader.
fn stream_reader(
    mut file: impl io::Read,
    max_bytes: u64,
    sink: &mut dyn FnMut(&str),
    whole: impl FnOnce() -> io::Result<TextStream>,
) -> io::Result<TextStream> {
    // Read granularity. A multi-byte character can straddle a block boundary;
    // the trailing partial bytes are carried to the front of the next block.
    const BLOCK: usize = 64 * 1024;
    let refuse = |why| io::Error::new(io::ErrorKind::InvalidData, why);
    let mut buf = vec![0u8; BLOCK];
    // Bytes of a character split across two blocks, kept at the front.
    let mut carry = 0;
    let mut total: u64 = 0;
    let mut first = true;
    loop {
        // Fill the block (a read may return less than asked).
        let mut filled = carry;
        while let Some(room) = buf.get_mut(filled..).filter(|room| !room.is_empty()) {
            match file.read(room) {
                Ok(0) => break,
                // A read never returns more than the room it was given.
                Ok(n) => {
                    #[expect(
                        clippy::arithmetic_side_effects,
                        reason = "RCA-EXC-2: a read returns at most the room it was given, so filled + n is at most buf.len()"
                    )]
                    let next = filled + n;
                    filled = next;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: filled starts at carry and only grows"
        )]
        let read = filled - carry;
        // A total that does not fit `u64` is over any cap: the file is refused.
        total = u64::try_from(read)
            .ok()
            .and_then(|n| total.checked_add(n))
            .ok_or_else(|| refuse(TextReadError::TooLarge))?;
        if total > max_bytes {
            return Err(refuse(TextReadError::TooLarge));
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "RCA-EXC-2: the fill loop stops at buf.len(), so filled is at most buf.len()"
        )]
        let block = &buf[..filled];
        if first {
            first = false;
            if vix_encoding::sniff_bom(block).is_some() || block.iter().take(8192).any(|&b| b == 0)
            {
                return whole();
            }
        }
        let valid = match std::str::from_utf8(block) {
            Ok(text) => {
                sink(text);
                block.len()
            }
            // Invalid UTF-8: decode the whole file the usual way.
            Err(e) if e.error_len().is_some() => return whole(),
            // A character cut off by the block's end: keep its bytes.
            Err(e) => {
                let valid = e.valid_up_to();
                #[expect(
                    clippy::indexing_slicing,
                    reason = "RCA-EXC-2: valid_up_to is at most the block length"
                )]
                if let Ok(text) = std::str::from_utf8(&block[..valid]) {
                    sink(text);
                }
                valid
            }
        };
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: valid is a prefix length of the block, so at most filled"
        )]
        let left_over = filled - valid;
        carry = left_over;
        if read == 0 {
            // End of file: a character still cut off is invalid UTF-8.
            return if carry == 0 {
                Ok(TextStream::Streamed)
            } else {
                whole()
            };
        }
        // `valid <= filled <= buf.len()` (see above), so the range is in bounds.
        buf.copy_within(valid..filled, 0);
    }
}

/// The decoding half of [`read_text_guarded`], for bytes read some other way
/// (a remote authority reads them over SSH, T712): refuse more than
/// `max_bytes` or binary content, detect the encoding, and decode.
///
/// # Errors
///
/// An `InvalidData` error wrapping [`TextReadError::TooLarge`] or
/// [`TextReadError::Binary`].
pub fn decode_text(mut bytes: Vec<u8>, max_bytes: u64) -> io::Result<TextFile> {
    let refuse = |why| io::Error::new(io::ErrorKind::InvalidData, why);
    if u64::try_from(bytes.len()).map_or(true, |len| len > max_bytes) {
        return Err(refuse(TextReadError::TooLarge));
    }
    let bom = vix_encoding::sniff_bom(&bytes);
    if bom.is_none() && bytes.iter().take(8192).any(|&b| b == 0) {
        return Err(refuse(TextReadError::Binary));
    }
    let utf8 = vix_encoding::TextEncoding::UTF8;
    if bom.is_none() {
        // The common case, without copying the text.
        match String::from_utf8(bytes) {
            Ok(text) => {
                return Ok(TextFile {
                    text,
                    lossy: false,
                    encoding: utf8,
                });
            }
            Err(e) => bytes = e.into_bytes(),
        }
    }
    let file = match vix_encoding::detect(&bytes) {
        Some((text, encoding)) => TextFile {
            text,
            lossy: false,
            encoding,
        },
        None => TextFile {
            text: match bom {
                Some(enc) => vix_encoding::decode_lossy(&bytes, enc).0,
                None => String::from_utf8_lossy(&bytes).into_owned(),
            },
            lossy: true,
            encoding: utf8,
        },
    };
    // A UTF-16 BOM skipped the NUL check on the raw bytes; a binary file that
    // merely starts with FF FE still has NULs once decoded.
    if file.text.chars().take(4096).any(|c| c == '\0') {
        return Err(refuse(TextReadError::Binary));
    }
    Ok(file)
}

/// Atomically replace a text file's contents with `text`, in the encoding and
/// BOM the file already has (T661), for writes that bypass an editor tab
/// (replace across files). A file that doesn't exist yet is written as UTF-8.
///
/// # Errors
///
/// `InvalidData` when the existing file only decodes lossily (writing would
/// corrupt it) or `text` has a character its encoding can't hold (with the
/// [`vix_encoding::Unmappable`] inside); otherwise the read or write error.
pub fn write_text_in_file_encoding(path: &Path, text: &str) -> io::Result<()> {
    let bytes = encode_like(read_text_guarded(path, HARD_MAX_TEXT_BYTES), text)?;
    write_atomic(path, &bytes)
}

/// The bytes [`write_text_in_file_encoding`] writes: `text` encoded the way
/// `existing` (the guarded read of the file about to be replaced) was, UTF-8
/// when it was not found. Shared with remote authorities (T712).
///
/// # Errors
///
/// `InvalidData` when `existing` was lossy or `text` can't be encoded;
/// `existing`'s own error unless it is `NotFound`.
pub fn encode_like(existing: io::Result<TextFile>, text: &str) -> io::Result<Vec<u8>> {
    let encoding = match existing {
        Ok(file) if file.lossy => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the file's encoding can't be decoded losslessly",
            ));
        }
        Ok(file) => file.encoding,
        Err(e) if e.kind() == io::ErrorKind::NotFound => vix_encoding::TextEncoding::UTF8,
        Err(e) => return Err(e),
    };
    vix_encoding::encode(text, encoding).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Read a user-chosen text file for a feature that only wants its contents
/// (insert, revert, compare): [`read_text_guarded`] at the default limit, so
/// legacy encodings decode too (T661) and undecodable text decodes lossily. The same refusals apply, so a FIFO or a
/// multi-GB file cannot freeze or exhaust Vix from any of those paths (T571).
///
/// # Errors
///
/// As [`read_text_guarded`].
pub fn read_to_string_guarded(path: &Path) -> io::Result<String> {
    read_text_guarded(path, MAX_TEXT_BYTES).map(|f| f.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legacy record's magic line.
    pub(super) const RECOVERY_MAGIC: &str = "VIXRECOVER";

    /// Records in the (test-isolated) recovery directory for `f`.
    fn records_for(f: &Path) -> Vec<Recovery> {
        let want = dunce::canonicalize(f).unwrap();
        pending_recoveries(&recovery_dir().unwrap())
            .into_iter()
            .filter(|r| r.original == want)
            .collect()
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// T865 (PQ-02): a temp-file write or sync failure is the save's error.
    /// It used to be retried as a truncating in-place write.
    #[test]
    fn a_temp_write_or_sync_failure_fails_the_save_and_keeps_the_original() {
        for (fault, kind) in [
            (SaveFault::TempWrite, io::ErrorKind::StorageFull),
            (SaveFault::TempSync, io::ErrorKind::Other),
        ] {
            let dir = scratch("temp-fault");
            let f = dir.join("f.txt");
            fs::write(&f, b"old").unwrap();
            let armed = fault::inject(fault);
            let err = write_atomic(&f, b"new").unwrap_err();
            let private = write_atomic_private(&f, b"new").unwrap_err();
            drop(armed);
            assert_eq!(
                (err.kind(), private.kind()),
                (kind, kind),
                "{fault:?}: {err}"
            );
            assert!(err.to_string().contains(&format!("{fault:?}")), "{err}");
            assert!(
                !err.to_string().contains("atomic write also failed"),
                "{err}"
            );
            assert_eq!(fs::read(&f).unwrap(), b"old");
            assert_eq!(names(&dir), ["f.txt"], "the temp file is removed");
            assert_eq!(records_for(&f), [], "no in-place write was tried");
            write_atomic(&f, b"new").unwrap();
            assert_eq!(fs::read(&f).unwrap(), b"new");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// T865: a required in-place write (a hard link) with no usable recovery
    /// copy fails before touching the file; it used to go ahead with none.
    #[cfg(unix)]
    #[test]
    fn an_in_place_save_without_a_recovery_copy_is_refused() {
        let dir = scratch("backup-fault");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, b"old").unwrap();
        fs::hard_link(&a, &b).unwrap();
        let armed = fault::inject(SaveFault::Backup);
        let err = write_atomic(&a, b"new").unwrap_err();
        drop(armed);
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        assert!(err.to_string().contains("left unchanged"), "{err}");
        assert_eq!(
            (fs::read(&a).unwrap(), fs::read(&b).unwrap()),
            (b"old".to_vec(), b"old".to_vec())
        );
        assert_eq!(records_for(&a), []);
        // No recovery directory at all is refused the same way.
        let err = write_in_place(&a, &mut |w| w.write_all(b"new"), CopyPolicy::Required(None))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
        assert_eq!(fs::read(&a).unwrap(), b"old");
        // A new file needs no copy.
        let fresh = dir.join("fresh.txt");
        write_in_place(
            &fresh,
            &mut |w| w.write_all(b"x"),
            CopyPolicy::Required(None),
        )
        .unwrap();
        assert_eq!(fs::read(&fresh).unwrap(), b"x");
        let _ = fs::remove_dir_all(&dir);
    }

    /// The unwritable-directory fallback needs its copy too.
    #[cfg(unix)]
    #[test]
    fn the_unwritable_directory_fallback_needs_its_recovery_copy() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("rodir-backup-fault");
        let p = dir.join("f.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let armed = fault::inject(SaveFault::Backup);
        let result = write_atomic(&p, b"new");
        drop(armed);
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
        if let Err(e) = result {
            assert!(e.to_string().contains("left unchanged"), "{e}");
            assert_eq!(fs::read(&p).unwrap(), b"old");
        } // else: root, whose atomic route never needed the fallback
        let _ = fs::remove_dir_all(&dir);
    }

    /// T865: an in-place write that fails after truncating puts the original
    /// back, and when even that fails the published record holds it.
    #[cfg(unix)]
    #[test]
    fn a_failed_in_place_write_leaves_usable_recovery_bytes() {
        let dir = scratch("inplace-fault");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, b"old bytes").unwrap();
        fs::hard_link(&a, &b).unwrap();
        let armed = fault::inject(SaveFault::InPlaceWrite);
        let err = write_atomic(&a, b"new").unwrap_err();
        drop(armed);
        assert_eq!(err.kind(), io::ErrorKind::StorageFull, "{err}");
        assert!(err.to_string().contains("kept in"), "{err}");
        let left = records_for(&a);
        assert_eq!(left.len(), 1, "the record survives the failure");
        assert_eq!(left[0].contents().unwrap(), b"old bytes");
        assert_eq!(left[0].read().unwrap().format, RecoveryFormat::Framed);
        left[0].restore().unwrap();
        assert_eq!(
            fs::read(&b).unwrap(),
            b"old bytes",
            "restored through the link"
        );
        assert_eq!(records_for(&a), []);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A refused rename is an unavailable atomic route: the save goes in place,
    /// with its copy taken and then removed.
    #[test]
    fn a_refused_rename_falls_back_in_place() {
        let dir = scratch("rename-fault");
        let f = dir.join("f.txt");
        fs::write(&f, b"old").unwrap();
        let armed = fault::inject(SaveFault::Rename);
        write_atomic(&f, b"new").unwrap();
        drop(armed);
        assert_eq!(fs::read(&f).unwrap(), b"new");
        assert_eq!(names(&dir), ["f.txt"]);
        assert_eq!(records_for(&f), []);
        let _ = fs::remove_dir_all(&dir);
    }

    /// T865 (PQ-03): a newline in a Unix file name, and empty contents, come
    /// back exactly (the legacy layout gave a different file and contents).
    #[cfg(unix)]
    #[test]
    fn recovery_records_keep_any_path_and_contents_exactly() {
        let dir = scratch("lossless");
        let rec = dir.join("rec");
        let odd = dir.join("a\nb.txt");
        fs::write(&odd, b"line one\nline two").unwrap();
        let copy = make_recovery_copy(&odd, &rec).unwrap();
        let empty = dir.join("empty.txt");
        fs::write(&empty, b"").unwrap();
        make_recovery_copy(&empty, &rec).unwrap();
        let found = pending_recoveries(&rec);
        assert_eq!(found.len(), 2);
        let odd_rec = found.iter().find(|r| r.copy == copy).unwrap();
        assert_eq!(odd_rec.original, odd);
        assert_eq!(odd_rec.contents().unwrap(), b"line one\nline two");
        let empty_rec = found.iter().find(|r| r.copy != copy).unwrap();
        assert_eq!(empty_rec.contents().unwrap(), b"");
        assert!(empty_rec.read().unwrap().original.is_some());
        // Non-UTF-8 path bytes (not every file system accepts them as names,
        // so the record is written directly).
        let raw_path = b"/tmp/caf\xe9.txt";
        fs::write(
            rec.join("9-9-x.vixrecover"),
            recovery_record::encode(recovery_record::PathKind::Unix, raw_path, b"x"),
        )
        .unwrap();
        let raw = Recovery {
            copy: rec.join("9-9-x.vixrecover"),
            original: PathBuf::new(),
        };
        let read = raw.read().unwrap();
        assert_eq!(
            std::os::unix::ffi::OsStrExt::as_bytes(read.original.unwrap().as_os_str()),
            raw_path
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// T865: an incomplete record is never offered: a cut-off framed record
    /// and an unpublished `-partial` file.
    #[test]
    fn incomplete_recovery_records_are_rejected() {
        let dir = scratch("incomplete");
        let f = dir.join("f.txt");
        fs::write(&f, b"contents").unwrap();
        let copy = make_recovery_copy(&f, &dir).unwrap();
        let whole = fs::read(&copy).unwrap();
        fs::write(&copy, whole.get(..whole.len() - 3).unwrap()).unwrap();
        fs::write(dir.join("1-2-g.vixrecover-partial"), &whole).unwrap();
        assert_eq!(pending_recoveries(&dir), []);
        let cut = Recovery { copy, original: f };
        assert_eq!(
            cut.contents().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// T865: a legacy record is trusted only when its path is unambiguous;
    /// otherwise `restore` refuses and `restore_to` takes a chosen file.
    #[cfg_attr(not(unix), ignore = "needs a newline in a file name")]
    #[test]
    fn legacy_records_restore_only_when_their_file_is_established() {
        let dir = dunce::canonicalize(scratch("legacy")).unwrap();
        let rec = dir.join("rec");
        fs::create_dir_all(&rec).unwrap();
        let f = dir.join("notes.txt");
        fs::write(&f, b"damaged").unwrap();
        fs::write(
            rec.join("10-0-notes.txt.vixrecover"),
            format!("{RECOVERY_MAGIC}\n{}\nold\n", f.display()),
        )
        .unwrap();
        // What the legacy writer made of `<dir>/a\nb.txt`: the split moves.
        fs::write(dir.join("a"), b"unrelated").unwrap();
        fs::write(
            rec.join("10-1-a\nb.txt.vixrecover"),
            format!(
                "{RECOVERY_MAGIC}\n{}\nb.txt\nold\n",
                dir.join("a").display()
            ),
        )
        .unwrap();
        let found = pending_recoveries(&rec);
        assert_eq!(found.len(), 2);
        let ordinary = found.iter().find(|r| r.original == f).unwrap();
        assert_eq!(ordinary.read().unwrap().format, RecoveryFormat::Legacy);
        ordinary.restore().unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"old\n");
        let ambiguous = found.iter().find(|r| r.original != f).unwrap();
        assert_eq!(ambiguous.read().unwrap().original, None);
        assert_eq!(
            ambiguous.restore().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            fs::read(dir.join("a")).unwrap(),
            b"unrelated",
            "not written"
        );
        let chosen = dir.join("chosen.txt");
        ambiguous.restore_to(&chosen).unwrap();
        assert_eq!(fs::read(&chosen).unwrap(), b"b.txt\nold\n");
        assert_eq!(pending_recoveries(&rec), []);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Take the recovery copy an in-place save of `f` would take, into `rec`.
    fn make_recovery_copy(f: &Path, rec: &Path) -> io::Result<PathBuf> {
        publish_recovery_record(f, &fs::read(f)?, rec)
    }

    /// A unique scratch directory for one test, created fresh.
    fn scratch(tag: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("vix-fileops-{tag}-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Stream `path`, returning the outcome and the text the sink received.
    fn stream(path: &Path, max: u64) -> (io::Result<TextStream>, String) {
        let mut got = String::new();
        let out = stream_text_guarded(path, max, &mut |s| got.push_str(s));
        (out, got)
    }

    /// T749: plain UTF-8 streams in blocks, a character split across a
    /// block boundary included, and matches what `read_text_guarded` reads.
    #[test]
    fn stream_text_guarded_streams_utf8_in_blocks() {
        let dir = scratch("stream-utf8");
        let path = dir.join("big.txt");
        // 64 KiB blocks: an odd-length ASCII prefix puts 2- and 3-byte
        // characters across every boundary.
        let text = format!("x{}\n", "é日".repeat(60_000));
        fs::write(&path, &text).unwrap();
        let (out, got) = stream(&path, MAX_TEXT_BYTES);
        assert!(matches!(out, Ok(TextStream::Streamed)), "{out:?}");
        assert_eq!(got, text);
        assert_eq!(read_text_guarded(&path, MAX_TEXT_BYTES).unwrap().text, got);

        fs::write(&path, "").unwrap();
        let (out, got) = stream(&path, MAX_TEXT_BYTES);
        assert!(matches!(out, Ok(TextStream::Streamed)));
        assert_eq!(got, "");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Anything that is not plain UTF-8 comes back whole, decoded exactly as
    /// `read_text_guarded` decodes it; the guards refuse as they do there.
    #[test]
    fn stream_text_guarded_falls_back_and_refuses_like_read_text_guarded() {
        let dir = scratch("stream-whole");
        let path = dir.join("f.txt");
        // A BOM; Latin-1 past the first block; a character cut off at EOF.
        let mut late_latin1 = "a".repeat(100_000).into_bytes();
        late_latin1.push(0xE9);
        for bytes in [
            b"\xEF\xBB\xBFbom".to_vec(),
            late_latin1,
            b"cut \xE6\x97".to_vec(),
        ] {
            fs::write(&path, &bytes).unwrap();
            let (out, _) = stream(&path, MAX_TEXT_BYTES);
            let Ok(TextStream::Whole(file)) = out else {
                panic!("{out:?}");
            };
            let want = read_text_guarded(&path, MAX_TEXT_BYTES).unwrap();
            assert_eq!(
                (file.text, file.lossy, file.encoding),
                (want.text, want.lossy, want.encoding)
            );
        }
        let refused =
            |out: io::Result<TextStream>| out.err().and_then(|e| TextReadError::from_io(&e));
        fs::write(&path, b"bin\0ary").unwrap();
        assert_eq!(
            refused(stream(&path, MAX_TEXT_BYTES).0),
            Some(TextReadError::Binary)
        );
        fs::write(&path, "0123456789").unwrap();
        assert_eq!(refused(stream(&path, 5).0), Some(TextReadError::TooLarge));
        assert_eq!(
            refused(stream(&dir, MAX_TEXT_BYTES).0),
            Some(TextReadError::NotRegular)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A per-test scratch directory under the isolated temp root (T832).
    #[cfg(unix)]
    fn within_scratch(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let base =
            user_dirs::temp_dir().join(format!("vix-within-{tag}-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, outside) = (base.join("root"), base.join("outside"));
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        (base, root, outside)
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_within_writes_inside_and_refuses_links_out() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let (base, root, outside) = within_scratch("basic");
        let victim = outside.join("victim.txt");
        fs::write(&victim, "precious").unwrap();
        // A new file, and an existing one whose mode is kept.
        write_atomic_within(&root, &root.join("sub/new.txt"), b"new").unwrap();
        assert_eq!(fs::read_to_string(root.join("sub/new.txt")).unwrap(), "new");
        fs::write(root.join("a.txt"), "old").unwrap();
        fs::set_permissions(root.join("a.txt"), fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic_within(&root, &root.join("a.txt"), b"saved").unwrap();
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "saved");
        let mode = fs::metadata(root.join("a.txt"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o640);
        // A link that stays inside is written through, as `write_atomic` does.
        symlink(root.join("a.txt"), root.join("alias.txt")).unwrap();
        write_atomic_within(&root, &root.join("alias.txt"), b"via alias").unwrap();
        assert!(
            fs::symlink_metadata(root.join("alias.txt"))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "via alias");
        // Links out, to a file, a directory, or nothing, are refused.
        symlink(&victim, root.join("out.txt")).unwrap();
        symlink(&outside, root.join("outdir")).unwrap();
        symlink(outside.join("planted.txt"), root.join("dangling.txt")).unwrap();
        for p in ["out.txt", "outdir/x.txt", "dangling.txt"] {
            let e = write_atomic_within(&root, &root.join(p), b"evil").unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::PermissionDenied, "{p}");
        }
        assert_eq!(fs::read_to_string(&victim).unwrap(), "precious");
        assert!(!outside.join("x.txt").exists());
        assert!(!outside.join("planted.txt").exists());
        // The root itself, and a path outside it, are refused.
        assert!(write_atomic_within(&root, &root, b"x").is_err());
        assert!(write_atomic_within(&root, &outside.join("y.txt"), b"x").is_err());
        assert!(!outside.join("y.txt").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_within_refuses_a_file_swapped_for_a_link_after_the_check() {
        // T832: the ACP save checked the path, then wrote it by name; a link
        // swapped in between those two was followed out of the workspace.
        let (base, root, outside) = within_scratch("swap-file");
        let victim = outside.join("victim.txt");
        fs::write(&victim, "precious").unwrap();
        let file = root.join("a.txt");
        fs::write(&file, "old").unwrap();
        let (f, v) = (file.clone(), victim.clone());
        fault::between_check_and_write(move || {
            fs::remove_file(&f).unwrap();
            std::os::unix::fs::symlink(&v, &f).unwrap();
        });
        let e = write_atomic_within(&root, &file, b"evil").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "precious");
        // A new file, where a dangling link out appears.
        let fresh = root.join("fresh.txt");
        let (f, p) = (fresh.clone(), outside.join("planted.txt"));
        fault::between_check_and_write(move || std::os::unix::fs::symlink(&p, &f).unwrap());
        assert!(write_atomic_within(&root, &fresh, b"evil").is_err());
        assert!(!outside.join("planted.txt").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_within_refuses_a_directory_swapped_for_a_link_after_the_check() {
        let (base, root, outside) = within_scratch("swap-dir");
        fs::write(root.join("sub/a.txt"), "old").unwrap();
        fs::write(outside.join("a.txt"), "precious").unwrap();
        let (sub, out) = (root.join("sub"), outside.clone());
        fault::between_check_and_write(move || {
            fs::rename(&sub, sub.with_extension("moved")).unwrap();
            std::os::unix::fs::symlink(&out, &sub).unwrap();
        });
        let e = write_atomic_within(&root, &root.join("sub/a.txt"), b"evil").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            fs::read_to_string(outside.join("a.txt")).unwrap(),
            "precious"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_within_keeps_hard_links_through_the_fallback() {
        let (base, root, _outside) = within_scratch("hardlink");
        let (a, b) = (root.join("a.txt"), root.join("b.txt"));
        fs::write(&a, "old").unwrap();
        fs::hard_link(&a, &b).unwrap();
        write_atomic_within(&root, &a, b"both").unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "both");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_hard_links() {
        let dir = scratch("hardlink");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, b"old").unwrap();
        fs::hard_link(&a, &b).unwrap();
        write_atomic(&a, b"new").unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"new", "link was split");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_place_write_leaves_recovery_copy_only_if_interrupted() {
        let dir = scratch("recover");
        let rec = dir.join("rec");
        let f = dir.join("f.txt");
        fs::write(&f, b"original").unwrap();
        // A completed save removes its copy.
        write_in_place_with_recovery(&f, b"done", Some(&rec)).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"done");
        assert_eq!(pending_recoveries(&rec).len(), 0);
        // Simulate a crash: take the copy and never finish.
        let copy = make_recovery_copy(&f, &rec).unwrap();
        let pending = pending_recoveries(&rec);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].copy, copy);
        assert_eq!(pending[0].original, f);
        assert_eq!(pending[0].contents().unwrap(), b"done");
        fs::write(&f, b"tru").unwrap();
        pending[0].restore().unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"done");
        assert_eq!(pending_recoveries(&rec).len(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn discard_removes_copy_and_keeps_file() {
        let dir = scratch("discard");
        let rec = dir.join("rec");
        let f = dir.join("f.txt");
        fs::write(&f, b"x").unwrap();
        make_recovery_copy(&f, &rec).unwrap();
        fs::write(&f, b"y").unwrap();
        pending_recoveries(&rec)[0].discard().unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"y");
        assert_eq!(pending_recoveries(&rec).len(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_replaces_content_and_is_readable() {
        let dir = scratch("atomic");
        let path = dir.join("file.txt");
        write_atomic(&path, b"first").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first");
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        // No temp leftovers in the directory.
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains("vixtmp"))
            .collect();
        assert!(leftovers.is_empty(), "temp files leaked: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_new_file_matches_a_plain_write_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        // A brand-new file must get the umask-default mode, exactly like
        // `fs::write` — not a fixed owner-only 0600.
        let dir = scratch("atomic-newmode");
        let a = dir.join("via_atomic.txt");
        write_atomic(&a, b"x").unwrap();
        let b = dir.join("via_plain.txt");
        fs::write(&b, b"x").unwrap();
        let ma = fs::metadata(&a).unwrap().permissions().mode() & 0o777;
        let mb = fs::metadata(&b).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            ma, mb,
            "new-file mode must match a plain write (umask-respected)"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_preserves_an_existing_files_exact_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("atomic-preserve");
        let p = dir.join("f.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&p, b"new").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o640,
            "existing file's exact mode must be preserved"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_private_new_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("atomic-private-new");
        let p = dir.join("secret.json");
        write_atomic_private(&p, b"x").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"x");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600,
            "a brand-new file must be owner-only, unlike write_atomic"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// T859: a streamed private write lands the pieces in order, owner-only,
    /// and an error from `fill` leaves the old file and no temp behind.
    #[test]
    fn write_atomic_private_with_streams_and_aborts_cleanly() {
        let dir = scratch("atomic-private-with");
        let p = dir.join("backup.json");
        write_atomic_private_with(&p, |w| {
            for piece in ["a", "bc", "", "def"] {
                w.write_all(piece.as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"abcdef");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let aborted = write_atomic_private_with(&p, |w| {
            w.write_all(b"half")?;
            Err(io::Error::new(io::ErrorKind::Interrupted, "superseded"))
        });
        assert_eq!(aborted.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(
            fs::read(&p).unwrap(),
            b"abcdef",
            "the old file is untouched"
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temp file left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_private_preserves_an_existing_files_exact_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        // Same "don't silently narrow an already-wider-open file" guarantee
        // as write_atomic -- the "private" behavior only ever applies to a
        // file's very first write.
        let dir = scratch("atomic-private-preserve");
        let p = dir.join("f.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        write_atomic_private(&p, b"new").unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o644,
            "an existing file's mode must be preserved, not forced private"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn restrict_to_owner_narrows_an_existing_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("restrict");
        let p = dir.join("f.txt");
        fs::write(&p, b"x").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        restrict_to_owner(&p);
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restrict_to_owner_is_a_silent_no_op_on_a_missing_path() {
        // Best-effort: a caller that races a deletion (or just made a typo)
        // gets no panic and no error to handle.
        restrict_to_owner(Path::new("/does/not/exist/at/all"));
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_saves_a_writable_file_in_an_unwritable_directory() {
        use std::os::unix::fs::PermissionsExt as _;
        // The file is writable but its directory is not: the atomic temp+rename
        // can't run, so the save must fall back to an in-place write (as root the
        // atomic path just succeeds — either way the save works).
        let dir = scratch("atomic-rodir");
        let p = dir.join("f.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = write_atomic(&p, b"new");
        // Restore dir perms first so cleanup can proceed no matter what.
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
        result.expect("save must succeed via the in-place fallback");
        assert_eq!(fs::read(&p).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_reports_the_fallback_error_when_both_attempts_fail() {
        use std::os::unix::fs::PermissionsExt as _;
        // T535 (Run H): when the atomic write AND its in-place fallback both
        // fail, the returned error must reflect the *fallback's* own failure
        // (the one that actually explains why nothing was saved), not the
        // earlier atomic attempt's — a prior version of this function
        // discarded the fallback's error entirely via `.map_err(|_| atomic_err)`.
        // Block the atomic path (unwritable directory) *and* the fallback
        // (read-only file itself), so both genuinely fail.
        let dir = scratch("atomic-both-fail");
        let p = dir.join("f.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = write_atomic(&p, b"new");
        // Restore perms first so cleanup can proceed no matter what.
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o644));
        let Err(e) = result else {
            // Running as root: chmod doesn't actually block anything, so both
            // attempts genuinely succeed — nothing to assert, and the file's
            // content is already proven correct by the sibling test above.
            return;
        };
        assert_eq!(
            e.kind(),
            io::ErrorKind::PermissionDenied,
            "the reported kind matches the fallback's own failure (a direct \
             fs::write to the read-only file has this same kind), not some \
             other, earlier failure: {e}"
        );
        let msg = e.to_string();
        assert!(
            msg.contains("atomic write also failed"),
            "the atomic attempt's error is kept too, not silently dropped: {msg:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_writes_through_a_symlink_preserving_it() {
        use std::os::unix::fs::symlink;
        let dir = scratch("atomic-sym");
        let real = dir.join("real.txt");
        fs::write(&real, b"orig").unwrap();
        let link = dir.join("link.txt");
        symlink(&real, &link).unwrap();
        // Writing "through" the link updates the real file and keeps the link.
        write_atomic(&link, b"updated").unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"updated");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the symlink must be preserved, not replaced by a regular file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn copy_recursive_does_not_dereference_symlinks() {
        use std::os::unix::fs::symlink;
        let base = scratch("copy-sym");
        let src = base.join("src");
        fs::create_dir_all(&src).unwrap();
        let secret = base.join("secret.txt");
        fs::write(&secret, b"TOPSECRET").unwrap();
        symlink(&secret, src.join("link")).unwrap();
        let dst = base.join("dst");
        copy_recursive(&src, &dst).unwrap();
        let copied = dst.join("link");
        assert!(
            fs::symlink_metadata(&copied)
                .unwrap()
                .file_type()
                .is_symlink(),
            "must copy the link itself, not the secret's contents"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn copy_recursive_replaces_a_destination_symlink_instead_of_writing_through_it() {
        use std::os::unix::fs::symlink;
        // T832: a hostile tree ships `notes.txt -> <outside>`; pasting a file
        // named `notes.txt` over it (the conflict prompt's "overwrite") must
        // replace the link, never write into what it points at.
        let base = scratch("copy-dst-sym");
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("victim.txt");
        fs::write(&victim, b"precious").unwrap();
        let work = base.join("work");
        fs::create_dir_all(&work).unwrap();
        symlink(&victim, work.join("notes.txt")).unwrap();
        // A dangling link to a file that does not exist yet.
        symlink(outside.join("planted.txt"), work.join("new.txt")).unwrap();
        // A link to a directory, and a directory copied onto it.
        symlink(&outside, work.join("dir")).unwrap();
        let src = base.join("src");
        fs::create_dir_all(src.join("dir")).unwrap();
        fs::write(src.join("notes.txt"), b"pasted").unwrap();
        fs::write(src.join("dir/inner.txt"), b"pasted").unwrap();

        copy_recursive(&src.join("notes.txt"), &work.join("notes.txt")).unwrap();
        copy_recursive(&src.join("notes.txt"), &work.join("new.txt")).unwrap();
        copy_recursive(&src.join("dir"), &work.join("dir")).unwrap();

        assert_eq!(fs::read(&victim).unwrap(), b"precious", "written through");
        assert!(!outside.join("planted.txt").exists(), "created through");
        assert!(!outside.join("inner.txt").exists(), "copied into the link");
        for name in ["notes.txt", "new.txt"] {
            let meta = fs::symlink_metadata(work.join(name)).unwrap();
            assert!(meta.is_file(), "{name} is now a regular file");
        }
        assert_eq!(fs::read(work.join("dir/inner.txt")).unwrap(), b"pasted");
        assert!(fs::symlink_metadata(work.join("dir")).unwrap().is_dir());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn a_symlink_another_user_owns_in_a_sticky_shared_directory_is_not_followed() {
        use std::os::unix::fs::{MetadataExt as _, symlink};
        // Needs a shared sticky `/tmp` that this user does not own (not root).
        let Ok(tmp) = dunce::canonicalize("/tmp") else {
            return;
        };
        let me = nix::unistd::geteuid().as_raw();
        let shared = fs::metadata(&tmp).is_ok_and(|m| m.mode() & 0o1002 == 0o1002 && m.uid() != me);
        if !shared {
            return;
        }
        let base = scratch("sticky-victim");
        let victim = base.join("victim.txt");
        fs::write(&victim, b"precious").unwrap();
        let link = tmp.join(format!("vix-sticky-{}", std::process::id()));
        let _ = fs::remove_file(&link);
        symlink(&victim, &link).unwrap();
        // Our own link in /tmp may be followed, so saving through it works.
        assert_eq!(foreign_sticky_symlink(&link, me), None);
        assert!(refuse_foreign_sticky_symlink(&link).is_ok());
        // To any other user it is a foreign link in a shared sticky
        // directory: the save must stop there, for the link and below it.
        let other = me.checked_add(1).unwrap();
        assert_eq!(foreign_sticky_symlink(&link, other), Some(link.clone()));
        assert_eq!(
            foreign_sticky_symlink(&link.join("below"), other),
            Some(link.clone())
        );
        // A link in a private directory is never refused.
        let private = base.join("link.txt");
        symlink(&victim, &private).unwrap();
        assert_eq!(foreign_sticky_symlink(&private, other), None);
        let _ = fs::remove_file(&link);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_replaces_a_dangling_symlink_rather_than_creating_its_target() {
        use std::os::unix::fs::symlink;
        // T832: a dangling link cannot be canonicalized, so the save renames
        // over the link itself; nothing appears where it pointed.
        let base = scratch("atomic-dangling");
        let link = base.join("link.txt");
        symlink(base.join("elsewhere.txt"), &link).unwrap();
        write_atomic(&link, b"saved").unwrap();
        assert!(!base.join("elsewhere.txt").exists());
        assert!(fs::symlink_metadata(&link).unwrap().is_file());
        assert_eq!(fs::read(&link).unwrap(), b"saved");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn remove_path_on_symlink_to_dir_does_not_delete_the_target() {
        use std::os::unix::fs::symlink;
        let base = scratch("rm-sym");
        let real_dir = base.join("real_dir");
        fs::create_dir_all(&real_dir).unwrap();
        fs::write(real_dir.join("keep.txt"), b"keep").unwrap();
        let link = base.join("link_to_dir");
        symlink(&real_dir, &link).unwrap();
        remove_path(&link).unwrap();
        // The link is gone but the target directory and its contents remain.
        assert!(!link.exists());
        assert!(
            real_dir.join("keep.txt").exists(),
            "target dir was destroyed via the link"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn write_private_temp_creates_a_unique_file() {
        let a = write_private_temp("vix-test", b"one").unwrap();
        let b = write_private_temp("vix-test", b"two").unwrap();
        assert_ne!(a, b, "each call gets a distinct name");
        assert_eq!(fs::read(&a).unwrap(), b"one");
        assert_eq!(fs::read(&b).unwrap(), b"two");
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
    }

    #[test]
    fn a_private_temp_file_is_removed_once_on_remove_or_drop() {
        let t = PrivateTempFile::create("vix-guard", b"data").unwrap();
        let path = t.path().to_path_buf();
        assert_eq!(fs::read(&path).unwrap(), b"data");
        t.remove();
        assert!(!path.exists());
        // A second removal (and the drop) touches nothing, even a new file
        // that took the name.
        fs::write(&path, b"other").unwrap();
        t.remove();
        drop(t);
        assert!(path.exists());
        fs::remove_file(&path).unwrap();

        let t = PrivateTempFile::create("vix-guard", b"x").unwrap();
        let path = t.path().to_path_buf();
        drop(t);
        assert!(!path.exists(), "dropping it removes the file");
    }

    #[test]
    #[cfg(unix)]
    fn write_private_temp_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let p = write_private_temp("vix-perm", b"secret").unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "temp file must not be group/world readable");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn trash_path_moves_a_file_out_of_its_original_location() {
        // A unique name so a re-run (or a parallel test) never collides with
        // a leftover from a previous pass; nothing here cleans the trash
        // itself back up, matching what a real "move to trash" should do.
        let base = std::env::temp_dir();
        let target = base.join(format!(
            "vix-trash-test-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&target, b"trash me").unwrap();
        trash_path(&target).expect("the OS trash mechanism is available");
        assert!(
            !target.exists(),
            "file should be gone from its original location"
        );
    }

    #[test]
    fn trashing_a_missing_path_is_not_found_on_every_platform() {
        // The macOS and fallback mechanisms used to report this as `Other`.
        let missing = std::env::temp_dir().join(format!(
            "vix-trash-missing-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(!missing.exists());
        let err = trash_path(&missing).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
    }

    #[test]
    fn read_text_guarded_refuses_non_text_and_decodes_lossily() {
        let dir = std::env::temp_dir().join(format!("vix-guard-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let why = |p: &Path, max| {
            TextReadError::from_io(&read_text_guarded(p, max).unwrap_err()).unwrap()
        };
        assert_eq!(why(&dir, 100), TextReadError::NotRegular);
        let big = dir.join("big");
        fs::write(&big, vec![b'a'; 200]).unwrap();
        assert_eq!(why(&big, 100), TextReadError::TooLarge);
        let bin = dir.join("bin");
        fs::write(&bin, b"ab\0cd").unwrap();
        assert_eq!(why(&bin, 100), TextReadError::Binary);
        let read = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            fs::write(&p, bytes).unwrap();
            let f = read_text_guarded(&p, 100).unwrap();
            (f.text, f.lossy, f.encoding.to_string())
        };
        // T661: legacy text decodes losslessly in its own encoding now.
        assert_eq!(
            read("latin", b"caf\xe9"),
            ("café".into(), false, "windows-1252".into())
        );
        assert_eq!(
            read("ok", "héllo".as_bytes()),
            ("héllo".into(), false, "UTF-8".into())
        );
        // UTF-16's NULs are text, not a sign of a binary file...
        assert_eq!(
            read("utf16", b"\xFF\xFEh\0i\0"),
            ("hi".into(), false, "UTF-16LE BOM".into())
        );
        // ...unless they survive decoding.
        let fake = dir.join("fake-utf16");
        fs::write(&fake, b"\xFF\xFE\0\0\0\0").unwrap();
        assert_eq!(why(&fake, 100), TextReadError::Binary);
        // A BOM over bytes its encoding can't decode is the lossy, read-only case.
        assert_eq!(
            read("bad-bom", b"\xEF\xBB\xBFcaf\xe9"),
            ("caf\u{fffd}".into(), true, "UTF-8".into())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn is_unwritable_detects_a_read_only_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let p = std::env::temp_dir().join(format!("vix-ro-{}", std::process::id()));
        fs::write(&p, b"x").unwrap();
        assert!(!is_unwritable(&p));
        fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(is_unwritable(&p));
        assert!(!is_unwritable(&p.with_extension("missing")));
        let _ = fs::remove_file(&p);
    }

    /// T662: `**` spans directories, `~/` is the home directory, and an
    /// invalid pattern is skipped without losing the others.
    #[test]
    fn path_patterns_match_globs_and_home() {
        let home = home_dir_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"))
            .expect("tests run with a home directory");
        assert_eq!(
            home_dir_from(None, Some(std::ffi::OsString::from("/fallback"))),
            Some(PathBuf::from("/fallback"))
        );
        let p = PathPatterns::new(&[
            "**/node_modules/**",
            "~/.cargo/registry/**",
            "a[",
            "/nix/store/**",
        ]);
        assert!(p.matches(Path::new("/w/app/node_modules/left-pad/index.js")));
        assert!(p.matches(&home.join(".cargo/registry/src/x/lib.rs")));
        assert!(p.matches(Path::new("/nix/store/abc-hello/bin/hello")));
        assert!(!p.matches(Path::new("/w/app/src/main.rs")));
        assert!(!p.matches(Path::new("/w/node_modules_notes.md")));
        assert!(!PathPatterns::default().matches(Path::new("/nix/store/x")));
    }

    /// T661: a write that bypasses a tab keeps the file's encoding, and
    /// refuses a file that only decodes lossily.
    #[test]
    fn write_text_in_file_encoding_keeps_the_encoding() {
        let dir = std::env::temp_dir().join(format!("vix-wenc-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let utf16 = dir.join("utf16");
        fs::write(&utf16, b"\xFF\xFEa\0").unwrap();
        write_text_in_file_encoding(&utf16, "bc").unwrap();
        assert_eq!(fs::read(&utf16).unwrap(), b"\xFF\xFEb\0c\0");
        let broken = dir.join("broken");
        fs::write(&broken, b"\xEF\xBB\xBF\xe9").unwrap();
        assert!(write_text_in_file_encoding(&broken, "x").is_err());
        assert_eq!(fs::read(&broken).unwrap(), b"\xEF\xBB\xBF\xe9");
        let new = dir.join("new");
        write_text_in_file_encoding(&new, "é").unwrap();
        assert_eq!(fs::read(&new).unwrap(), "é".as_bytes());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod cov_tests {
    use super::tests::RECOVERY_MAGIC;
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vix-fileops-cov-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copy_recursive_creates_missing_parents_for_files_and_links() {
        let base = scratch("copy-parents");
        let file = base.join("a.txt");
        fs::write(&file, b"hello").unwrap();
        let dst = base.join("x").join("y").join("a.txt");
        copy_recursive(&file, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"hello");
        #[cfg(unix)]
        {
            let link = base.join("link");
            std::os::unix::fs::symlink("a.txt", &link).unwrap();
            let copied = base.join("p").join("q").join("link");
            copy_recursive(&link, &copied).unwrap();
            assert_eq!(fs::read_link(&copied).unwrap(), Path::new("a.txt"));
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn move_path_renames_or_merges_then_removes_the_source() {
        let base = scratch("move");
        let src = base.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub").join("f.txt"), b"data").unwrap();
        let dst = base.join("dst");
        move_path(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(dst.join("sub").join("f.txt")).unwrap(), b"data");

        // A rename onto a non-empty directory fails, so the copy+remove
        // fallback merges the source into it and still removes the source.
        let src2 = base.join("src2");
        fs::create_dir_all(&src2).unwrap();
        fs::write(src2.join("g.txt"), b"more").unwrap();
        move_path(&src2, &dst).unwrap();
        assert!(!src2.exists());
        assert_eq!(fs::read(dst.join("g.txt")).unwrap(), b"more");
        assert_eq!(fs::read(dst.join("sub").join("f.txt")).unwrap(), b"data");
        assert!(move_path(&base.join("missing"), &base.join("nowhere")).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn remove_path_deletes_files_and_directory_trees() {
        let base = scratch("remove");
        let tree = base.join("tree");
        fs::create_dir_all(tree.join("deep")).unwrap();
        fs::write(tree.join("deep").join("f"), b"x").unwrap();
        remove_path(&tree).unwrap();
        assert!(!tree.exists());
        let file = base.join("f");
        fs::write(&file, b"x").unwrap();
        remove_path(&file).unwrap();
        assert!(!file.exists());
        assert!(remove_path(&file).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn which_on_path_finds_a_standard_tool_and_not_a_missing_one() {
        let sh = which_on_path("sh").expect("sh is on PATH");
        assert!(sh.is_file());
        assert_eq!(sh.file_name().unwrap(), "sh");
        assert_eq!(which_on_path("vix-definitely-not-a-program-xyz"), None);
    }

    #[test]
    fn identity_refusal_and_text_refusals_describe_themselves() {
        assert!(
            RenameWouldChangeIdentity
                .to_string()
                .contains("hard links or owner")
        );
        let all = [
            TextReadError::NotRegular.to_string(),
            TextReadError::TooLarge.to_string(),
            TextReadError::Binary.to_string(),
        ];
        assert_eq!(all[0], "not a regular file");
        assert_eq!(all[2], "binary file");
        assert!(all[1].contains("too large"));
        let wrapped = io::Error::new(io::ErrorKind::InvalidData, TextReadError::Binary);
        assert_eq!(
            TextReadError::from_io(&wrapped),
            Some(TextReadError::Binary)
        );
        assert_eq!(TextReadError::from_io(&io::Error::other("x")), None);
    }

    #[test]
    fn recoveries_skip_junk_and_report_malformed_copies() {
        let dir = scratch("recover");
        assert_eq!(pending_recoveries(&dir.join("missing")), []);
        fs::write(dir.join("notes.txt"), b"ignored: wrong extension").unwrap();
        fs::write(dir.join("a.vixrecover"), b"WRONG MAGIC\n/x\ndata").unwrap();
        fs::write(dir.join("b.vixrecover"), RECOVERY_MAGIC.as_bytes()).unwrap();
        assert_eq!(pending_recoveries(&dir), []);

        let good = dir.join("c.vixrecover");
        let original = dir.join("orig.txt");
        let body = format!("{RECOVERY_MAGIC}\n{}\nsaved bytes", original.display());
        fs::write(&good, body).unwrap();
        let found = pending_recoveries(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].original, original);
        assert_eq!(found[0].contents().unwrap(), b"saved bytes");

        let bad = Recovery {
            copy: dir.join("b.vixrecover"),
            original: original.clone(),
        };
        assert_eq!(
            bad.contents().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let gone = Recovery {
            copy: dir.join("nope.vixrecover"),
            original,
        };
        assert_eq!(gone.contents().unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn private_atomic_write_falls_back_in_place_and_keeps_the_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("private-fallback");
        let p = dir.join("secret.txt");
        fs::write(&p, b"old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = write_atomic_private(&p, b"new");
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
        result.expect("falls back to an in-place write");
        assert_eq!(fs::read(&p).unwrap(), b"new");
        // An existing file keeps its own mode.
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_over_a_directory_fails_with_both_attempts_reported() {
        let dir = scratch("write-dir");
        let target = dir.join("is-a-dir");
        fs::create_dir_all(&target).unwrap();
        assert!(write_atomic(&target, b"x").is_err());
        assert!(target.is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_temp_reports_errors_other_than_name_clashes() {
        let err = write_private_temp("no-such-dir/prefix", b"x").unwrap_err();
        assert_ne!(err.kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn unique_copy_names_count_up_and_keep_the_extension() {
        let dir = scratch("copyname");
        let original = dir.join("a.txt");
        fs::write(&original, b"x").unwrap();
        assert_eq!(
            unique_copy_name(&dir, &original),
            Some(dir.join("a copy.txt"))
        );
        fs::write(dir.join("a copy.txt"), b"x").unwrap();
        fs::write(dir.join("a copy 2.txt"), b"x").unwrap();
        assert_eq!(
            unique_copy_name(&dir, &original),
            Some(dir.join("a copy 3.txt"))
        );
        let bare = dir.join("Makefile");
        assert_eq!(
            unique_copy_name(&dir, &bare),
            Some(dir.join("Makefile copy"))
        );
        fs::write(dir.join("Makefile copy"), b"x").unwrap();
        assert_eq!(
            unique_copy_name(&dir, &bare),
            Some(dir.join("Makefile copy 2"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decode_text_applies_its_guards_and_decodes_legacy_bytes() {
        let too_big = decode_text(vec![b'a'; 10], 5).unwrap_err();
        assert_eq!(
            TextReadError::from_io(&too_big),
            Some(TextReadError::TooLarge)
        );
        let binary = decode_text(b"ab\0cd".to_vec(), 100).unwrap_err();
        assert_eq!(TextReadError::from_io(&binary), Some(TextReadError::Binary));
        let plain = decode_text("héllo".as_bytes().to_vec(), 100).unwrap();
        assert_eq!(plain.text, "héllo");
        assert!(!plain.lossy);
        // Not UTF-8: the legacy detector or the lossy fallback still yields text.
        let legacy = decode_text(b"caf\xe9".to_vec(), 100).unwrap();
        assert!(legacy.text.starts_with("caf"));
        // A UTF-16 BOM skips the raw NUL check, but NULs once decoded are binary.
        let utf16_nuls = decode_text(vec![0xff, 0xfe, 0, 0, 0, 0], 100).unwrap_err();
        assert_eq!(
            TextReadError::from_io(&utf16_nuls),
            Some(TextReadError::Binary)
        );
    }

    #[test]
    fn encode_like_follows_the_existing_file_and_passes_errors_through() {
        let missing = Err(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(encode_like(missing, "é").unwrap(), "é".as_bytes());
        let other = Err(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            encode_like(other, "x").unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let lossy = TextFile {
            text: String::new(),
            lossy: true,
            encoding: vix_encoding::TextEncoding::UTF8,
        };
        assert_eq!(
            encode_like(Ok(lossy), "x").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn read_to_string_guarded_reads_text_and_refuses_directories() {
        let dir = scratch("guarded");
        let f = dir.join("t.txt");
        fs::write(&f, "hello\n").unwrap();
        assert_eq!(read_to_string_guarded(&f).unwrap(), "hello\n");
        let err = read_to_string_guarded(&dir).unwrap_err();
        assert_eq!(
            TextReadError::from_io(&err),
            Some(TextReadError::NotRegular)
        );
        assert!(read_to_string_guarded(&dir.join("missing")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn which_on_path_with_handles_empty_segments_and_windows_pathext() {
        let dir = scratch("which");
        let exe = dir.join("tool.EXE");
        fs::write(&exe, b"").unwrap();
        let path_var = std::env::join_paths([PathBuf::new(), dir.clone()]).unwrap();
        assert_eq!(which_on_path_with("tool", &path_var, true, None), Some(exe));
        assert_eq!(
            which_on_path_with("missing", &path_var, true, Some(".COM;.BAT")),
            None
        );
        assert_eq!(which_on_path_with("missing", &path_var, false, None), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_in_place_rolls_back_on_fill_error_and_handles_skip_policy() {
        let dir = scratch("inplace-rollback");
        let rec = dir.join("rec");
        let target = dir.join("f.txt");
        fs::write(&target, b"original").unwrap();

        // Rollback succeeds when fill fails with a recovery copy.
        let err = write_in_place(
            &target,
            &mut |_| Err(io::Error::other("disk full")),
            CopyPolicy::Required(Some(&rec)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("put back as it was"));
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(pending_recoveries(&rec), [] as [Recovery; 0]);

        // CopyPolicy::Skip returns the fill error directly without a recovery copy.
        let err = write_in_place(
            &target,
            &mut |_| Err(io::Error::other("plain write fail")),
            CopyPolicy::Skip,
        )
        .unwrap_err();
        assert!(err.to_string().contains("plain write fail"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn refuse_foreign_sticky_symlink_for_denies_other_users_link() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("sticky-refuse");
        let target = dir.join("target.txt");
        fs::write(&target, b"hi").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        // Mark `dir` sticky + world-writable (`0o1777`). Notice `link.uid() == dir.uid()`,
        // so use `/tmp` (owned by root, uid 0) if it is sticky+world-writable, else verify
        // our own symlink is permitted for our own uid.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(refuse_foreign_sticky_symlink_for(&link, nix::unistd::geteuid().as_raw()).is_ok());

        let tmp = Path::new("/tmp");
        let tmp_link = tmp.join(format!(
            "vix-sticky-test-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        if std::os::unix::fs::symlink(&target, &tmp_link).is_ok() {
            let fake_other_uid = nix::unistd::geteuid().as_raw().wrapping_add(1);
            let res = refuse_foreign_sticky_symlink_for(&tmp_link, fake_other_uid);
            let _ = fs::remove_file(&tmp_link);
            if let Err(err) = res {
                assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
                assert!(err.to_string().contains("not following it"));
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_text_stream_handles_chunk_boundary_multibyte_utf8_and_overflow() {
        let dir = scratch("stream-utf8");
        let f = dir.join("multi.txt");
        // Put a 3-byte UTF-8 character straddling the 64 KiB block boundary.
        let mut data = vec![b'a'; 65_535];
        data.extend_from_slice("€tail".as_bytes());
        fs::write(&f, &data).unwrap();

        let mut collected = String::new();
        let res =
            stream_text_guarded(&f, 128 * 1024, &mut |chunk| collected.push_str(chunk)).unwrap();
        assert!(matches!(res, TextStream::Streamed));
        assert_eq!(collected.as_bytes(), data.as_slice());

        // Exceeding max_bytes returns TooLarge.
        let err = stream_text_guarded(&f, 1024, &mut |_| {}).unwrap_err();
        assert_eq!(TextReadError::from_io(&err), Some(TextReadError::TooLarge));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_collision_temp_exhaustion_stream_errors_and_lossy_decode() {
        struct FlakyReader {
            step: u8,
        }
        impl io::Read for FlakyReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.step += 1;
                match self.step {
                    1 => Err(io::Error::new(io::ErrorKind::Interrupted, "retry")),
                    2 => {
                        let s = b"ok";
                        buf[..s.len()].copy_from_slice(s);
                        Ok(s.len())
                    }
                    _ => Ok(0),
                }
            }
        }
        struct FailReader;
        impl io::Read for FailReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "boom"))
            }
        }

        // 1. `publish_recovery_record_seq` refuses to overwrite an existing published copy
        //    and removes its partial file.
        let dir = scratch("rec-collide");
        let rec_dir = dir.join("rec");
        let target = dir.join("f.txt");
        fs::write(&target, b"original").unwrap();
        create_recovery_dir(&rec_dir).unwrap();
        let seq = 999_999;
        let published = rec_dir.join(format!("{}-{seq}-f.txt.vixrecover", std::process::id()));
        fs::write(&published, b"existing").unwrap();
        let err = publish_recovery_record_seq(&target, b"original", &rec_dir, seq).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert!(
            !rec_dir
                .join(format!(
                    "{}-{seq}-f.txt.vixrecover-partial",
                    std::process::id()
                ))
                .exists()
        );

        // 2. `sync_dir` on a missing path is a quiet no-op.
        sync_dir(&dir.join("missing-dir"));

        // 3. `write_private_temp_in` retries on AlreadyExists and fails when exhausted.
        let taken = dir.join(format!("p-{}-0.tmp", std::process::id()));
        fs::write(&taken, b"taken").unwrap();
        let err = write_private_temp_in(&dir, "p", b"x", 2, || 0).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        let err0 = write_private_temp_in(&dir, "p", b"x", 0, || 0).unwrap_err();
        assert_eq!(err0.kind(), io::ErrorKind::AlreadyExists);

        // 4. `stream_reader` retries `Interrupted`, propagates other errors, and enforces `max_bytes`.
        let noop_whole = || Ok(TextStream::Streamed);
        let mut out = String::new();
        let res = stream_reader(
            FlakyReader { step: 0 },
            16,
            &mut |chunk| out.push_str(chunk),
            noop_whole,
        )
        .unwrap();
        assert!(matches!(res, TextStream::Streamed));
        assert_eq!(out, "ok");

        let err = stream_reader(FailReader, 16, &mut |_| {}, noop_whole).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);

        // Growing past `max_bytes` during streaming returns `TooLarge`.
        let err =
            stream_reader(io::Cursor::new(b"0123456789"), 4, &mut |_| {}, noop_whole).unwrap_err();
        assert_eq!(TextReadError::from_io(&err), Some(TextReadError::TooLarge));
        // Exercise `noop_whole` via invalid UTF-8 fallback too.
        let mut sink = |s: &str| out.push_str(s);
        assert!(matches!(
            stream_reader(io::Cursor::new(&[0xffu8, 0xfe]), 16, &mut sink, noop_whole).unwrap(),
            TextStream::Streamed
        ));
        sink("");

        // 5. `decode_text` falls back to `String::from_utf8_lossy` when no BOM is
        //    present and `vix_encoding::detect` cannot round-trip the bytes
        //    (Shift_JIS text containing the non-canonical NEC-IBM pair `0xED 0x40`).
        let sjis = vix_encoding::TextEncoding::from_label("Shift_JIS").unwrap();
        let mut unmappable =
            vix_encoding::encode("これは日本語の普通のテキストファイルです。\n", sjis).unwrap();
        unmappable.extend_from_slice(&[0xED, 0x40]);
        let decoded = decode_text(unmappable, 1024).unwrap();
        assert!(decoded.lossy, "encoding={:?}", decoded.encoding);
        assert!(decoded.text.contains('\u{FFFD}'));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn l4_copy_recursive_root_destination_has_no_parent() {
        let dir = scratch("copy-root-dst");
        let file = dir.join("f.txt");
        fs::write(&file, "x").unwrap();
        assert!(copy_recursive(&file, Path::new("/")).is_err());
        #[cfg(unix)]
        {
            let link = dir.join("l");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(copy_recursive(&link, Path::new("/")).is_err());
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

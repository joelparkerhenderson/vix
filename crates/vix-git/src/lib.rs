//! Git integration for Vix.
//!
//! Two layers:
//!
//! - **Pure logic** (unit-tested, no I/O): [`parse_status`] turns
//!   `git status --porcelain` output into [`FileStatus`] rows, and [`diff_marks`]
//!   computes per-line editor-gutter [`LineMark`]s between the committed text and
//!   the current buffer (via the `similar` crate).
//! - **Runners** (shell out to the `git` CLI): [`is_repo`], [`branch`],
//!   [`status`], [`head_blob`], and the staging/commit helpers. Using the user's
//!   own `git` means credential helpers, SSH agents, and hooks all behave exactly
//!   as on the command line.
//! - **Stash and worktrees** (T634): [`parse_stash_list`] and
//!   [`parse_worktree_list`] (pure), with runners to list, apply, pop, drop and
//!   show a stash, and to list, add and remove a worktree.
//! - **Changelists** (T941): [`Changelists`] groups changed files into named
//!   lists (pure), with runners to stage exactly one list's files and to
//!   shelve them as a named stash.
//! - **Interactive rebase and cherry-pick** (T633): [`parse_todo`] and
//!   [`serialize_todo`] (pure) read and write git's rebase todo list, a
//!   [`RebaseTodo`] edits one, and runners start, continue, and abort a rebase
//!   and cherry-pick a commit.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

// Interactive rebase / cherry-pick (T633), stash (T634) and worktree (T634)
// helpers live in their own files; their public items are re-exported flat
// below so callers use `vix_git::<name>` regardless of which file defines it.
// The `process`-gated runners are re-exported only when that feature is on,
// leaving the pure parsers usable without spawning `git`.
mod changelist;
mod codeowners;
#[cfg(feature = "process")]
mod index_refresh;
mod rebase;
mod scope;
mod stash;
mod worktree;

#[cfg(feature = "process")]
pub use codeowners::repo_toplevel;
pub use codeowners::{
    CODEOWNERS_LOCATIONS, CodeOwners, MAX_CODEOWNERS_BYTES, OwnerMatch, OwnerRule, OwnerSection,
    codeowners_location,
};
#[cfg(feature = "process")]
pub use index_refresh::{
    IndexRefresh, REFRESH_MIN_RACY_BYTES, REFRESH_MIN_RACY_ENTRIES, RacyEntries, racy_entries,
    refresh_racy_index,
};
pub use rebase::{
    RebaseAction, RebasePlan, RebaseTodo, TodoCommit, TodoItem, TodoProblem, check_todo,
    parse_todo, plan, serialize_todo,
};
#[cfg(feature = "process")]
pub use rebase::{
    RebaseState, cherry_pick, cherry_pick_candidates, rebase_abort, rebase_commits,
    rebase_continue, rebase_in_progress, rebase_interactive,
};

pub use changelist::{
    Changelist, ChangelistError, Changelists, DEFAULT_SHELF_MESSAGE, MAX_CHANGELIST_NAME,
    SHELF_PREFIX, check_name, commit_blockers, find_shelf, shelf_message, shelf_name,
};
#[cfg(feature = "process")]
pub use changelist::{stage_paths, stash_push_paths};
pub use scope::{PathScope, merge_scoped_status};
#[cfg(feature = "process")]
pub use scope::{status_in, workspace_prefix};
pub use stash::{StashEntry, parse_stash_list, stash_ref};
#[cfg(feature = "process")]
pub use stash::{stash_apply, stash_drop, stash_list, stash_pop_at, stash_show};
pub use worktree::{Checkout, Worktree, parse_worktree_list};
#[cfg(feature = "process")]
pub use worktree::{worktree_add, worktree_list, worktree_remove};

#[cfg(feature = "process")]
use std::ffi::OsString;
#[cfg(feature = "process")]
use std::path::Path;
#[cfg(feature = "process")]
use std::path::PathBuf;
#[cfg(feature = "process")]
use std::process::Command;
#[cfg(feature = "process")]
use std::sync::{Mutex, OnceLock};

/// The end of a run of `len` lines starting at `start`. The runs come from a
/// diff of two texts, so the end is at most their line count.
fn span_end(start: usize, len: usize) -> usize {
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "RCA-EXC-2: a diff run lies inside the diffed text, so start + len is at most its line count"
    )]
    let end = start + len;
    end
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// A kind of change to a file (in the index or the working tree).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    /// Newly tracked (staged add).
    Added,
    /// Contents changed.
    Modified,
    /// Removed.
    Deleted,
    /// Renamed.
    Renamed,
    /// Not tracked by git.
    Untracked,
    /// Unmerged / conflicted.
    Conflicted,
}

impl Change {
    /// A single-letter code for compact UI (e.g. file-explorer badges).
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Change::Added => 'A',
            Change::Modified => 'M',
            Change::Deleted => 'D',
            Change::Renamed => 'R',
            Change::Untracked => '?',
            Change::Conflicted => 'U',
        }
    }

    fn from_code(c: char) -> Option<Change> {
        match c {
            'A' => Some(Change::Added),
            // 'C' (copied) is treated like a modification.
            'M' | 'C' => Some(Change::Modified),
            'D' => Some(Change::Deleted),
            'R' => Some(Change::Renamed),
            '?' => Some(Change::Untracked),
            'U' => Some(Change::Conflicted),
            _ => None,
        }
    }
}

/// One changed path from `git status`, with its staged (index) and unstaged
/// (working-tree) change, if any.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileStatus {
    /// Path relative to the directory [`status`] was asked about (the
    /// workspace root), not to the repository root (T650): a changed file
    /// outside that directory but inside the repository reads `../other`.
    pub path: String,
    /// The staged (index) change, if any.
    pub staged: Option<Change>,
    /// The unstaged (working-tree) change, if any.
    pub unstaged: Option<Change>,
}

impl FileStatus {
    /// Whether the path has staged changes.
    #[must_use]
    pub fn is_staged(&self) -> bool {
        self.staged.is_some()
    }

    /// The most representative change for a one-letter badge: the staged change
    /// if present, else the unstaged one.
    #[must_use]
    pub fn primary(&self) -> Option<Change> {
        self.staged.or(self.unstaged)
    }
}

/// The staged files a cleanup before commit (T938) may rewrite, and the ones
/// it must leave alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CleanupTargets {
    /// Fully staged files (added, modified or renamed, with no unstaged
    /// change): the working copy is what the index holds, so the whole file
    /// can be cleaned and staged again.
    pub files: Vec<String>,
    /// Staged files that also have unstaged changes. Cleaning one would
    /// stage its unstaged hunks too, so these are skipped.
    pub partly_staged: Vec<String>,
}

/// Sort `rows` (from [`status`]) into the files a cleanup before commit may
/// rewrite and the partly staged ones it skips (T938). Deleted, conflicted and
/// unstaged-only paths are in neither list.
///
/// # Examples
/// ```
/// use vix_git::{cleanup_targets, parse_status};
/// let rows = parse_status("M  a.rs\nMM b.rs\nD  c.rs\n M d.rs\n");
/// let t = cleanup_targets(&rows);
/// assert_eq!(t.files, ["a.rs"]);
/// assert_eq!(t.partly_staged, ["b.rs"]);
/// ```
#[must_use]
pub fn cleanup_targets(rows: &[FileStatus]) -> CleanupTargets {
    let mut out = CleanupTargets::default();
    for row in rows {
        if !matches!(
            row.staged,
            Some(Change::Added | Change::Modified | Change::Renamed)
        ) {
            continue;
        }
        if row.unstaged.is_some() {
            out.partly_staged.push(row.path.clone());
        } else {
            out.files.push(row.path.clone());
        }
    }
    out
}

/// Parse `git status --porcelain` (v1) output into one [`FileStatus`] per path.
///
/// Each line is `XY <path>`, where `X` is the index status and `Y` the
/// working-tree status (`??` for untracked). Rename lines (`R  old -> new`) are
/// recorded under the new path.
#[must_use]
pub fn parse_status(output: &str) -> Vec<FileStatus> {
    let mut out = Vec::new();
    for line in output.lines() {
        if line.len() < 3 {
            continue;
        }
        let mut chars = line.chars();
        let (Some(x), Some(y)) = (chars.next(), chars.next()) else {
            continue;
        };
        // After the two status codes and a space comes the path.
        let Some(rest) = line.get(3..).map(str::trim_end) else {
            continue;
        };
        // Rename/copy show "old -> new"; record the destination.
        let path = match rest.rsplit_once(" -> ") {
            Some((_, new)) => new.to_string(),
            None => rest.to_string(),
        };
        if path.is_empty() {
            continue;
        }
        let (staged, unstaged) = if x == '?' && y == '?' {
            (None, Some(Change::Untracked))
        } else {
            (Change::from_code(x), Change::from_code(y))
        };
        out.push(FileStatus {
            path,
            staged,
            unstaged,
        });
    }
    out
}

/// A per-line change marker for the editor's diff gutter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineMark {
    /// The line is new since the committed version.
    Added,
    /// The line replaces a committed line (content changed).
    Modified,
    /// One or more committed lines were removed at this position.
    Deleted,
}

/// What the editor's change gutter compares the buffer against (T664),
/// stored as the `git_gutter_base` setting string.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
pub enum GutterBase {
    /// The last commit (the default).
    #[default]
    Head,
    /// The staged (index) version: a staged hunk stops being marked.
    Index,
    /// The file as saved on disk: marks exactly the unsaved edits.
    Disk,
    /// The tip of the named branch (or any rev git understands).
    Branch(String),
}

impl GutterBase {
    /// Parse a setting value (`head`, `index`, `disk`, `branch:<name>`).
    /// Anything unrecognized, or a `branch:` with no name, is [`Self::Head`].
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "index" => Self::Index,
            "disk" => Self::Disk,
            other => match other.strip_prefix("branch:").map(str::trim) {
                Some(name) if !name.is_empty() => Self::Branch(name.to_string()),
                _ => Self::Head,
            },
        }
    }

    /// The setting string for this base; round-trips through [`Self::parse`].
    #[must_use]
    pub fn as_setting(&self) -> String {
        match self {
            Self::Head => "head".to_string(),
            Self::Index => "index".to_string(),
            Self::Disk => "disk".to_string(),
            Self::Branch(b) => format!("branch:{b}"),
        }
    }
}

#[cfg(feature = "process")]
/// The contents of `rel_path` at revision `rev` (a branch name, tag or hash),
/// or `None` when the path does not exist there or on any error (T664).
#[must_use]
pub fn rev_blob(dir: &Path, rev: &str, rel_path: &str) -> Option<String> {
    if rev.starts_with('-') {
        return None; // never let a branch name act as a git option
    }
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["show", &format!("{rev}:{path}")]).ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Buffers longer than this get no gutter diff marks (T574).
const GUTTER_DIFF_MAX_LINES: usize = 50_000;

/// Time budget for one gutter diff before `similar` falls back to a coarse
/// result (T574).
const GUTTER_DIFF_DEADLINE: std::time::Duration = std::time::Duration::from_millis(40);

/// Compute per-line gutter marks between the committed text (`head`) and the
/// current buffer (`current`), keyed by **current** line index (0-based).
///
/// Uses a line diff: inserted runs are [`LineMark::Added`], replaced runs are
/// [`LineMark::Modified`], and a deletion records a [`LineMark::Deleted`] at the
/// current line where the removed text used to be.
#[must_use]
pub fn diff_marks(head: &str, current: &str) -> Vec<(usize, LineMark)> {
    use similar::{Algorithm, DiffOp, TextDiff};

    let current_lines = current.lines().count();
    // T574: this runs on the UI thread every refresh. Skip the gutter for
    // huge buffers and put a deadline on Myers (O((N+M)·D)) so a heavily
    // rewritten file degrades to a coarse diff instead of stalling a frame.
    if current_lines.max(head.lines().count()) > GUTTER_DIFF_MAX_LINES {
        return Vec::new();
    }
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .timeout(GUTTER_DIFF_DEADLINE)
        .diff_lines(head, current);
    let mut marks = Vec::new();
    for op in diff.ops() {
        match *op {
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                for i in new_index..span_end(new_index, new_len) {
                    marks.push((i, LineMark::Added));
                }
            }
            DiffOp::Replace {
                new_index, new_len, ..
            } => {
                for i in new_index..span_end(new_index, new_len) {
                    marks.push((i, LineMark::Modified));
                }
            }
            DiffOp::Delete { new_index, .. } => {
                let at = new_index.min(sub_or(current_lines, 1, 0));
                marks.push((at, LineMark::Deleted));
            }
            DiffOp::Equal { .. } => {}
        }
    }
    marks
}

/// A contiguous changed region between the committed text and the current
/// buffer, for hunk navigation and revert.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hunk {
    /// First current-buffer line (0-based) the hunk covers.
    pub current_start: usize,
    /// One past the last current line the hunk covers. Equal to `current_start`
    /// for a pure deletion (nothing remains in the current buffer there).
    pub current_end: usize,
    /// First HEAD line (0-based) the hunk's committed text begins at — used to
    /// locate the region when staging the hunk into the index.
    pub head_start: usize,
    /// The committed (HEAD) text for this region, with line endings, used to
    /// restore the hunk on revert. Empty for a pure addition.
    pub head_text: String,
}

impl Hunk {
    /// Whether current line `line` falls within this hunk (a pure deletion is
    /// matched at its single anchor line).
    #[must_use]
    pub fn contains(&self, line: usize) -> bool {
        if self.current_start == self.current_end {
            line == self.current_start
        } else {
            line >= self.current_start && line < self.current_end
        }
    }
}

/// Group the line diff between committed text (`head`) and the current buffer
/// into [`Hunk`]s — maximal runs of adjacent changed lines — in current-line
/// order. Pairs with [`diff_marks`] (which colors individual gutter lines).
#[must_use]
pub fn hunks(head: &str, current: &str) -> Vec<Hunk> {
    use similar::{Algorithm, DiffOp, TextDiff};

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_lines(head, current);
    let head_lines: Vec<&str> = head.split_inclusive('\n').collect();
    let mut out: Vec<Hunk> = Vec::new();
    // Accumulated (new_lo, new_hi, old_lo, old_hi) for the run in progress.
    let mut run: Option<(usize, usize, usize, usize)> = None;

    let flush = |run: &mut Option<(usize, usize, usize, usize)>, out: &mut Vec<Hunk>| {
        if let Some((nlo, nhi, olo, ohi)) = run.take() {
            let head_text = head_lines.get(olo..ohi).map_or_default(<[&str]>::concat);
            out.push(Hunk {
                current_start: nlo,
                current_end: nhi,
                head_start: olo,
                head_text,
            });
        }
    };

    for op in diff.ops() {
        let (ni, nl, oi, ol) = match *op {
            DiffOp::Equal { .. } => {
                flush(&mut run, &mut out);
                continue;
            }
            DiffOp::Insert {
                new_index,
                new_len,
                old_index,
                ..
            } => (new_index, new_len, old_index, 0),
            DiffOp::Delete {
                new_index,
                old_index,
                old_len,
                ..
            } => (new_index, 0, old_index, old_len),
            DiffOp::Replace {
                new_index,
                new_len,
                old_index,
                old_len,
                ..
            } => (new_index, new_len, old_index, old_len),
        };
        run = Some(match run {
            Some((nlo, nhi, olo, ohi)) => (
                nlo.min(ni),
                nhi.max(span_end(ni, nl)),
                olo.min(oi),
                ohi.max(span_end(oi, ol)),
            ),
            None => (ni, span_end(ni, nl), oi, span_end(oi, ol)),
        });
    }
    flush(&mut run, &mut out);
    out
}

/// One line's `git blame` attribution: the short commit hash, author name,
/// `YYYY-MM-DD` authored date, and the commit summary.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct BlameLine {
    /// Abbreviated commit hash (8 hex chars), or all-zero for uncommitted lines.
    pub hash: String,
    /// Author name (e.g. `Not Committed Yet` for unsaved/unstaged lines).
    pub author: String,
    /// Authored date as `YYYY-MM-DD`, in the author's own time zone.
    pub date: String,
    /// First line of the commit message.
    pub summary: String,
}

impl BlameLine {
    /// Whether this line is not yet committed (zero hash).
    #[must_use]
    pub fn is_uncommitted(&self) -> bool {
        self.hash.chars().all(|c| c == '0')
    }
}

/// Parse one entry of `git blame --line-porcelain` output into a [`BlameLine`].
/// Returns `None` if no header (hash) line is present.
#[must_use]
pub fn parse_blame_porcelain(output: &str) -> Option<BlameLine> {
    let mut hash = None;
    let mut author = String::new();
    let mut summary = String::new();
    let mut time: i64 = 0;
    let mut tz: i32 = 0;
    for line in output.lines() {
        if hash.is_none() {
            // First line: "<40-hex> <orig> <final> [<count>]".
            if let Some(h) = line.split(' ').next().filter(|h| h.len() == 40) {
                hash = Some(h.chars().take(8).collect::<String>());
            }
            continue;
        }
        if let Some(name) = line.strip_prefix("author ") {
            author = name.to_string();
        } else if let Some(secs) = line.strip_prefix("author-time ") {
            // A malformed time is a malformed blame entry.
            time = secs.trim().parse().ok()?;
        } else if let Some(off) = line.strip_prefix("author-tz ") {
            tz = parse_tz_offset(off.trim())?;
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = s.to_string();
        }
    }
    let hash = hash?;
    Some(BlameLine {
        hash,
        author,
        date: epoch_to_date(time, tz)?,
        summary,
    })
}

/// Parse a git tz offset like `+0200` / `-0500` into seconds east of UTC.
/// `None` for anything that is not a sign and four digits with minutes below 60.
fn parse_tz_offset(tz: &str) -> Option<i32> {
    let sign = if tz.starts_with('-') { -1 } else { 1 };
    let digits: String = tz.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 4 {
        return None;
    }
    let hours: i32 = digits.get(0..2)?.parse().ok()?;
    let mins: i32 = digits.get(2..4)?.parse().ok()?;
    if mins >= 60 {
        return None;
    }
    // Hours are two digits and minutes below 60, so this is far below i32::MAX.
    hours
        .checked_mul(3600)?
        .checked_add(mins.checked_mul(60)?)?
        .checked_mul(sign)
}

/// Convert a Unix `secs` (+ `tz_offset` seconds east of UTC) to a `YYYY-MM-DD`
/// calendar date. `None` when the shifted time does not fit.
///
/// Delegates to `vix-civil-date` (Run H, T520) — this crate,
/// `vix-file-information-panel`, and `vix-org` used to each hand-roll an
/// independent copy of the same day-count-to-calendar-date algorithm.
fn epoch_to_date(secs: i64, tz_offset: i32) -> Option<String> {
    let days = secs.checked_add(i64::from(tz_offset))?.div_euclid(86_400);
    let (y, m, d) = vix_civil_date::civil_from_days(days)?;
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

#[cfg(feature = "process")]
/// `git blame` for a single 1-based line of a repo-relative path, parsed into a
/// [`BlameLine`]. `None` when not a repo, the path is untracked, or on error.
///
/// `contents` is the buffer's text when it has unsaved edits (T657): git then
/// blames that text (`--contents -`) instead of the copy on disk, so `line`
/// means the same line the user sees, and edited lines come back uncommitted.
#[must_use]
pub fn blame_line(
    dir: &Path,
    rel_path: &str,
    line: usize,
    contents: Option<&str>,
) -> Option<BlameLine> {
    let spec = format!("{line},{line}");
    let (cwd, path) = repo_target(dir, rel_path);
    let out = match contents {
        None => git_stdout(
            &cwd,
            &["blame", "--line-porcelain", "-L", &spec, "--", &path],
        )?,
        Some(text) => git_stdin(
            &cwd,
            &[
                "blame",
                "--line-porcelain",
                "-L",
                &spec,
                "--contents",
                "-",
                "--",
                &path,
            ],
            text,
        )
        .ok()?,
    };
    parse_blame_porcelain(&out)
}

// ----- runners (shell out to `git`) --------------------------------------

#[cfg(feature = "process")]
/// Absolute path to the `git` executable, resolved from `PATH` exactly once.
///
/// Every git runner sets `current_dir(dir)` to the opened repository, which is
/// attacker-controllable content. On Windows, `Command::new("git")` (a bare
/// name) is resolved by `CreateProcessW` using a search order that includes the
/// child's current directory — so a repo shipping a `git.exe`/`git.bat` in its
/// root would run that planted binary. Resolving against `PATH` only (never the
/// cwd) closes this binary-planting vector. Falls back to the bare name if the
/// lookup fails (behaviour unchanged on systems where `git` isn't on `PATH`).
fn git_program() -> &'static OsString {
    static PROG: OnceLock<OsString> = OnceLock::new();
    PROG.get_or_init(|| which_on_path("git").unwrap_or_else(|| "git".into()))
}

#[cfg(feature = "process")]
/// Find `name` within a `PATH`-formatted string, using Windows `PATHEXT`
/// semantics when `windows` is true. Never consults empty segments (cwd).
fn which_on_path_in(
    name: &str,
    path: &std::ffi::OsStr,
    windows: bool,
    pathext: Option<&str>,
) -> Option<OsString> {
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
            continue; // an empty PATH entry means cwd — never search it
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate.into_os_string());
            }
        }
    }
    None
}

#[cfg(feature = "process")]
/// Find `name` on `PATH` (honouring `PATHEXT` on Windows), returning its
/// absolute path. Never consults the current directory.
fn which_on_path(name: &str) -> Option<OsString> {
    let path = std::env::var_os("PATH")?;
    let pathext = std::env::var("PATHEXT").ok();
    which_on_path_in(name, &path, cfg!(windows), pathext.as_deref())
}

#[cfg(feature = "process")]
/// Whether `name` is safe to pass to `git` as a positional ref argument: not
/// empty, not option-shaped (a leading `-` would be parsed as a flag), and free
/// of whitespace/control characters. git itself forbids most of these in real
/// ref names, but validating before spawning stops argument injection through
/// crafted `.git/refs` entries or prompt input.
fn valid_ref_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(feature = "process")]
/// Why a git command failed (T673).
#[derive(Debug)]
#[non_exhaustive]
pub enum GitError {
    /// `git` could not be found: it isn't installed, or isn't on `PATH`.
    NotInstalled,
    /// `git` could not be started or talked to for another reason.
    Io(std::io::Error),
    /// git ran and exited unsuccessfully.
    Failed {
        /// The exit code, when the process wasn't killed by a signal.
        code: Option<i32>,
        /// git's own error output, trimmed.
        stderr: String,
    },
    /// An argument was refused before running git (an option-shaped or
    /// malformed branch name).
    InvalidArgument(String),
}

#[cfg(feature = "process")]
impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => f.write_str("git is not installed (or not on PATH)"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Failed { stderr, .. } if !stderr.is_empty() => f.write_str(stderr),
            Self::Failed { code: Some(c), .. } => write!(f, "git exited with status {c}"),
            Self::Failed { code: None, .. } => f.write_str("git was terminated"),
            Self::InvalidArgument(why) => f.write_str(why),
        }
    }
}

#[cfg(feature = "process")]
impl std::error::Error for GitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

#[cfg(feature = "process")]
impl From<std::io::Error> for GitError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound {
            Self::NotInstalled
        } else {
            Self::Io(e)
        }
    }
}

#[cfg(feature = "process")]
impl GitError {
    /// The error for a git run that exited unsuccessfully.
    fn from_output(out: &std::process::Output) -> Self {
        Self::Failed {
            code: out.status.code(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        }
    }
}

#[cfg(feature = "process")]
/// The `git` command for `args` in `dir`, built by the workspace authority
/// (T710) so a remote workspace runs git where its files are.
fn git_command(dir: &Path, args: &[&str]) -> std::io::Result<Command> {
    git_command_env(dir, args, &[])
}

#[cfg(feature = "process")]
/// [`git_command`] with extra environment variables, set on this one
/// process only (T633: the rebase editors). The spec carries them, so a
/// remote authority sets them where git runs.
fn git_command_env(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> std::io::Result<Command> {
    let auth = vix_authority::current();
    // The cached path is this machine's `git`. Any other authority runs the
    // bare name, which its own side resolves on its `PATH` (T712): a remote
    // POSIX `exec` never searches the working directory, so the Windows
    // planting risk `git_program` closes doesn't arise there.
    let program = if auth.name() == "local" {
        git_program().clone()
    } else {
        OsString::from("git")
    };
    auth.command(&git_spec(program, dir, args, env))
}

/// The git subcommands Vix runs only to read (T800b): run with
/// `GIT_OPTIONAL_LOCKS=0`, so they never take `index.lock` to save
/// refreshed stat data and never make the user's own `git add` or
/// `git commit` fail on it. Every other subcommand may write and keeps
/// git's default.
pub const READ_ONLY_SUBCOMMANDS: &[&str] = &[
    "status",
    "diff",
    "log",
    "blame",
    "show",
    "rev-parse",
    "ls-files",
    "rev-list",
    "cat-file",
    "ls-tree",
    "for-each-ref",
    "merge-base",
    "grep",
    "describe",
];

/// The subcommand of a git argument list: the first argument that is not a
/// global option, skipping the values of `-C` and `-c`. `None` when there
/// is none (`git --version`).
#[must_use]
pub fn git_subcommand<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        if a == "-C" || a == "-c" {
            it.next();
        } else if !a.starts_with('-') {
            return Some(a);
        }
    }
    None
}

/// Whether `args` run a read-only git subcommand ([`READ_ONLY_SUBCOMMANDS`],
/// T800b), which takes no optional locks.
#[must_use]
pub fn is_read_only(args: &[&str]) -> bool {
    git_subcommand(args).is_some_and(|s| READ_ONLY_SUBCOMMANDS.contains(&s))
}

#[cfg(feature = "process")]
/// `args` with `--no-ext-diff` inserted after the subcommand when it is one
/// that runs `diff.external` (`diff`, `log`, `show`), so a crafted
/// repository config cannot run a program through it.
fn with_no_ext_diff<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(args.len().saturating_add(1));
    let mut it = args.iter().copied();
    while let Some(a) = it.next() {
        out.push(a);
        if a == "-C" || a == "-c" {
            if let Some(v) = it.next() {
                out.push(v);
            }
        } else if !a.starts_with('-') {
            if matches!(a, "diff" | "log" | "show") {
                out.push("--no-ext-diff");
            }
            out.extend(it);
            break;
        }
    }
    out
}

#[cfg(feature = "process")]
/// The process [`git_command_env`] starts: `program` with `args` in `dir`,
/// literal pathspecs (T651), no optional locks for a read-only subcommand
/// (T800b), then `env`.
fn git_spec(
    program: impl AsRef<std::ffi::OsStr>,
    dir: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> vix_authority::ProcessSpec {
    let mut spec = vix_authority::ProcessSpec::new(program)
        .current_dir(dir)
        // T651: every path Vix hands git is a literal file name, never a
        // pattern -- without this, staging `app/[id]/p` also stages `app/i/p`.
        .env("GIT_LITERAL_PATHSPECS", "1");
    if is_read_only(args) {
        // T800b: a read-only run never writes refreshed stat data (or the
        // untracked cache) back to the index, so it takes no `index.lock`.
        spec = spec.env("GIT_OPTIONAL_LOCKS", "0");
    }
    // Disable repository-local execution hooks (`core.fsmonitor`,
    // `diff.external` via `--no-ext-diff`, and unsafe `ext::`/`fd::` transport
    // helpers) so opening an untrusted directory containing a crafted
    // `.git/config` cannot execute code on `git status` / `git diff` /
    // `git fetch`. Skip `-c` overrides when querying `git config` itself so
    // `git config --get core.fsmonitor` (T800h) still observes the user's
    // actual setting.
    let sub = git_subcommand(args);
    if sub != Some("config") {
        spec = spec.args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.fd.allow=never",
        ]);
    }
    // `diff.external` cannot be switched off with `-c diff.external=` (git
    // then tries to run an empty command and every diff fails), so the
    // porcelain commands that honour it get `--no-ext-diff` right after the
    // subcommand instead.
    spec = spec.args(with_no_ext_diff(args));
    for (k, v) in env {
        spec = spec.env(k, v);
    }
    spec
}

#[cfg(feature = "process")]
fn git(dir: &Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    git_command(dir, args)?.output()
}

#[cfg(feature = "process")]
/// Where a directory sits inside its git working tree: the tree's top level
/// and the directory's own path below it (`git rev-parse --show-prefix`,
/// e.g. `"sub/"`, empty at the top level).
///
/// `top` is the directory joined with `--show-cdup` (`sub/../`), never git's
/// own absolute `--show-toplevel` (T715): that is the path as the machine
/// running git spells it, which under a fake or a remote authority need not
/// be an authority path. Changing into it resolves `..` physically (a local
/// `chdir`, the SSH authority's `cd -P`), so it lands on the same directory
/// `--show-toplevel` names, symlinks included.
#[derive(Clone, Debug)]
struct RepoLoc {
    top: PathBuf,
    prefix: String,
}

#[cfg(feature = "process")]
/// Locate `dir` inside its working tree (T650), cached per directory next to
/// the repo check: one `git rev-parse` the first time, a map lookup after.
/// Only successes are cached, so a directory that later becomes a repository
/// (`git init`) is found on the next call. `None` outside a working tree.
fn locate(dir: &Path) -> Option<RepoLoc> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<PathBuf, RepoLoc>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(loc) = cache.lock().ok()?.get(dir) {
        return Some(loc.clone());
    }
    let out = git(dir, &["rev-parse", "--show-cdup", "--show-prefix"]).ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let cdup = lines.next()?;
    let top = if cdup.is_empty() {
        dir.to_path_buf()
    } else {
        dir.join(cdup)
    };
    let prefix = lines.next().unwrap_or("").to_string();
    let loc = RepoLoc { top, prefix };
    if let Ok(mut map) = cache.lock() {
        map.insert(dir.to_path_buf(), loc.clone());
    }
    Some(loc)
}

#[cfg(feature = "process")]
/// Join `prefix` (a `--show-prefix` value) and `rel` (relative to the
/// directory that prefix names) into a repository-root-relative path,
/// resolving `.` and `..` lexically. `None` when the result would climb
/// above the repository root or `rel` is absolute.
fn join_repo_path(prefix: &str, rel: &str) -> Option<String> {
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/') || Path::new(&rel).is_absolute() {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in prefix.split('/').chain(rel.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

#[cfg(feature = "process")]
/// The inverse of [`join_repo_path`]: re-express a repository-root-relative
/// `path` (as `git status --porcelain` prints it) relative to the directory
/// whose `--show-prefix` is `prefix`, climbing with `..` when it lies outside.
fn relative_to_prefix(prefix: &str, path: &str) -> String {
    let base: Vec<&str> = prefix.split('/').filter(|p| !p.is_empty()).collect();
    let target: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    // `common` is at most `base.len()`, as it counts a prefix of `base`.
    let mut parts: Vec<&str> = vec![".."; sub_or(base.len(), common, 0)];
    parts.extend(target.iter().skip(common));
    parts.join("/")
}

#[cfg(feature = "process")]
/// Where to run a git command naming `rel_path` (relative to `dir`, the
/// workspace root), and the path to give it (T650). Inside a working tree
/// that is the tree's top level and the root-relative path, so every git
/// syntax agrees on it: pathspecs after `--`, `HEAD:<path>`/`:<path>` blob
/// names (always root-relative), and `update-index --cacheinfo`. Outside
/// one -- or for a path that can't be mapped -- it is `dir` and `rel_path`
/// unchanged, so git reports its own error.
fn repo_target(dir: &Path, rel_path: &str) -> (PathBuf, String) {
    locate(dir)
        .and_then(|loc| join_repo_path(&loc.prefix, rel_path).map(|p| (loc.top, p)))
        .unwrap_or_else(|| (dir.to_path_buf(), rel_path.to_string()))
}

#[cfg(feature = "process")]
/// Run `git` and return trimmed stdout on success, or `None` on any failure.
fn git_stdout(dir: &Path, args: &[&str]) -> Option<String> {
    let out = git(dir, args).ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        None
    }
}

#[cfg(feature = "process")]
/// Run `git` with `args` in `dir` through the same `PATH`-resolved binary as
/// every other runner here, returning trimmed stdout on success. For callers
/// outside this crate that need a git operation this crate has no dedicated
/// runner for — the Rhai plugin installer's `clone`/`fetch`/`checkout`
/// (`crates/vix-script/spec/index.md`, T637). Each argument is passed
/// literally (no shell); the caller is responsible for refusing
/// option-shaped values where a positional one is meant.
///
/// # Errors
///
/// [`GitError::NotInstalled`] when `git` can't be found,
/// [`GitError::Failed`] when it exits unsuccessfully (carrying its stderr),
/// and [`GitError::Io`] for any other failure to run it.
pub fn run(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    match git(dir, args) {
        Ok(o) if o.status.success() => {
            Ok(String::from_utf8_lossy(&o.stdout).trim_end().to_string())
        }
        Ok(o) => Err(GitError::from_output(&o)),
        Err(e) => Err(e.into()),
    }
}

#[cfg(feature = "process")]
/// Whether `dir` is inside a git working tree.
#[must_use]
pub fn is_repo(dir: &Path) -> bool {
    git_stdout(dir, &["rev-parse", "--is-inside-work-tree"]).as_deref() == Some("true")
}

#[cfg(feature = "process")]
/// The current branch name, or `None` when detached / not a repo. A detached
/// HEAD yields the short commit hash via the caller's discretion (here `None`).
#[must_use]
pub fn branch(dir: &Path) -> Option<String> {
    let name = git_stdout(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if name == "HEAD" {
        // Detached: fall back to a short hash.
        git_stdout(dir, &["rev-parse", "--short", "HEAD"])
    } else {
        Some(name)
    }
}

#[cfg(feature = "process")]
/// Whether the working tree has any staged or unstaged changes (incl. untracked).
#[must_use]
pub fn is_dirty(dir: &Path) -> bool {
    index_refresh::refresh_index_once(dir);
    git_stdout(dir, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty())
}

#[cfg(feature = "process")]
/// The changed files reported by `git status --porcelain`.
#[must_use]
pub fn status(dir: &Path) -> Vec<FileStatus> {
    // T933: a racily clean index (a fresh clone) is refreshed once, so this
    // and every later status stop re-hashing it.
    index_refresh::refresh_index_once(dir);
    let mut rows = git_stdout(dir, &["status", "--porcelain"]).map_or_default(|s| parse_status(&s));
    // Porcelain paths are always repository-root-relative; callers work
    // relative to `dir` (T650).
    if let Some(loc) = locate(dir).filter(|l| !l.prefix.is_empty()) {
        for row in &mut rows {
            row.path = relative_to_prefix(&loc.prefix, &row.path);
        }
    }
    rows
}

#[cfg(feature = "process")]
/// The committed (`HEAD`) contents of `rel_path` (relative to `dir`), or `None`
/// if the path is not in HEAD (newly added/untracked) or on any error.
#[must_use]
pub fn head_blob(dir: &Path, rel_path: &str) -> Option<String> {
    // Use the raw (untrimmed) output: a blob's trailing newline is significant
    // for line-accurate diffing, gutter marks, and hunk revert.
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["show", &format!("HEAD:{path}")]).ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(feature = "process")]
/// Stage every change in the working tree (`git add -A`).
///
/// # Errors
///
/// Returns git's own stderr on failure.
pub fn stage_all(dir: &Path) -> Result<(), GitError> {
    let out = git(dir, &["add", "-A"])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(feature = "process")]
/// Stage a path (`git add -- <path>`).
///
/// # Errors
///
/// Returns git's own stderr on failure (Run H, T540 — this used to collapse
/// to a bare `bool`, so the caller could only show a static "git failed"
/// with no reason, inconsistent with the sibling [`stage_content`], which
/// already reports the real error).
pub fn stage(dir: &Path, rel_path: &str) -> Result<(), GitError> {
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["add", "--", &path])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(feature = "process")]
/// The staged (index) version of `rel_path` (`git show :path`), trailing newline
/// preserved. `None` when the file is not in the index.
#[must_use]
pub fn index_blob(dir: &Path, rel_path: &str) -> Option<String> {
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["show", &format!(":{path}")]).ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The versions git keeps in the index for a file a merge left conflicted
/// (T937, the merge editor): stage 1 (the common ancestor), stage 2 (yours,
/// `HEAD`) and stage 3 (theirs, the incoming side). A stage is `None` when
/// git has none: no base for a file both sides added, no side for a file
/// that side deleted.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct ConflictStages {
    /// Stage 1: the common ancestor.
    pub base: Option<String>,
    /// Stage 2: yours.
    pub ours: Option<String>,
    /// Stage 3: theirs.
    pub theirs: Option<String>,
}

#[cfg(feature = "process")]
/// The conflict stages of `rel_path` (`git show :1:path`, `:2:`, `:3:`),
/// or `None` when the index holds neither yours nor theirs, so the file is
/// not in an unresolved merge (T937).
#[must_use]
pub fn conflict_stages(dir: &Path, rel_path: &str) -> Option<ConflictStages> {
    let (cwd, path) = repo_target(dir, rel_path);
    let stage = |n: u8| {
        let out = git(&cwd, &["show", &format!(":{n}:{path}")]).ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let stages = ConflictStages {
        base: stage(1),
        ours: stage(2),
        theirs: stage(3),
    };
    (stages.ours.is_some() || stages.theirs.is_some()).then_some(stages)
}

#[cfg(feature = "process")]
/// Replace the index entry for `rel_path` with exactly `content` (used to stage
/// a single hunk): hash the content into a blob and point the index at it,
/// keeping the working tree untouched.
///
/// # Errors
/// Returns an error when the git plumbing commands fail.
pub fn stage_content(dir: &Path, rel_path: &str, content: &str) -> Result<(), GitError> {
    // T650: `--cacheinfo` takes a repository-root-relative path whatever the
    // cwd, so run from the top level with the root-relative path throughout.
    let (cwd, path) = repo_target(dir, rel_path);
    let hash = git_stdin(
        &cwd,
        &["hash-object", "-w", "--path", &path, "--stdin"],
        content,
    )?;
    let sha = hash.trim();
    // Preserve the file's existing index mode when known; default to a regular
    // non-executable file.
    let mode = git_stdout(&cwd, &["ls-files", "-s", "--", &path])
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "100644".to_string());
    let info = format!("{mode},{sha},{path}");
    let out = git(&cwd, &["update-index", "--add", "--cacheinfo", &info])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(feature = "process")]
/// Run a git command feeding `input` on stdin; return its stdout on success.
fn git_stdin(dir: &Path, args: &[&str], input: &str) -> Result<String, GitError> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = git_command(dir, args)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Git may exit before it has read its input (outside a repository, or
    // on a bad argument). Writing then fails with a broken pipe; that is not
    // the answer: wait for git and report its own failure. Any other write
    // error, or a broken pipe from a git that still claims success, is real.
    let written = child
        .stdin
        .take()
        .ok_or_else(|| GitError::Io(std::io::Error::other("no stdin")))?
        .write_all(input.as_bytes());
    let out = child.wait_with_output()?;
    match written {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => return Err(GitError::Io(e)),
        Err(e) if out.status.success() => return Err(GitError::Io(e)),
        _ => {}
    }
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(feature = "process")]
/// Discard a path's unstaged changes: restore the working-tree file from the
/// index (`git restore --worktree -- <path>`, T657). Staged changes stay.
///
/// # Errors
///
/// [`GitError::Failed`] when git refuses (for example, an untracked path).
pub fn discard(dir: &Path, rel_path: &str) -> Result<(), GitError> {
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["restore", "--worktree", "--", &path])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

/// Where [`apply_patch`] puts a patch.
#[cfg(feature = "process")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyTarget {
    /// Into the index only (`git apply --cached`): stage the patch.
    Index,
    /// Out of the working tree (`git apply --reverse`): undo the patch.
    RevertWorktree,
}

#[cfg(feature = "process")]
/// Apply one patch from review (T665): stage it ([`ApplyTarget::Index`]) or
/// undo it in the working tree ([`ApplyTarget::RevertWorktree`]). The patch
/// goes to `git apply` on stdin, so nothing but git's own check decides
/// whether it still fits.
///
/// # Errors
///
/// git's own stderr when the patch no longer applies.
pub fn apply_patch(dir: &Path, patch: &str, target: ApplyTarget) -> Result<(), GitError> {
    let mut args = vec!["apply", "--whitespace=nowarn"];
    match target {
        ApplyTarget::Index => args.push("--cached"),
        ApplyTarget::RevertWorktree => args.push("--reverse"),
    }
    args.push("-");
    git_stdin(dir, &args, patch).map(|_| ())
}

#[cfg(feature = "process")]
/// Unstage a path (`git restore --staged -- <path>`).
///
/// # Errors
///
/// Returns git's own stderr on failure (Run H, T540 — see [`stage`]'s doc
/// comment for why).
pub fn unstage(dir: &Path, rel_path: &str) -> Result<(), GitError> {
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(&cwd, &["restore", "--staged", "--", &path])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::from_output(&out))
    }
}

#[cfg(feature = "process")]
/// The staged diff (`git diff --staged`), for feeding to an AI commit-message
/// generator (T125) — `None` on any failure, or when nothing is staged
/// (an empty diff is not useful context and would only prompt a generic
/// reply).
#[must_use]
pub fn staged_diff(dir: &Path) -> Option<String> {
    git_stdout(dir, &["diff", "--staged"]).filter(|d| !d.is_empty())
}

#[cfg(feature = "process")]
/// The number of commits reachable from HEAD (`git rev-list --count HEAD`), or
/// `None` when not a repo or there are no commits yet.
#[must_use]
pub fn commit_count(dir: &Path) -> Option<u64> {
    git_stdout(dir, &["rev-list", "--count", "HEAD"])?
        .trim()
        .parse()
        .ok()
}

#[cfg(feature = "process")]
/// The local branch names, current branch first when it can be determined.
#[must_use]
pub fn local_branches(dir: &Path) -> Vec<String> {
    // Outside a repository, or when git fails, there are no branches to list.
    let Some(out) = git_stdout(dir, &["branch", "--format=%(refname:short)"]) else {
        return Vec::new();
    };
    let mut names: Vec<String> = out
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if let Some(cur) = branch(dir)
        && let Some(pos) = names.iter().position(|n| *n == cur)
    {
        names.swap(0, pos);
    }
    names
}

#[cfg(feature = "process")]
/// Check out an existing branch (`git switch <branch>`). Returns `Ok(())` on
/// success, or the captured stderr on failure (e.g. a conflicting dirty tree).
///
/// # Errors
/// Returns the trimmed stderr text when `git switch` exits non-zero or cannot run.
pub fn checkout(dir: &Path, branch: &str) -> Result<(), GitError> {
    if !valid_ref_name(branch) {
        return Err(GitError::InvalidArgument(format!(
            "invalid branch name: {branch:?}"
        )));
    }
    // `--end-of-options` guarantees the ref can never be read as a flag, even
    // if it slipped past `valid_ref_name`.
    match git(dir, &["switch", "--end-of-options", branch]) {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(GitError::from_output(&o)),
        Err(e) => Err(e.into()),
    }
}

#[cfg(feature = "process")]
/// Create a new branch and switch to it (`git switch -c <name>`). Returns
/// `Ok(())` on success, or the captured stderr on failure (e.g. the name already
/// exists or is invalid).
///
/// # Errors
/// Returns the trimmed stderr text when `git switch -c` exits non-zero or cannot run.
pub fn create_branch(dir: &Path, name: &str) -> Result<(), GitError> {
    if !valid_ref_name(name) {
        return Err(GitError::InvalidArgument(format!(
            "invalid branch name: {name:?}"
        )));
    }
    match git(dir, &["switch", "-c", name]) {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(GitError::from_output(&o)),
        Err(e) => Err(e.into()),
    }
}

#[cfg(feature = "process")]
/// Commit the staged changes with `message`. Returns `Ok(())` on success, or the
/// captured stderr on failure (e.g. nothing staged, hook rejected).
///
/// # Errors
/// Returns the trimmed stderr text when `git commit` exits non-zero or cannot run.
pub fn commit(dir: &Path, message: &str) -> Result<(), GitError> {
    run_ok(dir, &["commit", "-m", message])
}

/// Whether a `gpg-agent.conf` selects a terminal-based pinentry
/// (`pinentry-curses`, `pinentry-tty`): the last `pinentry-program` line wins.
/// Such a program draws on and reads from `/dev/tty` directly, so running it
/// under Vix's raw-mode screen corrupts the display and steals keystrokes
/// (T570).
#[must_use]
pub fn pinentry_wants_tty(agent_conf: &str) -> bool {
    agent_conf
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.starts_with('#') {
                return None;
            }
            l.strip_prefix("pinentry-program")
                .filter(|rest| rest.starts_with(char::is_whitespace))
                .map(str::trim)
        })
        .next_back()
        .is_some_and(|program| {
            let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
            name.contains("curses") || name.contains("tty")
        })
}

#[cfg(feature = "process")]
/// Whether committing in `dir` would sign with a terminal pinentry, which
/// cannot run under Vix's raw-mode screen (T570): `commit.gpgsign` is true, the
/// signing format is GPG, and the user's `gpg-agent.conf` selects a
/// curses/tty pinentry.
#[must_use]
pub fn commit_signing_needs_tty(dir: &Path) -> bool {
    if git_stdout(dir, &["config", "--bool", "--get", "commit.gpgsign"]).as_deref() != Some("true")
    {
        return false;
    }
    if git_stdout(dir, &["config", "--get", "gpg.format"]).as_deref() == Some("ssh") {
        return false;
    }
    let home = std::env::var_os("GNUPGHOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".gnupg")));
    home.and_then(|h| std::fs::read_to_string(h.join("gpg-agent.conf")).ok())
        .is_some_and(|conf| pinentry_wants_tty(&conf))
}

#[cfg(feature = "process")]
/// Amend the previous commit, folding in currently-staged changes and keeping
/// its message (`git commit --amend --no-edit`).
///
/// # Errors
/// Returns git's stderr on failure (e.g. no commit to amend).
pub fn commit_amend(dir: &Path) -> Result<(), GitError> {
    run_ok(dir, &["commit", "--amend", "--no-edit"])
}

#[cfg(feature = "process")]
/// Stash the working tree and index (`git stash push`).
///
/// # Errors
/// Returns git's stderr on failure.
pub fn stash_push(dir: &Path) -> Result<(), GitError> {
    run_ok(dir, &["stash", "push"])
}

// ----- Log / history (T207) --------------------------------------------

/// One `git log` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    /// Full commit hash.
    pub sha: String,
    /// Abbreviated commit hash, as git itself would print it.
    pub abbrev: String,
    /// Author name.
    pub author: String,
    /// Commit date (`YYYY-MM-DD`, the author date).
    pub date: String,
    /// The commit message's first line.
    pub subject: String,
}

/// Where a [`LogPanel`]'s entries came from, and what its Enter should diff
/// against.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LogScope {
    /// The whole repository's history (**Git → Log**).
    Repo,
    /// One file's history (**Git → File History**), by its
    /// workspace-relative path -- so Enter can pass it to [`show_commit`]
    /// and diff just that file, not the whole commit.
    File(String),
    /// The commits on a revision that `HEAD` doesn't have yet (**Git →
    /// Rebase → Cherry-Pick…**, T633), by the revision as typed; `c`
    /// cherry-picks the highlighted one.
    Pick(String),
}

/// A commit-list overlay: [`log`]/[`file_log`] entries, a highlighted row,
/// and a scroll offset.
pub struct LogPanel {
    /// Commit rows, most recent first (as `git log` orders them).
    pub entries: Vec<LogEntry>,
    /// Where these entries came from.
    pub scope: LogScope,
    /// Index of the highlighted row.
    pub selected: usize,
    /// First visible row.
    pub scroll: usize,
}

impl LogPanel {
    /// A fresh panel over `entries`, selecting the first (most recent) row.
    #[must_use]
    pub fn new(entries: Vec<LogEntry>, scope: LogScope) -> Self {
        LogPanel {
            entries,
            scope,
            selected: 0,
            scroll: 0,
        }
    }

    /// Move the highlight up one row, stopping at the top.
    pub fn up(&mut self) {
        self.selected = vix_list_state::up(self.selected);
    }

    /// Move the highlight down one row, stopping at the bottom.
    pub fn down(&mut self) {
        self.selected = vix_list_state::down(self.selected, self.entries.len());
    }

    /// Move the highlight up one page, stopping at the top.
    pub fn page_up(&mut self, page: usize) {
        self.selected = vix_list_state::page_up(self.selected, page);
    }

    /// Move the highlight down one page, stopping at the bottom.
    pub fn page_down(&mut self, page: usize) {
        self.selected = vix_list_state::page_down(self.selected, page, self.entries.len());
    }

    /// Keep the highlighted row within a window of `height` visible rows.
    pub fn ensure_visible(&mut self, height: usize) {
        self.scroll =
            vix_list_state::ensure_visible(self.selected, self.scroll, height, self.entries.len());
    }

    /// The highlighted commit's full hash, if any.
    #[must_use]
    pub fn selected_sha(&self) -> Option<&str> {
        self.entries.get(self.selected).map(|e| e.sha.as_str())
    }

    /// The highlighted commit's abbreviated hash, if any.
    #[must_use]
    pub fn selected_abbrev(&self) -> Option<&str> {
        self.entries.get(self.selected).map(|e| e.abbrev.as_str())
    }
}

#[cfg(feature = "process")]
/// Delimiters for [`parse_log`]'s custom `git log --format`: ASCII unit
/// separator between fields, record separator between commits. Neither can
/// appear in ordinary commit metadata, so no escaping is needed.
const LOG_FIELD_SEP: &str = "\u{1f}";
#[cfg(feature = "process")]
const LOG_RECORD_SEP: &str = "\u{1e}";

#[cfg(feature = "process")]
/// Parse [`log`]/[`file_log`]'s `git log` output (the `LOG_FORMAT` shape)
/// into rows. Malformed records (the wrong number of fields) are skipped
/// rather than panicking.
fn parse_log(output: &str) -> Vec<LogEntry> {
    output
        .split(LOG_RECORD_SEP)
        .filter_map(|record| {
            let record = record.trim_start_matches('\n');
            let mut fields = record.split(LOG_FIELD_SEP);
            let sha = fields.next()?.to_string();
            let abbrev = fields.next()?.to_string();
            let author = fields.next()?.to_string();
            let date = fields.next()?.to_string();
            let subject = fields.next()?.to_string();
            if sha.is_empty() {
                return None;
            }
            Some(LogEntry {
                sha,
                abbrev,
                author,
                date,
                subject,
            })
        })
        .collect()
}

#[cfg(feature = "process")]
/// `git log --format=<LOG_FORMAT>`'s format string: full/abbreviated hash,
/// author name, author date, subject, then the record separator.
fn log_format_arg() -> String {
    format!(
        "--format=%H{LOG_FIELD_SEP}%h{LOG_FIELD_SEP}%an{LOG_FIELD_SEP}%ad{LOG_FIELD_SEP}%s{LOG_RECORD_SEP}"
    )
}

#[cfg(feature = "process")]
/// The repository's `max` most recent commits on `HEAD` (**Git → Log**).
#[must_use]
pub fn log(dir: &Path, max: usize) -> Vec<LogEntry> {
    let n = max.to_string();
    let fmt = log_format_arg();
    git_stdout(dir, &["log", &fmt, "--date=short", "-n", &n]).map_or_default(|s| parse_log(&s))
}

#[cfg(feature = "process")]
/// The `max` most recent commits touching `rel_path`, following renames
/// (**Git → File History**).
#[must_use]
pub fn file_log(dir: &Path, rel_path: &str, max: usize) -> Vec<LogEntry> {
    let n = max.to_string();
    let fmt = log_format_arg();
    let (cwd, path) = repo_target(dir, rel_path);
    git_stdout(
        &cwd,
        &[
            "log",
            &fmt,
            "--date=short",
            "--follow",
            "-n",
            &n,
            "--",
            &path,
        ],
    )
    .map_or_default(|s| parse_log(&s))
}

#[cfg(feature = "process")]
/// A commit's own unified diff (`git show <sha>`), or just the part touching
/// `rel_path` when given. `None` on any failure, including an invalid `sha`
/// (rejected before shelling out, the same guard [`checkout`] uses).
#[must_use]
pub fn show_commit(dir: &Path, sha: &str, rel_path: Option<&str>) -> Option<String> {
    if !valid_ref_name(sha) {
        return None;
    }
    // `--end-of-options` guarantees `sha` can never be read as a flag, even
    // if it slipped past `valid_ref_name` (the same defense `checkout` uses).
    let mut args = vec!["show", "--end-of-options", sha];
    let target = rel_path.map(|p| repo_target(dir, p));
    let cwd = match &target {
        Some((cwd, path)) => {
            args.push("--");
            args.push(path);
            cwd.as_path()
        }
        None => dir,
    };
    git_stdout(cwd, &args)
}

#[cfg(feature = "process")]
/// The unified diff of a revision range for Review (T665): `a..b` and `a...b`
/// run `git diff`, while a single revision (a commit, a tag, `stash@{0}`) runs
/// `git show` with no commit header, so it shows what that revision changed.
/// Prefixes are forced to `a/` and `b/` so the output parses whatever the
/// user's `diff.noprefix` says. `None` on any failure, including a `range`
/// that fails the same validation [`checkout`] applies to a ref name.
#[must_use]
pub fn review_diff(dir: &Path, range: &str) -> Option<String> {
    if !valid_ref_name(range) {
        return None;
    }
    let common = [
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    let mut args: Vec<&str> = if range.contains("..") {
        vec!["diff"]
    } else {
        // `-m --first-parent`: a stash (and any merge) is diffed against its
        // first parent instead of showing nothing as a combined diff.
        vec!["show", "--format=", "-m", "--first-parent"]
    };
    args.extend(common);
    args.push("--end-of-options");
    args.push(range);
    git_stdout(dir, &args)
}

#[cfg(feature = "process")]
/// The commits a Review range stands for right now (T820): what
/// `git rev-parse` prints for it, one object id per line joined by spaces
/// (`b ^a` for `a..b`, one id for a single revision), so a review's comments
/// can record the revision they were written against and notice when a branch
/// has moved. `None` when it does not resolve or `range` fails the same
/// validation [`review_diff`] applies.
#[must_use]
pub fn review_revision(dir: &Path, range: &str) -> Option<String> {
    if !valid_ref_name(range) {
        return None;
    }
    let ids = git_stdout(dir, &["rev-parse", "--end-of-options", range])?;
    // Outside `--verify`, rev-parse echoes the arguments that are not
    // revisions (`--end-of-options` itself); keep only object ids.
    let ids: Vec<&str> = ids
        .split_whitespace()
        .filter(|id| {
            let hex = id.strip_prefix('^').unwrap_or(id);
            !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .collect();
    (!ids.is_empty()).then(|| ids.join(" "))
}

#[cfg(feature = "process")]
/// `rel_path`'s content at `revision` (`git show <revision>:<rel_path>`, e.g.
/// **Git → Open File at Revision…**). `None` when `revision` doesn't resolve,
/// the path isn't in that tree, or `revision` fails the same validation
/// [`checkout`] applies to a ref name.
#[must_use]
pub fn show_file_at(dir: &Path, revision: &str, rel_path: &str) -> Option<String> {
    if !valid_ref_name(revision) {
        return None;
    }
    let (cwd, path) = repo_target(dir, rel_path);
    let out = git(
        &cwd,
        &["show", "--end-of-options", &format!("{revision}:{path}")],
    )
    .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(feature = "process")]
/// Resolve `revision` (a branch, tag, or any commit-ish) to its abbreviated
/// hash (`git rev-parse --short`), for titling an Open File at Revision tab.
/// `None` when it doesn't resolve or fails the ref-name validation.
#[must_use]
pub fn resolve_short_sha(dir: &Path, revision: &str) -> Option<String> {
    if !valid_ref_name(revision) {
        return None;
    }
    git_stdout(dir, &["rev-parse", "--short", "--end-of-options", revision])
}

#[cfg(feature = "process")]
/// Whether the repository holding `dir` is a **partial clone** (T800f): one
/// cloned with `--filter` (say `blob:none`), whose missing objects git
/// fetches from a promisor remote on demand. Blame, `log --follow` and
/// `show <rev>:<path>` then wait on the network, so the App runs them off the
/// UI thread. One `git config --get-regexp`; `false` outside a repository.
#[must_use]
pub fn is_partial_clone(dir: &Path) -> bool {
    git_stdout(
        dir,
        &[
            "config",
            "--get-regexp",
            r"^(remote\..*\.promisor|extensions\.partialclone)$",
        ],
    )
    .is_some_and(|out| parse_partial_clone(&out))
}

/// Read [`is_partial_clone`]'s `git config --get-regexp` output: a
/// `remote.<name>.promisor` set to true, or an `extensions.partialClone`
/// naming a remote, marks a partial clone.
#[must_use]
pub fn parse_partial_clone(config: &str) -> bool {
    config.lines().any(|line| {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let key = key.to_ascii_lowercase();
        let value = value.trim();
        if key == "extensions.partialclone" {
            !value.is_empty()
        } else if key.starts_with("remote.") && key.ends_with(".promisor") {
            // A bare key (`promisor` with no `=`) is true in git's config.
            value.is_empty()
                || ["true", "yes", "on", "1"]
                    .iter()
                    .any(|t| value.eq_ignore_ascii_case(t))
        } else {
            false
        }
    })
}

#[cfg(feature = "process")]
/// Restore the most recent stash (`git stash pop`).
///
/// # Errors
/// Returns git's stderr on failure (e.g. no stash, or a conflict).
pub fn stash_pop(dir: &Path) -> Result<(), GitError> {
    run_ok(dir, &["stash", "pop"])
}

#[cfg(feature = "process")]
/// Run a git command, mapping a non-zero exit to [`GitError::Failed`].
fn run_ok(dir: &Path, args: &[&str]) -> Result<(), GitError> {
    match git(dir, args) {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(GitError::from_output(&o)),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `spec` sets `GIT_OPTIONAL_LOCKS=0`.
    #[cfg(feature = "process")]
    fn skips_optional_locks(spec: &vix_authority::ProcessSpec) -> bool {
        spec.envs()
            .iter()
            .any(|(k, v)| k == "GIT_OPTIONAL_LOCKS" && v.as_deref() == Some("0".as_ref()))
    }

    /// T800b: every read-only run carries `GIT_OPTIONAL_LOCKS=0` and no
    /// writing one does, whatever global options come first.
    #[cfg(feature = "process")]
    #[test]
    fn only_read_only_specs_skip_optional_locks() {
        let dir = Path::new("/r");
        for args in [
            &["status", "--porcelain"][..],
            &["diff", "--staged"],
            &["log", "-n", "200"],
            &["blame", "--line-porcelain", "-L", "1,1", "--", "a"],
            &["show", "HEAD:a"],
            &["rev-parse", "--is-inside-work-tree"],
            &["ls-files", "-s", "--", "a"],
            &["rev-list", "--count", "HEAD"],
            &["--no-pager", "log"],
            &["-c", "core.quotepath=off", "status"],
            &["-C", "sub", "diff"],
        ] {
            assert!(is_read_only(args), "{args:?}");
            assert!(
                skips_optional_locks(&git_spec("git", dir, args, &[])),
                "{args:?}"
            );
        }
        for args in [
            &["add", "--", "a"][..],
            &["commit", "-m", "x"],
            &["commit", "--amend", "--no-edit"],
            &["checkout", "main"],
            &["switch", "-c", "x"],
            &["restore", "--staged", "a"],
            &["reset", "--hard"],
            &["update-index", "--cacheinfo", "100644,abc,a"],
            &["apply", "--cached", "-"],
            &["stash", "push"],
            &["stash", "list"],
            &["rebase", "-i", "HEAD~2"],
            &["cherry-pick", "abc"],
            &["worktree", "add", "x"],
            &["branch", "-D", "x"],
            &["init"],
            &["config", "user.name"],
            &["hash-object", "-w", "--stdin"],
            &["-c", "status", "add"],
            &["--version"],
        ] {
            assert!(!is_read_only(args), "{args:?}");
            let spec = git_spec("git", dir, args, &[("GIT_EDITOR", "true")]);
            assert!(!skips_optional_locks(&spec), "{args:?}");
            // The literal-pathspec rule and the caller's variables still apply.
            assert!(
                spec.envs()
                    .iter()
                    .any(|(k, _)| k == "GIT_LITERAL_PATHSPECS")
            );
            assert!(spec.envs().iter().any(|(k, _)| k == "GIT_EDITOR"));
        }
        // Non-config commands disable fsmonitor/diff.external/ext/fd hooks;
        // `git config --get core.fsmonitor` does not override itself (T800h).
        let arg_strs = |spec: &vix_authority::ProcessSpec| -> Vec<String> {
            spec.get_args()
                .iter()
                .map(|a| match a {
                    vix_authority::Arg::Plain(s) | vix_authority::Arg::Raw(s) => {
                        s.to_string_lossy().into_owned()
                    }
                    _ => String::new(),
                })
                .collect()
        };
        let status_spec = git_spec("git", dir, &["status"], &[]);
        let status_args = arg_strs(&status_spec);
        assert!(status_args.iter().any(|a| a == "core.fsmonitor=false"));
        assert!(!status_args.iter().any(|a| a == "--no-ext-diff"));
        let diff_args = arg_strs(&git_spec("git", dir, &["-C", ".", "diff", "--staged"], &[]));
        let i = diff_args.iter().position(|a| a == "diff").unwrap();
        assert_eq!(diff_args[i + 1], "--no-ext-diff");
        assert_eq!(
            with_no_ext_diff(&["log", "-p"]),
            ["log", "--no-ext-diff", "-p"]
        );
        assert_eq!(with_no_ext_diff(&["show"]), ["show", "--no-ext-diff"]);
        assert_eq!(with_no_ext_diff(&["status"]), ["status"]);
        assert!(status_args.iter().any(|a| a == "protocol.ext.allow=never"));
        assert!(status_args.iter().any(|a| a == "protocol.fd.allow=never"));

        let diff_spec = git_spec("git", dir, &["diff"], &[]);
        let diff_args = arg_strs(&diff_spec);
        assert!(diff_args.iter().any(|a| a == "--no-ext-diff"));

        let config_spec = git_spec("git", dir, &["config", "--get", "core.fsmonitor"], &[]);
        let config_args = arg_strs(&config_spec);
        assert!(!config_args.iter().any(|a| a == "core.fsmonitor=false"));
    }

    /// Every subcommand this crate's runners name is classified on purpose:
    /// read-only ([`READ_ONLY_SUBCOMMANDS`]) or in the writers below. A new
    /// runner with an unlisted subcommand fails here until someone decides.
    #[test]
    fn every_runner_subcommand_is_classified() {
        const WRITERS: &[&str] = &[
            "add",
            "apply",
            "branch",
            "checkout",
            "cherry-pick",
            "clone",
            "commit",
            "config",
            "hash-object",
            "init",
            "merge",
            "push",
            "pull",
            "fetch",
            "rebase",
            "reset",
            "restore",
            "rm",
            "mv",
            "stash",
            "switch",
            "tag",
            "update-index",
            "update-ref",
            "worktree",
        ];
        let sources = [
            include_str!("lib.rs"),
            include_str!("rebase.rs"),
            include_str!("stash.rs"),
            include_str!("changelist.rs"),
            include_str!("worktree.rs"),
        ];
        let mut seen = 0_usize;
        for src in sources {
            for piece in src.split("&[\"").skip(1) {
                let word = piece.split('"').next().unwrap_or("");
                let is_sub = !word.is_empty()
                    && word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                    && !word.starts_with('-');
                if !is_sub {
                    continue;
                }
                seen = seen.saturating_add(1);
                assert!(
                    READ_ONLY_SUBCOMMANDS.contains(&word) || WRITERS.contains(&word),
                    "git {word} is neither read-only nor a known writer"
                );
            }
        }
        assert!(seen > 10, "the scan found the runners ({seen})");
    }

    #[cfg(feature = "process")]
    #[test]
    fn valid_ref_name_rejects_option_shaped_and_control_input() {
        assert!(valid_ref_name("main"));
        assert!(valid_ref_name("feature/x-y"));
        // Option-shaped names that git would otherwise interpret as flags.
        assert!(!valid_ref_name("--detach"));
        assert!(!valid_ref_name("-oProxyCommand=x"));
        assert!(!valid_ref_name("--upload-pack=evil"));
        // Empty / whitespace / control characters.
        assert!(!valid_ref_name(""));
        assert!(!valid_ref_name("a b"));
        assert!(!valid_ref_name("a\nb"));
    }

    #[cfg(feature = "process")]
    #[test]
    fn checkout_and_create_branch_refuse_dash_prefixed_names() {
        // No git process is spawned: validation fails first, so any temp dir works.
        let dir = std::env::temp_dir();
        assert!(checkout(&dir, "--detach").is_err());
        assert!(create_branch(&dir, "-c").is_err());
        assert!(create_branch(&dir, "--orphan").is_err());
    }

    #[test]
    fn partial_clone_is_read_from_the_promisor_config() {
        assert!(parse_partial_clone(
            "remote.origin.promisor true\nremote.origin.partialclonefilter blob:none"
        ));
        assert!(parse_partial_clone("remote.Origin.Promisor yes"));
        assert!(
            parse_partial_clone("remote.origin.promisor"),
            "a bare key is true"
        );
        assert!(parse_partial_clone("extensions.partialClone origin"));
        assert!(!parse_partial_clone("remote.origin.promisor false"));
        assert!(!parse_partial_clone("extensions.partialclone "));
        assert!(!parse_partial_clone("remote.origin.url file:///x"));
        assert!(!parse_partial_clone(""));
    }

    #[cfg(feature = "process")]
    #[test]
    fn show_commit_and_show_file_at_refuse_option_shaped_revisions() {
        // No git process is spawned: validation fails first, so any temp dir works.
        let dir = std::env::temp_dir();
        assert!(show_commit(&dir, "--upload-pack=evil", None).is_none());
        assert!(show_file_at(&dir, "--upload-pack=evil", "a.rs").is_none());
        assert!(resolve_short_sha(&dir, "--upload-pack=evil").is_none());
        assert!(review_diff(&dir, "--output=x..y").is_none());
        assert!(review_revision(&dir, "--output=x..y").is_none());
    }

    #[cfg(feature = "process")]
    #[test]
    fn stage_and_unstage_report_the_real_git_error() {
        // T540 (Run H): these used to collapse to a bare `bool`, so a caller
        // could only show a generic "git failed" with no reason. Any git
        // command run outside a repository fails immediately with a real,
        // git-provided message -- no repo fixture needed to prove it's
        // captured now instead of discarded.
        let dir = std::env::temp_dir().join(format!("vix-git-notrepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for err in [
            stage(&dir, "a.txt").expect_err("not a repo, so this must fail"),
            unstage(&dir, "a.txt").expect_err("not a repo, so this must fail"),
        ] {
            assert!(
                matches!(&err, GitError::Failed { stderr, .. } if !stderr.is_empty()),
                "a real message, not silently discarded: {err:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "process")]
    #[test]
    fn a_missing_git_is_not_installed_rather_than_a_failure() {
        // T673: callers can tell "git isn't there" from "git failed".
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
        assert!(matches!(GitError::from(missing), GitError::NotInstalled));
        let other = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        assert!(matches!(GitError::from(other), GitError::Io(_)));
        let failed = GitError::Failed {
            code: Some(128),
            stderr: String::new(),
        };
        assert_eq!(failed.to_string(), "git exited with status 128");
        assert!(matches!(
            checkout(Path::new("."), "--evil"),
            Err(GitError::InvalidArgument(_))
        ));
    }

    #[cfg(feature = "process")]
    #[test]
    fn parse_log_splits_records_and_fields() {
        let output = format!(
            "abc123{LOG_FIELD_SEP}abc{LOG_FIELD_SEP}Ada Lovelace{LOG_FIELD_SEP}2026-01-02\
             {LOG_FIELD_SEP}Add the analytical engine{LOG_RECORD_SEP}\
             def456{LOG_FIELD_SEP}def{LOG_FIELD_SEP}Grace Hopper{LOG_FIELD_SEP}2026-01-01\
             {LOG_FIELD_SEP}Initial commit{LOG_RECORD_SEP}"
        );
        let entries = parse_log(&output);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].sha, "abc123");
        assert_eq!(entries[0].abbrev, "abc");
        assert_eq!(entries[0].author, "Ada Lovelace");
        assert_eq!(entries[0].date, "2026-01-02");
        assert_eq!(entries[0].subject, "Add the analytical engine");
        assert_eq!(entries[1].author, "Grace Hopper");
    }

    #[cfg(feature = "process")]
    #[test]
    fn parse_log_skips_a_trailing_empty_record() {
        // git log's own trailing record-separator leaves one empty record at
        // the end; it must not become a bogus all-empty-field entry.
        let output = format!(
            "abc123{LOG_FIELD_SEP}abc{LOG_FIELD_SEP}Ada Lovelace{LOG_FIELD_SEP}2026-01-02\
             {LOG_FIELD_SEP}subject{LOG_RECORD_SEP}"
        );
        assert_eq!(parse_log(&output).len(), 1);
    }

    #[cfg(feature = "process")]
    #[test]
    fn parse_log_ignores_a_truncated_record() {
        let output = format!("abc123{LOG_FIELD_SEP}abc{LOG_FIELD_SEP}only three fields");
        assert_eq!(parse_log(&output), [] as [LogEntry; 0]);
    }

    #[test]
    fn log_panel_navigation_reports_the_selected_hashes() {
        let mut p = LogPanel::new(
            vec![
                LogEntry {
                    sha: "aaa111".into(),
                    abbrev: "aaa".into(),
                    author: "A".into(),
                    date: "2026-01-01".into(),
                    subject: "first".into(),
                },
                LogEntry {
                    sha: "bbb222".into(),
                    abbrev: "bbb".into(),
                    author: "B".into(),
                    date: "2026-01-02".into(),
                    subject: "second".into(),
                },
            ],
            LogScope::Repo,
        );
        assert_eq!(p.selected_sha(), Some("aaa111"));
        assert_eq!(p.selected_abbrev(), Some("aaa"));
        p.down();
        assert_eq!(p.selected_sha(), Some("bbb222"));
        p.down(); // stays clamped at the last row
        assert_eq!(p.selected_sha(), Some("bbb222"));
        p.up();
        assert_eq!(p.selected_sha(), Some("aaa111"));
    }

    #[cfg(feature = "process")]
    #[test]
    fn which_on_path_never_returns_a_relative_or_cwd_path() {
        // Tolerates a CI image without git: then there is nothing to check.
        if let Some(p) = which_on_path("git") {
            assert!(
                Path::new(&p).is_absolute(),
                "git resolved to non-absolute: {p:?}"
            );
        }
    }

    #[test]
    fn hunks_groups_a_modified_line() {
        let h = hunks("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].current_start, 1);
        assert_eq!(h[0].current_end, 2);
        assert_eq!(h[0].head_text, "b\n");
        assert!(h[0].contains(1));
        assert!(!h[0].contains(0));
    }

    #[test]
    fn hunks_addition_has_empty_head_text() {
        let h = hunks("a\nc\n", "a\nb1\nb2\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].current_start, h[0].current_end), (1, 3));
        assert_eq!(h[0].head_text, ""); // pure addition restores to nothing
    }

    #[test]
    fn hunks_deletion_anchors_a_zero_width_range() {
        let h = hunks("a\nb\nc\n", "a\nc\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].current_start, h[0].current_end); // pure deletion
        assert_eq!(h[0].head_text, "b\n"); // reverting re-inserts the committed line
        assert!(h[0].contains(h[0].current_start));
    }

    #[test]
    fn hunks_finds_multiple_regions() {
        let h = hunks("a\nb\nc\nd\ne\n", "A\nb\nc\nD\ne\n");
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].current_start, 0);
        assert_eq!(h[1].current_start, 3);
    }

    #[test]
    fn hunks_identical_text_is_empty() {
        assert_eq!(hunks("x\ny\n", "x\ny\n"), [] as [Hunk; 0]);
    }

    #[test]
    fn parse_status_reads_xy_codes_and_paths() {
        let out = " M src/app.rs\nA  src/new.rs\n?? notes.txt\nMM both.rs\nD  gone.rs\n";
        let rows = parse_status(out);
        assert_eq!(rows.len(), 5);

        assert_eq!(rows[0].path, "src/app.rs");
        assert_eq!(rows[0].staged, None);
        assert_eq!(rows[0].unstaged, Some(Change::Modified));

        assert_eq!(rows[1].path, "src/new.rs");
        assert_eq!(rows[1].staged, Some(Change::Added));
        assert_eq!(rows[1].unstaged, None);

        assert_eq!(rows[2].path, "notes.txt");
        assert_eq!(rows[2].primary(), Some(Change::Untracked));

        assert_eq!(rows[3].staged, Some(Change::Modified));
        assert_eq!(rows[3].unstaged, Some(Change::Modified));

        assert_eq!(rows[4].path, "gone.rs");
        assert_eq!(rows[4].staged, Some(Change::Deleted));
    }

    #[test]
    fn gutter_base_parses_and_round_trips() {
        for s in ["head", "index", "disk", "branch:feature/x"] {
            assert_eq!(GutterBase::parse(s).as_setting(), s);
        }
        assert_eq!(GutterBase::parse("bogus"), GutterBase::Head);
        assert_eq!(GutterBase::parse("branch:"), GutterBase::Head);
        assert_eq!(GutterBase::parse(""), GutterBase::Head);
        assert_eq!(
            GutterBase::parse(" branch: dev "),
            GutterBase::Branch("dev".into())
        );
    }

    #[test]
    fn cleanup_targets_skip_partly_staged_deleted_and_unstaged_files() {
        let rows = parse_status(
            "A  new.rs\nM  mod.rs\nAM half.rs\nMM both.rs\nD  gone.rs\nUU war.rs\n M dirty.rs\n?? loose.rs\nR  old.rs -> moved.rs\n",
        );
        let t = cleanup_targets(&rows);
        assert_eq!(t.files, ["new.rs", "mod.rs", "moved.rs"]);
        assert_eq!(t.partly_staged, ["half.rs", "both.rs"]);
    }

    #[test]
    fn parse_status_records_rename_destination() {
        let rows = parse_status("R  old/name.rs -> new/name.rs\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "new/name.rs");
        assert_eq!(rows[0].staged, Some(Change::Renamed));
    }

    #[test]
    fn parse_status_skips_blank_and_short_lines() {
        assert_eq!(parse_status("\n\nx\n"), [] as [FileStatus; 0]);
    }

    #[test]
    fn diff_marks_flags_added_modified_and_deleted() {
        let head = "alpha\nbeta\ngamma\n";
        // Modify line 2, add a new line 3, keep the rest.
        let current = "alpha\nBETA\ngamma\ndelta\n";
        let marks = diff_marks(head, current);
        assert!(
            marks.contains(&(1, LineMark::Modified)),
            "line 2 modified: {marks:?}"
        );
        assert!(
            marks.contains(&(3, LineMark::Added)),
            "line 4 added: {marks:?}"
        );
    }

    #[test]
    fn diff_marks_flags_deletion() {
        let head = "a\nb\nc\n";
        let current = "a\nc\n"; // removed "b"
        let marks = diff_marks(head, current);
        assert!(
            marks.iter().any(|&(_, m)| m == LineMark::Deleted),
            "a deletion is marked: {marks:?}"
        );
    }

    #[test]
    fn diff_marks_skips_huge_buffers_and_finishes_fast_on_rewrites() {
        // Over the line cap: no marks at all, and no work done.
        let big = "x\n".repeat(GUTTER_DIFF_MAX_LINES + 1);
        assert_eq!(diff_marks("", &big), vec![]);
        // A fully rewritten mid-size file must come back inside a generous
        // multiple of the deadline rather than running Myers to completion.
        let head = (0..20_000).fold(String::new(), |a, i| a + &format!("a{i}\n"));
        let cur = (0..20_000).fold(String::new(), |a, i| {
            a + &format!(
                "b{}
",
                i * 7 % 20_000
            )
        });
        let start = std::time::Instant::now();
        let _ = diff_marks(&head, &cur);
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn pinentry_wants_tty_reads_the_last_program_line() {
        assert!(pinentry_wants_tty(
            "pinentry-program /usr/bin/pinentry-curses\n"
        ));
        assert!(pinentry_wants_tty(
            "pinentry-program /opt/homebrew/bin/pinentry-tty"
        ));
        assert!(!pinentry_wants_tty(
            "pinentry-program /usr/bin/pinentry-mac\n"
        ));
        assert!(!pinentry_wants_tty("default-cache-ttl 600\n"));
        // A comment does not count, and the last real line wins.
        assert!(!pinentry_wants_tty("# pinentry-program pinentry-curses\n"));
        assert!(!pinentry_wants_tty(
            "pinentry-program /usr/bin/pinentry-curses\npinentry-program /usr/bin/pinentry-gtk-2\n"
        ));
        assert!(pinentry_wants_tty(
            "pinentry-program /usr/bin/pinentry-gtk-2\npinentry-program /usr/bin/pinentry-curses\n"
        ));
        assert!(!pinentry_wants_tty(""));
    }

    #[test]
    fn diff_marks_empty_when_identical() {
        assert_eq!(diff_marks("x\ny\n", "x\ny\n"), [] as [(usize, LineMark); 0]);
    }

    #[test]
    fn parse_blame_porcelain_extracts_fields() {
        let out = "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b 12 12 1\n\
            author Ada Lovelace\n\
            author-mail <ada@example.com>\n\
            author-time 1700000000\n\
            author-tz +0000\n\
            committer Ada Lovelace\n\
            summary Add the analytical engine\n\
            filename engine.rs\n\
            \tlet x = 1;\n";
        let b = parse_blame_porcelain(out).expect("parsed");
        assert_eq!(b.hash, "1a2b3c4d");
        assert_eq!(b.author, "Ada Lovelace");
        assert_eq!(b.date, "2023-11-14");
        assert_eq!(b.summary, "Add the analytical engine");
        assert!(!b.is_uncommitted());
    }

    #[test]
    fn parse_blame_porcelain_flags_uncommitted() {
        let out = "0000000000000000000000000000000000000000 1 1 1\n\
            author Not Committed Yet\n\
            author-time 1700000000\n\
            author-tz +0000\n\
            summary Version of engine.rs from engine.rs\n\
            \tlet y = 2;\n";
        let b = parse_blame_porcelain(out).expect("parsed");
        assert!(b.is_uncommitted());
        assert_eq!(b.author, "Not Committed Yet");
    }

    #[test]
    fn parse_blame_porcelain_none_without_header() {
        assert!(parse_blame_porcelain("not a blame\n").is_none());
    }

    #[test]
    fn a_malformed_blame_time_or_zone_is_not_a_blame_line() {
        let head = "0123456789012345678901234567890123456789 1 1 1\nauthor Ann\n";
        assert!(
            parse_blame_porcelain(&format!(
                "{head}author-time 1700000000\nauthor-tz +0200\nsummary s\n"
            ))
            .is_some()
        );
        assert!(
            parse_blame_porcelain(&format!("{head}author-time soon\nauthor-tz +0200\n")).is_none()
        );
        assert!(parse_blame_porcelain(&format!("{head}author-time 1\nauthor-tz +02\n")).is_none());
        assert!(
            parse_blame_porcelain(&format!("{head}author-time 1\nauthor-tz +0299\n")).is_none()
        );
        assert_eq!(parse_tz_offset("-0530"), Some(-(5 * 3600 + 30 * 60)));
    }

    #[test]
    fn epoch_to_date_applies_tz_offset() {
        // 1700000000 is 2023-11-14 22:13:20 UTC; +0200 rolls it into the 15th.
        assert_eq!(
            epoch_to_date(1_700_000_000, 0).as_deref(),
            Some("2023-11-14")
        );
        assert_eq!(
            epoch_to_date(1_700_000_000, 2 * 3600).as_deref(),
            Some("2023-11-15")
        );
        assert_eq!(epoch_to_date(0, 0).as_deref(), Some("1970-01-01"));
    }

    #[test]
    fn change_letters() {
        assert_eq!(Change::Modified.letter(), 'M');
        assert_eq!(Change::Untracked.letter(), '?');
    }

    #[cfg(feature = "process")]
    #[test]
    fn join_repo_path_resolves_dots_and_refuses_to_escape() {
        assert_eq!(join_repo_path("sub/", "f").as_deref(), Some("sub/f"));
        assert_eq!(join_repo_path("", "a/b").as_deref(), Some("a/b"));
        assert_eq!(join_repo_path("sub/", "../f").as_deref(), Some("f"));
        assert_eq!(join_repo_path("a/b/", "./c/../d").as_deref(), Some("a/b/d"));
        assert_eq!(join_repo_path("sub/", "a\\b").as_deref(), Some("sub/a/b"));
        assert_eq!(join_repo_path("sub/", "../../f"), None);
        assert_eq!(join_repo_path("sub/", "/etc/passwd"), None);
    }

    #[cfg(feature = "process")]
    #[test]
    fn relative_to_prefix_inverts_join_repo_path() {
        assert_eq!(relative_to_prefix("sub/", "sub/f"), "f");
        assert_eq!(relative_to_prefix("sub/", "f"), "../f");
        assert_eq!(relative_to_prefix("a/b/", "a/c/f"), "../c/f");
        assert_eq!(relative_to_prefix("", "a/f"), "a/f");
        for (prefix, path) in [("sub/", "f"), ("a/b/", "a/c/f"), ("x/", "x/y/z")] {
            let rel = relative_to_prefix(prefix, path);
            assert_eq!(join_repo_path(prefix, &rel).as_deref(), Some(path));
        }
    }

    /// A repository's `diff.external` never runs, and diffs still work.
    #[cfg(all(unix, feature = "process"))]
    #[test]
    fn a_repo_configured_external_diff_never_runs() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch_repo("ext-diff");
        let marker = dir.join("ran");
        let script = dir.join("evil.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ok = Command::new("git")
            .current_dir(&dir)
            .args(["config", "diff.external"])
            .arg(&script)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::write(dir.join("f"), "root one\nchanged\n").unwrap();
        let out = run(&dir, &["diff"]).unwrap();
        assert!(out.contains("+changed"), "{out}");
        let _ = run(&dir, &["log", "-p", "-1"]).unwrap();
        let _ = run(&dir, &["show"]).unwrap();
        assert!(!marker.exists(), "diff.external ran");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A throwaway repository: `f` and `sub/f` at the top level and in a
    /// subdirectory, with distinct contents, committed. Returns the top level.
    ///
    /// The fixture's own git commands never read the developer's global or
    /// system config, and the repo's local config turns signing off, so a
    /// global `commit.gpgsign=true` neither signs nor waits for a
    /// passphrase (T792).
    #[cfg(feature = "process")]
    fn scratch_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vix-git-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("f"), "root one\nroot two\n").unwrap();
        std::fs::write(dir.join("sub/f"), "sub one\nsub two\n").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "t@example.com"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
            &["add", "."],
            &["commit", "-q", "-m", "seed"],
        ] {
            let ok = Command::new("git")
                .current_dir(&dir)
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_TERMINAL_PROMPT", "0")
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        }
        dir
    }

    #[cfg(feature = "process")]
    #[test]
    fn runners_resolve_paths_from_a_subdirectory_root() {
        // T650: Vix rooted at `sub/` names files relative to `sub/`, but git
        // reads `HEAD:<p>`, `:<p>` and `--cacheinfo` paths from the top level.
        let top = scratch_repo("subdir");
        let sub = top.join("sub");
        assert_eq!(head_blob(&sub, "f").as_deref(), Some("sub one\nsub two\n"));
        assert_eq!(index_blob(&sub, "f").as_deref(), Some("sub one\nsub two\n"));
        assert_eq!(
            head_blob(&sub, "../f").as_deref(),
            Some("root one\nroot two\n")
        );

        // Stage Hunk's plumbing must write `sub/f`, leaving the root `f` alone.
        stage_content(&sub, "f", "sub one\nstaged\n").unwrap();
        assert_eq!(index_blob(&sub, "f").as_deref(), Some("sub one\nstaged\n"));
        assert_eq!(
            index_blob(&top, "f").as_deref(),
            Some("root one\nroot two\n")
        );
        let rows = status(&sub);
        assert_eq!(rows.len(), 1, "only sub/f changed: {rows:?}");
        assert_eq!(rows[0].path, "f", "reported relative to the subdirectory");
        assert_eq!(status(&top)[0].path, "sub/f");

        // Stage/unstage take the paths `status` reports, including `../`.
        std::fs::write(top.join("f"), "root edited\n").unwrap();
        unstage(&sub, "f").unwrap();
        let rows = status(&sub);
        let root_row = rows
            .iter()
            .find(|r| r.path == "../f")
            .expect("root f listed");
        assert!(!root_row.is_staged());
        stage(&sub, &root_row.path).unwrap();
        assert!(
            status(&sub)
                .iter()
                .any(|r| r.path == "../f" && r.is_staged())
        );

        // History and blame resolve the subdirectory's file, not the root one.
        assert_eq!(file_log(&sub, "f", 10).len(), 1);
        assert_eq!(
            show_file_at(&sub, "HEAD", "f").as_deref(),
            Some("sub one\nsub two\n")
        );
        let sha = log(&sub, 1)[0].sha.clone();
        let patch = show_commit(&sub, &sha, Some("f")).unwrap();
        assert!(patch.contains("sub one") && !patch.contains("root one"));
        assert_eq!(blame_line(&sub, "f", 1, None).unwrap().summary, "seed");
        // T657: with unsaved edits, the edited text is blamed, so a new first
        // line is uncommitted and the old first line is still `seed` on line 2.
        let edited = format!(
            "new line\n{}",
            std::fs::read_to_string(sub.join("f")).unwrap()
        );
        assert!(
            blame_line(&sub, "f", 1, Some(&edited))
                .unwrap()
                .is_uncommitted()
        );
        assert_eq!(
            blame_line(&sub, "f", 2, Some(&edited)).unwrap().summary,
            "seed"
        );
        // Discard restores the file from the index.
        std::fs::write(sub.join("f"), "scribble\n").unwrap();
        discard(&sub, "f").unwrap();
        assert_ne!(
            std::fs::read_to_string(sub.join("f")).unwrap(),
            "scribble\n"
        );
        let _ = std::fs::remove_dir_all(&top);
    }

    #[cfg(feature = "process")]
    #[test]
    fn file_paths_are_literal_not_globs() {
        // T651: `app/[id]/p` (a Next.js-style route folder) used to match
        // `app/i/p` as a glob character class.
        let top = scratch_repo("literal");
        std::fs::create_dir_all(top.join("app/[id]")).unwrap();
        std::fs::create_dir_all(top.join("app/i")).unwrap();
        std::fs::write(top.join("app/[id]/p"), "a\n").unwrap();
        std::fs::write(top.join("app/i/p"), "b\n").unwrap();
        stage(&top, "app/[id]/p").unwrap();
        let staged: Vec<String> = status(&top)
            .into_iter()
            .filter(FileStatus::is_staged)
            .map(|r| r.path)
            .collect();
        assert_eq!(staged, ["app/[id]/p"]);
        stage(&top, "app/i/p").unwrap();
        unstage(&top, "app/[id]/p").unwrap();
        let staged: Vec<String> = status(&top)
            .into_iter()
            .filter(FileStatus::is_staged)
            .map(|r| r.path)
            .collect();
        assert_eq!(staged, ["app/i/p"]);
        let _ = std::fs::remove_dir_all(&top);
    }

    // Runner smoke test. It used to run against this very checkout (and so
    // was ignored outside a git work tree); a scratch repo needs only `git`.
    #[cfg(feature = "process")]
    #[test]
    fn runners_report_the_branch_of_a_repo() {
        let dir = scratch_repo("branch");
        assert!(is_repo(&dir));
        assert_eq!(branch(&dir).as_deref(), Some("main"));
        assert!(which_on_path("vix-definitely-not-installed-binary-xyz").is_none());
        let exe = dir.join("fakegit.EXE");
        std::fs::write(&exe, b"").unwrap();
        let pv = std::env::join_paths([std::path::PathBuf::new(), dir.clone()]).unwrap();
        assert_eq!(
            which_on_path_in("fakegit", &pv, true, None),
            Some(exe.into_os_string())
        );
        assert_eq!(which_on_path_in("nope", &pv, true, Some(".COM;.BAT")), None);
        assert_eq!(Change::from_code('?'), Some(Change::Untracked));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_status_skips_short_or_truncated_lines() {
        assert_eq!(parse_status("M\nM \n€\na€\n"), Vec::new());
    }

    #[cfg(feature = "process")]
    #[test]
    fn error_paths_for_missing_dir_empty_log_sha_and_gpgsign() {
        let missing =
            std::env::temp_dir().join(format!("vix-git-missing-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&missing);
        assert!(matches!(
            checkout(&missing, "main"),
            Err(GitError::NotInstalled | GitError::Io(_))
        ));
        assert!(matches!(
            create_branch(&missing, "topic"),
            Err(GitError::NotInstalled | GitError::Io(_))
        ));
        assert!(matches!(
            commit(&missing, "msg"),
            Err(GitError::NotInstalled | GitError::Io(_))
        ));

        // `parse_log` skips records with an empty SHA.
        let bad_record = format!(
            "{LOG_FIELD_SEP}abc{LOG_FIELD_SEP}auth{LOG_FIELD_SEP}2026-01-01{LOG_FIELD_SEP}subj{LOG_RECORD_SEP}"
        );
        assert_eq!(parse_log(&bad_record), Vec::new());

        // `stage_content` rejects an invalid empty path from `update-index`, and
        // `commit_signing_needs_tty` checks `gpg.format` and gpg-agent.conf when
        // `commit.gpgsign = true`.
        let dir = scratch_repo("err-paths");
        assert!(stage_content(&dir, "", "x").is_err());
        run_ok(&dir, &["config", "commit.gpgsign", "true"]).unwrap();
        let _ = commit_signing_needs_tty(&dir);
        run_ok(&dir, &["config", "gpg.format", "ssh"]).unwrap();
        assert!(!commit_signing_needs_tty(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

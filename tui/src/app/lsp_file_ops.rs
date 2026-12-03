//! File operations and language servers (T623, `crates/vix-lsp/spec`): the
//! explorer's moves, copies, deletes and the directory editor's renames,
//! creates and deletes first ask servers for their `will*Files` edits (held
//! for at most [`FILE_OP_WAIT`]), then tell them with `did*Files`; and a
//! bounded recursive scan lets servers' registered `**/*.x` file watchers see
//! files nobody has open. The scan walks the tree on a worker thread
//! (T830): the event loop starts it and picks up its changes on a later
//! poll, so a large workspace never stalls a frame.
//!
//! One operation can be held at a time. While it waits, the work that would
//! follow is parked as a [`FileOpCont`] and run when the last server has
//! answered or the wait runs out; a second operation started meanwhile goes
//! ahead without waiting.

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

use crate::geo::{Geo, later};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::lsp_core::file_ops::{
    self, FileChangeType, FileOp, FileOpItem, WatchMatcher, WatchSnapshot, diff_snapshots,
};

use super::App;
use super::dir_edit::DirEditConfirm;

/// How long a file operation waits for language servers' `will*Files` answers
/// before going ahead anyway.
const FILE_OP_WAIT: Duration = Duration::from_secs(3);

/// How long after one recursive watcher scan lands the next one starts.
const SCAN_EVERY: Duration = Duration::from_secs(3);

/// How many subproject directories have their manifests stat'ed on each
/// watched-files poll (T800g): the open files' subprojects first, then the
/// file index's, in path order.
pub(super) const SUBPROJECT_MANIFEST_DIRS_MAX: usize = 256;

/// How many of the host's own announced file changes are remembered, to keep
/// the next scan from reporting them a second time.
const ANNOUNCED_KEPT: usize = 256;

/// The work parked while servers answer `will*Files`.
pub(crate) enum FileOpCont {
    /// Rename the active file `old` to `new` (`File → Rename`).
    Rename {
        /// The current path.
        old: PathBuf,
        /// The new path.
        new: PathBuf,
    },
    /// Carry on pasting the explorer clipboard (`App::paste`).
    Paste,
    /// Delete (or trash) these explorer paths.
    Delete(Vec<PathBuf>),
    /// Apply this confirmed directory-editor plan.
    DirEdit(DirEditConfirm),
}

/// A file operation held for servers' answers.
pub(crate) struct PendingFileOp {
    /// What to do once they have answered.
    cont: FileOpCont,
    /// When the servers were asked.
    since: Instant,
}

/// State of the recursive file-watcher scan.
#[derive(Default)]
pub(crate) struct WatchState {
    /// When the next scan is due; `None` until the first.
    next_scan: Option<Instant>,
    /// The covered files the last scan found; taken by a scan in flight,
    /// which compares its walk with it and hands its own back.
    snapshot: Option<WatchSnapshot>,
    /// A scan running on a worker thread (T830): its new snapshot and the
    /// changes since the old one arrive here.
    job: Option<mpsc::Receiver<ScanDone>>,
    /// File changes the host already told servers about itself.
    announced: Vec<(PathBuf, FileChangeType)>,
    /// The directories below the workspace root that hold a watched manifest
    /// in the file index (T800g); `None` until worked out from the current
    /// index.
    index_manifest_dirs: Option<Vec<PathBuf>>,
    /// Each open file's nearest subproject directory, from the walk up to the
    /// workspace root (T800g, T800c's lookup); looked up once per open file.
    walked: HashMap<PathBuf, Option<PathBuf>>,
}

/// What a recursive watcher scan on a worker thread hands back.
pub(crate) type ScanDone = (WatchSnapshot, Vec<(PathBuf, FileChangeType)>);

/// Walk `matcher`'s roots for the files it covers and compare them with
/// `old` (none: the first scan, which only records the baseline). What the
/// worker thread runs; a free function so tests can run it on the spot.
pub(crate) fn rescan(matcher: &WatchMatcher, old: Option<&WatchSnapshot>) -> ScanDone {
    let new = file_ops::scan_watched(
        matcher.roots(),
        &|p| matcher.covers(p),
        file_ops::SCAN_MAX_ENTRIES,
    );
    let found = old.map_or_default(|old| diff_snapshots(old, &new));
    (new, found)
}

impl WatchState {
    /// The file index was replaced: work its manifest directories out again
    /// on the next poll (T800g).
    pub(super) fn index_changed(&mut self) {
        self.index_manifest_dirs = None;
    }
}

impl App {
    /// Ask servers for the `will*Files` edits `groups` imply. Returns whether
    /// the operation must now wait for them (the caller then parks its work
    /// with [`App::hold_file_op`]); `false` when no server wants it or another
    /// operation is already held.
    pub(super) fn ask_servers_before(&mut self, groups: &[(FileOp, Vec<FileOpItem>)]) -> bool {
        self.pending_file_op.is_none() && self.lsp.will_file_operations(groups)
    }

    /// Park `cont` until servers have answered the request just sent by
    /// [`App::ask_servers_before`].
    pub(super) fn hold_file_op(&mut self, cont: FileOpCont) {
        self.pending_file_op = Some(PendingFileOp {
            cont,
            since: Instant::now(),
        });
    }

    /// A server answered `will*Files`: apply its edits, and once every server
    /// has answered, run the held operation.
    pub(super) fn on_will_file_ops_reply(&mut self, edits: &[crate::lsp::FileEdits], last: bool) {
        if self.pending_file_op.is_none() {
            return;
        }
        if !edits.is_empty() {
            self.apply_workspace_edit(edits);
        }
        if last {
            self.run_pending_file_op();
        }
    }

    /// Go ahead when servers have not answered within [`FILE_OP_WAIT`].
    pub(super) fn expire_pending_file_op(&mut self) {
        if self
            .pending_file_op
            .as_ref()
            .is_some_and(|p| p.since.elapsed() >= FILE_OP_WAIT)
        {
            self.run_pending_file_op();
        }
    }

    /// Carry out the held operation.
    fn run_pending_file_op(&mut self) {
        let Some(pending) = self.pending_file_op.take() else {
            return;
        };
        match pending.cont {
            FileOpCont::Rename { old, new } => self.finish_rename(&old, &new),
            FileOpCont::Paste => self.process_paste(),
            FileOpCont::Delete(paths) => self.delete_confirmed_now(&paths),
            FileOpCont::DirEdit(confirm) => self.apply_dir_edit_plan(&confirm),
        }
    }

    /// Tell servers the operations in `groups` happened (`did*Files`, plus
    /// watched-file events), and remember the file changes so the next scan
    /// does not repeat them.
    pub(super) fn announce_file_ops(&mut self, groups: &[(FileOp, Vec<FileOpItem>)]) {
        let changes = self.lsp.did_file_operations(groups);
        let kept = &mut self.watch_scan.announced;
        kept.extend(changes);
        if kept.len() > ANNOUNCED_KEPT {
            kept.drain(..kept.len().minus(ANNOUNCED_KEPT));
        }
    }

    /// The subproject directories whose manifests (`names`) the watched-files
    /// poll stats (T800g): each open file's nearest subproject, found by
    /// walking up to the workspace root (T800c), then every directory below
    /// the root that holds one of `names` in the file index; deduplicated and
    /// at most [`SUBPROJECT_MANIFEST_DIRS_MAX`].
    pub(super) fn subproject_manifest_dirs(&mut self, names: &[&str]) -> Vec<PathBuf> {
        let open: Vec<PathBuf> = self
            .editor
            .tabs
            .iter()
            .filter_map(|t| t.path.clone())
            .collect();
        self.watch_scan.walked.retain(|p, _| open.contains(p));
        let unseen: Vec<(PathBuf, Option<PathBuf>)> = open
            .iter()
            .filter(|p| !self.watch_scan.walked.contains_key(*p))
            .map(|p| {
                let dir = self
                    .nearest_subproject_for(p)
                    .map(|s| self.root.join(s.relative_root));
                (p.clone(), dir)
            })
            .collect();
        self.watch_scan.walked.extend(unseen);
        let mut walked: Vec<PathBuf> = self.watch_scan.walked.values().flatten().cloned().collect();
        walked.sort();
        if self.watch_scan.index_manifest_dirs.is_none() {
            let mut dirs: Vec<PathBuf> = self
                .file_index
                .iter()
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| names.contains(&n))
                })
                .filter_map(|p| p.parent().map(std::path::Path::to_path_buf))
                .filter(|d| *d != self.root)
                .collect();
            dirs.sort();
            dirs.dedup();
            self.watch_scan.index_manifest_dirs = Some(dirs);
        }
        let indexed = self.watch_scan.index_manifest_dirs.iter().flatten();
        let mut seen = HashSet::new();
        walked
            .iter()
            .chain(indexed)
            .filter(|d| **d != self.root && seen.insert((*d).clone()))
            .take(SUBPROJECT_MANIFEST_DIRS_MAX)
            .cloned()
            .collect()
    }

    /// Forget the scan's baseline (no server watches files any more).
    pub(super) fn reset_watch_scan(&mut self) {
        self.watch_scan.snapshot = None;
        self.watch_scan.next_scan = None;
        // A scan in flight finishes on its own; nobody reads its answer.
        self.watch_scan.job = None;
    }

    /// Scan the workspace for files servers' registered watchers cover and add
    /// the created, changed and deleted ones to `events` (T623). The walk runs
    /// on a worker thread (T830): this call adds what the last finished scan
    /// found and, when none is in flight and [`SCAN_EVERY`] has passed since
    /// the last one landed, starts the next. Each scan visits at most
    /// [`file_ops::SCAN_MAX_ENTRIES`] directory entries, and the first only
    /// records the baseline.
    pub(super) fn scan_watched_files(&mut self, events: &mut Vec<(PathBuf, FileChangeType)>) {
        let matcher = self.lsp.watch_matcher();
        self.scan_watched_with(matcher, events);
    }

    /// [`App::scan_watched_files`] with the watchers and roots given.
    pub(super) fn scan_watched_with(
        &mut self,
        matcher: WatchMatcher,
        events: &mut Vec<(PathBuf, FileChangeType)>,
    ) {
        let now = Instant::now();
        if let Some(job) = &self.watch_scan.job {
            match job.try_recv() {
                Ok((new, found)) => {
                    self.watch_scan.job = None;
                    self.watch_scan.snapshot = Some(new);
                    self.watch_scan.next_scan = Some(later(now, SCAN_EVERY));
                    self.add_scan_changes(found, events);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                // The worker died: the next scan records a new baseline.
                Err(mpsc::TryRecvError::Disconnected) => self.watch_scan.job = None,
            }
            return;
        }
        if self.watch_scan.next_scan.is_some_and(|t| now < t) {
            return;
        }
        self.watch_scan.next_scan = Some(later(now, SCAN_EVERY));
        if matcher.roots().is_empty() {
            return;
        }
        let old = self.watch_scan.snapshot.take();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // The App may have reset the scan meanwhile: nobody waits then.
            let _ = tx.send(rescan(&matcher, old.as_ref()));
        });
        self.watch_scan.job = Some(rx);
    }

    /// Add a finished scan's changes to `events`, leaving out those the host
    /// already announced itself and paths already there.
    fn add_scan_changes(
        &mut self,
        found: Vec<(PathBuf, FileChangeType)>,
        events: &mut Vec<(PathBuf, FileChangeType)>,
    ) {
        for change in found {
            if let Some(i) = self.watch_scan.announced.iter().position(|a| *a == change) {
                self.watch_scan.announced.remove(i);
            } else if !events.iter().any(|(p, _)| *p == change.0) {
                events.push(change);
            }
        }
    }
}

/// Collect `(operation, item)` pairs into one group per operation, in the order
/// renames, creates, deletes; operations with no items are left out.
pub(super) fn group_ops(
    ops: impl IntoIterator<Item = (FileOp, FileOpItem)>,
) -> Vec<(FileOp, Vec<FileOpItem>)> {
    let mut groups: Vec<(FileOp, Vec<FileOpItem>)> =
        [FileOp::Rename, FileOp::Create, FileOp::Delete]
            .into_iter()
            .map(|op| (op, Vec::new()))
            .collect();
    for (op, item) in ops {
        if let Some((_, items)) = groups.iter_mut().find(|(o, _)| *o == op) {
            items.push(item);
        }
    }
    groups.retain(|(_, items)| !items.is_empty());
    groups
}

/// The item for `path`, noting now whether it is a folder (a delete removes
/// that knowledge).
pub(super) fn item(path: &std::path::Path) -> FileOpItem {
    FileOpItem::single(path, path.is_dir())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn group_ops_orders_renames_creates_deletes_and_drops_empty_groups() {
        let one = |p: &str| FileOpItem::single(Path::new(p), false);
        let groups = group_ops([
            (FileOp::Delete, one("/w/d")),
            (FileOp::Create, one("/w/c")),
            (FileOp::Delete, one("/w/e")),
        ]);
        let ops: Vec<FileOp> = groups.iter().map(|(op, _)| *op).collect();
        assert_eq!(ops, [FileOp::Create, FileOp::Delete]);
        assert_eq!(groups[1].1.len(), 2);
        assert_eq!(group_ops([]).len(), 0);
    }

    #[test]
    fn k4_lsp_file_ops_edge_branches() {
        use crate::app::cov4::{app_at, temp};
        let dir = temp("k4-lsp-fops");
        let mut app = app_at(&dir);

        // run_pending_file_op when None
        app.run_pending_file_op();

        // on_will_file_ops_reply with last=false keeps pending_file_op
        app.pending_file_op = Some(PendingFileOp {
            since: Instant::now()
                .checked_sub(FILE_OP_WAIT + Duration::from_secs(1))
                .expect("time sub"),
            cont: FileOpCont::Delete(Vec::new()),
        });
        app.on_will_file_ops_reply(&[], false);
        assert!(app.pending_file_op.is_some());

        // expire_pending_file_op runs expired pending op
        app.expire_pending_file_op();
        assert!(app.pending_file_op.is_none());

        // announce_file_ops drains excess beyond ANNOUNCED_KEPT
        for i in 0..=ANNOUNCED_KEPT {
            app.watch_scan.announced.push((
                dir.join(format!("f{i}.rs")),
                crate::lsp_core::file_ops::FileChangeType::Created,
            ));
        }
        app.announce_file_ops(&[]);
        assert_eq!(app.watch_scan.announced.len(), ANNOUNCED_KEPT);

        // scan_watched_files when watch_roots is empty returns early
        let mut events = Vec::new();
        app.watch_scan.next_scan = None;
        app.scan_watched_files(&mut events);
        assert_eq!(events.len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Run scans until the one in flight lands, adding its changes to `events`.
    fn land(app: &mut App, matcher: &WatchMatcher, events: &mut Vec<(PathBuf, FileChangeType)>) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.watch_scan.job.is_some() {
            assert!(Instant::now() < deadline, "the watcher scan never landed");
            app.scan_watched_with(matcher.clone(), events);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The recursive watcher scan walks on a worker thread (T830): the call
    /// that starts it returns with the walk in flight and nothing installed,
    /// a later poll picks up its snapshot and changes, a change the host
    /// announced itself is not repeated, and a reset drops a scan in flight.
    #[test]
    fn the_watcher_scan_walks_on_a_worker_and_lands_on_a_later_poll() {
        use crate::app::cov4::{app_at, temp};
        let dir = temp("watch-scan-worker");
        std::fs::create_dir_all(dir.join("deep")).unwrap();
        std::fs::write(dir.join("deep/old.cfg"), "1").unwrap();
        std::fs::write(dir.join("deep/note.txt"), "1").unwrap();
        let mut app = app_at(&dir);
        let watchers = file_ops::parse_watchers(&serde_json::json!({
            "watchers": [{"globPattern": "**/*.cfg"}]
        }));
        let matcher = WatchMatcher::new(watchers, vec![dir.clone()]);

        let mut events = Vec::new();
        app.scan_watched_with(matcher.clone(), &mut events);
        assert!(app.watch_scan.job.is_some(), "the walk is in flight");
        assert!(app.watch_scan.snapshot.is_none(), "nothing installed yet");
        land(&mut app, &matcher, &mut events);
        assert_eq!(
            app.watch_scan.snapshot.as_ref().map(WatchSnapshot::len),
            Some(1)
        );
        assert!(events.is_empty(), "the first scan is the baseline");
        // Not due again until SCAN_EVERY after it landed.
        app.scan_watched_with(matcher.clone(), &mut events);
        assert!(app.watch_scan.job.is_none());

        std::fs::write(dir.join("deep/new.cfg"), "1").unwrap();
        std::fs::write(dir.join("deep/new.txt"), "1").unwrap();
        app.watch_scan.next_scan = None;
        app.scan_watched_with(matcher.clone(), &mut events);
        land(&mut app, &matcher, &mut events);
        assert_eq!(
            events,
            vec![(dir.join("deep/new.cfg"), FileChangeType::Created)]
        );

        events.clear();
        let gone = (dir.join("deep/old.cfg"), FileChangeType::Deleted);
        app.watch_scan.announced.push(gone.clone());
        std::fs::remove_file(&gone.0).unwrap();
        app.watch_scan.next_scan = None;
        app.scan_watched_with(matcher.clone(), &mut events);
        land(&mut app, &matcher, &mut events);
        assert!(events.is_empty(), "{events:?}");
        assert_eq!(app.watch_scan.announced, Vec::new());

        app.watch_scan.next_scan = None;
        app.scan_watched_with(matcher.clone(), &mut events);
        app.reset_watch_scan();
        assert!(app.watch_scan.job.is_none());
        assert!(app.watch_scan.snapshot.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rescan_compares_with_the_old_snapshot() {
        use crate::app::cov4::temp;
        let dir = temp("watch-rescan");
        std::fs::write(dir.join("a.cfg"), "1").unwrap();
        let watchers = file_ops::parse_watchers(&serde_json::json!({
            "watchers": [{"globPattern": "**/*.cfg"}]
        }));
        let matcher = WatchMatcher::new(watchers, vec![dir.clone()]);
        let (first, found) = rescan(&matcher, None);
        assert_eq!(found, Vec::new());
        std::fs::write(dir.join("b.cfg"), "1").unwrap();
        let (_, found) = rescan(&matcher, Some(&first));
        assert_eq!(found, vec![(dir.join("b.cfg"), FileChangeType::Created)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

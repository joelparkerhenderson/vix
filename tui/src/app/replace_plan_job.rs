//! Planning a workspace replace (T972): which text each file is planned
//! from, and doing the reading off the input thread.
//!
//! Replace in Files and Structural Replace in Workspace read every candidate
//! file before they can show a preview. A small local workspace is planned on
//! the spot; a large or remote one on a worker thread, while Escape cancels
//! and other keys are ignored, so a key typed ahead cannot confirm a preview
//! nobody has seen. Owning spec: `spec/find-and-replace/index.md`
//! ("Responsiveness").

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

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TryRecvError};

use regex::Regex;
use vix_input::{KeyCode, KeyEvent};
use vix_structural_replace::{Pattern, render_replacement};

use super::remote_search::{self, IndexLine, ScanSnapshot};
use super::{App, ReplaceConfirm, ReplaceReview, ReviewOrigin};
use crate::geo::Geo;
use crate::workspace_search::tool::ToolQuery;

/// The most indexed files a local workspace has and is still planned on the
/// input thread.
const INLINE_FILES: usize = 500;

/// Files larger than this are not planned unless open in a tab.
const MAX_FILE_BYTES: u64 = 2_000_000;

/// Where a file's text comes from: the one rule every replace plan follows,
/// and the one [`App::apply_reviewed`] compares against.
pub(super) struct PlanSource {
    /// The workspace authority.
    auth: Arc<dyn crate::authority::Authority>,
    /// Each named tab's text, and whether the buffer rather than the file is
    /// what a replace changes (unsaved, locked or an image).
    tabs: HashMap<PathBuf, (String, bool)>,
}

impl PlanSource {
    /// The text a replace of `path` is planned from. A clean tab the file
    /// has moved on from is not it (T970).
    pub(super) fn text(&self, path: &Path) -> Option<String> {
        let canon = self
            .auth
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        match self.tabs.get(&canon) {
            Some((text, true)) => Some(text.clone()),
            Some((text, false)) => Some(
                self.auth
                    .read_to_string_guarded(path)
                    .unwrap_or_else(|_| text.clone()),
            ),
            None => {
                let meta = self.auth.metadata(path).ok()?;
                if meta.len > MAX_FILE_BYTES {
                    return None;
                }
                self.auth.read_to_string_guarded(path).ok()
            }
        }
    }
}

/// What a plan looks for in each file.
enum Rewrite {
    /// Replace in Files: the panel's pattern and replacement.
    Text {
        /// The panel's pattern.
        re: Regex,
        /// Whether the replacement may name captures.
        use_regex: bool,
        /// The replacement.
        replacement: String,
    },
    /// Structural Replace in Workspace.
    Structural {
        /// The compiled `$X` pattern.
        pattern: Pattern,
        /// The replacement template.
        template: String,
    },
}

impl Rewrite {
    /// `content` rewritten and how many replacements, or `None` when
    /// nothing changes.
    fn apply(&self, content: &str) -> Option<(String, usize)> {
        let (new, count) = match self {
            Self::Text {
                re,
                use_regex,
                replacement,
            } => crate::find_panel::replace_all(content, re, *use_regex, replacement),
            Self::Structural { pattern, template } => {
                let hits = pattern.find_all(content);
                let mut new = content.to_string();
                for m in hits.iter().rev() {
                    let rendered = render_replacement(template, content, m);
                    new.replace_range(m.start..m.end, &rendered);
                }
                (new, hits.len())
            }
        };
        (count > 0 && new != content).then_some((new, count))
    }
}

/// One file the preview will list.
struct Row {
    /// The file.
    path: PathBuf,
    /// The text it was planned from.
    content: String,
    /// The text to write.
    new: String,
    /// Replacements in it.
    count: usize,
}

/// Everything a plan reads, owned, so it can run on a worker thread.
struct Request {
    /// File texts.
    source: PlanSource,
    /// What to do to each.
    rewrite: Rewrite,
    /// Only these files (a refreshed preview of changed targets).
    only: Option<Vec<PathBuf>>,
    /// The indexed files, in index order.
    files: Vec<PathBuf>,
    /// For Replace in Files on a local workspace: the batched search that
    /// finds the candidate files, with its query and path filter.
    scan: Option<(ScanSnapshot, ToolQuery)>,
    /// Replace in Files' include and exclude paths.
    filter: Option<crate::find_panel::PathFilter>,
    /// The workspace root the filter is relative to.
    root: PathBuf,
}

impl Request {
    /// The files to try, in the order the preview lists them.
    fn candidates(&mut self) -> Vec<PathBuf> {
        if let Some(only) = self.only.take() {
            return only;
        }
        let Some(filter) = &self.filter else {
            return std::mem::take(&mut self.files);
        };
        let allow = |rel: &str| filter.allows(&rel.replace('\\', "/"));
        let mut paths: Vec<PathBuf> = if let (Some((snapshot, query)), Rewrite::Text { re, .. }) =
            (&self.scan, &self.rewrite)
        {
            let mut seen = std::collections::HashSet::new();
            snapshot.scan().run(
                query,
                remote_search::Source::Buffers,
                &allow,
                &mut |line: &IndexLine<'_>| {
                    if !seen.contains(line.path)
                        && crate::find_panel::next_match(line.text, re, 0).is_some()
                    {
                        seen.insert(line.path.to_path_buf());
                    }
                    ControlFlow::Continue(())
                },
            );
            seen.into_iter().collect()
        } else {
            // A remote search tool stops after a fixed number of lines, so
            // every file is read (T864).
            let root = &self.root;
            std::mem::take(&mut self.files)
                .into_iter()
                .filter(|p| allow(&p.strip_prefix(root).unwrap_or(p).to_string_lossy()))
                .collect()
        };
        paths.sort();
        paths
    }

    /// Read and rewrite every candidate, or `None` once `cancel` is set.
    fn run(mut self, cancel: &AtomicBool) -> Option<Vec<Row>> {
        let mut rows = Vec::new();
        for path in self.candidates() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Some(content) = self.source.text(&path) else {
                continue;
            };
            let Some((new, count)) = self.rewrite.apply(&content) else {
                continue;
            };
            rows.push(Row {
                path,
                content,
                new,
                count,
            });
        }
        (!cancel.load(Ordering::Relaxed)).then_some(rows)
    }
}

/// What the finished rows become.
struct Preview {
    /// Which flow asked.
    origin: ReviewOrigin,
    /// A whole-workspace plan, not a refresh of changed targets.
    whole: bool,
    /// The file index was incomplete when it was asked for (PQ-04).
    partial: bool,
}

/// A plan being read on a worker thread.
pub(crate) struct PlanJob {
    /// The worker's one answer.
    rx: mpsc::Receiver<Vec<Row>>,
    /// Set on drop: the worker stops reading.
    cancel: Arc<AtomicBool>,
    /// What to do with the answer.
    preview: Preview,
}

impl Drop for PlanJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl App {
    /// Whether a scan of the workspace is small enough to do on this thread.
    pub(super) fn scan_inline(&self) -> bool {
        crate::authority::current().is_local() && self.file_index.len() <= INLINE_FILES
    }

    /// The texts a replace is planned from, as of now.
    pub(super) fn plan_source(&self) -> PlanSource {
        PlanSource {
            auth: crate::authority::current(),
            tabs: self
                .editor
                .tabs
                .iter()
                .filter_map(|t| {
                    let authoritative = t.dirty || t.read_only || t.is_image();
                    Some((t.path.clone()?, (t.text(), authoritative)))
                })
                .collect(),
        }
    }

    /// Plan a project-wide replace from the panel's pattern: compute the new
    /// text of each target but write nothing, then open the confirmation
    /// overlay listing every file with its count. Returns whether a preview
    /// is open now (a large plan opens it later).
    ///
    /// The scope is every eligible file (T864, PQ-04): every indexed file
    /// the panel's path filter allows whose text has a match, never the
    /// panel's hits, which stop at their display cap. `only` narrows it to
    /// those paths.
    pub(super) fn plan_text_replace(&mut self, only: Option<&[PathBuf]>) -> bool {
        let Some(ps) = self.workspace_search.as_mut() else {
            return false;
        };
        if !ps.flags.contains(super::WorkspaceFlags::REPLACING) {
            return false;
        }
        let Some(pat) = ps.pattern() else {
            return false;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                ps.status = t!("msg.bad_regex", error = e).to_string();
                return false;
            }
        };
        let use_regex = ps.flags.contains(super::WorkspaceFlags::REGEX);
        let replacement = ps.replace.clone();
        let filter = ps.path_filter();
        let query = remote_search::buffers_query(ToolQuery::search(
            &ps.query,
            use_regex,
            ps.flags.contains(super::WorkspaceFlags::CASE_SENSITIVE),
        ));
        let scan = (only.is_none() && crate::authority::current().is_local())
            .then(|| (self.scan_snapshot(remote_search::Source::Buffers), query));
        let rewrite = Rewrite::Text {
            re,
            use_regex,
            replacement,
        };
        self.start_plan(ReviewOrigin::Text, rewrite, only, scan, Some(filter))
    }

    /// [`App::plan_text_replace`] for Structural Replace in Workspace.
    pub(super) fn plan_structural_workspace(
        &mut self,
        pattern: &Pattern,
        template: &str,
        only: Option<&[PathBuf]>,
    ) -> bool {
        let origin = ReviewOrigin::Structural {
            pattern: pattern.clone(),
            template: template.to_string(),
        };
        let rewrite = Rewrite::Structural {
            pattern: pattern.clone(),
            template: template.to_string(),
        };
        self.start_plan(origin, rewrite, only, None, None)
    }

    /// Run a plan here, or on a worker for a large or remote workspace.
    fn start_plan(
        &mut self,
        origin: ReviewOrigin,
        rewrite: Rewrite,
        only: Option<&[PathBuf]>,
        scan: Option<(ScanSnapshot, ToolQuery)>,
        filter: Option<crate::find_panel::PathFilter>,
    ) -> bool {
        self.replace_plan_job = None;
        let preview = Preview {
            origin,
            whole: only.is_none(),
            partial: only.is_none() && self.file_index_incomplete(),
        };
        let request = Request {
            source: self.plan_source(),
            rewrite,
            only: only.map(<[_]>::to_vec),
            files: if only.is_none() {
                self.file_index.clone()
            } else {
                Vec::new()
            },
            scan,
            filter,
            root: self.root.clone(),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if only.is_some() || self.scan_inline() {
            return request
                .run(&cancel)
                .is_some_and(|rows| self.show_plan(preview, rows));
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::clone(&cancel);
        // The request goes through a channel so it is still ours to run here
        // when no thread can be started.
        let (give, take) = mpsc::channel::<Request>();
        let spawned = std::thread::Builder::new()
            .name("vix-replace-plan".into())
            .spawn(move || {
                if let Ok(request) = take.recv()
                    && let Some(rows) = request.run(&stop)
                {
                    // A dropped job has nobody to tell.
                    let _ = tx.send(rows);
                }
            });
        let unsent = match spawned {
            Ok(_) => give.send(request).err().map(|e| e.0),
            Err(_) => Some(request),
        };
        if let Some(request) = unsent {
            return request
                .run(&cancel)
                .is_some_and(|rows| self.show_plan(preview, rows));
        }
        let note = t!("status.replace_planning").to_string();
        if let Some(p) = self.workspace_search.as_mut() {
            p.status.clone_from(&note);
        }
        self.status = note;
        self.replace_plan_job = Some(PlanJob {
            rx,
            cancel,
            preview,
        });
        false
    }

    /// Open the preview of `rows`. Returns whether one opened.
    fn show_plan(&mut self, preview: Preview, rows: Vec<Row>) -> bool {
        let text = matches!(preview.origin, ReviewOrigin::Text);
        if text && self.workspace_search.is_none() {
            return false;
        }
        let mut plan: Vec<(PathBuf, String)> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut replaced = 0usize;
        let mut review = ReplaceReview::new(preview.origin, preview.partial);
        for row in rows {
            lines.push(format!("{} ({})", self.root_relative(&row.path), row.count));
            review.push(row.count, &row.content);
            replaced = replaced.plus(row.count);
            plan.push((row.path, row.new));
        }
        if plan.is_empty() {
            if preview.whole {
                if !text {
                    self.status = t!("status.sr_no_matches").into();
                } else if let Some(p) = self.workspace_search.as_mut() {
                    p.status = t!("status.replaced_in_files", replaced = 0, files = 0).to_string();
                }
            }
            return false;
        }
        self.replace_confirm = Some(ReplaceConfirm {
            plan,
            replaced,
            lines,
            scroll: 0,
        });
        self.replace_review = Some(review);
        true
    }

    /// Open the preview a worker finished, if one has. Called on each tick.
    pub(super) fn poll_replace_plan(&mut self) {
        let Some(job) = self.replace_plan_job.as_ref() else {
            return;
        };
        let rows = match job.rx.try_recv() {
            Ok(rows) => Some(rows),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let Some(mut job) = self.replace_plan_job.take() else {
            return;
        };
        let preview = Preview {
            origin: std::mem::replace(&mut job.preview.origin, ReviewOrigin::Text),
            whole: job.preview.whole,
            partial: job.preview.partial,
        };
        let Some(rows) = rows else {
            // The worker died without an answer.
            self.cancel_replace_plan_note();
            return;
        };
        if let Some(p) = self.workspace_search.as_mut() {
            p.status.clear();
        }
        self.status.clear();
        self.show_plan(preview, rows);
        self.request_frame();
    }

    /// Say that planning stopped.
    fn cancel_replace_plan_note(&mut self) {
        let note = t!("status.replace_plan_cancelled").to_string();
        if let Some(p) = self.workspace_search.as_mut() {
            p.status.clone_from(&note);
        }
        self.status = note;
    }

    /// While a plan is being read, Escape cancels it and every other key is
    /// ignored. Returns whether the key was taken.
    pub(super) fn replace_plan_key(&mut self, key: KeyEvent) -> bool {
        if self.replace_plan_job.is_none() {
            return false;
        }
        if key.code == KeyCode::Esc {
            self.replace_plan_job = None;
            self.cancel_replace_plan_note();
        }
        true
    }
}

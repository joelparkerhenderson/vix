//! Version control: Git status/diff/staging/branches/log/blame and the
//! Git panel. The sibling Jujutsu dispatcher lives in `jj.rs`, and the `run.*`
//! debugger actions in `lsp_dap.rs` (T585).
//!
//! Moved out of `app.rs` verbatim (T141, slice 2); these methods were scattered
//! across the file rather than one contiguous block. An inherent `impl App`
//! block can live in any module of the crate.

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

use crate::app::chooser::ChooserSlot;
use crate::geo::Geo;
use std::path::{Path, PathBuf};

use crate::app::picker_panels::list_panel_full_nav_key;
use vix_input::{KeyCode, KeyEvent, MouseEvent};

use super::git_refresh::{GitSnapshot, SlowStatus};
#[cfg(feature = "ai")]
use super::{AiDest, AiReplace};
use super::{
    App, AppFlags, BranchChooser, Confirm, ConfirmKind, GitPanel, Prompt, PromptKind, gutter_sign,
};
use crate::editor::Tab;

impl GitSnapshot {
    /// Read the git state of `root`: three `git` runs (repo?, branch,
    /// status) inside a working tree, one outside it. A status that takes
    /// longer than `slow` adds one `git config` run, and one `git
    /// rev-parse` when `core.fsmonitor` is unset (T800h).
    pub(super) fn take(root: &Path, slow: std::time::Duration) -> Self {
        if crate::git::is_repo(root) {
            let branch = crate::git::branch(root);
            let started = std::time::Instant::now();
            let status = crate::git::status(root);
            let took = started.elapsed();
            let slow_without_fsmonitor = if took > slow {
                SlowStatus::check(root, took)
            } else {
                None
            };
            Self {
                repo: true,
                branch,
                status,
                slow_without_fsmonitor,
            }
        } else {
            Self {
                repo: false,
                branch: None,
                status: Vec::new(),
                slow_without_fsmonitor: None,
            }
        }
    }
}

impl SlowStatus {
    /// A slow status in `root` that took `took`, when `core.fsmonitor` is
    /// unset there (T800h). Any value counts as set, `false` included: the
    /// user chose it. Only reads the configuration, never writes it.
    fn check(root: &Path, took: std::time::Duration) -> Option<Self> {
        if crate::git::run(root, &["config", "--get", "core.fsmonitor"]).is_ok() {
            return None;
        }
        let repo = crate::git::run(root, &["rev-parse", "--show-toplevel"]).ok()?;
        Some(Self { repo, took })
    }
}

impl App {
    /// Bail (with the standard "not a repository" status message) unless
    /// `self.root` is a git repository. Extracted after this exact 3-line
    /// guard was found copy-pasted at 13 call sites (Run H, T519) — always
    /// a fresh filesystem check, matching every one of those sites'
    /// original behavior exactly (not the cached `AppFlags::GIT_REPO`,
    /// which a couple of *other* sites use instead for a different reason
    /// and are left alone here to avoid changing their check semantics).
    pub(super) fn require_git_repo(&mut self) -> bool {
        if crate::git::is_repo(&self.root) {
            return true;
        }
        self.status = t!("status.git_not_repo").into();
        false
    }

    /// Bail (with the standard "nothing staged" status message) unless at
    /// least one file is staged. Extracted after this exact 7-line guard was
    /// found copy-pasted at 2 call sites (Run H, T519).
    fn require_staged(&mut self) -> bool {
        let any_staged = self
            .git_status
            .iter()
            .any(crate::git::FileStatus::is_staged);
        if any_staged {
            return true;
        }
        self.status = t!("status.git_nothing_staged").into();
        false
    }

    /// Dispatch a `git.*` action. Returns `true` if `action` was handled.
    /// Extracted from [`App::run_action`] to keep that function within the line
    /// limit.
    pub(super) fn run_git_action(&mut self, action: &str) -> bool {
        match action {
            "git.changes" => self.open_git_panel(),
            "git.changes_subproject" => self.open_git_panel_subproject(),
            "git.changes_workspace" => self.open_git_panel_scoped(crate::git::PathScope::Workspace),
            "git.status_subproject" => self.git_status_subproject(),
            "git.status_workspace" => self.git_status_scoped(&crate::git::PathScope::Workspace),
            "git.log_subproject" => self.git_log_subproject(),
            "git.grep_subproject" => self.git_begin_grep_subproject(),
            "git.push" => self.git_remote_command("git push"),
            "git.pull_ff" => self.git_remote_command("git pull --ff-only"),
            "git.pull_rebase" => self.git_remote_command("git pull --rebase"),
            "git.pull_merge" => self.git_remote_command("git pull --no-rebase"),
            "git.pull_squash" => self.git_remote_command("git pull --squash"),
            "git.fetch" => self.git_remote_command("git fetch"),
            "git.switch_branch" => self.open_branch_chooser(),
            "git.gutter_base" => self.open_gutter_base_chooser(),
            "git.merge_branch" => self.open_branch_chooser_mode(true),
            "git.init" => self.git_init(),
            "git.new_branch" => self.git_begin_new_branch(),
            "git.log" => self.git_log(),
            "git.log_graph" => self.git_log_graph(),
            "git.log_since_1_day_ago" => self.git_log_since(Some("1-day-ago")),
            "git.log_since_1_week_ago" => self.git_log_since(Some("1-week-ago")),
            "git.log_since_1_month_ago" => self.git_log_since(Some("1-month-ago")),
            "git.browse_log" => self.open_git_log(),
            "git.graph" => self.open_git_graph(),
            "git.file_history" => self.open_git_file_history(),
            "git.open_at_revision" => self.open_git_at_revision_prompt(),
            "git.status" => self.git_status_to_dock(),
            "git.clone" => self.git_begin_clone(),
            "git.edit_description" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GitEditDescription,
                    t!("prompt.git_edit_description").to_string(),
                ));
            }
            "git.delete_branch" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GitDeleteBranch,
                    t!("prompt.git_delete_branch").to_string(),
                ));
            }
            "git.grep" => {
                self.git_grep_scope = None;
                self.prompt = Some(Prompt::new(
                    PromptKind::GitGrep,
                    t!("prompt.git_grep").to_string(),
                ));
            }
            "git.blame" => self.git_blame_line(),
            "git.blame_inline" => self.toggle_inline_blame(),
            "git.revert_hunk" => self.revert_hunk(),
            "git.stage_hunk" => self.stage_hunk(),
            "git.unstage_hunk" => self.unstage_hunk(),
            "git.conflict_ours" => self.resolve_conflict(crate::conflict_tool::Resolution::Ours),
            "git.conflict_theirs" => {
                self.resolve_conflict(crate::conflict_tool::Resolution::Theirs);
            }
            "git.conflict_both" => self.resolve_conflict(crate::conflict_tool::Resolution::Both),
            "git.conflict_next" => self.conflict_next(),
            "git.conflict_list" => self.open_conflict_list(),
            "git.stash" => self.git_op(crate::git::stash_push, "status.git_stashed"),
            "git.stash_pop" => self.git_op(crate::git::stash_pop, "status.git_stash_popped"),
            other if self.run_git_stash_worktree_action(other) => {}
            other if self.run_git_review_action(other) => {}
            other if self.run_git_rebase_action(other) => {}
            other if self.run_git_merge_action(other) => {}
            other if self.run_changelist_action(other) => {}
            "git.amend" => {
                if !self.commit_signing_blocked() {
                    self.git_op(crate::git::commit_amend, "status.git_amended");
                }
            }
            "git.diff_head" => self.git_diff_active(DiffBase::Head),
            "git.diff_index" => self.git_diff_active(DiffBase::Index),
            "git.diff_next" => self.diff_goto(true),
            "git.diff_prev" => self.diff_goto(false),
            _ => return false,
        }
        true
    }

    /// Refresh the cached git state (repo?, branch, changed files) for the workspace
    /// root. Cheap enough to call after saves and git actions; not per-frame.
    ///
    /// Synchronous: it supersedes a background refresh in flight
    /// ([`App::start_git_refresh`], T830), whose older answer is dropped,
    /// and satisfies one asked for ([`App::request_git_refresh`], T800a).
    /// A save, a rename and a finished command ask instead of calling this.
    pub fn refresh_git(&mut self) {
        self.git_refresh_job = None;
        self.git_refresh_wanted = false;
        let snapshot = GitSnapshot::take(&self.root, self.git_slow_status);
        self.apply_git_snapshot(snapshot);
    }

    /// Install a git snapshot: from [`App::refresh_git`], or one a background
    /// refresh posted (T830).
    pub(super) fn apply_git_snapshot(&mut self, snapshot: GitSnapshot) {
        self.flags.set(AppFlags::GIT_REPO, snapshot.repo);
        // HEAD may have moved (commit/checkout) or the working tree changed; drop
        // the cached HEAD blobs so the diff gutter refetches.
        self.git_head_cache.clear();
        self.git_gutter_base_cache.clear();
        self.git_gutter_cache_key = None;
        self.git_branch = snapshot.branch;
        self.git_status = snapshot.status;
        if let Some(slow) = snapshot.slow_without_fsmonitor {
            self.hint_fsmonitor(slow);
        }
        // HEAD may have moved: blame again (T800e).
        self.forget_inline_blame();
    }

    /// Suggest a file-system monitor after a slow status (T800h): one
    /// Messages-dock hint per repository per session, naming the two
    /// `git config` commands. Vix never runs them itself.
    fn hint_fsmonitor(&mut self, slow: SlowStatus) {
        let ms = slow.took.as_millis();
        if self.git_fsmonitor_hinted.insert(slow.repo) {
            self.messages
                .advice(t!("msg.git_fsmonitor_hint", ms = ms).to_string());
        }
    }

    /// Recompute the editor diff gutter for the active tab: a colored bar on each
    /// line that differs from its committed (HEAD) version. The HEAD blob is
    /// fetched once per path and cached; the diff itself is skipped entirely
    /// when neither the path nor the buffer's edit revision changed since the
    /// last call (T510: this runs on every redraw, so a cheap `(path,
    /// revision)` check avoids a full buffer materialization + Myers diff on
    /// every frame a git-tracked file is open but untouched).
    pub fn refresh_git_gutter(&mut self) {
        if !self.flags.contains(AppFlags::GIT_REPO) {
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.clear_gutter_marks();
            }
            return;
        }
        let Some((path, revision)) = self.editor.active_tab().and_then(|t| {
            // Images and PDFs have no lines to mark, and a read-only tab
            // named by a title (an HL7 reply, a review, test output) is no
            // file: against HEAD every line of it read as added.
            if t.is_image()
                || t.is_pdf()
                || (t.read_only && t.path.as_ref().is_some_and(|p| p.is_relative()))
            {
                return None;
            }
            t.path.clone().map(|p| (p, t.editor.revision()))
        }) else {
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.clear_gutter_marks();
            }
            return;
        };
        let base = crate::git::GutterBase::parse(&self.settings.git_gutter_base);
        let key = (path.clone(), revision, base.as_setting());
        if self.git_gutter_cache_key.as_ref() == Some(&key) {
            return;
        }
        self.git_gutter_cache_key = Some(key);
        let current = self.editor.active_tab().map_or_default(Tab::text);
        let base_text = self.gutter_base_text(&path, &base);
        let marks = crate::git::diff_marks(&base_text, &current);
        let signs: Vec<_> = marks
            .iter()
            .map(|&(line, m)| {
                let (hex, glyph) = gutter_sign(m);
                (line, hex, glyph)
            })
            .collect();
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.set_gutter_signs(
                signs
                    .iter()
                    .map(|(line, hex, glyph)| (*line, hex.as_ref(), *glyph))
                    .collect(),
            );
        }
    }

    /// The text of `path` at the change-gutter `base` (T664), cached per path
    /// until the next git refresh. A file absent from the base (new, or not on
    /// the branch) compares against empty, so every line reads as added.
    fn gutter_base_text(&mut self, path: &Path, base: &crate::git::GutterBase) -> String {
        use crate::git::GutterBase;
        if matches!(base, GutterBase::Head) {
            return self.head_text_cached(path);
        }
        if let Some(t) = self.git_gutter_base_cache.get(path) {
            return t.clone();
        }
        let rel = self
            .path_under_root(path)
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        let text = match base {
            GutterBase::Disk => std::fs::read_to_string(path).unwrap_or_default(),
            GutterBase::Index => rel
                .and_then(|r| crate::git::index_blob(&self.root, &r))
                .unwrap_or_default(),
            GutterBase::Branch(b) => rel
                .and_then(|r| crate::git::rev_blob(&self.root, b, &r))
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.git_gutter_base_cache
            .insert(path.to_path_buf(), text.clone());
        text
    }

    /// The cached HEAD blob of `path`, fetched on first use.
    fn head_text_cached(&mut self, path: &Path) -> String {
        if !self.git_head_cache.contains_key(path) {
            let head = self
                .path_under_root(path)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .and_then(|rel| crate::git::head_blob(&self.root, &rel))
                .unwrap_or_default();
            self.git_head_cache.insert(path.to_path_buf(), head);
        }
        self.git_head_cache.get(path).cloned().unwrap_or_default()
    }

    /// Git -> Change Gutter Base...: choose what the change gutter compares
    /// against (T664).
    fn open_gutter_base_chooser(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        let mut rows = vec!["head".to_string(), "index".to_string(), "disk".to_string()];
        rows.extend(
            crate::git::local_branches(&self.root)
                .into_iter()
                .map(|b| format!("branch:{b}")),
        );
        let current = crate::git::GutterBase::parse(&self.settings.git_gutter_base).as_setting();
        let selected = rows.iter().position(|r| *r == current).unwrap_or(0);
        self.chooser.open_branch(BranchChooser {
            branches: rows,
            selected,
            merge: false,
            gutter: true,
        });
    }

    /// Make `value` the change-gutter base and force a recompute (T664).
    pub(crate) fn set_gutter_base(&mut self, value: &str) {
        let base = crate::git::GutterBase::parse(value).as_setting();
        self.settings.git_gutter_base.clone_from(&base);
        self.git_gutter_base_cache.clear();
        self.git_gutter_cache_key = None;
        self.status = t!("status.gutter_base_set", base = base).to_string();
    }

    /// The diff hunks for the active tab (committed HEAD vs the current buffer),
    /// populating the HEAD blob cache on demand. Empty outside a repo or for
    /// images / unsaved buffers.
    fn active_hunks(&mut self) -> Vec<crate::git::Hunk> {
        if !self.flags.contains(AppFlags::GIT_REPO) {
            return Vec::new();
        }
        let Some((path, current)) = self.editor.active_tab().and_then(|t| {
            if t.is_image() {
                return None;
            }
            t.path.clone().map(|p| (p, t.text()))
        }) else {
            return Vec::new();
        };
        if !self.git_head_cache.contains_key(&path) {
            let head = self
                .path_under_root(&path)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .and_then(|rel| crate::git::head_blob(&self.root, &rel))
                .unwrap_or_default();
            self.git_head_cache.insert(path.clone(), head);
        }
        crate::git::hunks(
            self.git_head_cache.get(&path).map_or("", String::as_str),
            &current,
        )
    }

    /// Move the cursor to the next (or previous) changed hunk, wrapping around.
    pub(super) fn diff_goto(&mut self, forward: bool) {
        let hunks = self.active_hunks();
        if hunks.is_empty() {
            self.status = t!("status.no_changes").to_string();
            return;
        }
        let line = self
            .editor
            .active_tab()
            .map_or(0, |t| t.editor.cursor_line());
        let target = if forward {
            hunks.iter().map(|h| h.current_start).find(|&s| s > line)
        } else {
            hunks
                .iter()
                .rev()
                .map(|h| h.current_start)
                .find(|&s| s < line)
        };
        // Wrap to the first/last hunk when there is none beyond the cursor.
        let Some(target) = target.or_else(|| {
            let edge = if forward { hunks.first() } else { hunks.last() };
            edge.map(|h| h.current_start)
        }) else {
            return;
        };
        let area = self.editor_view();
        self.editor.goto(target.plus(1), None, area);
    }

    /// Restore the committed (HEAD) version of the hunk under the cursor in the
    /// working buffer. No-op (with a status) when there is no hunk there.
    fn revert_hunk(&mut self) {
        let hunks = self.active_hunks();
        if hunks.is_empty() {
            self.status = t!("status.no_changes").to_string();
            return;
        }
        let Some((line, content)) = self
            .editor
            .active_tab()
            .map(|t| (t.editor.cursor_line(), t.text()))
        else {
            return;
        };
        let Some(hunk) = hunks.into_iter().find(|h| h.contains(line)) else {
            self.status = t!("status.no_hunk").to_string();
            return;
        };
        let lines: Vec<&str> = content.split_inclusive('\n').collect();
        let start = hunk.current_start.min(lines.len());
        let end = hunk.current_end.min(lines.len()).max(start);
        let mut rebuilt = String::new();
        rebuilt.push_str(&lines.get(..start).unwrap_or_default().concat());
        rebuilt.push_str(&hunk.head_text);
        rebuilt.push_str(&lines.get(end..).unwrap_or_default().concat());
        let caret: usize = lines
            .get(..start)
            .unwrap_or_default()
            .iter()
            .map(|l| l.chars().count())
            .sum();
        self.apply_rebuilt_buffer(&rebuilt, caret, "status.hunk_reverted");
    }

    /// Resolve the merge conflict at (or after) the cursor by keeping `how`.
    fn resolve_conflict(&mut self, how: crate::conflict_tool::Resolution) {
        let Some((content, line)) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| (t.text(), t.editor.cursor_line()))
        else {
            return;
        };
        let Some(conflict) = crate::conflict_tool::find(&content, line) else {
            self.status = t!("status.no_conflict").to_string();
            return;
        };
        let (rebuilt, caret) = rebuild_with_resolution(&content, &conflict, how);
        self.apply_rebuilt_buffer(&rebuilt, caret, "status.conflict_resolved");
    }

    /// Replace the active tab's content with `rebuilt` (a hunk-revert or
    /// conflict-resolution result), place the cursor at `caret`, and report
    /// `status_key`. Extracted after `revert_hunk` and `resolve_conflict`
    /// were found sharing this exact 8-line tail (Run H, T522).
    fn apply_rebuilt_buffer(&mut self, rebuilt: &str, caret: usize, status_key: &str) {
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.set_content(rebuilt);
            t.editor.set_cursor(caret);
            t.editor.set_selection(None);
            t.dirty = true;
            t.preview = false;
        }
        self.refresh_git_gutter();
        self.status = t!(status_key).to_string();
    }

    /// Move the cursor to the next merge conflict at or after it.
    fn conflict_next(&mut self) {
        let Some((content, line)) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| (t.text(), t.editor.cursor_line()))
        else {
            return;
        };
        // Search from past the conflict the cursor is inside (or the line
        // after it), so repeated calls advance instead of re-finding it.
        let from = crate::conflict_tool::find(&content, line)
            .filter(|c| c.start <= line)
            .map_or(line.plus(1), |c| c.end);
        match crate::conflict_tool::find(&content, from)
            .or_else(|| crate::conflict_tool::find(&content, 0))
        {
            Some(c) => {
                let area = self.editor_view();
                self.editor.goto(c.start.plus(1), None, area);
            }
            None => self.status = t!("status.no_conflict").to_string(),
        }
    }

    // ----- conflict overlay (T556) -----------------------------------------

    /// Open the Conflict overlay (`git.conflict_list`), listing every merge
    /// conflict in the active buffer. Reports a status when there are none.
    fn open_conflict_list(&mut self) {
        let Some(text) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(Tab::text)
        else {
            return;
        };
        let entries = crate::conflict_tool::find_all(&text);
        if entries.is_empty() {
            self.status = t!("status.no_conflict").to_string();
            return;
        }
        self.conflict_list = Some(crate::conflict_tool::List::new(entries));
    }

    /// Handle a key in the merge-conflict list: Up/Down/PageUp/PageDown/Home/End move the
    /// selection, Enter jumps to the conflict, `o`/`t`/`b` resolve it with ours/theirs/both,
    /// Esc closes.
    pub(super) fn conflict_list_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.conflict_list.height)).max(1);
        if list_panel_full_nav_key(self.conflict_list.as_mut(), key.code, page) {
            return;
        }
        match key.code {
            KeyCode::Enter => self.jump_to_conflict_list_selection(),
            KeyCode::Char('o') => {
                self.resolve_conflict_list_selection(crate::conflict_tool::Resolution::Ours);
            }
            KeyCode::Char('t') => {
                self.resolve_conflict_list_selection(crate::conflict_tool::Resolution::Theirs);
            }
            KeyCode::Char('b') => {
                self.resolve_conflict_list_selection(crate::conflict_tool::Resolution::Both);
            }
            KeyCode::Esc => self.conflict_list = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the conflict list: a left click on a row selects it and jumps to
    /// the conflict; clicks outside the list are ignored.
    pub(super) fn conflict_list_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.conflict_list;
        let Some(row) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        if let Some(l) = self.conflict_list.as_mut() {
            let idx = l.scroll.plus(row);
            if l.select_index(idx) {
                self.jump_to_conflict_list_selection();
            }
        }
    }

    /// Jump the cursor to the highlighted conflict and close the overlay.
    fn jump_to_conflict_list_selection(&mut self) {
        let Some(start) = self
            .conflict_list
            .as_ref()
            .and_then(|l| l.entries.get(l.selected))
            .map(|c| c.start)
        else {
            return;
        };
        self.conflict_list = None;
        self.with_jump(|s| {
            let area = s.editor_view();
            s.editor.goto(start.plus(1), None, area);
            s.focus = crate::app::Focus::Editor;
        });
    }

    /// Resolve the highlighted conflict with `how`, without leaving the
    /// overlay: rebuilds the buffer, then re-scans it for the (now shorter)
    /// list of remaining conflicts, closing the overlay once none are left.
    fn resolve_conflict_list_selection(&mut self, how: crate::conflict_tool::Resolution) {
        let Some(content) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(Tab::text)
        else {
            return;
        };
        let Some(conflict) = self
            .conflict_list
            .as_ref()
            .and_then(|l| l.entries.get(l.selected))
            .cloned()
        else {
            return;
        };
        let (rebuilt, caret) = rebuild_with_resolution(&content, &conflict, how);
        self.apply_rebuilt_buffer(&rebuilt, caret, "status.conflict_resolved");
        let refreshed = self.editor.active_tab().map_or_default(Tab::text);
        if let Some(list) = self.conflict_list.as_mut() {
            list.refresh(&refreshed);
            if list.is_empty() {
                self.conflict_list = None;
            }
        }
    }

    /// Run a workspace-level git op (stash/amend), then refresh state and report
    /// success with `ok_key` or the error in the status line.
    fn git_op(&mut self, op: fn(&Path) -> Result<(), crate::git::GitError>, ok_key: &str) {
        if !self.flags.contains(AppFlags::GIT_REPO) {
            self.status = t!("status.git_not_repo").to_string();
            return;
        }
        match op(&self.root) {
            Ok(()) => {
                self.refresh_git();
                self.refresh_git_gutter();
                self.status = t!(ok_key).to_string();
            }
            Err(e) => {
                self.status = t!("msg.git_failed_reason", error = git_error_text(&e)).to_string();
            }
        }
    }

    /// Resolve the hunk under the cursor plus its file's absolute path and
    /// current content, or set a status message (keyed on `failed_key` for
    /// the "outside workspace" case) and return `None`. Extracted after this
    /// ~20-line preamble was found duplicated in `stage_hunk`/`unstage_hunk`
    /// (Run H, T528) — the hunk-math each does with the result still differs
    /// enough to stay in each caller.
    fn active_hunk_context(
        &mut self,
        failed_key: &str,
    ) -> Option<(crate::git::Hunk, PathBuf, String, String)> {
        let hunks = self.active_hunks();
        if hunks.is_empty() {
            self.status = t!("status.no_changes").to_string();
            return None;
        }
        let line = self
            .editor
            .active_tab()
            .map_or(0, |t| t.editor.cursor_line());
        let Some(hunk) = hunks.into_iter().find(|h| h.contains(line)) else {
            self.status = t!("status.no_hunk").to_string();
            return None;
        };
        let (path, current) = self
            .editor
            .active_tab()
            .and_then(|t| t.path.clone().map(|p| (p, t.text())))?;
        let Some(rel) = self.path_under_root(&path) else {
            self.status = t!(failed_key, error = "outside workspace").to_string();
            return None;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        Some((hunk, path, rel, current))
    }

    /// Write `new_index` as `rel`'s index content, reporting success via
    /// `ok_key` or failure via `err_key` (with git's own error). Extracted
    /// after this tail was found duplicated in `stage_hunk`/`unstage_hunk`
    /// (Run H, T528).
    fn apply_hunk_index(&mut self, rel: &str, new_index: &str, ok_key: &str, err_key: &str) {
        match crate::git::stage_content(&self.root, rel, new_index) {
            Ok(()) => {
                self.refresh_git();
                self.status = t!(ok_key).to_string();
            }
            Err(e) => self.status = t!(err_key, error = git_error_text(&e)).to_string(),
        }
    }

    /// Stage just the hunk under the cursor into the git index, leaving the rest
    /// of the file's changes unstaged and the working tree untouched. Safe: it
    /// only stages when the index still matches HEAD for the hunk's region.
    fn stage_hunk(&mut self) {
        let Some((hunk, path, rel, current)) = self.active_hunk_context("status.stage_hunk_failed")
        else {
            return;
        };
        // Base the new index content on the currently-staged version (== HEAD
        // when nothing is staged yet), so other hunks stay unstaged.
        let base = crate::git::index_blob(&self.root, &rel)
            .or_else(|| self.git_head_cache.get(&path).cloned())
            .unwrap_or_default();
        let base_lines: Vec<&str> = base.split_inclusive('\n').collect();
        let head_count = hunk.head_text.split_inclusive('\n').count();
        // The hunk's committed lines must still be present in the index region,
        // or staging this hunk could corrupt other staged changes.
        let region = base_lines.get(hunk.head_start..hunk.head_start.plus(head_count));
        if region.map(<[&str]>::concat).as_deref() != Some(hunk.head_text.as_str()) {
            self.status = t!("status.stage_hunk_failed", error = "index diverged").to_string();
            return;
        }
        let cur_lines: Vec<&str> = current.split_inclusive('\n').collect();
        let added = cur_lines
            .get(hunk.current_start..hunk.current_end)
            .map_or_default(<[&str]>::concat);
        let mut new_index = base_lines
            .get(..hunk.head_start)
            .unwrap_or_default()
            .concat();
        new_index.push_str(&added);
        new_index.push_str(
            &base_lines
                .get(hunk.head_start.plus(head_count)..)
                .unwrap_or_default()
                .concat(),
        );
        self.apply_hunk_index(
            &rel,
            &new_index,
            "status.hunk_staged",
            "status.stage_hunk_failed",
        );
    }

    /// Unstage just the hunk under the cursor from the git index, leaving the
    /// rest of the file's staged changes and the working tree untouched. The
    /// mirror of [`App::stage_hunk`]: safe — it only unstages when the hunk's
    /// working-tree lines are present in the index at the expected position.
    fn unstage_hunk(&mut self) {
        let Some((hunk, _path, rel, current)) =
            self.active_hunk_context("status.unstage_hunk_failed")
        else {
            return;
        };
        // The index must currently carry this hunk's working-tree lines (i.e. it
        // is staged); replacing them with the committed text removes it.
        let Some(base) = crate::git::index_blob(&self.root, &rel) else {
            self.status = t!("status.unstage_hunk_failed", error = "nothing staged").to_string();
            return;
        };
        let base_lines: Vec<&str> = base.split_inclusive('\n').collect();
        let cur_lines: Vec<&str> = current.split_inclusive('\n').collect();
        let added = cur_lines
            .get(hunk.current_start..hunk.current_end)
            .map_or_default(<[&str]>::concat);
        let added_count = hunk.current_end.minus(hunk.current_start);
        let region = base_lines.get(hunk.head_start..hunk.head_start.plus(added_count));
        if region.map(<[&str]>::concat).as_deref() != Some(added.as_str()) {
            self.status = t!("status.unstage_hunk_failed", error = "hunk not staged").to_string();
            return;
        }
        let mut new_index = base_lines
            .get(..hunk.head_start)
            .unwrap_or_default()
            .concat();
        new_index.push_str(&hunk.head_text);
        new_index.push_str(
            &base_lines
                .get(hunk.head_start.plus(added_count)..)
                .unwrap_or_default()
                .concat(),
        );
        self.apply_hunk_index(
            &rel,
            &new_index,
            "status.hunk_unstaged",
            "status.unstage_hunk_failed",
        );
    }

    /// Whether the working tree has uncommitted changes (derived from the cached
    /// `git status`).
    #[must_use]
    pub fn git_dirty(&self) -> bool {
        !self.git_status.is_empty()
    }

    /// The git change for a file `path` (absolute, under the workspace root), from
    /// the cached status — `None` when not in a repo or the file is unchanged.
    #[must_use]
    pub fn git_change_for(&self, path: &Path) -> Option<crate::git::Change> {
        if !self.flags.contains(AppFlags::GIT_REPO) {
            return None;
        }
        let rel = path
            .strip_prefix(&self.root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        self.git_status
            .iter()
            .find(|s| s.path == rel)
            .and_then(crate::git::FileStatus::primary)
    }

    /// Open the git changes panel (refreshing status first). Reports a status when
    /// the workspace root is not a git repository.
    fn open_git_panel(&mut self) {
        self.git_panel_scope = crate::git::PathScope::Repository;
        self.refresh_git();
        if !self.flags.contains(AppFlags::GIT_REPO) {
            self.status = t!("status.git_not_repo").into();
            return;
        }
        self.ensure_changelists();
        self.git_panel = Some(GitPanel { selected: 0 });
    }

    /// **Git → In Subproject → Changes…** (T800d): the changes panel listing
    /// only the active file's nearest subproject.
    fn open_git_panel_subproject(&mut self) {
        if let Some(scope) = self.git_subproject_scope() {
            self.open_git_panel_scoped(scope);
        }
    }

    /// Open the changes panel limited to `scope` (T800d): only that part of
    /// the tree is re-read (`git status -- <pathspec>`, 16× faster than the
    /// whole repository on the T800 fixture); the rest of the cached status
    /// is kept.
    pub(super) fn open_git_panel_scoped(&mut self, scope: crate::git::PathScope) {
        if !self.require_git_repo() {
            return;
        }
        self.flags.insert(AppFlags::GIT_REPO);
        self.git_panel_scope = scope;
        self.refresh_git_panel();
        self.ensure_changelists();
        self.git_panel = Some(GitPanel { selected: 0 });
    }

    /// The active file's nearest subproject as a path scope, or `None` with
    /// the standard "no subproject" status (T800d). Uses the same lookup as
    /// **Project → Subproject** (T800c).
    fn git_subproject_scope(&mut self) -> Option<crate::git::PathScope> {
        let Some(sub) = self.nearest_subproject_for_active_file() else {
            self.status = t!("status.project_no_subproject").to_string();
            return None;
        };
        Some(crate::git::PathScope::dir(&sub.relative_root))
    }

    /// Re-read git state for the changes panel: everything when it lists the
    /// whole repository ([`App::refresh_git`]), otherwise only its scope's
    /// rows, merged into the cached status (T800d). A background refresh in
    /// flight is dropped as [`App::refresh_git`] drops it, since it may
    /// predate the change just made, and asked for again so the rows outside
    /// the scope catch up off the UI thread.
    fn refresh_git_panel(&mut self) {
        let scope = self.git_panel_scope.clone();
        if scope == crate::git::PathScope::Repository {
            self.refresh_git();
            return;
        }
        if self.git_refresh_job.take().is_some() {
            self.request_git_refresh();
        }
        let fresh = crate::git::status_in(&self.root, &scope);
        crate::git::merge_scoped_status(&mut self.git_status, &scope, fresh);
        self.git_branch = crate::git::branch(&self.root);
        self.git_head_cache.clear();
        self.git_gutter_base_cache.clear();
        self.git_gutter_cache_key = None;
    }

    /// The scopes `f` in the changes panel cycles through, in order: the
    /// whole repository, the workspace folder (only when the workspace root
    /// is below the repository's top level) and the active file's subproject
    /// (when it has one).
    fn git_panel_scope_cycle(&mut self) -> Vec<crate::git::PathScope> {
        let mut out = vec![crate::git::PathScope::Repository];
        if crate::git::workspace_prefix(&self.root).is_some_and(|p| !p.is_empty()) {
            out.push(crate::git::PathScope::Workspace);
        }
        if let Some(sub) = self.nearest_subproject_for_active_file() {
            out.push(crate::git::PathScope::dir(&sub.relative_root));
        }
        out
    }

    /// `f` in the changes panel: show the next scope (T800d). Only a
    /// filter over the status already read; `r` re-reads it.
    fn git_panel_next_scope(&mut self) {
        let cycle = self.git_panel_scope_cycle();
        let next = cycle
            .iter()
            .position(|s| *s == self.git_panel_scope)
            .and_then(|i| cycle.get(i.plus(1)))
            .or_else(|| cycle.first())
            .cloned()
            .unwrap_or_default();
        self.git_panel_scope = next;
        if let Some(p) = self.git_panel.as_mut() {
            p.selected = 0;
        }
    }

    /// Handle a key in the Git status panel: Up/Down move; Space toggles, `s` stages, `u`
    /// unstages, `c` begins a commit, Enter opens the diff against HEAD, `d` asks to discard,
    /// `g` generates a commit message (AI builds only), `r` refreshes, Esc closes.
    pub(super) fn git_panel_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(p) = self.git_panel.as_mut() {
                    p.selected = p.selected.minus(1);
                }
            }
            KeyCode::Down => {
                let rows = self.git_panel_rows().len();
                if let Some(p) = self.git_panel.as_mut()
                    && p.selected.plus(1) < rows
                {
                    p.selected = p.selected.plus(1);
                }
            }
            // Space / s / u toggle or set the staged state of the selected file.
            KeyCode::Char(' ') => self.git_toggle_stage(),
            KeyCode::Char('s' | 'S') => self.git_stage_selected(true),
            KeyCode::Char('u' | 'U') => self.git_stage_selected(false),
            KeyCode::Char('c' | 'C') => self.git_begin_commit(),
            // T657: open the selected file's changes, or discard them.
            KeyCode::Enter => {
                if let Some(rel) = self.git_selected_path() {
                    self.git_show_diff(&rel, DiffBase::Head);
                }
            }
            KeyCode::Char('d' | 'D') => self.git_confirm_discard(),
            #[cfg(feature = "ai")]
            KeyCode::Char('g' | 'G') => self.git_generate_commit_message(),
            KeyCode::Char('r' | 'R') => {
                self.refresh_git_panel();
                self.clamp_git_selection();
            }
            KeyCode::Char('f' | 'F') => self.git_panel_next_scope(),
            // T941: move the selected file to another changelist, or make one.
            KeyCode::Char('m' | 'M') => {
                self.run_changelist_action("git.changelist_move");
            }
            KeyCode::Char('n' | 'N') => {
                self.run_changelist_action("git.changelist_new");
            }
            KeyCode::Esc => self.git_panel = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the Git status panel: a left click on a file row selects it and
    /// toggles its staged state.
    pub(super) fn git_panel_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.git_panel;
        let Some(row) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        // T941: a changelist header is not a file; a click on it does nothing.
        if let Some(super::GitPanelLine::File(idx)) = self.git_panel_lines().get(row).cloned() {
            if let Some(p) = self.git_panel.as_mut() {
                p.selected = idx;
            }
            self.git_toggle_stage();
        }
    }

    /// The repo-relative path of the selected changed file.
    fn git_selected_path(&self) -> Option<String> {
        let idx = self.git_panel.as_ref()?.selected;
        self.git_panel_rows().get(idx).map(|s| s.path.clone())
    }

    /// Keep the panel selection inside the (possibly shrunk) status list after a refresh.
    fn clamp_git_selection(&mut self) {
        let rows = self.git_panel_rows().len();
        if let Some(p) = self.git_panel.as_mut() {
            p.selected = p.selected.min(rows.minus(1));
        }
    }

    /// Stage (or unstage) the selected file, then refresh.
    fn git_stage_selected(&mut self, stage: bool) {
        let Some(path) = self.git_selected_path() else {
            return;
        };
        let result = if stage {
            crate::git::stage(&self.root, &path)
        } else {
            crate::git::unstage(&self.root, &path)
        };
        // T540 (Run H): mirrors `git_op`'s identical `Err` handling above --
        // `stage`/`unstage` used to collapse to a bare `bool`, so this could
        // only show the generic, non-interpolated `msg.git_failed`.
        if let Err(e) = result {
            self.messages
                .error(t!("msg.git_failed_reason", error = git_error_text(&e)).to_string());
        }
        self.refresh_git_panel();
        self.clamp_git_selection();
    }

    /// Toggle the selected file between staged and unstaged based on its current
    /// state (staged → unstage; otherwise stage).
    fn git_toggle_stage(&mut self) {
        let rows = self.git_panel_rows();
        let staged = self
            .git_panel
            .as_ref()
            .and_then(|p| rows.get(p.selected).copied())
            .is_some_and(crate::git::FileStatus::is_staged);
        self.git_stage_selected(!staged);
    }

    /// Begin a commit: prompt for a message (only when something is staged).
    fn git_begin_commit(&mut self) {
        let any_staged = self
            .git_status
            .iter()
            .any(crate::git::FileStatus::is_staged);
        if !any_staged && !self.git_status.is_empty() {
            // T577: nothing staged but the tree is dirty.
            match self.settings.smart_commit.as_str() {
                "never" => {}
                "always" => {
                    self.git_stage_all_then_commit();
                    return;
                }
                _ => {
                    self.confirm = Some(Confirm {
                        message: t!("confirm.git_stage_all_commit").to_string(),
                        paths: Vec::new(),
                        kind: ConfirmKind::StageAllAndCommit,
                    });
                    return;
                }
            }
        }
        if !self.require_staged() {
            return;
        }
        self.git_panel = None;
        self.prompt = Some(Prompt::new(
            PromptKind::GitCommit,
            t!("prompt.git_commit").to_string(),
        ));
    }

    /// `git add -A`, refresh the status, and open the commit prompt (T577).
    pub(super) fn git_stage_all_then_commit(&mut self) {
        match crate::git::stage_all(&self.root) {
            Ok(()) => {
                self.refresh_git();
                self.git_begin_commit();
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.git_stage_failed", error = git_error_text(&e)).to_string());
            }
        }
    }

    /// Generate a commit message from the staged diff with the configured AI
    /// backend (T125), opening the commit prompt pre-filled with the reply
    /// once it arrives (`AiDest::GitCommitMessage` in `poll_ai_replace`) --
    /// this only fills the message box, it never commits on its own; the
    /// user still reviews the text and presses Enter (or Esc to discard).
    #[cfg(feature = "ai")]
    fn git_generate_commit_message(&mut self) {
        // T730: refuse before running `git diff` for a request never sent.
        if self.ai_refused() {
            return;
        }
        if self.ai_replace.is_some() {
            self.status = t!("status.ai_busy").to_string();
            return;
        }
        if !self.require_staged() {
            return;
        }
        let Some(diff) = crate::git::staged_diff(&self.root) else {
            self.status = t!("status.ai_no_input").to_string();
            return;
        };
        let instruction = "Write a concise git commit message for this staged diff: a short \
             summary line (50 characters or fewer, imperative mood), optionally a blank line \
             then a longer body explaining what changed and why. Output only the commit \
             message text -- no explanation, no code fence, no surrounding quotes.";
        let label = t!("menu.item.git.generate_commit_message").to_string();
        if let Some(rx) = self.spawn_ai(instruction, &diff) {
            self.ai_replace = Some(AiReplace {
                rx,
                dest: AiDest::GitCommitMessage,
                label: label.clone(),
            });
            self.status = t!("status.ai_running", action = label).to_string();
        }
    }

    /// Warn and block a commit when `needs_tty` is true.
    pub(super) fn warn_commit_signing_blocked(&mut self, needs_tty: bool) -> bool {
        if !needs_tty {
            return false;
        }
        self.messages
            .warn(t!("msg.git_signing_needs_tty").to_string());
        true
    }

    /// Whether signing this commit would run a terminal pinentry, which draws
    /// over Vix's screen and steals its keystrokes (T570). Warns instead of
    /// committing, so nothing is half-done.
    pub(super) fn commit_signing_blocked(&mut self) -> bool {
        let needs_tty = crate::git::commit_signing_needs_tty(&self.root);
        self.warn_commit_signing_blocked(needs_tty)
    }

    /// Run `git commit -m <message>` and report the outcome.
    pub(super) fn git_commit(&mut self, message: &str) {
        let message = message.trim();
        if message.is_empty() {
            self.status = t!("status.git_empty_message").into();
            return;
        }
        if self.commit_signing_blocked() {
            return;
        }
        // T938: clean the staged files up first; the commit follows once
        // the cleanup (and any language-server step) is done.
        if self.settings.commit.cleanup_on_commit {
            self.begin_commit_cleanup(message);
            return;
        }
        self.git_commit_now(message);
    }

    /// `git commit -m <message>` with a checked, non-empty `message`, then
    /// report the outcome.
    pub(super) fn git_commit_now(&mut self, message: &str) {
        let committed = match crate::git::commit(&self.root, message) {
            Ok(()) => {
                self.status = t!("status.git_committed").into();
                true
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.git_commit_failed", error = git_error_text(&e)).to_string());
                false
            }
        };
        self.refresh_git();
        // T941: committed files leave their changelists.
        if committed {
            self.prune_changelists();
        }
    }

    /// Begin creating a topic branch: prompt for its name (only in a repo).
    fn git_begin_new_branch(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        self.prompt = Some(Prompt::new(
            PromptKind::GitNewBranch,
            t!("prompt.git_new_branch").to_string(),
        ));
    }

    /// Create a new topic branch named `name` and switch to it.
    pub(super) fn git_create_branch(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = t!("status.git_empty_branch").into();
            return;
        }
        match crate::git::create_branch(&self.root, name) {
            Ok(()) => {
                self.status = t!("status.git_switched", branch = name).to_string();
                self.refresh_git();
                // Files on disk may now differ; refresh the explorer tree.
                self.explorer.rebuild();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_branch_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// Show the commit history, streaming `git log` into the bottom dock.
    fn git_log(&mut self) {
        self.git_log_since(None);
    }

    /// Show the commit log, optionally limited to commits newer than `since`
    /// (a git date spec like `1-day-ago`), streaming it into the bottom dock.
    fn git_log_since(&mut self, since: Option<&str>) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        let filter = since.map_or_default(|s| format!(" --since={s}"));
        self.run_command(&format!("git --no-pager log{filter}"));
    }

    /// Show a decorated commit graph across all refs, streaming it into the
    /// bottom dock.
    fn git_log_graph(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        self.run_command(
            "git --no-pager log --graph --topo-order --date=iso8601-strict \
             --no-abbrev-commit --decorate --all --boundary \
             --pretty=format:'%ad %h -%d %s [%aN <%aE>] %G?'",
        );
    }

    // ----- T207: interactive log / file history / open-at-revision --------

    /// **Git → Log → Browse Log…**: an interactive commit-list panel over
    /// the whole repository's history, distinct from the plain
    /// streamed-to-the-dock views above. `Enter` opens the highlighted
    /// commit's diff in a read-only tab.
    fn open_git_log(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        let entries = crate::git::log(&self.root, 200);
        if entries.is_empty() {
            self.status = t!("status.git_no_commits").into();
            return;
        }
        self.git_log = Some(crate::git::LogPanel::new(
            entries,
            crate::git::LogScope::Repo,
        ));
    }

    /// **Git → Log → File History**: the active file's own commit history
    /// (`git log --follow`). `Enter` opens the highlighted commit's diff for
    /// just this file. No-op (with a status message) without an active file
    /// or one with no history yet.
    fn open_git_file_history(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        let Some(path) = self.active_path() else {
            return;
        };
        let rel = self
            .path_under_root(&path)
            .as_deref()
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        // `git log --follow` may fetch blobs in a partial clone (T800f).
        self.run_git_fetching(super::git_fetch::FetchAsk::History {
            dir: self.root.clone(),
            rel,
        });
    }

    /// Open the File History panel on `entries` (or say there are none).
    pub(super) fn show_file_history(&mut self, rel: String, entries: Vec<crate::git::LogEntry>) {
        if entries.is_empty() {
            self.status = t!("status.git_no_file_history").into();
            return;
        }
        self.git_log = Some(crate::git::LogPanel::new(
            entries,
            crate::git::LogScope::File(rel),
        ));
    }

    /// Handle a key in the Git log view: Up/Down/PageUp/PageDown move, Enter opens the commit
    /// diff, `c` cherry-picks (only in the pick-a-commit scope), Esc closes.
    pub(super) fn git_log_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.editor.height)).max(1).minus(2);
        match key.code {
            KeyCode::Up => {
                if let Some(p) = self.git_log.as_mut() {
                    p.up();
                }
            }
            KeyCode::Down => {
                if let Some(p) = self.git_log.as_mut() {
                    p.down();
                }
            }
            KeyCode::PageUp => {
                if let Some(p) = self.git_log.as_mut() {
                    p.page_up(page);
                }
            }
            KeyCode::PageDown => {
                if let Some(p) = self.git_log.as_mut() {
                    p.page_down(page);
                }
            }
            KeyCode::Enter => self.open_selected_commit_diff(),
            KeyCode::Char('c')
                if self
                    .git_log
                    .as_ref()
                    .is_some_and(|p| matches!(p.scope, crate::git::LogScope::Pick(_))) =>
            {
                self.cherry_pick_selected_commit();
            }
            KeyCode::Esc => self.git_log = None,
            _ => {}
        }
    }

    /// Open the highlighted commit's diff (scoped to the file alone, for
    /// File History) in a read-only tab titled `<abbrev> log` or
    /// `<abbrev> <filename>`, and close the log panel.
    fn open_selected_commit_diff(&mut self) {
        let Some(panel) = self.git_log.as_ref() else {
            return;
        };
        let Some(sha) = panel.selected_sha().map(str::to_string) else {
            return;
        };
        let abbrev = panel.selected_abbrev().unwrap_or(&sha).to_string();
        let rel_path = match &panel.scope {
            crate::git::LogScope::File(p) => Some(p.clone()),
            _ => None,
        };
        let title = rel_path.as_deref().map_or_else(
            || format!("{abbrev} log"),
            |p| {
                let name = Path::new(p)
                    .file_name()
                    .map_or_else(|| p.to_string(), |n| n.to_string_lossy().into_owned());
                format!("{abbrev} {name}")
            },
        );
        // The diff's blobs may need fetching in a partial clone (T800f).
        self.run_git_fetching(super::git_fetch::FetchAsk::CommitDiff {
            dir: self.root.clone(),
            sha,
            abbrev,
            rel: rel_path,
            title,
            from: super::git_fetch::DiffFrom::Log,
        });
    }

    /// Open a commit's diff `patch` in a read-only tab titled `title` and
    /// close the panel it came from, or report that `git show` failed.
    pub(super) fn show_commit_diff(
        &mut self,
        abbrev: &str,
        title: &str,
        from: super::git_fetch::DiffFrom,
        patch: Option<String>,
    ) {
        let Some(patch) = patch else {
            self.messages
                .error(t!("msg.git_show_failed", sha = abbrev).to_string());
            return;
        };
        match from {
            super::git_fetch::DiffFrom::Log => self.git_log = None,
            super::git_fetch::DiffFrom::Graph => self.git_graph = None,
        }
        self.open_readonly_text_tab(title, &patch);
    }

    /// **Git → Log → Open File at Revision…**: prompt for a revision, then
    /// open the active file's content at it. No-op without an active file.
    fn open_git_at_revision_prompt(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        if self.active_path().is_none() {
            return;
        }
        self.prompt = Some(Prompt::new(
            PromptKind::GitOpenAtRevision,
            t!("prompt.git_open_at_revision").to_string(),
        ));
    }

    /// `PromptKind::GitOpenAtRevision`'s accept handler: open the active
    /// file's content at `revision` in a read-only tab titled
    /// `<filename> @ <abbrev>`. Empty input is a no-op; an unresolvable
    /// revision (or a path not present in it) reports an error.
    pub(super) fn git_open_at_revision(&mut self, revision: &str) {
        if revision.is_empty() {
            return;
        }
        let Some(path) = self.active_path() else {
            return;
        };
        let rel = self
            .path_under_root(&path)
            .as_deref()
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let name = path
            .file_name()
            .map_or_else(|| rel.clone(), |n| n.to_string_lossy().into_owned());
        // `git show rev:path` fetches the blob in a partial clone (T800f).
        self.run_git_fetching(super::git_fetch::FetchAsk::AtRevision {
            dir: self.root.clone(),
            revision: revision.to_string(),
            rel,
            name,
        });
    }

    /// Open `content`, the file `name` at `revision`, in a read-only tab
    /// titled `<name> @ <abbrev>`, or report that it does not resolve.
    pub(super) fn show_file_at_revision(
        &mut self,
        revision: &str,
        name: &str,
        content: Option<String>,
        abbrev: Option<String>,
    ) {
        let Some(content) = content else {
            self.messages
                .error(t!("msg.git_revision_not_found", revision = revision).to_string());
            return;
        };
        let abbrev = abbrev.unwrap_or_else(|| revision.to_string());
        self.open_readonly_text_tab(&format!("{name} @ {abbrev}"), &content);
    }

    /// Handle a click in the T207 commit-list panel: hit-test the row under
    /// the cursor, select it, and open its diff -- matches `outline_mouse`'s
    /// own click-selects-and-jumps convention.
    pub(super) fn git_log_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.git_log;
        let Some(row) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        let hit = self.git_log.as_mut().is_some_and(|p| {
            let idx = p.scroll.plus(row);
            let ok = idx < p.entries.len();
            if ok {
                p.selected = idx;
            }
            ok
        });
        if hit {
            self.open_selected_commit_diff();
        }
    }

    /// Show the working-tree status, streaming `git status` into the bottom dock.
    fn git_status_to_dock(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        self.run_command("git --no-pager status");
    }

    /// **Git → In Subproject → Status** (T800d): `git status -- <dir>` for the
    /// active file's nearest subproject, streamed into the bottom dock.
    fn git_status_subproject(&mut self) {
        if let Some(scope) = self.git_subproject_scope() {
            self.git_status_scoped(&scope);
        }
    }

    /// `git status -- <pathspec>` for `scope`, streamed into the bottom dock
    /// (T800d): **In Subproject → Status**, and **In Workspace Folder →
    /// Status** (`-- .`) for a workspace opened below the repository's top
    /// level.
    fn git_status_scoped(&mut self, scope: &crate::git::PathScope) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        let Some(spec) = scope.pathspec() else {
            self.run_command("git --no-pager status");
            return;
        };
        self.run_argv("git", &["--no-pager", "status", "--", &spec]);
    }

    /// **Git → Log → Subproject Log** (T800d): `git log -- <dir>` for the
    /// active file's nearest subproject, streamed into the bottom dock.
    fn git_log_subproject(&mut self) {
        let Some(scope) = self.git_subproject_scope() else {
            return;
        };
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        let Some(spec) = scope.pathspec() else {
            return;
        };
        self.run_argv("git", &["--no-pager", "log", "--", &spec]);
    }

    /// **Git → In Subproject → Grep…** (T800d): the Git Grep prompt, its
    /// search limited to the active file's nearest subproject.
    fn git_begin_grep_subproject(&mut self) {
        let Some(scope) = self.git_subproject_scope() else {
            return;
        };
        let dir = scope.pathspec().unwrap_or_default();
        self.git_grep_scope = Some(scope);
        self.prompt = Some(Prompt::new(
            PromptKind::GitGrep,
            t!("prompt.git_grep_subproject", dir = dir).to_string(),
        ));
    }

    /// Initialize a git repository in the workspace, refusing (for safety) if one
    /// already exists (a `.git` directory or a detected repo).
    fn git_init(&mut self) {
        if crate::authority::current().exists(&self.root.join(".git"))
            || crate::git::is_repo(&self.root)
        {
            self.status = t!("status.git_already_init").to_string();
            return;
        }
        self.run_command("git init");
    }

    /// Begin cloning a repository: prompt for its URL (works outside a repo too).
    fn git_begin_clone(&mut self) {
        self.git_panel = None;
        self.prompt = Some(Prompt::new(
            PromptKind::GitClone,
            t!("prompt.git_clone").to_string(),
        ));
    }

    /// Clone `url` into the workspace, streaming `git clone` into the bottom dock.
    pub(super) fn git_clone(&mut self, url: &str) {
        let url = url.trim();
        if url.is_empty() {
            self.status = t!("status.git_empty_url").into();
            return;
        }
        if !Self::vcs_arg_ok(url, false) {
            self.status = t!("status.git_bad_argument").into();
            return;
        }
        // `--` ends option parsing; the protocol switches stop `ext::`/`fd::`
        // URLs from running arbitrary commands (T569).
        self.run_argv(
            "git",
            &[
                "-c",
                "protocol.ext.allow=never",
                "-c",
                "protocol.fd.allow=never",
                "clone",
                "--",
                url,
            ],
        );
    }

    /// Set the current branch's description (`git branch --edit-description`),
    /// feeding the prompted text via a throwaway `GIT_EDITOR` that copies it into
    /// the description file (so no interactive editor opens).
    pub(super) fn git_edit_description(&mut self, desc: &str) {
        if !self.require_git_repo() {
            return;
        }
        // Checked first so the file below is attached to this command, not
        // one already running.
        if self.running_command.is_some() {
            self.status = t!("status.command_busy").to_string();
            return;
        }
        let Ok(tmp) = crate::fileops::PrivateTempFile::create("vix-branchdesc", desc.as_bytes())
        else {
            self.status = t!("status.git_not_repo").into();
            return;
        };
        // Passed as environment, not as shell syntax, so it works under
        // `cmd.exe` too; git runs the editor through its own `sh`.
        let path = tmp.path().display().to_string();
        let root = self.root.clone();
        self.git_panel = None;
        self.run_argv_env_in(
            &root,
            &[
                ("VIX_BRANCH_DESC", &path),
                ("GIT_EDITOR", "cp -- \"$VIX_BRANCH_DESC\""),
            ],
            "git",
            &["branch", "--edit-description"],
        );
        // The running command owns the file, which goes when it finishes or
        // is cancelled; a command that did not start drops it here.
        if let Some(rc) = self.running_command.as_mut() {
            rc.temp = Some(tmp);
        }
    }

    /// Delete the named branch (`git branch --delete`), streaming the result to
    /// the bottom dock.
    pub(super) fn git_delete_branch(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        if !Self::vcs_arg_ok(name, false) {
            self.status = t!("status.git_bad_argument").into();
            return;
        }
        self.run_argv("git", &["branch", "--delete", "--", name]);
    }

    /// Search the repository for `pattern` (`git grep`), streaming matches with
    /// line numbers into the bottom dock.
    pub(super) fn git_grep(&mut self, pattern: &str) {
        let scope = self.git_grep_scope.take();
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return;
        }
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        // The pattern is one argv element (`-e` keeps a leading `-` from being
        // an option), so regex metacharacters are inert (T569).
        if !Self::vcs_arg_ok(pattern, true) {
            self.status = t!("status.git_bad_argument").into();
            return;
        }
        // T800d: a subproject grep adds `-- <dir>` (32× faster on the T800
        // fixture than the whole tree).
        match scope.and_then(|s| s.pathspec()) {
            Some(spec) => {
                self.run_argv(
                    "git",
                    &["--no-pager", "grep", "-n", "-e", pattern, "--", &spec],
                );
            }
            None => self.run_argv("git", &["--no-pager", "grep", "-n", "-e", pattern]),
        }
    }

    /// Annotate the cursor's current line with its `git blame` attribution
    /// (short hash, author, date, and commit summary) in the status bar.
    fn git_blame_line(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        let Some((path, line)) = self
            .editor
            .active_tab()
            .and_then(|t| t.path.clone().map(|p| (p, t.editor.cursor_line().plus(1))))
        else {
            self.status = t!("status.blame_no_file").into();
            return;
        };
        // Blame from the file's own directory so git resolves the repo itself —
        // robust to symlinked roots (e.g. macOS `/var` → `/private/var`).
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            self.status = t!("status.blame_no_file").into();
            return;
        };
        // Blaming an old line may fetch many blobs in a partial clone (T800f).
        self.run_git_fetching(super::git_fetch::FetchAsk::Blame {
            dir: dir.to_path_buf(),
            name: name.to_string_lossy().into_owned(),
            line,
            contents: self.active_unsaved_text(),
        });
    }

    /// Show `blame`, line `line`'s attribution, in the status bar.
    pub(super) fn show_blame_line(&mut self, line: usize, blame: Option<crate::git::BlameLine>) {
        match blame {
            Some(b) if b.is_uncommitted() => {
                self.status = t!("status.blame_uncommitted", line = line).to_string();
            }
            Some(b) => {
                self.status = t!(
                    "status.blame",
                    line = line,
                    hash = b.hash,
                    author = b.author,
                    date = b.date,
                    summary = b.summary
                )
                .to_string();
            }
            None => self.status = t!("status.blame_none").into(),
        }
    }

    /// Toggle the inline (end-of-line) git blame for the cursor's line, persisting
    /// the preference. Clears the annotation immediately when turned off.
    fn toggle_inline_blame(&mut self) {
        self.settings.subsystems.inline_blame = !self.settings.subsystems.inline_blame;
        let on = self.settings.subsystems.inline_blame;
        if !on {
            self.clear_inline_blame();
        }
        self.status = t!(if on {
            "status.inline_blame_on"
        } else {
            "status.inline_blame_off"
        })
        .to_string();
    }

    /// Run a remote git command (push/pull/fetch) asynchronously, streaming its
    /// output to the bottom dock. Git state refreshes when it completes.
    fn git_remote_command(&mut self, cmd: &str) {
        if !self.require_git_repo() {
            return;
        }
        self.git_panel = None;
        self.run_command(cmd);
    }

    /// Open the branch chooser in checkout mode (see `open_branch_chooser_mode` for merge
    /// mode).
    fn open_branch_chooser(&mut self) {
        self.open_branch_chooser_mode(false);
    }

    /// Open the branch chooser; `merge` picks merge-into-current rather than
    /// checkout.
    fn open_branch_chooser_mode(&mut self, merge: bool) {
        if !self.require_git_repo() {
            return;
        }
        let branches = crate::git::local_branches(&self.root);
        if branches.is_empty() {
            self.status = t!("status.git_no_branches").into();
            return;
        }
        self.chooser.open_branch(BranchChooser {
            branches,
            selected: 0,
            merge,
            gutter: false,
        });
    }

    /// Handle a key in the branch chooser: Up/Down move (wrapping), Enter checks the branch
    /// out, Esc closes.
    pub(super) fn branch_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.branch_mut() {
                    let n = c.branches.len();
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.branch_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, c.branches.len());
                }
            }
            KeyCode::Enter => self.checkout_selected_branch(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the branch chooser: clicking a branch row checks it out.
    pub(super) fn branch_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.branch_mut()
            && idx < c.branches.len()
        {
            c.selected = idx;
            self.checkout_selected_branch();
        }
    }

    /// Apply the highlighted branch and close the chooser: merge it into the
    /// current branch (merge mode) or check it out.
    fn checkout_selected_branch(&mut self) {
        let Some(c) = self.chooser.take_branch() else {
            return;
        };
        let Some(branch) = c.branches.get(c.selected).cloned() else {
            return;
        };
        if c.gutter {
            self.set_gutter_base(&branch);
            return;
        }
        if c.merge {
            // Merge streams its output (and any conflicts) to the bottom dock;
            // git state and the tree refresh when it finishes.
            self.run_command(&format!("git merge {branch}"));
            return;
        }
        match crate::git::checkout(&self.root, &branch) {
            Ok(()) => {
                self.status = t!("status.git_switched", branch = branch).to_string();
                self.refresh_git();
                // Files on disk may now differ; refresh the explorer tree and
                // reload any open clean buffers so they reflect the new branch.
                self.explorer.rebuild();
                let n = self.reload_clean_buffers();
                if n > 0 {
                    self.messages
                        .info(t!("status.git_reloaded", count = n).to_string());
                }
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_checkout_failed", error = git_error_text(&e)).to_string()),
        }
    }
}

/// Rebuild `content` with `conflict` replaced by its `how` resolution,
/// returning the new text and the caret position (character offset) right
/// before the resolved block. Shared by `App::resolve_conflict` (the
/// cursor-based per-conflict actions) and `App::resolve_conflict_list_
/// selection` (T556, the Conflict overlay) — one implementation, not two
/// that could drift.
fn rebuild_with_resolution(
    content: &str,
    conflict: &crate::conflict_tool::Conflict,
    how: crate::conflict_tool::Resolution,
) -> (String, usize) {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let mut rebuilt = lines.get(..conflict.start).unwrap_or_default().concat();
    rebuilt.push_str(&conflict.resolved(how));
    rebuilt.push_str(
        &lines
            .get(conflict.end.min(lines.len())..)
            .unwrap_or_default()
            .concat(),
    );
    let caret: usize = lines
        .get(..conflict.start)
        .unwrap_or_default()
        .iter()
        .map(|l| l.chars().count())
        .sum();
    (rebuilt, caret)
}

/// The text to show for a failed git command: a translated install hint when
/// git isn't there at all (T673), otherwise git's own message.
pub(super) fn git_error_text(e: &crate::git::GitError) -> String {
    match e {
        crate::git::GitError::NotInstalled => t!("msg.git_not_installed").to_string(),
        other => other.to_string(),
    }
}

/// What [`App::git_show_diff`] compares the working file against (T657).
#[derive(Clone, Copy)]
enum DiffBase {
    /// The last commit.
    Head,
    /// The staged (index) version.
    Index,
}

impl App {
    /// The active buffer's text when it has unsaved edits, for blaming what the
    /// user sees rather than the copy on disk (T657).
    pub(super) fn active_unsaved_text(&self) -> Option<String> {
        self.editor
            .active_tab()
            .filter(|t| t.dirty && !t.is_image())
            .map(crate::editor::Tab::text)
    }

    /// `git.diff_head` / `git.diff_index`: diff the active file against HEAD or
    /// the index.
    fn git_diff_active(&mut self, base: DiffBase) {
        if !self.require_git_repo() {
            return;
        }
        let Some(rel) = self.active_path().and_then(|p| self.path_under_root(&p)) else {
            self.status = t!("status.blame_no_file").into();
            return;
        };
        self.git_show_diff(&rel.to_string_lossy().replace('\\', "/"), base);
    }

    /// Open the unified diff of root-relative `rel` against `base`: the open
    /// buffer's text (unsaved edits included) when the file is open, else the
    /// file on disk. A file that isn't in `base` diffs against nothing.
    fn git_show_diff(&mut self, rel: &str, base: DiffBase) {
        let abs = self.root.join(rel);
        let canon = crate::authority::current()
            .canonicalize(&abs)
            .unwrap_or_else(|_| abs.clone());
        let current = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(canon.as_path()))
            .map(crate::editor::Tab::text)
            .or_else(|| {
                crate::authority::current()
                    .read_to_string_guarded(&abs)
                    .ok()
            })
            .unwrap_or_default();
        let (old, label) = match base {
            DiffBase::Head => (crate::git::head_blob(&self.root, rel), "HEAD".to_string()),
            DiffBase::Index => (
                crate::git::index_blob(&self.root, rel),
                t!("ui.git_diff_staged").to_string(),
            ),
        };
        let lines = crate::diff_view::build(&old.unwrap_or_default(), &current);
        if lines.is_empty() {
            self.status = t!("status.diff_identical").to_string();
            return;
        }
        self.diff_view = Some(crate::app::DiffViewState {
            title: format!("{label} ↔ {rel}"),
            lines,
            scroll: 0,
        });
    }

    /// `d` in the Changes panel: ask before discarding the selected file's
    /// unstaged changes. An untracked file has nothing to restore, so it is
    /// refused rather than deleted.
    fn git_confirm_discard(&mut self) {
        let Some(idx) = self.git_panel.as_ref().map(|p| p.selected) else {
            return;
        };
        let rows = self.git_panel_rows();
        let Some(row) = rows.get(idx).copied() else {
            return;
        };
        if row.unstaged == Some(crate::git::Change::Untracked) {
            self.status = t!("status.git_discard_untracked").to_string();
            return;
        }
        let rel = row.path.clone();
        self.confirm = Some(Confirm {
            message: t!("confirm.git_discard", path = rel).to_string(),
            paths: vec![PathBuf::from(rel)],
            kind: ConfirmKind::GitDiscard,
        });
    }

    /// A key in a git confirm: `y` discards the file (T657) or stages
    /// everything and commits (smart commit); `n`/`Esc` cancels.
    pub(super) fn git_confirm_key(&mut self, kind: ConfirmKind, key: KeyEvent) {
        if matches!(
            kind,
            ConfirmKind::GitReviewDiscard
                | ConfirmKind::GitReviewDiscardAll
                | ConfirmKind::GitReviewDiscardLines
        ) {
            let yes = match key.code {
                KeyCode::Char('y' | 'Y') => true,
                KeyCode::Char('n' | 'N') | KeyCode::Esc => false,
                _ => return,
            };
            self.confirm = None;
            if kind == ConfirmKind::GitReviewDiscardAll {
                self.review_discard_all_answered(yes);
            } else if kind == ConfirmKind::GitReviewDiscardLines {
                self.review_discard_lines_answered(yes);
            } else {
                self.review_discard_answered(yes);
            }
            return;
        }
        if matches!(
            kind,
            ConfirmKind::GitStashDrop | ConfirmKind::GitWorktreeRemove
        ) {
            let yes = match key.code {
                KeyCode::Char('y' | 'Y') => true,
                KeyCode::Char('n' | 'N') | KeyCode::Esc => false,
                _ => return,
            };
            let Some(target) = self.confirm.take().and_then(|c| c.paths.into_iter().next()) else {
                return;
            };
            if kind == ConfirmKind::GitStashDrop {
                self.git_stash_drop_answered(&target, yes);
            } else {
                self.git_worktree_remove_answered(&target, yes);
            }
            return;
        }
        match (key.code, kind) {
            (KeyCode::Char('y' | 'Y'), ConfirmKind::GitDiscard) => {
                if let Some(rel) = self.confirm.take().and_then(|c| c.paths.into_iter().next()) {
                    self.git_discard_confirmed(&rel);
                }
            }
            (KeyCode::Char('y' | 'Y'), _) => {
                self.confirm = None;
                self.git_stage_all_then_commit();
            }
            (KeyCode::Char('n' | 'N') | KeyCode::Esc, ConfirmKind::GitDiscard) => {
                self.confirm = None;
            }
            (KeyCode::Char('n' | 'N') | KeyCode::Esc, _) => {
                self.confirm = None;
                self.status = t!("status.git_nothing_staged").into();
            }
            _ => {}
        }
    }

    /// The confirmed discard: restore the file from the index and reload its
    /// buffer if one is open and clean.
    fn git_discard_confirmed(&mut self, rel: &Path) {
        let rel = rel.to_string_lossy().replace('\\', "/");
        match crate::git::discard(&self.root, &rel) {
            Ok(()) => {
                self.status = t!("status.git_discarded", path = rel).to_string();
                self.reload_clean_buffers();
                self.refresh_git();
                self.refresh_git_gutter();
                self.clamp_git_selection();
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.git_failed_reason", error = git_error_text(&e)).to_string());
            }
        }
    }
}

#[cfg(test)]
mod cov_r3;
#[cfg(test)]
mod cov_r4;
#[cfg(test)]
mod scope_tests;
#[cfg(test)]
pub(super) mod tests;

#[cfg(test)]
mod k4_git_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use ratatui::layout::Rect;
    use vix_input::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    #[test]
    fn k4_git_image_empty_and_error_edges() {
        let dir = temp("k4-git-edges");
        let mut app = app_at(&dir);

        // Non-repo guards: open_git_panel_scoped, git_status_scoped, git_log_subproject
        app.open_git_panel_scoped(crate::git::PathScope::Repository);
        app.git_status_scoped(&crate::git::PathScope::Repository);
        // Set up a subproject directory with Cargo.toml so git_subproject_scope returns Some
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).expect("mkdir sub");
        std::fs::write(sub.join("Cargo.toml"), "[package]\nname = \"s\"\n").expect("write");
        let f = sub.join("lib.rs");
        std::fs::write(&f, "fn f() {}\n").expect("write");
        app.open_path(&f, false);
        app.git_log_subproject();

        // apply_hunk_index error path in non-git directory
        app.status.clear();
        app.apply_hunk_index(
            "lib.rs",
            "x\n",
            "status.hunk_staged",
            "status.stage_hunk_failed",
        );
        // Not a repository: the failure is reported, not a staged hunk.
        assert_ne!(app.status, "");
        assert_ne!(app.status, t!("status.hunk_staged").to_string());

        // open_selected_commit_diff when LogPanel is empty
        app.git_log = Some(crate::git::LogPanel::new(
            Vec::new(),
            crate::git::LogScope::Repo,
        ));
        app.open_selected_commit_diff();

        // conflict_list_mouse with panel closed and with out-of-bounds row
        app.layout.conflict_list = Rect::new(0, 0, 40, 20);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 15,
            modifiers: KeyModifiers::NONE,
        };
        app.conflict_list = None;
        app.conflict_list_mouse(click);
        app.conflict_list = Some(crate::conflict_tool::List::new(Vec::new()));
        app.conflict_list_mouse(click);

        // resolve_conflict_list_selection & apply_rebuilt_buffer with no active tab
        app.editor.tabs.clear();
        app.resolve_conflict_list_selection(crate::conflict_tool::Resolution::Ours);
        app.apply_rebuilt_buffer("x", 0, "status.hunk_reverted");

        // refresh_git_gutter & git_diff_active on an image tab
        #[cfg(feature = "image")]
        {
            let picker = crate::app::ImagePicker::halfblocks();
            let proto = picker.new_resize_protocol(image::DynamicImage::new_rgb8(4, 4));
            app.editor.open_image(&dir.join("pic.png"), proto);
            app.flags.insert(AppFlags::GIT_REPO);
            app.refresh_git_gutter();
            app.git_diff_active(DiffBase::Head);
            app.flags.remove(AppFlags::GIT_REPO);
        }

        // refresh_git_panel with scoped path and a pending git_refresh_job
        app.git_panel_scope = crate::git::PathScope::dir("sub");
        app.start_git_refresh();
        app.git_panel = Some(GitPanel { selected: 0 });
        app.refresh_git_panel();
    }

    #[test]
    fn l1_git_hunk_ai_and_scoped_edges() {
        let dir = temp("l1-git-edges");
        let mut app = app_at(&dir);
        app.flags.insert(AppFlags::GIT_REPO);

        // active_hunks on an image tab (L367) + diff_goto with no hunks (L413)
        #[cfg(feature = "image")]
        {
            let picker = crate::app::ImagePicker::halfblocks();
            let proto = picker.new_resize_protocol(image::DynamicImage::new_rgb8(4, 4));
            app.editor.open_image(&dir.join("pic.png"), proto);
            app.diff_goto(true);
        }

        // revert_hunk with no active tab (L432)
        app.editor.tabs.clear();
        app.revert_hunk();

        // stage_hunk on a file with no git index blob -> falls back to git_head_cache (L702)
        let f = dir.join("tracked.rs");
        std::fs::write(&f, "new line\n").expect("write");
        app.open_path(&f, false);
        let canon = app.active_path().expect("active path");
        app.git_head_cache.insert(canon, "old line\n".into());
        app.stage_hunk();

        // git_panel_mouse clicking a row while git_panel is None (L959)
        app.git_status.push(crate::git::FileStatus {
            path: "tracked.rs".into(),
            staged: Some(crate::git::Change::Modified),
            unstaged: None,
        });
        app.git_panel = None;
        app.layout.git_panel = Rect::new(0, 0, 40, 10);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        };
        app.git_panel_mouse(click);

        // git_generate_commit_message with staged entry in non-git dir -> staged_diff None (L1078-1079)
        #[cfg(feature = "ai")]
        {
            app.git_generate_commit_message();
            assert_eq!(app.status, t!("status.ai_no_input").to_string());
        }

        // git_status_scoped with PathScope::Repository -> pathspec() None (L1407-1408)
        app.git_status_scoped(&crate::git::PathScope::Repository);
        app.cancel_command();

        // git_log_subproject when active file is at workspace root (pathspec None -> L1424)
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"r\"\n").expect("write");
        app.open_path(&f, false);
        app.git_log_subproject();
        app.cancel_command();

        let _ = std::fs::remove_dir_all(&dir);
    }
}

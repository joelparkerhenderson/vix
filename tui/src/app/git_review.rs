//! Branch review (T665): **Git → Review Range…** opens a revision range (a
//! branch comparison, a commit, a stash) as one read-only multi-file diff
//! buffer. Line comments are saved per repository in
//! `.vix/review/<range>.json` and can be exported as Markdown. The model, the
//! rendering and the export live in `vix-review`; the diff comes from
//! `vix-git`; this file only wires them to the editor. Stage and discard act
//! on the hunk under the cursor by handing its patch to `git apply` (T665
//! follow-up); the stash chooser opens a stash here with `r`.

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

use crate::geo::Geo;
use std::path::PathBuf;

use vix_review::{
    BoundReview, LineMode, LineSelection, Rendered, SelectError, Side, SideBySide, Target,
};

use super::git::git_error_text;
use super::{App, Confirm, ConfirmKind, Prompt, PromptKind};

/// What one pane needs to draw the two-pane review: the layout and the
/// state of the tab the pane shows.
#[derive(Debug, Clone, Copy)]
pub struct PaneView<'a> {
    /// The review laid out for the two-pane view.
    pub panes: &'a SideBySide,
    /// Whether long lines wrap (the tab's soft wrap).
    pub wrap: bool,
    /// The tab's cursor row in the inline buffer.
    pub cursor: usize,
    /// The tab's first visible row in the inline buffer.
    pub top: usize,
}

/// The review shown in the editor, if any.
pub struct ReviewState {
    /// The range, its diff, the revision it was taken at, and its comments
    /// with what binds each to the revision it was written against (T820).
    pub review: BoundReview,
    /// The buffer as last rendered, mapping each row to what it shows.
    pub rendered: Rendered,
    /// The path the review tab carries (a title, not a file).
    pub tab_path: PathBuf,
    /// The diff line a comment prompt is open for: file index, side, line.
    pub pending: Option<(usize, Side, usize)>,
    /// The existing comment (by index) a comment prompt is editing, when it
    /// was opened on a comment row; outdated comments are edited this way.
    pub pending_comment: Option<usize>,
    /// The hunk a discard confirmation is open for: file index, hunk index.
    pub pending_hunk: Option<(usize, usize)>,
    /// The changed lines a line-level discard confirmation is open for.
    pub pending_lines: Option<LineSelection>,
    /// Whether the two-pane (side-by-side) view is wanted. It is drawn only
    /// when the editor is wide enough ([`vix_review::MIN_SIDE_BY_SIDE_WIDTH`]);
    /// otherwise the inline buffer shows.
    pub side_by_side: bool,
    /// The review laid out for the two-pane view, rebuilt with `rendered`.
    pub panes: SideBySide,
}

impl App {
    /// Dispatch a `git.review*` action. `true` when `action` is one.
    pub(super) fn run_git_review_action(&mut self, action: &str) -> bool {
        match action {
            "git.review" => self.begin_review(),
            "git.review_comment" => self.begin_review_comment(),
            "git.review_export" => self.export_review(),
            "git.review_next" => self.review_goto_hunk(true),
            "git.review_prev" => self.review_goto_hunk(false),
            "git.review_stage_hunk" => self.review_stage_hunk(),
            "git.review_stage_all" => self.review_stage_all(),
            "git.review_stage_lines" => self.review_stage_lines(),
            "git.review_discard_lines" => self.begin_review_discard_lines(),
            "git.review_discard_hunk" => self.begin_review_discard_hunk(),
            "git.review_discard_all" => self.begin_review_discard_all(),
            "git.review_toggle_view" => self.review_toggle_view(),
            _ => return false,
        }
        true
    }

    /// Ask for the range to review.
    fn begin_review(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        self.prompt = Some(Prompt::new(
            PromptKind::GitReview,
            t!("prompt.git_review").to_string(),
        ));
    }

    /// `PromptKind::GitReview`'s accept handler: diff `range` and open it.
    pub(super) fn open_review(&mut self, range: &str) {
        if range.is_empty() || !self.require_git_repo() {
            return;
        }
        let Some(diff) = crate::git::review_diff(&self.root, range) else {
            self.messages
                .error(t!("msg.git_review_failed", range = range).to_string());
            return;
        };
        let revision = crate::git::review_revision(&self.root, range);
        self.open_review_at(range, &diff, revision.as_deref());
    }

    /// Open `diff` (the unified diff of `range`) as a review tab, loading any
    /// comments already saved for the range. No revision is recorded; see
    /// [`Self::open_review_at`].
    pub fn open_review_from_diff(&mut self, range: &str, diff: &str) {
        self.open_review_at(range, diff, None);
    }

    /// Open `diff`, the unified diff of `range` taken at `revision` (what
    /// `vix_git::review_revision` says the range is), as a review tab. Saved
    /// comments are loaded and placed in this diff: one written at another
    /// revision follows its code, or is listed as outdated (T820).
    pub fn open_review_at(&mut self, range: &str, diff: &str, revision: Option<&str>) {
        let mut review = BoundReview::new(range, diff, revision);
        if review.files.is_empty() {
            self.status = t!("status.git_review_empty", range = range).to_string();
            return;
        }
        let auth = crate::authority::current();
        // The hashed file first; else an older lossy-named file, which
        // `load_json` accepts only when its stored range is this one.
        let loaded = auth
            .read_to_string_guarded(&self.review_file(range, "json"))
            .is_ok_and(|json| review.load_json(&json));
        if !loaded {
            let legacy = self
                .root
                .join(".vix")
                .join("review")
                .join(format!("{}.json", vix_review::legacy_store_name(range)));
            if let Ok(json) = auth.read_to_string_guarded(&legacy) {
                review.load_json(&json);
            }
        }
        let tab_path = PathBuf::from(format!("review {range}"));
        let rendered = review.render();
        let panes = review.side_by_side();
        let side_by_side = self.settings.review_view == "side_by_side";
        self.status = review_status(&review);
        self.open_readonly_text_tab(&tab_path.to_string_lossy(), &rendered.text);
        self.review = Some(ReviewState {
            review,
            rendered,
            tab_path,
            pending: None,
            pending_comment: None,
            pending_hunk: None,
            pending_lines: None,
            side_by_side,
            panes,
        });
    }

    /// `.vix/review/<range>.<ext>` under the workspace root.
    fn review_file(&self, range: &str, ext: &str) -> PathBuf {
        self.root
            .join(".vix")
            .join("review")
            .join(format!("{}.{ext}", vix_review::store_name(range)))
    }

    /// The review state when the active tab is its tab.
    fn active_review(&self) -> Option<&ReviewState> {
        let state = self.review.as_ref()?;
        (self.active_path().as_ref() == Some(&state.tab_path)).then_some(state)
    }

    /// Mutable review state when the active tab is its tab.
    fn active_review_mut(&mut self) -> Option<&mut ReviewState> {
        let active = self.editor.active_tab()?.path.as_ref()?;
        let state = self.review.as_mut()?;
        (active == &state.tab_path).then_some(state)
    }

    /// **Git → Comment on Review Line…**: prompt for the comment on the diff
    /// line (or its existing comment row) under the cursor.
    fn begin_review_comment(&mut self) {
        let row = self.editor.cursor_line();
        let Some(state) = self.active_review_mut() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        // On a comment row (or an outdated comment's excerpt): edit that
        // comment by its index.
        if let Some(Target::Comment(i)) = state.rendered.targets.get(row)
            && let Some(c) = state.review.comments.get(*i)
        {
            let existing = c.text.clone();
            state.pending = None;
            state.pending_comment = Some(*i);
            self.prompt = Some(
                Prompt::new(
                    PromptKind::GitReviewComment,
                    t!("prompt.git_review_comment").to_string(),
                )
                .with_input(existing),
            );
            return;
        }
        let target = match state.rendered.targets.get(row) {
            Some(Target::Line { file, side, line }) => Some((*file, *side, *line)),
            _ => None,
        };
        let Some((file, side, line)) = target else {
            self.status = t!("status.git_review_no_line").to_string();
            return;
        };
        let existing = state
            .review
            .files
            .get(file)
            .and_then(|f| state.review.comment_text(&f.path, side, line))
            .unwrap_or_default()
            .to_string();
        state.pending = Some((file, side, line));
        state.pending_comment = None;
        self.prompt = Some(
            Prompt::new(
                PromptKind::GitReviewComment,
                t!("prompt.git_review_comment").to_string(),
            )
            .with_input(existing),
        );
    }

    /// `PromptKind::GitReviewComment`'s accept handler: store (or, when
    /// empty, remove) the comment, save the file, and redraw the review.
    pub(super) fn accept_review_comment(&mut self, text: &str) {
        let Some(state) = self.review.as_mut() else {
            return;
        };
        if let Some(index) = state.pending_comment.take() {
            state.review.edit_comment(index, text);
        } else {
            let Some((file, side, line)) = state.pending.take() else {
                return;
            };
            let Some(path) = state.review.files.get(file).map(|f| f.path.clone()) else {
                return;
            };
            state.review.set_comment(&path, side, line, text);
        }
        let range = state.review.range.clone();
        let status = review_status(&state.review);
        self.save_review_comments(&range);
        self.redraw_review();
        // The count of comments changed: the status line said the old one.
        self.status = status;
    }

    /// Write the comments of the open review to `.vix/review/<range>.json`.
    fn save_review_comments(&mut self, range: &str) {
        let Some(json) = self.review.as_ref().map(|s| s.review.to_json()) else {
            return;
        };
        if let Err(e) = self.write_review_file(range, "json", &json) {
            self.messages
                .error(t!("msg.git_review_save_failed", error = e).to_string());
        }
    }

    /// Write `contents` to `.vix/review/<range>.<ext>`, creating the folder.
    fn write_review_file(&self, range: &str, ext: &str, contents: &str) -> std::io::Result<()> {
        let path = self.review_file(range, ext);
        let auth = crate::authority::current();
        if let Some(dir) = path.parent() {
            auth.create_dir_all(dir)?;
        }
        auth.write(&path, contents.as_bytes())
    }

    /// Re-render the review into its tab, keeping the cursor row.
    fn redraw_review(&mut self) {
        let row = self.editor.cursor_line();
        let Some(state) = self.review.as_mut() else {
            return;
        };
        state.rendered = state.review.render();
        state.panes = state.review.side_by_side();
        let (title, text) = (
            state.tab_path.to_string_lossy().into_owned(),
            state.rendered.text.clone(),
        );
        self.editor.close_active();
        self.open_readonly_text_tab(&title, &text);
        self.editor.goto(row.plus(1), None, self.layout.editor);
    }

    /// **Git → Export Review Comments**: write `.vix/review/<range>.md` and
    /// `.json` for the open review.
    fn export_review(&mut self) {
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        let range = state.review.range.clone();
        let count = state.review.comments.len();
        let (md, json) = (state.review.to_markdown(), state.review.to_json());
        let result = self
            .write_review_file(&range, "md", &md)
            .and_then(|()| self.write_review_file(&range, "json", &json));
        match result {
            Ok(()) => {
                self.status = t!(
                    "status.git_review_exported",
                    count = count,
                    path = self.review_file(&range, "md").display().to_string()
                )
                .to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_save_failed", error = e).to_string()),
        }
    }

    /// **Git → Next/Previous Review Hunk**: move to the next or previous hunk
    /// header of the review buffer, wrapping around.
    fn review_goto_hunk(&mut self, forward: bool) {
        let row = self.editor.cursor_line();
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        let target = if forward {
            state.rendered.next_hunk(row)
        } else {
            state.rendered.prev_hunk(row)
        };
        if let Some(r) = target {
            self.editor.goto(r.plus(1), None, self.layout.editor);
        }
    }

    /// The hunk under the cursor of the active review: `(file, hunk, file_name,
    /// diff_text)`. Says why in the status line when there is none.
    fn review_hunk_under_cursor(&mut self) -> Option<(usize, usize, String, String)> {
        let row = self.editor.cursor_line();
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return None;
        };
        let Some((file, hunk)) = state.rendered.hunk_at(row) else {
            self.status = t!("status.git_review_no_hunk").to_string();
            return None;
        };
        let diff_text = state.review.hunk_patch(file, hunk)?;
        let file_name = state.review.files.get(file)?.path.clone();
        Some((file, hunk, file_name, diff_text))
    }

    /// **Git → Stage Review Hunk**: stage the hunk under the cursor.
    fn review_stage_hunk(&mut self) {
        let Some((_, _, file_name, diff_text)) = self.review_hunk_under_cursor() else {
            return;
        };
        match crate::git::apply_patch(&self.root, &diff_text, crate::git::ApplyTarget::Index) {
            Ok(()) => {
                self.status = t!("status.git_review_staged", path = file_name).to_string();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_apply_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// **Git → Stage All Review Hunks**: stage every text hunk of the open
    /// review at once (for a stash, the whole stash).
    fn review_stage_all(&mut self) {
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        let range = state.review.range.clone();
        let Some(diff_text) = state.review.full_patch() else {
            self.status = t!("status.git_review_no_hunk").to_string();
            return;
        };
        match crate::git::apply_patch(&self.root, &diff_text, crate::git::ApplyTarget::Index) {
            Ok(()) => {
                self.status = t!("status.git_review_staged_all", range = range).to_string();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_apply_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// After a stage or discard, diff the range again and redraw the review
    /// with the new diff, keeping its comments. When git cannot diff the range
    /// any more the buffer is left as it was.
    fn rediff_review(&mut self) {
        let Some(s) = self.review.as_mut() else {
            return;
        };
        let Some(diff) = crate::git::review_diff(&self.root, &s.review.range) else {
            return;
        };
        let revision = crate::git::review_revision(&self.root, &s.review.range);
        s.review.replace_diff(&diff, revision.as_deref());
        self.redraw_review();
    }

    /// **Git → Discard Review Hunk…**: ask before undoing the hunk under the
    /// cursor in the working tree.
    fn begin_review_discard_hunk(&mut self) {
        let Some((file, hunk, file_name, _)) = self.review_hunk_under_cursor() else {
            return;
        };
        if let Some(s) = self.review.as_mut() {
            s.pending_hunk = Some((file, hunk));
        }
        self.confirm = Some(Confirm {
            message: t!("confirm.git_review_discard", path = file_name.as_str()).to_string(),
            paths: vec![PathBuf::from(file_name)],
            kind: ConfirmKind::GitReviewDiscard,
        });
    }

    /// The answer to [`ConfirmKind::GitReviewDiscard`]: undo the pending hunk
    /// on yes (git refuses when it no longer applies).
    pub(super) fn review_discard_answered(&mut self, yes: bool) {
        let pending = self.review.as_mut().and_then(|s| s.pending_hunk.take());
        let (true, Some((file, hunk))) = (yes, pending) else {
            return;
        };
        let Some((diff_text, file_name)) = self.review.as_ref().and_then(|s| {
            Some((
                s.review.hunk_patch(file, hunk)?,
                s.review.files.get(file)?.path.clone(),
            ))
        }) else {
            return;
        };
        match crate::git::apply_patch(
            &self.root,
            &diff_text,
            crate::git::ApplyTarget::RevertWorktree,
        ) {
            Ok(()) => {
                self.status = t!("status.git_review_discarded", path = file_name).to_string();
                self.reload_clean_buffers();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_apply_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// The changed lines the user means in the active review: those in the
    /// visual selection, or else the one under the cursor. Says why in the
    /// status line when there are none.
    fn review_line_selection(&mut self) -> Option<LineSelection> {
        let cursor = self.editor.cursor_line();
        let span = self.editor.active_tab().and_then(|t| {
            let (start, end) = t.editor.selection_span()?;
            let code = t.editor.code_ref();
            Some((code.char_to_line(start), code.char_to_line(end.minus(1))))
        });
        let (first, last) = span.unwrap_or((cursor, cursor));
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return None;
        };
        match state.review.select_rows(&state.rendered, first, last) {
            Ok(sel) => Some(sel),
            Err(e) => {
                self.status = review_select_error(e);
                None
            }
        }
    }

    /// **Git → Stage Review Lines**: stage only the changed lines in the
    /// selection (or under the cursor) through a reduced one-hunk patch.
    fn review_stage_lines(&mut self) {
        let Some(sel) = self.review_line_selection() else {
            return;
        };
        let Some((reduced, file)) = self.review_lines_patch(&sel, LineMode::Stage) else {
            return;
        };
        match crate::git::apply_patch(&self.root, &reduced, crate::git::ApplyTarget::Index) {
            Ok(()) => {
                self.status = t!(
                    "status.git_review_staged_lines",
                    count = sel.lines.len(),
                    path = file
                )
                .to_string();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_apply_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// The reduced patch for `sel` and its file's path; the reason in the
    /// status line when the lines cannot be expressed as one.
    fn review_lines_patch(
        &mut self,
        sel: &LineSelection,
        mode: LineMode,
    ) -> Option<(String, String)> {
        let state = self.review.as_ref()?;
        match state.review.lines_patch(sel, mode) {
            Ok(patch) => Some((patch, state.review.files.get(sel.file)?.path.clone())),
            Err(e) => {
                self.status = review_select_error(e);
                None
            }
        }
    }

    /// **Git → Discard Review Lines…**: ask before undoing only the changed
    /// lines in the selection (or under the cursor) in the working tree.
    fn begin_review_discard_lines(&mut self) {
        let Some(sel) = self.review_line_selection() else {
            return;
        };
        // Build the patch now so an inexpressible selection is refused before
        // anything is asked.
        let Some((_, path)) = self.review_lines_patch(&sel, LineMode::Discard) else {
            return;
        };
        let count = sel.lines.len();
        if let Some(s) = self.review.as_mut() {
            s.pending_lines = Some(sel);
        }
        self.confirm = Some(Confirm {
            message: t!(
                "confirm.git_review_discard_lines",
                count = count,
                path = path.as_str()
            )
            .to_string(),
            paths: vec![PathBuf::from(path)],
            kind: ConfirmKind::GitReviewDiscardLines,
        });
    }

    /// The answer to [`ConfirmKind::GitReviewDiscardLines`]: on yes, reverse
    /// the reduced patch in the working tree (git refuses when it no longer
    /// applies, and its reason is shown).
    pub(super) fn review_discard_lines_answered(&mut self, yes: bool) {
        let pending = self.review.as_mut().and_then(|s| s.pending_lines.take());
        let (true, Some(sel)) = (yes, pending) else {
            return;
        };
        let Some((reduced, file)) = self.review_lines_patch(&sel, LineMode::Discard) else {
            return;
        };
        match crate::git::apply_patch(
            &self.root,
            &reduced,
            crate::git::ApplyTarget::RevertWorktree,
        ) {
            Ok(()) => {
                self.status = t!(
                    "status.git_review_discarded_lines",
                    count = sel.lines.len(),
                    path = file
                )
                .to_string();
                self.reload_clean_buffers();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_review_apply_failed", error = git_error_text(&e)).to_string()),
        }
    }

    /// **Git → Discard All Review Hunks…**: ask, naming how many hunks and
    /// files, before undoing every text hunk of the open review.
    fn begin_review_discard_all(&mut self) {
        let Some(state) = self.active_review() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        let (hunks, files) = state.review.patch_counts();
        if hunks == 0 {
            self.status = t!("status.git_review_no_hunk").to_string();
            return;
        }
        self.confirm = Some(Confirm {
            message: t!(
                "confirm.git_review_discard_all",
                hunks = hunks,
                files = files
            )
            .to_string(),
            paths: Vec::new(),
            kind: ConfirmKind::GitReviewDiscardAll,
        });
    }

    /// The answer to [`ConfirmKind::GitReviewDiscardAll`]: on yes, reverse the
    /// whole review patch in one `git apply`, which is all or nothing, so a
    /// hunk that no longer fits leaves the working tree untouched and git's
    /// reason is reported.
    pub(super) fn review_discard_all_answered(&mut self, yes: bool) {
        if !yes {
            return;
        }
        let Some((patch, range, counts)) = self.review.as_ref().and_then(|s| {
            Some((
                s.review.full_patch()?,
                s.review.range.clone(),
                s.review.patch_counts(),
            ))
        }) else {
            return;
        };
        match crate::git::apply_patch(&self.root, &patch, crate::git::ApplyTarget::RevertWorktree) {
            Ok(()) => {
                self.status = t!(
                    "status.git_review_discarded_all",
                    hunks = counts.0,
                    files = counts.1,
                    range = range
                )
                .to_string();
                self.reload_clean_buffers();
                self.refresh_git();
                self.refresh_git_gutter();
                self.rediff_review();
            }
            Err(e) => self.messages.error(
                t!(
                    "msg.git_review_discard_all_failed",
                    error = git_error_text(&e)
                )
                .to_string(),
            ),
        }
    }

    /// **Git → Review Two-Pane View** (and `v` in the review): switch the
    /// open review between the inline buffer and the side-by-side view.
    fn review_toggle_view(&mut self) {
        let Some(state) = self.active_review_mut() else {
            self.status = t!("status.git_review_none").to_string();
            return;
        };
        state.side_by_side = !state.side_by_side;
        self.status = if state.side_by_side {
            t!("status.git_review_view_side_by_side")
        } else {
            t!("status.git_review_view_inline")
        }
        .to_string();
    }

    /// `v` in the review tab toggles the view. `true` when the key was taken.
    pub(super) fn review_view_key(&mut self, key: vix_input::KeyEvent) -> bool {
        use vix_input::{KeyCode, KeyModifiers};
        if key.code != KeyCode::Char('v')
            || !key.modifiers.difference(KeyModifiers::SHIFT).is_empty()
            || self.active_review().is_none()
        {
            return false;
        }
        self.review_toggle_view();
        true
    }

    /// A mouse event over the editor while the two-pane view is drawn (T665):
    /// a left click puts the cursor on the inline row of the clicked cell
    /// (left half is the old line, right half the new one), the wheel scrolls
    /// the rows by one, dragging the cursor along when it would leave the
    /// view. `true` when the event was taken; the inline buffer (and any other
    /// tab) is left to the ordinary editor handling.
    pub(super) fn review_mouse(&mut self, mouse: vix_input::MouseEvent) -> bool {
        use vix_input::{MouseButton, MouseEventKind};
        let area = self.layout.editor;
        let Some(state) = self.active_review() else {
            return false;
        };
        if !state.side_by_side || area.width < vix_review::MIN_SIDE_BY_SIDE_WIDTH {
            return false;
        }
        let panes = &state.panes;
        let (width, height) = (usize::from(area.width), usize::from(area.height));
        let wrap = self.review_wrap();
        let rh = |i: usize| panes.row_height(i, width, wrap);
        let (top, cursor) = (self.editor.top_visible_line(), self.editor.cursor_line());
        let first = panes.view_start(top, cursor, height, rh);
        // The target: a cursor inline row and the inline top to scroll to.
        let (new_cursor, new_top) = match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let inside = mouse.column >= area.x
                    && mouse.column < area.x.plus(area.width)
                    && mouse.row >= area.y
                    && mouse.row < area.y.plus(area.height);
                if !inside {
                    return true;
                }
                // A click on a wrapped continuation line is on its row.
                let Some((index, _)) =
                    panes.row_at(first, usize::from(mouse.row.minus(area.y)), rh)
                else {
                    return true;
                };
                let (left, _) = vix_review::SideBySide::halves(width);
                let half = if usize::from(mouse.column.minus(area.x)) < left {
                    vix_review::Half::Left
                } else {
                    vix_review::Half::Right
                };
                let Some(line) = panes.inline_at(index, half) else {
                    return true;
                };
                (line, top)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let last_first = panes.last_first(height, rh);
                let moved = if matches!(mouse.kind, MouseEventKind::ScrollUp) {
                    first.minus(1)
                } else {
                    first.plus(1).min(last_first)
                };
                // Keep the cursor's row inside the new view.
                let selected = panes.row_for_inline(cursor);
                let (mut used, mut visible_last) = (0, moved);
                for i in moved..panes.rows.len() {
                    used = used.plus(rh(i).max(1));
                    if used > height && i > moved {
                        break;
                    }
                    visible_last = i;
                }
                let clamped = selected.clamp(moved, visible_last);
                let line = if clamped == selected {
                    cursor
                } else {
                    panes
                        .inline_at(clamped, vix_review::Half::Right)
                        .unwrap_or(cursor)
                };
                (line, panes.top_for_row(moved))
            }
            // Drags and releases would select text in the hidden buffer.
            _ => return true,
        };
        if let Some(t) = self.editor.active_tab_mut() {
            let off = t.editor.code_ref().offset(new_cursor, 0);
            t.editor.set_cursor(off);
            t.editor.set_offset_y(new_top);
        }
        self.focus = super::Focus::Editor;
        true
    }

    /// Whether the two-pane review wraps long lines: the editor's soft wrap
    /// (View → Soft Wrap) on the review tab.
    #[must_use]
    pub fn review_wrap(&self) -> bool {
        self.editor
            .active_tab()
            .is_some_and(|t| t.editor.soft_wrap_enabled())
    }

    /// The review state when tab `tab_index` (not necessarily the active one:
    /// split panes show other tabs too) is the review's tab.
    fn review_for_tab(&self, tab_index: usize) -> Option<&ReviewState> {
        let state = self.review.as_ref()?;
        let tab = self.editor.tabs.get(tab_index)?;
        (tab.path.as_ref() == Some(&state.tab_path)).then_some(state)
    }

    /// The two-pane layout to draw for tab `tab_index` into a text area
    /// `width` columns wide, with that tab's wrap flag, cursor row and top
    /// row, or `None` when the inline buffer shows instead: the view is off,
    /// `width` is under [`vix_review::MIN_SIDE_BY_SIDE_WIDTH`], or the tab is
    /// not the review. Each split pane asks for itself, so a pane too narrow
    /// for two columns shows the inline buffer while a wide one beside it
    /// shows the pairs, and a pane that is not focused is drawn from its own
    /// tab's cursor and scroll position.
    #[must_use]
    pub fn review_panes_for(&self, tab_index: usize, width: u16) -> Option<PaneView<'_>> {
        let state = self.review_for_tab(tab_index)?;
        if !state.side_by_side || width < vix_review::MIN_SIDE_BY_SIDE_WIDTH {
            return None;
        }
        let editor = &self.editor.tabs.get(tab_index)?.editor;
        Some(PaneView {
            panes: &state.panes,
            wrap: editor.soft_wrap_enabled(),
            cursor: editor.cursor_line(),
            top: editor.top_line(),
        })
    }
}

/// The status-line text for a selection that cannot become a line patch.
/// The status line for an open review: its range, files and comments, and
/// how many comments are outdated when any are.
fn review_status(review: &BoundReview) -> String {
    let outdated = review.outdated_count();
    if outdated == 0 {
        t!(
            "status.git_review_opened",
            range = review.range.as_str(),
            files = review.files.len(),
            comments = review.comments.len()
        )
    } else {
        t!(
            "status.git_review_opened_outdated",
            range = review.range.as_str(),
            files = review.files.len(),
            comments = review.comments.len(),
            outdated = outdated
        )
    }
    .to_string()
}

fn review_select_error(e: SelectError) -> String {
    match e {
        SelectError::NoLines => t!("status.git_review_no_lines"),
        SelectError::SpansHunks => t!("status.git_review_lines_span"),
        SelectError::NoNewline => t!("status.git_review_lines_newline"),
        _ => t!("status.git_review_no_hunk"),
    }
    .to_string()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod k4_git_review_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use vix_review::Review;

    const SAMPLE_DIFF: &str = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,3 @@
 keep
-old
+new1
+new2
";

    #[test]
    fn k4_git_review_none_and_apply_error_paths() {
        let dir = temp("k4-git-review");
        let mut app = app_at(&dir);

        // Handlers when self.review is None
        app.accept_review_comment("hi");
        app.save_review_comments("HEAD~1..HEAD");
        app.redraw_review();
        app.rediff_review();

        // Legacy comment file load path
        let legacy_dir = dir.join(".vix").join("review");
        std::fs::create_dir_all(&legacy_dir).expect("mkdir review");
        let range = "main..feat";
        let legacy = legacy_dir.join(format!("{}.json", vix_review::legacy_store_name(range)));
        let mut tmp_rev = Review::new(range, SAMPLE_DIFF);
        tmp_rev.set_comment("a.txt", Side::New, 2, "new1", "note");
        std::fs::write(&legacy, tmp_rev.to_json()).expect("write legacy json");

        app.open_review_from_diff(range, SAMPLE_DIFF);
        assert_eq!(
            app.review.as_ref().expect("review").review.comments.len(),
            1
        );

        // accept_review_comment with out-of-bounds file index
        app.review.as_mut().expect("review").pending = Some((99, Side::New, 1));
        app.accept_review_comment("oops");

        // review_discard_answered with out-of-bounds pending_hunk
        app.review.as_mut().expect("review").pending_hunk = Some((99, 99));
        app.review_discard_answered(true);

        // review_discard_lines_answered with out-of-bounds file/hunk -> review_lines_patch None (L554)
        app.review.as_mut().expect("review").pending_lines = Some(LineSelection {
            file: 99,
            hunk: 99,
            lines: Vec::new(),
        });
        app.review_discard_lines_answered(true);

        // Position cursor on an added line (`+new1`) so stage_hunk / stage_all / stage_lines
        // build valid patches and hit the git apply Err path in a non-git dir.
        let added_row = app
            .review
            .as_ref()
            .expect("review")
            .rendered
            .targets
            .iter()
            .position(|t| {
                matches!(
                    t,
                    Target::Line {
                        side: Side::New,
                        line: 2,
                        ..
                    }
                )
            })
            .expect("added row");
        app.editor.goto(added_row + 1, None, app.layout.editor);
        let before = app.messages.items.len();
        app.review_stage_hunk();
        app.review_stage_all();
        app.review_stage_lines();
        // Not a repository: each stage attempt's git error is reported.
        assert!(app.messages.items.len() > before);

        // review_goto_hunk when review has no hunks at all
        app.review
            .as_mut()
            .expect("review")
            .rendered
            .targets
            .clear();
        app.review_goto_hunk(true);

        // begin_review_discard_lines on a no-newline hunk hits review_lines_patch None (L527).
        let no_nl_diff = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-old
\\ No newline at end of file
+new
\\ No newline at end of file
";
        app.open_review_from_diff(range, no_nl_diff);
        // Selecting only the removed line while the added line carries `\ No newline`
        // forces the unselected added line to become context -> SelectError::NoNewline.
        let old_row = app
            .review
            .as_ref()
            .expect("review")
            .rendered
            .targets
            .iter()
            .position(|t| {
                matches!(
                    t,
                    Target::Line {
                        side: Side::Old,
                        ..
                    }
                )
            })
            .expect("old row");
        app.editor.goto(old_row + 1, None, app.layout.editor);
        app.begin_review_discard_lines();
        assert!(app.confirm.is_none());
    }
}

//! Multi-file workspace edits (T819, `crates/vix-lsp/spec` § Workspace edits):
//! apply one and report the real outcome (which files changed, which were
//! skipped and why), keep a previewed code action's edit pending behind its
//! diff so Enter applies exactly what was reviewed and Esc cancels it, answer a
//! server's `workspace/applyEdit` with what really happened, and revert the
//! last edit without losing unsaved work that was in a buffer before it.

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

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use vix_edit_plan::{
    Change, EditPlan, FileOp, FileOutcome, Fingerprint, Position, RangeEdit, Skip,
};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};
use vix_undo_store::local_history;

use super::edit_plan::PlanMode;
use super::{App, Focus, apply_edits_to_text};

/// The plan's name for a language server's position encoding.
pub(crate) fn plan_encoding(enc: crate::lsp_core::Encoding) -> vix_edit_plan::Encoding {
    match enc {
        crate::lsp_core::Encoding::Utf8 => vix_edit_plan::Encoding::Utf8,
        crate::lsp_core::Encoding::Utf16 => vix_edit_plan::Encoding::Utf16,
        crate::lsp_core::Encoding::Utf32 => vix_edit_plan::Encoding::Utf32,
    }
}

/// A language server's text edits as the plan's ranges.
pub(crate) fn plan_ranges(edits: &[(crate::lsp_core::Range, String)]) -> Vec<RangeEdit> {
    edits
        .iter()
        .map(|(r, text)| {
            RangeEdit::new(
                Position::new(r.start.line, r.start.character),
                Position::new(r.end.line, r.end.character),
                text.clone(),
            )
        })
        .collect()
}

/// Why a workspace edit skipped a file, as the Messages panel and the
/// server's `failureReason` say it.
fn skip_reason(skip: &Skip) -> String {
    match skip {
        Skip::Unreadable(why) | Skip::Failed(why) => why.clone(),
        Skip::Changed => "the file changed since the edit was planned".into(),
        Skip::Missing => "the file does not exist".into(),
        Skip::ReadOnly => "the file is read-only".into(),
        Skip::Exists => "a file is already there".into(),
        _ => "skipped".into(),
    }
}

/// One file's ranged change, bound to `text` (no fingerprint without it).
fn range_op(
    path: &Path,
    encoding: crate::lsp_core::Encoding,
    edits: &[(crate::lsp_core::Range, String)],
    text: Option<&str>,
) -> FileOp {
    FileOp::edit(
        path.to_path_buf(),
        text.map(Fingerprint::of),
        Change::Ranges {
            encoding: plan_encoding(encoding),
            edits: plan_ranges(edits),
        },
    )
}

/// A code action's edit as the user reviews it. Every file is read once, so
/// the diff, the fingerprint and the later check are all of the same text
/// (T962).
pub(super) struct Reviewed {
    /// The unified diffs, and a line for each file that could not be read.
    pub(super) body: String,
    /// The changes to the files that were read.
    pub(super) plan: EditPlan,
    /// The files that could not be read, with the reason; never applied.
    pub(super) unreadable: Vec<(PathBuf, String)>,
}

/// Build the review of `edits`, reading each file with `read`.
pub(super) fn review_edits(
    edits: &[crate::lsp::FileEdits],
    encoding_for: impl Fn(&Path) -> crate::lsp_core::Encoding,
    mut read: impl FnMut(&Path) -> Result<String, String>,
) -> Reviewed {
    let mut body = String::new();
    let mut ops = Vec::new();
    let mut unreadable = Vec::new();
    for (path, file_edits) in edits.iter().filter(|(_, e)| !e.is_empty()) {
        let _ = writeln!(body, "--- {0}\n+++ {0}", path.display());
        match read(path) {
            Ok(text) => {
                let encoding = encoding_for(path);
                let new = apply_edits_to_text(&text, encoding, file_edits);
                body.push_str(&local_history::unified_diff(&text, &new));
                ops.push(range_op(path, encoding, file_edits, Some(&text)));
            }
            Err(why) => {
                let line = t!("ui.refactor_preview_unreadable", reason = why);
                let _ = writeln!(body, "{line}");
                unreadable.push((path.clone(), why));
            }
        }
    }
    Reviewed {
        body,
        plan: ops.into_iter().collect(),
        unreadable,
    }
}

/// What one file looked like before a workspace edit changed it, so
/// [`App::revert_workspace_edit`] can put it back.
#[derive(Debug, Clone)]
pub(crate) enum Before {
    /// An open buffer: its text before the edit (which keeps any unsaved
    /// work that was already there).
    Buffer {
        /// The buffer's text before the edit.
        text: String,
    },
    /// A closed file on disk: its contents before the edit.
    Disk(String),
}

/// One file a workspace edit changed: how it was before and what the edit
/// left there.
#[derive(Debug, Clone)]
pub(crate) struct Changed {
    /// The file.
    pub(crate) path: PathBuf,
    /// Its state before the edit.
    pub(crate) before: Before,
    /// The text the edit produced.
    pub(crate) after: String,
}

/// The real result of applying a multi-file edit.
#[derive(Debug, Clone, Default)]
pub(crate) struct EditOutcome {
    /// Files changed, in edit order (open buffers in memory, closed files on
    /// disk).
    changed: Vec<Changed>,
    /// Files left untouched, each with the reason.
    pub(crate) skipped: Vec<(PathBuf, String)>,
}

impl EditOutcome {
    /// The skipped files, in the order they were reported.
    #[cfg(test)]
    pub(crate) fn skipped_paths(&self) -> Vec<&Path> {
        self.skipped.iter().map(|(p, _)| p.as_path()).collect()
    }

    /// The changed files, in edit order.
    pub(crate) fn changed_paths(&self) -> Vec<&Path> {
        self.changed.iter().map(|c| c.path.as_path()).collect()
    }
}

/// A code action's edit waiting behind its preview diff (T819): what the user
/// reviewed, so applying acts on exactly that.
#[derive(Debug, Clone)]
pub(crate) struct PendingPreview {
    /// The action's title.
    title: String,
    /// The edit itself, bound to the text of each file the preview showed
    /// (T923).
    plan: EditPlan,
    /// Files the preview could not read, with the reason.
    unreadable: Vec<(PathBuf, String)>,
    /// The read-only preview tab's (pseudo) path.
    tab: PathBuf,
}

impl App {
    /// A path for messages: relative to the workspace root when under it.
    fn edit_display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// Comma-separated display names of `paths`.
    fn edit_names<'a>(&self, paths: impl IntoIterator<Item = &'a Path>) -> String {
        paths
            .into_iter()
            .map(|p| self.edit_display(p))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The index of the open tab showing `path`, matching either the raw path
    /// or its canonicalized form when `path` is absolute (since `Editor::open`
    /// stores canonical paths while language-server URIs may not be).
    pub(super) fn lsp_tab_index(&self, path: &Path) -> Option<usize> {
        let canon = path.is_absolute().then(|| Self::canonical_target(path));
        self.editor.tabs.iter().position(|t| {
            t.path.as_deref() == Some(path)
                || canon
                    .as_ref()
                    .is_some_and(|c| t.path.as_deref() == Some(c.as_path()))
        })
    }

    /// The text of `path` as Vix sees it now: the open tab's buffer, or the
    /// file on disk.
    fn current_text_of(&self, path: &Path) -> Result<String, String> {
        if let Some(tab) = self
            .lsp_tab_index(path)
            .and_then(|i| self.editor.tabs.get(i))
        {
            return Ok(tab.text());
        }
        // The same decoding the plan is applied with (T959).
        crate::authority::current()
            .read_to_string_guarded(path)
            .map_err(|e| e.to_string())
    }

    /// Apply a multi-file `WorkspaceEdit` (rename, code action, a server's
    /// `workspace/applyEdit`): edit open buffers in place (marking them dirty)
    /// and rewrite closed files on disk. A closed file that cannot be read or
    /// written is skipped and named; the status line says which files changed
    /// and which were skipped, the Messages panel lists each skip with its
    /// reason, and the edit is kept for [`Self::revert_workspace_edit`].
    pub(super) fn apply_workspace_edit(&mut self, edits: &[crate::lsp::FileEdits]) -> EditOutcome {
        let plan = self.lsp_edit_plan(edits);
        self.apply_lsp_plan(&plan, Vec::new())
    }

    /// The [`EditPlan`] of a language server's workspace edit (T923): one
    /// ranged change per file with edits, in the server's position encoding,
    /// bound to the text Vix has for that file now (the open buffer, or the
    /// file); a file that cannot be read gets no fingerprint and is reported
    /// when the plan is applied.
    pub(super) fn lsp_edit_plan(&self, edits: &[crate::lsp::FileEdits]) -> EditPlan {
        edits
            .iter()
            .filter(|(_, file_edits)| !file_edits.is_empty())
            .map(|(path, file_edits)| {
                range_op(
                    path,
                    self.lsp.encoding_for(path),
                    file_edits,
                    self.current_text_of(path).ok().as_deref(),
                )
            })
            .collect()
    }

    /// Apply a language server's [`EditPlan`] (see
    /// [`Self::apply_workspace_edit`]) and report it, with the files already
    /// `skipped` before it.
    fn apply_lsp_plan(&mut self, plan: &EditPlan, skipped: Vec<(PathBuf, String)>) -> EditOutcome {
        let (outcome, changed) = self.apply_plan(plan, PlanMode::Lsp);
        let mut out = EditOutcome { changed, skipped };
        for (path, result) in outcome.files {
            if let FileOutcome::Skipped(skip) = result {
                out.skipped.push((path, skip_reason(&skip)));
            }
        }
        self.request_git_refresh();
        self.report_edit_outcome(&out);
        if !out.changed.is_empty() {
            self.last_workspace_edit = Some(out.changed.clone());
        }
        out
    }

    /// Put an edit's outcome on the status line (and each skip in Messages).
    fn report_edit_outcome(&mut self, out: &EditOutcome) {
        if out.skipped.is_empty() {
            self.status = t!("status.renamed_in", n = out.changed.len()).to_string();
            return;
        }
        for (path, reason) in &out.skipped {
            let msg = t!(
                "msg.workspace_edit_skipped",
                path = self.edit_display(path),
                reason = reason
            )
            .to_string();
            self.messages.warn(msg);
        }
        let skipped = self.edit_names(out.skipped.iter().map(|(p, _)| p.as_path()));
        self.status = if out.changed.is_empty() {
            t!("status.workspace_edit_none_applied", skipped = skipped).to_string()
        } else {
            t!(
                "status.workspace_edit_partial",
                changed = self.edit_names(out.changed_paths()),
                skipped = skipped
            )
            .to_string()
        };
    }

    /// A server asked for an edit (`workspace/applyEdit`): apply it and
    /// answer with the real outcome. `applied` is true only when no file was
    /// skipped; otherwise `failureReason` names the skipped files (and any
    /// that did change, which the user can revert).
    pub(super) fn on_server_apply_edit(
        &mut self,
        ticket: &crate::lsp::ApplyEditTicket,
        edits: &[crate::lsp::FileEdits],
    ) {
        let out = self.apply_workspace_edit(edits);
        if out.skipped.is_empty() {
            self.lsp.answer_apply_edit(ticket, true, None);
            return;
        }
        let mut reason = String::from("skipped ");
        for (i, (path, why)) in out.skipped.iter().enumerate() {
            if i > 0 {
                reason.push_str("; ");
            }
            let _ = write!(reason, "{}: {why}", self.edit_display(path));
        }
        if !out.changed.is_empty() {
            let _ = write!(reason, "; changed {}", self.edit_names(out.changed_paths()));
        }
        self.lsp.answer_apply_edit(ticket, false, Some(&reason));
    }

    /// Revert the last multi-file edit (`lsp.revert_workspace_edit`): each
    /// open buffer gets back its text from before the edit (pre-existing
    /// unsaved work included), unsaved when it differs from the file, and
    /// each closed file its contents.
    /// A file changed again since the edit is left alone and named.
    pub(super) fn revert_workspace_edit(&mut self) {
        let Some(changed) = self.last_workspace_edit.take() else {
            self.status = t!("status.workspace_edit_revert_none").to_string();
            return;
        };
        let auth = crate::authority::current();
        let mut reverted = 0usize;
        let mut left: Vec<PathBuf> = Vec::new();
        let protected = self.editor.read_only_paths.clone();
        for c in changed {
            let tab_idx = self.lsp_tab_index(&c.path);
            let done = match (&c.before, tab_idx.and_then(|i| self.editor.tabs.get_mut(i))) {
                // A tab locked since the edit is left alone (T963).
                (Before::Buffer { text }, Some(tab)) if !tab.read_only && tab.text() == c.after => {
                    let caret = tab.editor.get_cursor().min(text.chars().count());
                    tab.editor.set_content(text);
                    tab.editor.set_cursor(caret);
                    // Unsaved means "differs from the file" now, not what it
                    // meant before the edit: it may have been saved since
                    // (T961).
                    tab.dirty = !auth
                        .read_to_string_guarded(&c.path)
                        .is_ok_and(|disk| disk == *text);
                    true
                }
                (Before::Disk(text), Some(tab))
                    if !tab.read_only
                        && !tab.is_image()
                        && !tab.dirty
                        && tab.text() == c.after
                        && !protected.matches(&App::canonical_target(&c.path))
                        && auth
                            .read_to_string_guarded(&c.path)
                            .is_ok_and(|now| now == c.after)
                        && super::edit_plan::write_in_file_encoding(
                            auth.as_ref(),
                            &c.path,
                            text,
                        )
                        .is_ok() =>
                {
                    let caret = tab.editor.get_cursor().min(text.chars().count());
                    tab.editor.set_content(text);
                    tab.editor.set_cursor(caret);
                    tab.dirty = false;
                    if !matches!(tab.disk_stamp, crate::editor::DiskStamp::Unknown) {
                        tab.disk_stamp = crate::editor::DiskStamp::capture(&c.path);
                    }
                    true
                }
                (Before::Disk(text), None) => {
                    !protected.matches(&App::canonical_target(&c.path))
                        && auth
                            .read_to_string_guarded(&c.path)
                            .is_ok_and(|now| now == c.after)
                        && super::edit_plan::write_in_file_encoding(auth.as_ref(), &c.path, text)
                            .is_ok()
                }
                _ => false,
            };
            if done {
                reverted = reverted.saturating_add(1);
            } else {
                left.push(c.path);
            }
        }
        self.request_git_refresh();
        self.status = if left.is_empty() {
            t!("status.workspace_edit_reverted", n = reverted).to_string()
        } else {
            t!(
                "status.workspace_edit_revert_partial",
                n = reverted,
                files = self.edit_names(left.iter().map(PathBuf::as_path))
            )
            .to_string()
        };
    }

    /// Preview the highlighted code action as a unified diff in a read-only
    /// tab, keeping its edit pending behind the preview: Enter in that tab
    /// (or `lsp.apply_previewed_edit`) applies it, Esc (or
    /// `lsp.cancel_previewed_edit`) cancels it.
    pub(super) fn preview_selected_code_action(&mut self) {
        let Some(menu) = self.code_actions.as_ref() else {
            return;
        };
        let Some((title, edits)) = menu.actions.get(menu.selected).cloned() else {
            return;
        };
        if edits.is_empty() {
            self.status = t!("status.code_action_no_edit", title = title).to_string();
            return;
        }
        let Reviewed {
            body,
            plan,
            unreadable,
        } = review_edits(
            &edits,
            |path| self.lsp.encoding_for(path),
            |path| self.current_text_of(path),
        );
        let tab_title = t!("ui.refactor_preview_title", title = title).to_string();
        self.cancel_previewed_edit_quietly();
        self.open_readonly_text_tab(&tab_title, &body);
        self.pending_preview = Some(PendingPreview {
            title,
            plan,
            unreadable,
            tab: PathBuf::from(tab_title),
        });
        self.code_actions = None;
        self.status = t!("status.refactor_preview_pending").to_string();
    }

    /// Close the preview tab of `pending`, if it is still open.
    fn close_preview_tab(&mut self, pending: &PendingPreview) {
        if let Some(idx) = self
            .editor
            .tabs
            .iter()
            .position(|t| t.read_only && t.path.as_deref() == Some(pending.tab.as_path()))
        {
            let was = self.editor.active;
            self.editor.active = idx;
            self.editor.close_active();
            if was != idx {
                self.editor.active = if was > idx {
                    was.saturating_sub(1)
                } else {
                    was
                };
            }
        }
    }

    /// Drop a pending preview (and its tab) without a status message.
    fn cancel_previewed_edit_quietly(&mut self) {
        if let Some(pending) = self.pending_preview.take() {
            self.close_preview_tab(&pending);
        }
    }

    /// Cancel the previewed edit (`lsp.cancel_previewed_edit`): nothing changes.
    pub(super) fn cancel_previewed_edit(&mut self) {
        if self.pending_preview.is_none() {
            self.status = t!("status.refactor_preview_none").to_string();
            return;
        }
        self.cancel_previewed_edit_quietly();
        self.status = t!("status.refactor_preview_cancelled").to_string();
    }

    /// Apply the previewed edit (`lsp.apply_previewed_edit`), but only if
    /// every affected file still has the text the preview showed; otherwise
    /// nothing is applied and the changed files are named.
    pub(super) fn apply_previewed_edit(&mut self) {
        let Some(pending) = self.pending_preview.take() else {
            self.status = t!("status.refactor_preview_none").to_string();
            return;
        };
        self.close_preview_tab(&pending);
        let stale: Vec<&Path> = pending
            .plan
            .ops()
            .iter()
            .filter(|op| {
                self.current_text_of(op.path())
                    .ok()
                    .map(|t| Fingerprint::of(&t))
                    != op.source()
            })
            .map(FileOp::path)
            .collect();
        if !stale.is_empty() {
            self.status = t!(
                "status.refactor_preview_stale",
                files = self.edit_names(stale),
                title = pending.title
            )
            .to_string();
            return;
        }
        self.apply_lsp_plan(&pending.plan, pending.unreadable);
    }

    /// Enter / Esc in the preview tab of a pending edit apply / cancel it.
    /// Returns whether the key was taken.
    pub(super) fn pending_preview_key(&mut self, key: KeyEvent) -> bool {
        let Some(pending) = self.pending_preview.as_ref() else {
            return false;
        };
        if self.focus != Focus::Editor || !key.modifiers.difference(KeyModifiers::SHIFT).is_empty()
        {
            return false;
        }
        let on_preview = self
            .editor
            .active_tab()
            .is_some_and(|t| t.read_only && t.path.as_deref() == Some(pending.tab.as_path()));
        if !on_preview {
            return false;
        }
        match key.code {
            KeyCode::Enter => self.apply_previewed_edit(),
            KeyCode::Esc => self.cancel_previewed_edit(),
            _ => return false,
        }
        true
    }
}

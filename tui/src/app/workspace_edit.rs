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

use vix_input::{KeyCode, KeyEvent, KeyModifiers};
use vix_undo_store::local_history;

use super::{App, Focus, apply_edits_to_text};

/// What one file looked like before a workspace edit changed it, so
/// [`App::revert_workspace_edit`] can put it back.
#[derive(Debug, Clone)]
pub(crate) enum Before {
    /// An open buffer: its text and dirty flag before the edit (the text keeps
    /// any unsaved work that was already there).
    Buffer {
        /// The buffer's text before the edit.
        text: String,
        /// Whether it had unsaved changes before the edit.
        dirty: bool,
    },
    /// A closed file on disk: its contents before the edit.
    Disk(String),
}

/// One file a workspace edit changed: how it was before and what the edit
/// left there.
#[derive(Debug, Clone)]
pub(crate) struct Changed {
    /// The file.
    path: PathBuf,
    /// Its state before the edit.
    before: Before,
    /// The text the edit produced.
    after: String,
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
    /// The edit itself.
    edits: Vec<crate::lsp::FileEdits>,
    /// Each affected file's text as the preview read it (`None`: unreadable).
    reviewed: Vec<(PathBuf, Option<String>)>,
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

    /// The text of `path` as Vix sees it now: the open tab's buffer, or the
    /// file on disk.
    fn current_text_of(&self, path: &Path) -> Result<String, String> {
        if let Some(tab) = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(path))
        {
            return Ok(tab.text());
        }
        crate::authority::current()
            .read_to_string(path)
            .map_err(|e| e.to_string())
    }

    /// Apply a multi-file `WorkspaceEdit` (rename, code action, a server's
    /// `workspace/applyEdit`): edit open buffers in place (marking them dirty)
    /// and rewrite closed files on disk. A closed file that cannot be read or
    /// written is skipped and named; the status line says which files changed
    /// and which were skipped, the Messages panel lists each skip with its
    /// reason, and the edit is kept for [`Self::revert_workspace_edit`].
    pub(super) fn apply_workspace_edit(&mut self, edits: &[crate::lsp::FileEdits]) -> EditOutcome {
        let mut out = EditOutcome::default();
        let auth = crate::authority::current();
        for (path, file_edits) in edits {
            if file_edits.is_empty() {
                continue;
            }
            let enc = self.lsp.encoding_for(path);
            if let Some(tab) = self
                .editor
                .tabs
                .iter_mut()
                .find(|t| t.path.as_deref() == Some(path.as_path()))
            {
                let text = tab.editor.get_content();
                let new = apply_edits_to_text(&text, enc, file_edits);
                if new != text {
                    let caret = tab.editor.get_cursor().min(new.chars().count());
                    let dirty = tab.dirty;
                    tab.editor.set_content(&new);
                    tab.editor.set_cursor(caret);
                    tab.dirty = true;
                    tab.preview = false;
                    out.changed.push(Changed {
                        path: path.clone(),
                        before: Before::Buffer { text, dirty },
                        after: new,
                    });
                }
                continue;
            }
            let text = match auth.read_to_string(path) {
                Ok(text) => text,
                Err(e) => {
                    out.skipped.push((path.clone(), e.to_string()));
                    continue;
                }
            };
            let new = apply_edits_to_text(&text, enc, file_edits);
            if new == text {
                continue;
            }
            match auth.write(path, new.as_bytes()) {
                Ok(()) => out.changed.push(Changed {
                    path: path.clone(),
                    before: Before::Disk(text),
                    after: new,
                }),
                Err(e) => out.skipped.push((path.clone(), e.to_string())),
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
    /// open buffer gets back its text and dirty flag from before the edit
    /// (pre-existing unsaved work included), each closed file its contents.
    /// A file changed again since the edit is left alone and named.
    pub(super) fn revert_workspace_edit(&mut self) {
        let Some(changed) = self.last_workspace_edit.take() else {
            self.status = t!("status.workspace_edit_revert_none").to_string();
            return;
        };
        let auth = crate::authority::current();
        let mut reverted = 0usize;
        let mut left: Vec<PathBuf> = Vec::new();
        for c in changed {
            let tab = self
                .editor
                .tabs
                .iter_mut()
                .find(|t| t.path.as_deref() == Some(c.path.as_path()));
            let done = match (&c.before, tab) {
                (Before::Buffer { text, dirty }, Some(tab)) if tab.text() == c.after => {
                    let caret = tab.editor.get_cursor().min(text.chars().count());
                    tab.editor.set_content(text);
                    tab.editor.set_cursor(caret);
                    tab.dirty = *dirty;
                    true
                }
                (Before::Disk(text), None) => {
                    auth.read_to_string(&c.path).is_ok_and(|now| now == c.after)
                        && auth.write(&c.path, text.as_bytes()).is_ok()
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
        let mut body = String::new();
        let mut reviewed = Vec::new();
        for (path, file_edits) in &edits {
            let enc = self.lsp.encoding_for(path);
            let old = self.current_text_of(path).ok();
            let text = old.clone().unwrap_or_default();
            let new = apply_edits_to_text(&text, enc, file_edits);
            let _ = writeln!(body, "--- {0}\n+++ {0}", path.display());
            body.push_str(&local_history::unified_diff(&text, &new));
            reviewed.push((path.clone(), old));
        }
        let tab_title = t!("ui.refactor_preview_title", title = title).to_string();
        self.cancel_previewed_edit_quietly();
        self.open_readonly_text_tab(&tab_title, &body);
        self.pending_preview = Some(PendingPreview {
            title,
            edits,
            reviewed,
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
            .reviewed
            .iter()
            .filter(|(path, seen)| self.current_text_of(path).ok() != *seen)
            .map(|(path, _)| path.as_path())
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
        self.apply_workspace_edit(&pending.edits);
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

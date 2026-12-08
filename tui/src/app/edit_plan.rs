//! The one apply path for every multi-file edit (T923,
//! `crates/vix-edit-plan/spec`).
//!
//! Replace in Files, Structural Replace in Workspace, the editable search
//! results ([`ReplaceReview::edit_plan`](super::ReplaceReview::edit_plan)),
//! language-server workspace edits ([`App::lsp_edit_plan`]) and a coding
//! agent's write (`App::acp_write`) each build a [`EditPlan`];
//! [`App::apply_plan`] carries it out through the file authority and the
//! open buffers, skipping every target whose text changed since the plan was
//! made, and returns one outcome per file. The [`PlanMode`] is the source's
//! policy for open buffers, kept exactly as each flow had it before the plan
//! type existed.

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

use std::path::Path;
use std::sync::Arc;

use vix_authority::Authority;
use vix_edit_plan::{Current, EditPlan, Outcome, Target, Wrote};

use super::App;
use super::workspace_edit::{Before, Changed};

/// How a plan treats a file that is open in a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlanMode {
    /// Replace in Files, Structural Replace, editable results: a read-only
    /// tab is refused; a dirty tab is changed in its buffer only and left
    /// dirty; anything else is written in the file's encoding and a clean tab
    /// on it refreshed.
    Review,
    /// A language server's workspace edit: an open tab is changed in its
    /// buffer and marked dirty; a closed file is rewritten; a read-only tab,
    /// or a closed file under `read_only_paths`, is refused. Each change is
    /// recorded so `lsp.revert_workspace_edit` can undo it.
    Lsp,
    /// A coding agent's write: only the open tab it was proposed for, changed
    /// in its buffer as one edit and marked dirty; nothing goes to disk.
    #[cfg(feature = "ai")]
    Agent,
}

/// Rewrite the file at `path` with `text` in the encoding and byte-order mark
/// it already has (T959). Written in place, not by rename, so a file that is
/// read-only on disk is still refused.
pub(super) fn write_in_file_encoding(
    auth: &dyn Authority,
    path: &Path,
    text: &str,
) -> std::io::Result<()> {
    let existing = auth.read_text_guarded(path, vix_fileops::HARD_MAX_TEXT_BYTES);
    auth.write(path, &vix_fileops::encode_like(existing, text)?)
}

/// The App as a [`Target`]: its tabs over the current authority.
struct AppTarget<'a> {
    /// The App.
    app: &'a mut App,
    /// The open-buffer policy.
    mode: PlanMode,
    /// The file authority.
    auth: Arc<dyn Authority>,
    /// What each change replaced ([`PlanMode::Lsp`] only), for a revert.
    changed: Vec<Changed>,
}

impl AppTarget<'_> {
    /// The tab open on `path`: by its canonical path in [`PlanMode::Review`]
    /// (as tabs store it), and matching either raw or canonical path
    /// otherwise.
    fn tab_index(&self, path: &Path) -> Option<usize> {
        if self.mode == PlanMode::Review {
            let key = App::canonical_target(path);
            self.app
                .editor
                .tabs
                .iter()
                .position(|t| t.path.as_deref() == Some(key.as_path()))
        } else {
            self.app.lsp_tab_index(path)
        }
    }
}

impl Target for AppTarget<'_> {
    fn current(&mut self, path: &Path) -> Current {
        let tab = self
            .tab_index(path)
            .and_then(|i| self.app.editor.tabs.get(i));
        match self.mode {
            PlanMode::Review => {
                if let Some(tab) = tab {
                    if tab.read_only || tab.is_image() {
                        return Current::ReadOnly;
                    }
                    if tab.dirty {
                        return Current::Text(tab.text());
                    }
                }
                // The write below is by rename, which would replace a file
                // this user may not write (T970).
                if self.auth.is_unwritable(path) {
                    return Current::ReadOnly;
                }
                match self.auth.read_to_string_guarded(path) {
                    Ok(text) => Current::Text(text),
                    Err(_) if !self.auth.exists(path) => Current::Missing,
                    Err(e) => Current::Unreadable(e.to_string()),
                }
            }
            PlanMode::Lsp => match tab {
                // A locked tab, or a closed file that would open locked, is
                // not the server's to change (T963).
                Some(tab) if tab.read_only || tab.is_image() => Current::ReadOnly,
                Some(tab) => Current::Text(tab.editor.get_content()),
                None if self
                    .app
                    .editor
                    .read_only_paths
                    .matches(&App::canonical_target(path)) =>
                {
                    Current::ReadOnly
                }
                // Decoded as the editor decodes it: a byte-order mark is
                // not column 0, and UTF-16 can be edited (T959).
                None => match self.auth.read_to_string_guarded(path) {
                    Ok(text) => Current::Text(text),
                    Err(e) => Current::Unreadable(e.to_string()),
                },
            },
            #[cfg(feature = "ai")]
            PlanMode::Agent => {
                tab.map_or(Current::Missing, |t| Current::Text(t.editor.get_content()))
            }
        }
    }

    fn write(&mut self, path: &Path, before: &str, after: &str) -> Result<Wrote, String> {
        let idx = self.tab_index(path);
        match self.mode {
            PlanMode::Review => {
                let tabs = &mut self.app.editor.tabs;
                if let Some(tab) = idx.and_then(|i| tabs.get_mut(i))
                    && tab.dirty
                {
                    tab.editor.set_content(after);
                    return Ok(Wrote::Buffer);
                }
                self.auth
                    .write_text_in_file_encoding(path, after)
                    .map_err(|e| e.to_string())?;
                if let Some(tab) = idx.and_then(|i| tabs.get_mut(i)) {
                    tab.editor.set_content(after);
                    tab.dirty = false;
                }
                Ok(Wrote::Disk)
            }
            PlanMode::Lsp => {
                if let Some(tab) = idx.and_then(|i| self.app.editor.tabs.get_mut(i)) {
                    let caret = tab.editor.get_cursor().min(after.chars().count());
                    tab.editor.set_content(after);
                    tab.editor.set_cursor(caret);
                    tab.dirty = true;
                    tab.preview = false;
                    self.changed.push(Changed {
                        path: path.to_path_buf(),
                        before: Before::Buffer {
                            text: before.to_string(),
                        },
                        after: after.to_string(),
                    });
                    return Ok(Wrote::Buffer);
                }
                write_in_file_encoding(self.auth.as_ref(), path, after)
                    .map_err(|e| e.to_string())?;
                self.changed.push(Changed {
                    path: path.to_path_buf(),
                    before: Before::Disk(before.to_string()),
                    after: after.to_string(),
                });
                Ok(Wrote::Disk)
            }
            #[cfg(feature = "ai")]
            PlanMode::Agent => {
                let Some(idx) = idx else {
                    return Err("the file is no longer open".into());
                };
                self.app
                    .apply_ai_replace(idx, super::AiTarget::Whole, after);
                Ok(Wrote::Buffer)
            }
        }
    }

    fn exists(&mut self, path: &Path) -> bool {
        self.tab_index(path).is_some() || self.auth.exists(path)
    }

    fn create(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            self.auth.create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        self.auth
            .write_atomic(path, text.as_bytes())
            .map_err(|e| e.to_string())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.auth.rename(from, to).map_err(|e| e.to_string())?;
        if let Some(tab) = self
            .tab_index(from)
            .and_then(|i| self.app.editor.tabs.get_mut(i))
        {
            tab.path = Some(to.to_path_buf());
        }
        Ok(())
    }

    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.auth.remove_file(path).map_err(|e| e.to_string())
    }
}

impl App {
    /// Apply `plan` with the open-buffer policy `mode`: every write goes
    /// through the current authority (or into an open buffer), a target whose
    /// text is no longer the text the plan was made from is skipped, and the
    /// outcome has one entry per operation. Also returns, for
    /// [`PlanMode::Lsp`], what each change replaced.
    pub(super) fn apply_plan(
        &mut self,
        plan: &EditPlan,
        mode: PlanMode,
    ) -> (Outcome, Vec<Changed>) {
        let mut target = AppTarget {
            app: self,
            mode,
            auth: crate::authority::current(),
            changed: Vec::new(),
        };
        let outcome = vix_edit_plan::apply(plan, &mut target);
        (outcome, target.changed)
    }
}

#[cfg(test)]
mod tests;

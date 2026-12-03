//! The three-pane merge editor (T937, **Git → Merge Editor…**,
//! `git.merge_editor`): theirs | result | yours for a file a merge left
//! conflicted, the base on demand. The merge itself is
//! `vix-conflict-tool`'s `merge` module; this file reads the stages from
//! git, routes the overlay's keys and saves the result through the normal
//! file save, then marks the file resolved (`git add`) once no change is
//! left undecided and no conflict marker remains.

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

use std::path::{Path, PathBuf};

use crate::conflict_tool::merge::{self, Choice, MergeEditor};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::git::git_error_text;

impl App {
    /// Dispatch a T937 merge-editor action. `true` when `action` is one.
    pub(super) fn run_git_merge_action(&mut self, action: &str) -> bool {
        match action {
            "git.merge_editor" => self.open_merge_editor(),
            _ => return false,
        }
        true
    }

    /// The file the merge editor opens: the active file when git lists it as
    /// conflicted or it holds conflict markers, else the first conflicted
    /// file `git status` lists. Relative to the workspace root.
    fn merge_target(&self) -> Option<String> {
        let conflicted = |rel: &str| {
            self.git_status
                .iter()
                .any(|s| s.path == rel && s.primary() == Some(crate::git::Change::Conflicted))
        };
        if let Some(tab) = self.editor.active_tab().filter(|t| !t.is_image())
            && let Some(rel) = tab
                .path
                .as_deref()
                .and_then(|p| p.strip_prefix(&self.root).ok())
                .and_then(Path::to_str)
            && (conflicted(rel) || !crate::conflict_tool::find_all(&tab.text()).is_empty())
        {
            return Some(rel.to_string());
        }
        self.git_status
            .iter()
            .find(|s| s.primary() == Some(crate::git::Change::Conflicted))
            .map(|s| s.path.clone())
    }

    /// **Git → Merge Editor…**: open the merge editor on [`App::merge_target`],
    /// from the index's conflict stages (base, yours, theirs) or, when git
    /// has none, from the file's conflict markers (no base then).
    fn open_merge_editor(&mut self) {
        if !self.require_git_repo() {
            return;
        }
        self.refresh_git();
        let Some(rel) = self.merge_target() else {
            self.status = t!("status.no_conflict").to_string();
            return;
        };
        let abs = self.root.join(&rel);
        if self.merge_tab(&abs).is_some_and(|t| t.dirty) {
            self.status = t!("status.git_merge_dirty", path = rel).to_string();
            return;
        }
        let editor = if let Some(st) = crate::git::conflict_stages(&self.root, &rel) {
            let has_base = st.base.is_some();
            let chunks = merge::merge3(
                st.base.as_deref().unwrap_or_default(),
                st.ours.as_deref().unwrap_or_default(),
                st.theirs.as_deref().unwrap_or_default(),
            );
            MergeEditor::new(rel, chunks, has_base)
        } else {
            let text = self
                .merge_tab(&abs)
                .map(crate::editor::Tab::text)
                .or_else(|| std::fs::read_to_string(&abs).ok())
                .unwrap_or_default();
            let chunks = merge::from_markers(&text);
            if chunks.is_empty() {
                self.status = t!("status.no_conflict").to_string();
                return;
            }
            MergeEditor::new(rel, chunks, false)
        };
        self.git_merge = Some(editor);
    }

    /// The open tab showing `abs`, if any.
    fn merge_tab(&self, abs: &Path) -> Option<&crate::editor::Tab> {
        self.editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(abs))
    }

    /// Handle a key in the merge editor: `n`/`p` (or `↓`/`↑`, `F7`/
    /// `Shift+F7`) move between changes; `t`/`←` accept theirs, `o`/`→`
    /// yours, `b` both, `i` ignore both (keep the base), `u` undo the
    /// decision; `a` applies every non-conflicting change; `v` shows or
    /// hides the base; `s` or `Ctrl+S` saves; `Esc` or `q` closes.
    pub(super) fn git_merge_key(&mut self, key: KeyEvent) {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(m) = self.git_merge.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Char('s') if ctrl => self.git_merge_save(),
            KeyCode::Char('n') | KeyCode::Down => {
                m.next_change();
            }
            KeyCode::F(7) if !shift => {
                m.next_change();
            }
            KeyCode::Char('p') | KeyCode::Up | KeyCode::F(7) => {
                m.prev_change();
            }
            KeyCode::Char('t') | KeyCode::Left => {
                m.accept(Choice::Theirs);
            }
            KeyCode::Char('o') | KeyCode::Right => {
                m.accept(Choice::Yours);
            }
            KeyCode::Char('b') => {
                m.accept(Choice::Both);
            }
            KeyCode::Char('i') => {
                m.accept(Choice::Base);
            }
            KeyCode::Char('u') => {
                m.undo();
            }
            KeyCode::Char('a') => {
                let count = m.apply_non_conflicting();
                self.status = t!("status.git_merge_applied", count = count).to_string();
            }
            KeyCode::Char('v') if m.has_base => m.show_base = !m.show_base,
            KeyCode::Char('v') => self.status = t!("status.git_merge_no_base").to_string(),
            KeyCode::Char('s') => self.git_merge_save(),
            KeyCode::Esc | KeyCode::Char('q') => {
                self.git_merge = None;
                self.status = t!("status.git_merge_closed").to_string();
            }
            _ => {}
        }
    }

    /// Save the merge result: put it in the file's tab (opening it) and save
    /// that through the normal file save. When every change has a decision
    /// and no conflict marker is left, mark the file resolved (`git add`)
    /// and close the editor; otherwise keep it open and say what is left.
    fn git_merge_save(&mut self) {
        let Some(m) = self.git_merge.as_ref() else {
            return;
        };
        let (rel, result, resolved) = (m.path.clone(), m.result(), m.is_resolved());
        let abs: PathBuf = self.root.join(&rel);
        self.open_path(&abs, false);
        let Some(tab) = self
            .editor
            .active_tab_mut()
            .filter(|t| t.path.as_deref() == Some(abs.as_path()))
        else {
            return;
        };
        tab.editor.set_content(&result);
        tab.dirty = true;
        tab.preview = false;
        self.run_action("file.save");
        if self.merge_tab(&abs).is_none_or(|t| t.dirty) {
            return; // the save failed and said why
        }
        let left = self.git_merge.as_ref().map_or(0, MergeEditor::undecided);
        if !resolved || !crate::conflict_tool::find_all(&result).is_empty() {
            self.status = t!("status.git_merge_saved", path = rel, count = left).to_string();
            return;
        }
        match crate::git::stage(&self.root, &rel) {
            Ok(()) => {
                self.git_merge = None;
                self.refresh_git();
                self.status = t!("status.git_merge_resolved", path = rel).to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.git_failed_reason", error = git_error_text(&e)).to_string()),
        }
    }
}

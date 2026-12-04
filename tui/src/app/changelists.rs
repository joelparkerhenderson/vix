//! Changelists (T941, `spec/ide-parity` IDE-14): named groups of changed
//! files in the Git changes panel, as `IntelliJ` keeps them. Files move
//! between lists, one list is committed on its own (exactly its files staged,
//! refused when another list's file is staged), and a list is shelved as a
//! named `git stash` and unshelved back into itself.
//!
//! The model is `vix_git::Changelists` (pure); the lists are saved per
//! workspace beside the session (`vix_session::Session::record_changelists`),
//! never in git. The pick-one overlay is the shared [`ChoiceList`].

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
use crate::git::{ChangelistError, Changelists};
use crate::session::ChangelistRecord;

use super::git::git_error_text;
use super::ide_parity::{ChoiceList, ChoicePurpose};
use super::{App, Prompt, PromptKind};

/// What a chosen changelist is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChangelistOp {
    /// Move this workspace-relative path into the chosen list.
    Move(String),
    /// Commit the chosen list.
    Commit,
    /// Shelve the chosen list.
    Shelve,
    /// Unshelve the chosen list.
    Unshelve,
    /// Delete the chosen (named) list.
    Delete,
}

impl App {
    /// Dispatch a `git.changelist_*` action. Returns `true` if `action`
    /// was handled.
    pub(super) fn run_changelist_action(&mut self, action: &str) -> bool {
        let op = match action {
            "git.changelist_new" => None,
            "git.changelist_move" => {
                let Some(path) = self.changelist_move_target() else {
                    if self.require_git_repo() {
                        self.status = t!("status.changelist_no_file").to_string();
                    }
                    return true;
                };
                Some(ChangelistOp::Move(path))
            }
            "git.changelist_commit" => Some(ChangelistOp::Commit),
            "git.changelist_shelve" => Some(ChangelistOp::Shelve),
            "git.changelist_unshelve" => Some(ChangelistOp::Unshelve),
            "git.changelist_delete" => Some(ChangelistOp::Delete),
            _ => return false,
        };
        if !self.require_git_repo() {
            return true;
        }
        self.ensure_changelists();
        match op {
            None => self.changelist_begin_new(None),
            Some(op) => self.changelist_choose(op),
        }
        true
    }

    /// Read this workspace's saved changelists, once per workspace: a
    /// workspace switch reads the new one's.
    pub(super) fn ensure_changelists(&mut self) {
        let key = self.session_key();
        if self.changelists_loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        let records = match &self.session_path {
            Some(path) => crate::session::Session::changelists_from(path, &key),
            None => crate::session::Session::changelists(&key),
        };
        self.changelists = Changelists::from_lists(
            records
                .into_iter()
                .map(|r| crate::git::Changelist::new(r.name, r.files, r.shelved))
                .collect(),
        );
        self.changelists_loaded_for = Some(key);
    }

    /// Save this workspace's changelists beside its session; a failure is
    /// reported in Messages.
    fn store_changelists(&mut self) {
        let Some(key) = self.changelists_loaded_for.clone() else {
            return;
        };
        let records: Vec<ChangelistRecord> = self
            .changelists
            .lists()
            .iter()
            .map(|l| ChangelistRecord::new(l.name.clone(), l.files.clone(), l.shelved.clone()))
            .collect();
        let saved = match &self.session_path {
            Some(path) => crate::session::Session::record_changelists_to(path, &key, &records),
            None => crate::session::Session::record_changelists(&key, &records),
        };
        if let Err(e) = saved {
            self.messages
                .error(t!("msg.changelist_save_failed", error = e.to_string()).to_string());
        }
    }

    /// After a commit: forget the assigned files that are no longer
    /// changed, so a list does not claim them forever.
    pub(super) fn prune_changelists(&mut self) {
        self.ensure_changelists();
        if self.changelists.retain_changed(&self.git_status) {
            self.store_changelists();
        }
    }

    /// The file `git.changelist_move` moves: the selected row of the open
    /// changes panel, else the active tab's file under the workspace root.
    fn changelist_move_target(&self) -> Option<String> {
        if self.git_panel.is_some() {
            return self.git_selected_row_path();
        }
        let path = self.active_path()?;
        let rel = self.path_under_root(&path)?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    }

    /// The path of the changes panel's selected row, if any.
    pub(super) fn git_selected_row_path(&self) -> Option<String> {
        let idx = self.git_panel.as_ref()?.selected;
        self.git_panel_rows().get(idx).map(|s| s.path.clone())
    }

    /// Ask for a new list's name; `then_move` is a file to put in it.
    pub(super) fn changelist_begin_new(&mut self, then_move: Option<String>) {
        self.changelist_new_moves = then_move;
        self.prompt = Some(Prompt::new(
            PromptKind::GitChangelistNew,
            t!("prompt.changelist_new").to_string(),
        ));
    }

    /// The new-list prompt was answered: make the list, and move the
    /// waiting file into it.
    pub(super) fn changelist_create(&mut self, name: &str) {
        self.ensure_changelists();
        let name = name.trim().to_string();
        let moves = self.changelist_new_moves.take();
        if let Err(e) = self.changelists.create(&name) {
            self.status = changelist_error_text(&e, &name);
            return;
        }
        self.status = t!("status.changelist_created", list = name.as_str()).to_string();
        if let Some(path) = moves {
            self.changelist_move(&path, &name);
        } else {
            self.store_changelists();
        }
    }

    /// Move `path` into the list `to`.
    fn changelist_move(&mut self, path: &str, to: &str) {
        match self.changelists.move_file(path, to) {
            Ok(()) => {
                self.store_changelists();
                self.status = t!(
                    "status.changelist_moved",
                    file = path,
                    list = Self::changelist_label_text(to)
                )
                .to_string();
                self.clamp_git_panel_to(path);
            }
            Err(e) => self.status = changelist_error_text(&e, to),
        }
    }

    /// Keep the panel's selection on `path` after its row moved group.
    fn clamp_git_panel_to(&mut self, path: &str) {
        let Some(idx) = self.git_panel_rows().iter().position(|r| r.path == path) else {
            return;
        };
        if let Some(p) = self.git_panel.as_mut() {
            p.selected = idx;
        }
    }

    /// Open the list chooser for `op`. Rows name each list with its
    /// changed-file count (and its shelf, when it has one); the open panel's
    /// selected row picks the list it is in.
    fn changelist_choose(&mut self, op: ChangelistOp) {
        // The whole repository's status: a list's files may lie outside a
        // narrowed panel.
        if !matches!(op, ChangelistOp::Move(_)) {
            self.refresh_git();
        }
        let shelves = if op == ChangelistOp::Unshelve {
            crate::git::stash_list(&self.root)
        } else {
            Vec::new()
        };
        let mut names: Vec<Option<String>> = Vec::new();
        let mut rows: Vec<String> = Vec::new();
        for list in self.changelists.lists() {
            let label = Self::changelist_label_text(&list.name);
            let keep = match &op {
                ChangelistOp::Delete => !list.is_default(),
                ChangelistOp::Unshelve => crate::git::find_shelf(&shelves, &list.name).is_some(),
                _ => true,
            };
            if !keep {
                continue;
            }
            let n = self
                .changelists
                .changed_files(&list.name, &self.git_status)
                .len();
            let mut row = t!("ui.changelist_count", list = label.as_str(), n = n).to_string();
            if !list.shelved.is_empty() {
                row.push_str("  ");
                row.push_str(&t!("ui.changelist_shelved", n = list.shelved.len()));
            }
            rows.push(row);
            names.push(Some(list.name.clone()));
        }
        if let ChangelistOp::Move(_) = &op {
            rows.push(t!("ui.changelist_new_row").to_string());
            names.push(None);
        }
        if names.is_empty() {
            self.status = match op {
                ChangelistOp::Unshelve => t!("status.changelist_no_shelves").to_string(),
                _ => t!("status.changelist_none_named").to_string(),
            };
            return;
        }
        let current = match &op {
            ChangelistOp::Move(path) => Some(self.changelists.list_of(path).to_string()),
            _ => self
                .git_selected_row_path()
                .map(|p| self.changelists.list_of(&p).to_string()),
        };
        let selected = current
            .and_then(|c| names.iter().position(|n| n.as_deref() == Some(c.as_str())))
            .unwrap_or_default();
        let title = match &op {
            ChangelistOp::Move(path) => {
                t!("ui.changelist_move_title", file = path.as_str()).to_string()
            }
            ChangelistOp::Commit => t!("ui.changelist_commit_title").to_string(),
            ChangelistOp::Shelve => t!("ui.changelist_shelve_title").to_string(),
            ChangelistOp::Unshelve => t!("ui.changelist_unshelve_title").to_string(),
            ChangelistOp::Delete => t!("ui.changelist_delete_title").to_string(),
        };
        self.choice_list = Some(ChoiceList {
            panel: vix_choice_list::Panel::new(title, t!("ui.changelist_hint").to_string(), rows)
                .with_selected(selected),
            purpose: ChoicePurpose::Changelist { op, names },
        });
    }

    /// Enter (`primary`) on chooser row `row`, whose list is `names[row]`.
    pub(super) fn changelist_picked(
        &mut self,
        op: ChangelistOp,
        names: &[Option<String>],
        row: usize,
        primary: bool,
    ) {
        if primary && let Some(name) = names.get(row) {
            self.changelist_chosen(op, name.clone());
        }
    }

    /// A list was chosen in the chooser: `None` is "New Changelist…".
    fn changelist_chosen(&mut self, op: ChangelistOp, name: Option<String>) {
        let Some(name) = name else {
            if let ChangelistOp::Move(path) = op {
                self.changelist_begin_new(Some(path));
            }
            return;
        };
        match op {
            ChangelistOp::Move(path) => self.changelist_move(&path, &name),
            ChangelistOp::Commit => self.changelist_commit(&name),
            ChangelistOp::Shelve => self.changelist_shelve(&name),
            ChangelistOp::Unshelve => self.changelist_unshelve(&name),
            ChangelistOp::Delete => self.changelist_delete(&name),
        }
    }

    /// Commit the list `name`: refuse while a file of another list is
    /// staged (the commit would carry it), else stage exactly the list's
    /// changed files and open the commit prompt, filled in with the list's
    /// name.
    fn changelist_commit(&mut self, name: &str) {
        let label = Self::changelist_label_text(name);
        let files = self.changelists.changed_files(name, &self.git_status);
        if files.is_empty() {
            self.status = t!("status.changelist_empty", list = label.as_str()).to_string();
            return;
        }
        let blockers = crate::git::commit_blockers(&self.git_status, &files);
        if !blockers.is_empty() {
            let text = t!(
                "msg.changelist_commit_mixed",
                list = label.as_str(),
                files = blockers.join(", ")
            )
            .to_string();
            self.messages.warn(text.clone());
            self.status = text;
            return;
        }
        if let Err(e) = crate::git::stage_paths(&self.root, &files) {
            self.messages.error(
                t!(
                    "msg.changelist_stage_failed",
                    list = label.as_str(),
                    error = git_error_text(&e)
                )
                .to_string(),
            );
            self.refresh_git();
            return;
        }
        self.refresh_git();
        self.git_panel = None;
        let input = if name.is_empty() {
            String::new()
        } else {
            name.to_string()
        };
        self.prompt = Some(
            Prompt::new(PromptKind::GitCommit, t!("prompt.git_commit").to_string())
                .with_input(input),
        );
        self.status = t!(
            "status.changelist_staged",
            list = label.as_str(),
            n = files.len()
        )
        .to_string();
    }

    /// Shelve the list `name`: stash exactly its changed files (new ones
    /// too) under its name, and remember them on its shelf.
    fn changelist_shelve(&mut self, name: &str) {
        let label = Self::changelist_label_text(name);
        let files = self.changelists.changed_files(name, &self.git_status);
        if files.is_empty() {
            self.status = t!("status.changelist_empty", list = label.as_str()).to_string();
            return;
        }
        match crate::git::stash_push_paths(&self.root, &crate::git::shelf_message(name), &files) {
            Ok(()) => {
                self.changelists.shelve(name, &files);
                self.store_changelists();
                self.status = t!(
                    "status.changelist_shelved",
                    list = label.as_str(),
                    n = files.len()
                )
                .to_string();
            }
            Err(e) => self.messages.error(
                t!(
                    "msg.changelist_shelve_failed",
                    list = label.as_str(),
                    error = git_error_text(&e)
                )
                .to_string(),
            ),
        }
        self.after_changelist_git_change();
    }

    /// Unshelve the list `name`: pop the most recent stash carrying its
    /// name and put the shelved files back into it.
    fn changelist_unshelve(&mut self, name: &str) {
        let label = Self::changelist_label_text(name);
        let shelves = crate::git::stash_list(&self.root);
        let Some(index) = crate::git::find_shelf(&shelves, name) else {
            self.status = t!("status.changelist_no_shelves").to_string();
            return;
        };
        match crate::git::stash_pop_at(&self.root, index) {
            Ok(()) => {
                self.changelists.unshelve(name);
                self.store_changelists();
                self.status = t!("status.changelist_unshelved", list = label.as_str()).to_string();
            }
            Err(e) => self.messages.error(
                t!(
                    "msg.changelist_unshelve_failed",
                    list = label.as_str(),
                    error = git_error_text(&e)
                )
                .to_string(),
            ),
        }
        self.after_changelist_git_change();
    }

    /// Delete the named list `name`; its files go back to the default list.
    fn changelist_delete(&mut self, name: &str) {
        match self.changelists.remove(name) {
            Ok(()) => {
                self.store_changelists();
                self.status = t!(
                    "status.changelist_deleted",
                    list = name,
                    default = Self::changelist_label_text("")
                )
                .to_string();
                self.clamp_git_panel_selection();
            }
            Err(e) => self.status = changelist_error_text(&e, name),
        }
    }

    /// A shelve or unshelve changed the working tree: re-read git, the
    /// open tabs and the explorer.
    fn after_changelist_git_change(&mut self) {
        self.refresh_git();
        self.reload_clean_buffers();
        self.explorer.rebuild();
        self.clamp_git_panel_selection();
    }

    /// Keep the panel's selection inside its (possibly shorter) rows.
    fn clamp_git_panel_selection(&mut self) {
        let rows = self.git_panel_rows().len();
        if let Some(p) = self.git_panel.as_mut() {
            p.selected = p.selected.min(rows.minus(1));
        }
    }
}

/// The status text for a refused changelist operation on `name`.
fn changelist_error_text(e: &ChangelistError, name: &str) -> String {
    let list = App::changelist_label_text(name);
    match e {
        ChangelistError::EmptyName => t!("status.changelist_name_empty").to_string(),
        ChangelistError::InvalidName => t!(
            "status.changelist_name_invalid",
            n = crate::git::MAX_CHANGELIST_NAME
        )
        .to_string(),
        ChangelistError::Exists => t!("status.changelist_exists", list = list).to_string(),
        ChangelistError::Shelved => t!("status.changelist_has_shelf", list = list).to_string(),
        ChangelistError::Default => t!("status.changelist_none_named").to_string(),
        _ => t!("status.changelist_unknown", list = list).to_string(),
    }
}

#[cfg(test)]
mod tests;

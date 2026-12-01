//! Tools → Compare with File: the read-only side-by-side diff overlay between the
//! active buffer and another file. Plain file comparison, independent of the
//! `git` capability (moved out of `git.rs` by T593 for that reason).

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
use vix_input::{KeyCode, KeyEvent};

use super::{App, DiffViewState};

impl App {
    /// Open a read-only unified-diff overlay comparing the active buffer with the
    /// file at `input` (resolved relative to the workspace root).
    pub(super) fn open_diff_with(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        let other = self.resolve(input);
        // A buffer backed by a file compares side by side, both sides
        // editable (T660); an untitled buffer keeps the unified overlay.
        if let Some(here) = self.editor.active_tab().and_then(|t| t.path.clone())
            && crate::authority::current().is_file(&other)
        {
            self.open_compare_files(&other, &here);
            return;
        }
        let Ok(other_text) = crate::authority::current().read_to_string_guarded(&other) else {
            self.messages
                .error(t!("msg.open_failed", error = other.display()).to_string());
            return;
        };
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let current = tab.editor.get_content();
        let here = tab.path.as_ref().and_then(|p| p.file_name()).map_or_else(
            || t!("ui.untitled").to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let there = other
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let lines = crate::diff_view::build(&other_text, &current);
        if lines.is_empty() {
            self.status = t!("status.diff_identical").to_string();
            return;
        }
        self.diff_view = Some(DiffViewState {
            title: format!("{there} ↔ {here}"),
            lines,
            scroll: 0,
        });
    }

    /// Handle a key in the read-only diff view: Esc/`q` closes it, Up/Down and PageUp/PageDown
    /// scroll (clamped to the last line). Closing it brings back a recovery
    /// prompt whose `d` opened it (T868).
    pub(super) fn diff_view_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.editor.height.max(1));
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.diff_view = None;
                self.show_next_recovery();
            }
            KeyCode::Up => {
                if let Some(d) = self.diff_view.as_mut() {
                    d.scroll = d.scroll.minus(1);
                }
            }
            KeyCode::Down => {
                if let Some(d) = self.diff_view.as_mut() {
                    d.scroll = d.scroll.plus(1).min(d.lines.len().minus(1));
                }
            }
            KeyCode::PageUp => {
                if let Some(d) = self.diff_view.as_mut() {
                    d.scroll = d.scroll.minus(page);
                }
            }
            KeyCode::PageDown => {
                if let Some(d) = self.diff_view.as_mut() {
                    d.scroll = d.scroll.plus(page).min(d.lines.len().minus(1));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod l1_diff_tool_tests {
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn l1_open_diff_with_no_tab_edge() {
        let dir = temp("l1-diff-tool");
        let f = dir.join("a.txt");
        std::fs::write(&f, "hello\n").expect("write");
        let mut app = app_at(&dir);
        app.editor.tabs.clear();
        app.open_diff_with("a.txt");
        assert!(app.diff_view.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

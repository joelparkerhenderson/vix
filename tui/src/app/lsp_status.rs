//! View → LSP Status… (T732): a live overlay listing every configured
//! language server — name, command, root, state, open files, in-flight
//! `$/progress` tasks, advertised capabilities and last error — with a
//! per-server restart, plus the status-bar progress segment.
//!
//! The rows are not snapshotted: the renderer reads
//! [`crate::lsp::Lsp::statuses`] every frame, so the panel follows a server
//! from Starting to Running (or Failed) while it is open. The panel itself
//! only remembers which server is highlighted.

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

use crate::app::info_panel::InfoSlot;
use crate::geo::Geo;
use vix_input::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};

use super::{App, rect_contains};

/// The LSP Status overlay's state: the highlighted server (an index into
/// [`crate::lsp::Lsp::statuses`]) and the first visible line.
#[derive(Clone, Debug, Default)]
pub(crate) struct LspStatusPanel {
    /// Index of the highlighted server.
    pub(crate) selected: usize,
    /// First visible line of the rendered list, kept by the renderer.
    pub(crate) scroll: usize,
    /// Each server's first line in the rendered list, as last drawn, so a
    /// click can be mapped back to a server.
    pub(crate) starts: Vec<usize>,
}

/// Longest progress text the status bar shows before eliding.
const PROGRESS_SEGMENT_CHARS: usize = 48;

impl App {
    /// Open View → LSP Status… (`lsp.status`).
    pub(super) fn open_lsp_status(&mut self) {
        self.info.open_lsp_status(LspStatusPanel::default());
    }

    /// Keys while the LSP Status panel is open: Up/Down pick a server, `r`
    /// or Enter restarts it, Esc or `q` closes.
    pub(super) fn lsp_status_key(&mut self, key: KeyEvent) {
        let count = self.lsp.statuses().len();
        let Some(panel) = self.info.lsp_status_mut() else {
            return;
        };
        match key.code {
            KeyCode::Up => panel.selected = panel.selected.minus(1),
            KeyCode::Down => {
                if panel.selected.plus(1) < count {
                    panel.selected = panel.selected.plus(1);
                }
            }
            KeyCode::Home => panel.selected = 0,
            KeyCode::End => panel.selected = count.minus(1),
            KeyCode::Enter | KeyCode::Char('r') => self.lsp_status_restart_selected(),
            KeyCode::Esc | KeyCode::Char('q') => self.info.close_lsp_status(),
            _ => {}
        }
    }

    /// A left click on a server's block in the LSP Status panel highlights
    /// it; any other mouse event is swallowed while the panel is open.
    pub(super) fn lsp_status_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let r = self.layout.lsp_status;
        if !rect_contains(r, mouse.column, mouse.row) {
            return;
        }
        let row = usize::from(mouse.row.minus(r.y));
        let Some(panel) = self.info.lsp_status_mut() else {
            return;
        };
        let line = panel.scroll.plus(row);
        if let Some(idx) = panel.starts.iter().rposition(|&s| s <= line) {
            panel.selected = idx;
        }
    }

    /// Restart the highlighted server in the LSP Status panel.
    fn lsp_status_restart_selected(&mut self) {
        let Some(selected) = self.info.lsp_status().map(|p| p.selected) else {
            return;
        };
        let Some(status) = self.lsp.statuses().into_iter().nth(selected) else {
            return;
        };
        let reopened = self.lsp.restart_language(&status.language_id);
        self.after_lsp_restart(reopened);
    }

    /// The status bar's language-server progress segment (T732): the
    /// newest in-flight `$/progress` task, elided to a fixed width and
    /// followed by a gap, or empty when nothing is in progress.
    #[must_use]
    pub(crate) fn lsp_progress_segment(&self) -> String {
        let Some(line) = self.lsp.progress_line() else {
            return String::new();
        };
        let mut text: String = line.chars().take(PROGRESS_SEGMENT_CHARS).collect();
        if line.chars().count() > PROGRESS_SEGMENT_CHARS {
            text.push('…');
        }
        format!("{text}   ")
    }
}

#[cfg(test)]
mod l1_lsp_status_tests {
    use crate::app::cov4::{app_at, click, temp};
    use crate::app::info_panel::InfoSlot as _;

    #[test]
    fn l1_lsp_status_none_and_empty_starts_edges() {
        let dir = temp("l1-lsp-status");
        let mut app = app_at(&dir);

        // lsp_status_mouse and lsp_status_restart_selected when panel is None (L85, L96):
        // the panel stays closed and nothing is restarted.
        app.layout.lsp_status = ratatui::layout::Rect::new(0, 0, 60, 20);
        app.info.close_lsp_status();
        app.status = "before".into();
        app.lsp_status_mouse(click(2, 2));
        app.lsp_status_restart_selected();
        assert!(app.info.lsp_status().is_none());
        assert_eq!(app.status, "before");

        // lsp_status_mouse when panel is open with empty starts (L90): no row
        // to select, so the selection stays put.
        app.open_lsp_status();
        let panel = app.info.lsp_status_mut().expect("lsp status");
        panel.starts.clear();
        let selected = panel.selected;
        app.lsp_status_mouse(click(2, 2));
        assert_eq!(
            app.info.lsp_status().expect("still open").selected,
            selected
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

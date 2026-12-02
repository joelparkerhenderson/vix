//! Screen-reader mode (`accessibility.screen_reader`, `spec/accessibility`):
//! the status line keeps only its latest message, so every message is also
//! kept in the Messages dock, and indicators drawn only as an icon or a
//! color also get a word.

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

use super::{App, DockResize, Focus, Visible};
use crate::geo::Geo;

/// Columns a side dock grows or shrinks by per View → Grow/Shrink Panel.
const SIDE_STEP: u16 = 2;

impl App {
    /// Grow (or shrink) the focused dock from the keyboard -- the explorer or
    /// the messages dock by two columns, the bottom dock by one row -- the
    /// same resize, with the same limits, a mouse drag on its edge does
    /// (`spec/accessibility`, keyboard reachability). With the editor (or a
    /// dock that cannot be resized) focused, the status line says so.
    pub(super) fn resize_focused_panel(&mut self, grow: bool) {
        let step = |v: u16, by: u16| if grow { v.plus(by) } else { v.minus(by) };
        let mirrored = crate::ui::layout_mirrored(self);
        match self.focus {
            Focus::Explorer if self.visible.contains(Visible::EXPLORER) => {
                let w = step(self.settings.explorer_width, SIDE_STEP);
                let ex = self.layout.explorer;
                let col = if mirrored {
                    ex.right().minus(w)
                } else {
                    ex.x.plus(w).minus(1)
                };
                self.drag_dock_edge(DockResize::Left, col);
            }
            Focus::Messages if self.visible.contains(Visible::MESSAGES) => {
                let w = step(self.settings.messages_width, SIDE_STEP);
                let m = self.layout.messages;
                let col = if mirrored {
                    m.x.plus(w).minus(1)
                } else {
                    m.right().minus(w)
                };
                self.drag_dock_edge(DockResize::Right, col);
            }
            Focus::BottomDock if self.visible.contains(Visible::BOTTOM_DOCK) => {
                let h = step(self.settings.bottom_dock_height, 1);
                let row = self.layout.bottom_dock.bottom().minus(h);
                self.resize_bottom_dock(row);
            }
            _ => self.status = t!("status.panel_not_resizable").to_string(),
        }
    }

    /// Resize a side dock as if its edge were dragged to column `col`.
    fn drag_dock_edge(&mut self, which: DockResize, col: u16) {
        let before = self.dock_resize.replace(which);
        self.resize_dock(col);
        self.dock_resize = before;
    }

    /// In screen-reader mode, copy a new status-bar message into the
    /// Messages dock, once: the status line shows only the latest message,
    /// so one replaced before it was read is otherwise gone. Called every
    /// loop iteration from [`App::tick`]; a no-op with the mode off, for an
    /// unchanged or empty status.
    pub(super) fn keep_status_message(&mut self) {
        if !self.settings.accessibility.screen_reader
            || self.status.is_empty()
            || self.status == self.kept_status
        {
            return;
        }
        self.kept_status.clone_from(&self.status);
        // A message already put in the dock (a warning also shown on the
        // status line) is not listed twice.
        if self
            .messages
            .items
            .last()
            .is_some_and(|m| m.text == self.status)
        {
            return;
        }
        self.messages.info(self.status.clone());
    }

    /// Whether indicators drawn only as an icon or a color should also show
    /// a word (screen-reader mode).
    #[must_use]
    pub fn text_labels(&self) -> bool {
        self.settings.accessibility.screen_reader
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn grow_and_shrink_panel_resize_the_focused_dock_within_its_limits() {
        use crate::app::{Focus, Visible};
        let dir = temp("a11y-resize-panel");
        let mut app = app_at(&dir);
        app.visible
            .insert(Visible::EXPLORER | Visible::MESSAGES | Visible::BOTTOM_DOCK);
        let draw = |app: &mut crate::app::App| {
            let mut term =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
            term.draw(|f| crate::ui::draw(app, f)).unwrap();
        };
        draw(&mut app);

        app.focus = Focus::Explorer;
        let w = app.settings.explorer_width;
        app.run_action("view.grow_panel");
        assert_eq!(app.settings.explorer_width, w + 2);
        draw(&mut app);
        app.run_action("view.shrink_panel");
        assert_eq!(app.settings.explorer_width, w);
        for _ in 0..100 {
            draw(&mut app);
            app.run_action("view.shrink_panel");
        }
        assert_eq!(app.settings.explorer_width, 12, "the drag's minimum");

        app.focus = Focus::Messages;
        let w = app.settings.messages_width;
        draw(&mut app);
        app.run_action("view.grow_panel");
        assert_eq!(app.settings.messages_width, w + 2);

        app.focus = Focus::BottomDock;
        let h = app.settings.bottom_dock_height;
        draw(&mut app);
        app.run_action("view.grow_panel");
        assert_eq!(app.settings.bottom_dock_height, h + 1);
        draw(&mut app);
        app.run_action("view.shrink_panel");
        assert_eq!(app.settings.bottom_dock_height, h);

        app.focus = Focus::Editor;
        app.run_action("view.grow_panel");
        assert_eq!(app.status, t!("status.panel_not_resizable"));
    }

    #[test]
    fn screen_reader_mode_keeps_each_status_message_once() {
        let dir = temp("a11y-keep-status");
        let mut app = app_at(&dir);
        let before = app.messages.items.len();
        app.status = "Saved".into();
        app.keep_status_message();
        assert_eq!(app.messages.items.len(), before, "off by default");

        app.settings.accessibility.screen_reader = true;
        app.keep_status_message();
        app.keep_status_message();
        assert_eq!(app.messages.items.len(), before + 1, "kept once");
        assert_eq!(
            app.messages.items.last().map(|m| m.text.as_str()),
            Some("Saved")
        );
        app.status = "Match 1 of 2".into();
        app.keep_status_message();
        assert_eq!(app.messages.items.len(), before + 2);
        app.status.clear();
        app.keep_status_message();
        assert_eq!(
            app.messages.items.len(),
            before + 2,
            "an empty status is not kept"
        );
        assert!(app.text_labels());

        // A warning that is also on the status line is listed once.
        app.messages.warn("Server not installed");
        app.status = "Server not installed".into();
        let count = app.messages.items.len();
        app.keep_status_message();
        assert_eq!(app.messages.items.len(), count, "not repeated");
    }
}

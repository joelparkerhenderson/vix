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
use crate::settings::TerminalCursor;

/// The bundled theme View → Accessibility → High Contrast Theme applies
/// (`tui/themes/high-contrast.json`, WCAG AAA; `spec/accessibility` §3).
pub(super) const HIGH_CONTRAST_THEME: &str = "High Contrast";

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

    /// The View → Accessibility actions (`spec/accessibility` §7): toggle
    /// screen-reader mode, pick a terminal-cursor mode, or apply the High
    /// Contrast theme. Each changes the in-memory settings (written to the
    /// user's config on exit, like View's other toggles) and confirms on the
    /// status line. Returns `false` for any other action.
    pub(super) fn run_accessibility_action(&mut self, action: &str) -> bool {
        match action {
            "view.screen_reader_toggle" => {
                let a11y = &mut self.settings.accessibility;
                a11y.screen_reader = !a11y.screen_reader;
                self.status = t!(if a11y.screen_reader {
                    "status.screen_reader_on"
                } else {
                    "status.screen_reader_off"
                })
                .to_string();
            }
            "view.terminal_cursor_follow" => self.set_terminal_cursor(TerminalCursor::Follow),
            "view.terminal_cursor_steady" => self.set_terminal_cursor(TerminalCursor::Steady),
            "view.terminal_cursor_hidden" => self.set_terminal_cursor(TerminalCursor::Hidden),
            "view.theme_high_contrast" => self.apply_high_contrast_theme(),
            _ => return false,
        }
        true
    }

    /// Set the `terminal_cursor` mode. The next frame places (or hides) the
    /// cursor by it; the terminal front end notices the change and asks for
    /// a steady cursor, or gives back the user's shape (`tui/src/entry.rs`).
    fn set_terminal_cursor(&mut self, mode: TerminalCursor) {
        self.settings.accessibility.terminal_cursor = mode;
        self.status = t!(match mode {
            TerminalCursor::Steady => "status.terminal_cursor_steady",
            TerminalCursor::Hidden => "status.terminal_cursor_hidden",
            _ => "status.terminal_cursor_follow",
        })
        .to_string();
    }

    /// Apply the bundled High Contrast theme the way View → Theme does, and
    /// say on the status line how to switch back.
    fn apply_high_contrast_theme(&mut self) {
        self.set_theme_by_name(HIGH_CONTRAST_THEME);
        if self.settings.theme == HIGH_CONTRAST_THEME {
            let path = format!(
                "{} \u{203a} {}",
                t!("menu.view"),
                t!("menu.item.view.theme")
            );
            self.status = t!(
                "status.theme_high_contrast",
                theme = HIGH_CONTRAST_THEME,
                path = path
            )
            .to_string();
        }
    }

    /// Whether the menu item that runs `action` is on, for the check and
    /// radio marks the menu draws (`crates/vix-menu/spec`, "Check and radio
    /// items"). `false` for an action with no on/off state.
    #[must_use]
    pub fn menu_item_checked(&self, action: &str) -> bool {
        let a11y = &self.settings.accessibility;
        match action {
            "view.screen_reader_toggle" => a11y.screen_reader,
            "view.terminal_cursor_follow" => a11y.terminal_cursor == TerminalCursor::Follow,
            "view.terminal_cursor_steady" => a11y.terminal_cursor == TerminalCursor::Steady,
            "view.terminal_cursor_hidden" => a11y.terminal_cursor == TerminalCursor::Hidden,
            _ => false,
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
    fn view_accessibility_actions_change_the_settings_and_confirm() {
        use crate::settings::TerminalCursor;
        let dir = temp("a11y-menu-actions");
        let mut app = app_at(&dir);
        assert!(!app.menu_item_checked("view.screen_reader_toggle"));
        assert!(app.menu_item_checked("view.terminal_cursor_follow"));

        app.run_action("view.screen_reader_toggle");
        assert!(app.settings.accessibility.screen_reader);
        assert!(app.text_labels(), "takes effect at once");
        assert_eq!(app.status, t!("status.screen_reader_on"));
        assert!(app.menu_item_checked("view.screen_reader_toggle"));
        app.run_action("view.screen_reader_toggle");
        assert!(!app.settings.accessibility.screen_reader);
        assert_eq!(app.status, t!("status.screen_reader_off"));

        for (action, mode, status) in [
            (
                "view.terminal_cursor_steady",
                TerminalCursor::Steady,
                "status.terminal_cursor_steady",
            ),
            (
                "view.terminal_cursor_hidden",
                TerminalCursor::Hidden,
                "status.terminal_cursor_hidden",
            ),
            (
                "view.terminal_cursor_follow",
                TerminalCursor::Follow,
                "status.terminal_cursor_follow",
            ),
        ] {
            app.run_action(action);
            assert_eq!(app.settings.accessibility.terminal_cursor, mode);
            assert_eq!(app.status, t!(status));
            assert!(app.menu_item_checked(action), "{action} is the chosen one");
            let others = [
                "view.terminal_cursor_follow",
                "view.terminal_cursor_steady",
                "view.terminal_cursor_hidden",
            ];
            assert_eq!(
                others.iter().filter(|a| app.menu_item_checked(a)).count(),
                1,
                "one radio item is on"
            );
        }
        assert!(!app.menu_item_checked("file.save"));
        assert!(!app.run_accessibility_action("file.save"));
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

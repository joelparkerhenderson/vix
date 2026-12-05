//! Terminal focus events (T628): the front end reports when the terminal
//! window gains or loses focus (xterm focus reporting, `CSI ? 1004 h`).
//!
//! Gaining focus checks open files for outside changes at once, instead of
//! waiting for the next one-second poll, so a file edited in another program
//! is already reloaded when the user looks back. Losing focus saves every
//! dirty buffer when `auto_save = "focus_lost"`.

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

use super::App;
use crate::settings::AutoSave;

impl App {
    /// The terminal window gained focus: run the external-change check
    /// (reload clean buffers, warn about dirty ones) now, bypassing its
    /// one-second throttle.
    pub fn on_focus_gained(&mut self) {
        self.last_disk_poll = None;
        self.poll_file_changes();
    }

    /// The terminal window lost focus: with `auto_save = "focus_lost"`, write
    /// every dirty buffer that can be saved in place (the same set Save All
    /// writes, without format-on-save), then return to the tab that was
    /// active; a failed write stops there and leaves its tab active. Any
    /// other `auto_save` mode does nothing here.
    pub fn on_focus_lost(&mut self) {
        if self.settings.editor_behavior.auto_save != AutoSave::FocusLost {
            return;
        }
        let (targets, _skipped) = self.savable_dirty_tabs();
        if targets.is_empty() {
            return;
        }
        let original = self.editor.active;
        for i in targets {
            self.editor.active = i;
            // A failure (or a save conflict's question) stays on that tab,
            // next to its cause, with its own status message — as Save All.
            if !self.write_active_to_disk_automatically() {
                return;
            }
        }
        self.editor.active = original;
        self.status = t!("status.auto_saved").to_string();
    }
}

#[cfg(test)]
mod l1_focus_tests {
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn l1_on_focus_lost_no_dirty_and_write_failure_edges() {
        let dir = temp("l1-focus");
        let mut app = app_at(&dir);
        app.settings.editor_behavior.auto_save = crate::settings::AutoSave::FocusLost;

        // No dirty tabs -> early return (L44): nothing saved, no status.
        app.status = "before".into();
        app.on_focus_lost();
        assert_eq!(app.status, "before");

        // Dirty tab whose path is a directory -> write_active_to_disk returns false (L52)
        let blocked = dir.join("is-a-dir");
        std::fs::create_dir_all(&blocked).expect("mkdir");
        app.editor.new_tab_with_content("modified\n");
        let failing = app.editor.active;
        let tab = app.editor.active_tab_mut().expect("tab");
        tab.path = Some(blocked.clone());
        tab.dirty = true;
        app.on_focus_lost();
        // The failure stays on that tab, still dirty, and is not reported as saved.
        assert_eq!(app.editor.active, failing);
        assert!(app.editor.active_tab().expect("tab").dirty);
        assert_ne!(app.status, t!("status.auto_saved").to_string());
        assert!(blocked.is_dir(), "the directory was not overwritten");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

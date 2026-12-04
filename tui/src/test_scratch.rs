//! Per-test scratch directories (test-only).
//!
//! Every directory here is fresh, empty and unique to one call, lives under
//! [`vix_fileops::user_dirs::temp_dir`] (the per-process isolated scratch
//! root in a test build, never the system temporary directory itself) and is
//! removed when its guard drops. A test that needs an `App` but no particular
//! workspace roots it in one, never in the temporary directory itself: `App::new`
//! lists its workspace root, and a shared temporary directory can hold
//! hundreds of thousands of entries (spec/test, "Scratch files").

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::settings::Settings;

/// A fresh, empty directory, removed (with everything in it) on drop.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// A new empty directory whose name starts with `vix-<tag>-`, canonical so
    /// it compares equal to the paths the app reports.
    pub(crate) fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create a scratch directory");
        Self(
            dir.canonicalize()
                .expect("canonicalize a scratch directory"),
        )
    }

    /// The directory.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// The directory, owned.
    pub(crate) fn to_path_buf(&self) -> PathBuf {
        self.0.clone()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An [`App`] rooted in its own empty [`Scratch`] workspace, which lives as
/// long as the app (and is removed after it). Derefs to the `App`.
pub(crate) struct ScratchApp {
    /// The app; declared first so it drops before its workspace.
    app: App,
    /// The workspace root.
    workspace: Scratch,
}

impl ScratchApp {
    /// An app with `settings` rooted in a fresh empty workspace.
    pub(crate) fn new(settings: Settings) -> Self {
        let workspace = Scratch::new("ws");
        let app = App::new(workspace.to_path_buf(), settings);
        Self { app, workspace }
    }

    /// The workspace root.
    pub(crate) fn workspace(&self) -> &Path {
        self.workspace.path()
    }
}

impl Deref for ScratchApp {
    type Target = App;
    fn deref(&self) -> &App {
        &self.app
    }
}

impl DerefMut for ScratchApp {
    fn deref_mut(&mut self) -> &mut App {
        &mut self.app
    }
}

/// Serializes the tests that switch the live theme or draw with it and
/// compare what they drew.
///
/// The active theme is one process-wide `RwLock` (`vix_theme_model`):
/// a theme chosen from **View → Theme**, the menu's hover preview, the
/// High Contrast theme and the theme editor's live preview all write it, and
/// every frame reads it. Without this, a test that leaves a preview or a
/// non-default theme in place can land between another test's revert and its
/// check of `vix::theme::region_fg` (seen on the macOS runner), and a test
/// that counts the cells one frame changed from the last sees every cell
/// change when another test previews a theme between its two frames (T940).
/// Every `App::new` writes the default theme too, which is harmless: that is
/// what the reverting tests expect, and what the drawing tests draw with. A
/// poisoned lock just means another theme test failed, so it is taken anyway.
pub(crate) fn live_theme_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scratch_dir_is_fresh_empty_and_removed_on_drop() {
        let s = Scratch::new("scratch-self");
        let path = s.to_path_buf();
        assert!(path.is_dir());
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
        assert!(path.starts_with(vix_fileops::user_dirs::temp_dir().canonicalize().unwrap()));
        std::fs::write(path.join("f"), "x").unwrap();
        drop(s);
        assert!(!path.exists());
    }

    #[test]
    fn a_scratch_app_is_rooted_in_its_own_workspace() {
        let app = ScratchApp::new(Settings::default());
        let ws = app.workspace().to_path_buf();
        assert!(ws.is_dir());
        drop(app);
        assert!(!ws.exists());
    }
}

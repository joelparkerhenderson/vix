//! The interactive tutorial: working-copy creation, chapter navigation, and
//! the live progress indicator (`crates/vix-tutor/spec/index.md`). `vix
//! --tutor` and **Help → Tutorial** both call [`App::open_tutor`].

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
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::App;

/// The active tutorial session: where its working copies live, and which
/// chapter is current. Not persisted across restarts (`spec/index.md`, §
/// Session state) — a fresh `App` always starts a fresh session.
pub(super) struct TutorSession {
    /// The `vix-tutor-<pid>-<n>` working directory holding every chapter's
    /// working copy, canonicalized (matching how `vix_editor::Editor::open`
    /// stores every `Tab::path`, so the two can be compared directly).
    pub(super) dir: PathBuf,
    /// 0-based index into `vix_tutor::CHAPTERS`.
    active: usize,
}

/// Disambiguates concurrent tutor sessions that would otherwise share one
/// `vix-tutor-<pid>` directory — every other `vix-<feature>-<pid>` temp dir
/// in this codebase is unique per test *call* (a distinct tag per test), but
/// every `open_tutor` call used the same tag, so two `App`s opening the
/// tutorial around the same time raced on one shared directory. Real,
/// separate OS processes almost never share a pid, but `cargo test` runs
/// every test as a thread *within one process* — `std::process::id()` is
/// identical across all of them — which is exactly how
/// `tests/integration/tutor.rs`'s own test suite caught this.
static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

impl App {
    /// Open (or resume) the interactive tutorial: on first call this
    /// session, copies every chapter's bundled body into a fresh working
    /// directory, then opens the active chapter as a normal, freely-editable
    /// tab. A later call (e.g. re-selecting **Help → Tutorial**) just
    /// re-opens whichever chapter was last active.
    pub fn open_tutor(&mut self) {
        if self.tutor.is_none() {
            let n = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = vix_fileops::user_dirs::temp_dir()
                .join(format!("vix-tutor-{}-{n}", std::process::id()));
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.messages
                    .error(t!("msg.open_failed", error = e).to_string());
                return;
            }
            let dir = dunce::canonicalize(&dir).unwrap_or(dir);
            for chapter in vix_tutor::CHAPTERS {
                let path = dir.join(chapter.filename());
                if let Err(e) = std::fs::write(&path, chapter.body()) {
                    self.messages
                        .error(t!("msg.open_failed", error = e).to_string());
                    return;
                }
            }
            self.tutor = Some(TutorSession { dir, active: 0 });
        }
        let active = self.tutor.as_ref().map_or(0, |s| s.active);
        self.open_tutor_chapter(active);
    }

    /// Open `ordinal`'s working copy as the active tab and refresh the
    /// status-bar progress indicator. No-op if the tutor has no session yet
    /// or `ordinal` is out of range (both defensive: every caller already
    /// guards these).
    fn open_tutor_chapter(&mut self, ordinal: usize) {
        let (Some(session), Some(chapter)) = (&self.tutor, vix_tutor::by_ordinal(ordinal)) else {
            return;
        };
        let path = session.dir.join(chapter.filename());
        self.open_path(&path, false);
        self.update_tutor_status();
    }

    /// **Help → Tutorial**'s companion navigation: move to the next chapter,
    /// clamped at the last one (no wraparound). No-op if the tutorial isn't
    /// open.
    pub(super) fn tutor_next_chapter(&mut self) {
        let Some(session) = &mut self.tutor else {
            return;
        };
        session.active = session
            .active
            .plus(1)
            .min(vix_tutor::CHAPTERS.len().minus(1));
        let ordinal = session.active;
        self.open_tutor_chapter(ordinal);
    }

    /// Move to the previous chapter, clamped at chapter 1. No-op if the
    /// tutorial isn't open.
    pub(super) fn tutor_prev_chapter(&mut self) {
        let Some(session) = &mut self.tutor else {
            return;
        };
        session.active = session.active.minus(1);
        let ordinal = session.active;
        self.open_tutor_chapter(ordinal);
    }

    /// Overwrite the active chapter's working copy with its pristine bundled
    /// body, discarding whatever the learner did to it — assumes the active
    /// tab *is* the tutorial chapter's own tab, which holds as long as this
    /// is invoked from inside it (its only sensible use). No-op if the
    /// tutorial isn't open.
    pub(super) fn tutor_restart_chapter(&mut self) {
        let Some(session) = &self.tutor else {
            return;
        };
        let Some(chapter) = vix_tutor::by_ordinal(session.active) else {
            return;
        };
        let path = session.dir.join(chapter.filename());
        let body = chapter.body();
        if let Err(e) = std::fs::write(&path, body) {
            self.messages
                .error(t!("msg.open_failed", error = e).to_string());
            return;
        }
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(body);
            tab.editor.set_cursor(0);
            tab.dirty = false;
        }
        self.status = t!("status.tutor_chapter_restarted").to_string();
        self.update_tutor_status();
    }

    /// Re-derive the active chapter's progress from the active tab's current
    /// text and cursor, and show it in the status bar — called after every
    /// key (`App::on_key`) so it stays live as the learner types, and
    /// again by every navigation/restart action above. A cheap no-op
    /// whenever the active tab isn't the tutor's own (the learner switched
    /// to some other file): the indicator is simply left as whatever it
    /// last said, not cleared or recomputed against unrelated text.
    pub(super) fn update_tutor_status(&mut self) {
        let (Some(session), Some(tab)) = (&self.tutor, self.editor.active_tab()) else {
            return;
        };
        let Some(chapter) = vix_tutor::by_ordinal(session.active) else {
            return;
        };
        if tab.path.as_deref() != Some(session.dir.join(chapter.filename()).as_path()) {
            return;
        }
        let progress = vix_tutor::progress(chapter.id, &tab.text(), tab.editor.get_cursor());
        self.status = t!(
            "status.tutor_progress",
            chapter = t!(chapter.title),
            done = progress.done,
            total = progress.total
        )
        .to_string();
    }
}

#[cfg(test)]
mod k4_tutor_tests {
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn k4_tutor_reopen_invalid_ordinal_and_no_tab() {
        let dir = temp("k4-tutor");
        let mut app = app_at(&dir);

        // Open tutor twice: second call skips session creation -> L71, so the
        // same working directory is reused.
        app.open_tutor();
        let tutor_dir = app.tutor.as_ref().map(|s| s.dir.clone());
        assert!(tutor_dir.as_ref().is_some_and(|d| d.is_dir()));
        app.open_tutor();
        assert_eq!(app.tutor.as_ref().map(|s| s.dir.clone()), tutor_dir);
        let opened = app.active_path();
        assert!(
            opened
                .as_ref()
                .is_some_and(|p| p.starts_with(tutor_dir.as_ref().unwrap()))
        );

        // Out-of-range chapter ordinal -> L82: the active tab does not change.
        app.open_tutor_chapter(999);
        assert_eq!(app.active_path(), opened);

        // tutor_restart_chapter with no active tab -> L138: the working copy
        // is still rewritten from the chapter and the restart reported.
        let first = vix_tutor::by_ordinal(0).expect("chapter 1");
        let copy = tutor_dir.as_ref().unwrap().join(first.filename());
        std::fs::write(&copy, "scribbled").expect("scribble");
        app.editor.tabs.clear();
        app.tutor_restart_chapter();
        assert_eq!(std::fs::read_to_string(&copy).expect("copy"), first.body());
        assert_eq!(app.status, t!("status.tutor_chapter_restarted").to_string());

        // Out-of-range active chapter on restart & status -> L125, L155:
        // neither touches the tab or the status.
        app.editor.new_tab_with_content("x");
        app.tutor.as_mut().expect("tutor").active = 999;
        app.status = "before".into();
        app.tutor_restart_chapter();
        app.update_tutor_status();
        assert_eq!(app.status, "before");
        assert_eq!(app.editor.active_tab().expect("tab").text(), "x");

        let _ = std::fs::remove_dir_all(tutor_dir.expect("tutor dir"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

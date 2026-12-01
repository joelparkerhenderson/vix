//! Inline blame off the UI thread (T800e).
//!
//! With `inline_blame` on, the cursor's line shows its last commit at the
//! end of the line. Blaming one line runs `git blame -L n,n`, 18–101 ms on
//! the 1,000-commit fixture of `spec/git-monorepos` and more with a longer
//! history, so it never runs on the UI thread: [`App::refresh_inline_blame`]
//! (from [`App::tick`]) notes where the cursor is, and only once it has
//! rested on one line for [`REST`] does a worker thread run the blame. One
//! blame runs at a time. An answer for a line the cursor has since left is
//! not shown, only cached; answers are cached per (file, `HEAD` revision,
//! buffer edit revision, line), so returning to a line shows its note at
//! once. The cache is dropped whenever a git refresh lands (a save, a commit,
//! a checkout), when the feature is turned off, and when it grows past
//! [`CACHE_CAP`] entries.
//! Owning spec: `crates/vix-git/spec/index.md` ("Inline blame").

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

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use super::App;

/// How long the cursor rests on a line before its blame is run (T800e):
/// long enough that a held `j` (a key every 30–50 ms) never starts one.
pub(crate) const REST: Duration = Duration::from_millis(150);

/// The most answers the cache keeps; past this it starts again empty.
const CACHE_CAP: usize = 4096;

/// What one inline blame asks of git.
pub(crate) struct BlameAsk {
    /// The directory holding the file.
    pub(crate) dir: PathBuf,
    /// The file's name inside `dir`.
    pub(crate) name: String,
    /// The 1-based line.
    pub(crate) line: usize,
    /// The buffer's text when it has unsaved edits (`git blame --contents -`).
    pub(crate) contents: Option<String>,
}

/// What a blame found.
pub(crate) struct BlameAnswer {
    /// The `HEAD` commit the blame ran against, `None` in a repository
    /// with no commits (or outside one).
    pub(crate) head: Option<String>,
    /// The line's commit, `None` when git has no blame for it.
    pub(crate) blame: Option<crate::git::BlameLine>,
}

/// Runs one blame; the real one shells out to git, tests inject a fake.
pub(crate) type BlameRunner = Arc<dyn Fn(&BlameAsk) -> BlameAnswer + Send + Sync>;

/// The real runner: `git rev-parse HEAD` and `git blame --line-porcelain`.
fn git_runner() -> BlameRunner {
    Arc::new(|ask: &BlameAsk| BlameAnswer {
        head: crate::git::run(&ask.dir, &["rev-parse", "--verify", "-q", "HEAD"]).ok(),
        blame: crate::git::blame_line(&ask.dir, &ask.name, ask.line, ask.contents.as_deref()),
    })
}

/// Where the cursor is, as far as a blame is concerned.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct BlameSpot {
    /// The file.
    pub(crate) path: PathBuf,
    /// The buffer's edit revision, so an edit asks again.
    pub(crate) revision: u64,
    /// The 1-based line.
    pub(crate) line: usize,
}

/// A cache key: a spot at a `HEAD` revision.
type CacheKey = (Option<String>, BlameSpot);

/// A blame running on a worker.
struct BlameJob {
    /// The answer, sent once.
    rx: mpsc::Receiver<BlameAnswer>,
    /// The spot it blames.
    spot: BlameSpot,
}

/// Inline-blame state kept by the [`App`].
pub(crate) struct InlineBlame {
    /// The spot the cursor was last seen on, and when it arrived there.
    at: Option<(BlameSpot, Instant)>,
    /// Whether `at` still needs a blame (not cached, none started).
    owed: bool,
    /// The blame in flight, if any.
    job: Option<BlameJob>,
    /// Finished notes (empty: git had nothing to say).
    cache: HashMap<CacheKey, String>,
    /// The `HEAD` revision the last answer ran against.
    head: Option<String>,
    /// How a blame is run.
    runner: BlameRunner,
    /// How long the cursor must rest first ([`REST`]).
    pub(crate) rest: Duration,
    /// How many blames have been started (for tests and the probe).
    pub(crate) runs: usize,
}

impl Default for InlineBlame {
    fn default() -> Self {
        Self {
            at: None,
            owed: false,
            job: None,
            cache: HashMap::new(),
            head: None,
            runner: git_runner(),
            rest: REST,
            runs: 0,
        }
    }
}

impl InlineBlame {
    /// Forget everything but the runner and the rest (the feature turned
    /// off). A blame in flight is abandoned: its worker's send fails.
    fn reset(&mut self) {
        self.at = None;
        self.owed = false;
        self.job = None;
        self.cache.clear();
        self.head = None;
    }

    /// Replace the runner (tests).
    #[cfg(test)]
    pub(crate) fn set_runner(&mut self, runner: BlameRunner) {
        self.runner = runner;
    }

    /// The spot the cursor was last seen on.
    pub(crate) fn spot(&self) -> Option<&BlameSpot> {
        self.at.as_ref().map(|(s, _)| s)
    }

    /// Whether a blame is owed or running.
    fn busy(&self) -> bool {
        self.owed || self.job.is_some()
    }

    /// Store a note, starting again when the cache is full.
    fn remember(&mut self, key: CacheKey, note: String) {
        if self.cache.len() >= CACHE_CAP {
            self.cache.clear();
        }
        self.cache.insert(key, note);
    }
}

/// The note shown for an answer: the commit, "uncommitted", or nothing.
fn note_for(blame: Option<&crate::git::BlameLine>) -> String {
    match blame {
        Some(b) if b.is_uncommitted() => t!("blame.uncommitted").to_string(),
        Some(b) => t!(
            "blame.inline",
            author = b.author,
            date = b.date,
            summary = b.summary
        )
        .to_string(),
        None => String::new(),
    }
}

impl App {
    /// Keep the inline blame of the cursor's line up to date (T800e). Called
    /// once per event-loop iteration and cheap: it installs a finished
    /// blame, shows a cached note at once, and starts a blame on a worker
    /// only when the cursor has rested on an uncached line for 150 ms.
    /// Nothing here waits for git.
    pub fn refresh_inline_blame(&mut self) {
        self.refresh_inline_blame_at(Instant::now());
    }

    /// [`App::refresh_inline_blame`] as of `now`.
    pub(crate) fn refresh_inline_blame_at(&mut self, now: Instant) {
        if !self.settings.subsystems.inline_blame {
            if self.inline_blame.at.is_some() || self.inline_blame.busy() {
                self.inline_blame.reset();
                self.set_inline_blame_note(None);
            }
            return;
        }
        self.land_inline_blame(false);
        let Some(here) = self.inline_blame_spot() else {
            if self.inline_blame.at.take().is_some() {
                self.set_inline_blame_note(None);
            }
            self.inline_blame.owed = false;
            return;
        };
        if self.inline_blame.spot() != Some(&here) {
            let key = (self.inline_blame.head.clone(), here.clone());
            let cached = self.inline_blame.cache.get(&key).cloned();
            self.inline_blame.owed = cached.is_none();
            self.inline_blame.at = Some((here.clone(), now));
            self.set_inline_blame_note(cached.map(|n| (here.line, n)));
        }
        self.start_inline_blame_if_rested(now);
    }

    /// Start the owed blame on a worker once the cursor has rested and no
    /// other blame is running.
    fn start_inline_blame_if_rested(&mut self, now: Instant) {
        let ib = &self.inline_blame;
        if !ib.owed || ib.job.is_some() {
            return;
        }
        let Some((spot, since)) = ib.at.clone() else {
            return;
        };
        if now.saturating_duration_since(since) < ib.rest {
            return;
        }
        let (Some(dir), Some(name)) = (spot.path.parent(), spot.path.file_name()) else {
            self.inline_blame.owed = false;
            return;
        };
        let ask = BlameAsk {
            dir: dir.to_path_buf(),
            name: name.to_string_lossy().into_owned(),
            line: spot.line,
            contents: self.active_unsaved_text(),
        };
        let runner = Arc::clone(&self.inline_blame.runner);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // The App may have abandoned the job: nobody is waiting then.
            let _ = tx.send(runner(&ask));
        });
        self.inline_blame.owed = false;
        self.inline_blame.runs = self.inline_blame.runs.saturating_add(1);
        self.inline_blame.job = Some(BlameJob { rx, spot });
    }

    /// Install the blame in flight if it has finished (or, with `block`,
    /// once it does): cache it, and show it if the cursor is still on its
    /// spot. An answer for a spot the cursor has left is only cached.
    fn land_inline_blame(&mut self, block: bool) {
        let Some(job) = self.inline_blame.job.take() else {
            return;
        };
        let got = if block {
            job.rx.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            job.rx.try_recv()
        };
        let answer = match got {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                self.inline_blame.job = Some(job);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                // The worker died; ask again for the spot it had.
                self.inline_blame.owed = self.inline_blame.at.is_some();
                return;
            }
        };
        let note = note_for(answer.blame.as_ref());
        self.inline_blame.head.clone_from(&answer.head);
        let current = self.inline_blame.spot() == Some(&job.spot);
        if current {
            let shown = (!note.is_empty()).then(|| (job.spot.line, note.clone()));
            self.set_inline_blame_note(shown);
        }
        self.inline_blame.remember((answer.head, job.spot), note);
    }

    /// The active tab's file and line, if it has a file to blame.
    fn inline_blame_spot(&self) -> Option<BlameSpot> {
        let t = self.editor.active_tab().filter(|t| !t.is_image())?;
        let path = t.path.clone()?;
        Some(BlameSpot {
            path,
            revision: t.editor.revision(),
            line: t.editor.cursor_line().saturating_add(1),
        })
    }

    /// Show `note` (1-based line, text) on the active tab, or clear it.
    fn set_inline_blame_note(&mut self, note: Option<(usize, String)>) {
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor
                .set_eol_note(note.map(|(line, text)| (line.saturating_sub(1), text)));
        }
    }

    /// Turn inline blame off at once: no note, nothing cached or running.
    pub(super) fn clear_inline_blame(&mut self) {
        self.inline_blame.reset();
        self.set_inline_blame_note(None);
    }

    /// Drop the cached notes (a git refresh landed: `HEAD` or the files
    /// may have changed). The note shown stays until the cursor moves.
    pub(super) fn forget_inline_blame(&mut self) {
        self.inline_blame.cache.clear();
        self.inline_blame.head = None;
    }

    /// Whether an inline blame is owed or running, so the event loop ticks
    /// soon enough to start and install it.
    #[must_use]
    pub fn inline_blame_busy(&self) -> bool {
        self.inline_blame.busy()
    }

    /// Run the owed inline blame now, without waiting for the cursor to
    /// rest, and block until it is installed: for tests, benches and probes
    /// that read the note as a later frame would.
    pub fn wait_for_inline_blame(&mut self) {
        self.refresh_inline_blame();
        while self.inline_blame.busy() {
            if self.inline_blame.job.is_none() {
                let far = Instant::now()
                    .checked_add(self.inline_blame.rest)
                    .unwrap_or_else(Instant::now);
                self.start_inline_blame_if_rested(far);
                if self.inline_blame.job.is_none() {
                    break;
                }
            }
            self.land_inline_blame(true);
            self.refresh_inline_blame();
        }
    }
}

/// A fake runner for tests: answers `blamed N` for every line N,
/// after `delay`, counting the runs in `count`.
#[cfg(test)]
pub(crate) fn fake_runner(
    delay: Duration,
    count: Arc<std::sync::atomic::AtomicUsize>,
) -> BlameRunner {
    Arc::new(move |ask: &BlameAsk| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(delay);
        BlameAnswer {
            head: Some("abc".to_string()),
            blame: Some(crate::git::BlameLine {
                hash: "abc1234".to_string(),
                author: "test".to_string(),
                date: "2026-11-29".to_string(),
                summary: format!("blamed {}", ask.line),
            }),
        }
    })
}

#[cfg(test)]
#[path = "inline_blame_tests.rs"]
mod tests;

#[cfg(test)]
mod k4_inline_blame_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn k4_inline_blame_cache_cap_root_path_and_disconnected_worker() {
        let dir = temp("k4-blame");
        let mut app = app_at(&dir);

        // Cache eviction when cache.len() >= CACHE_CAP
        for i in 0..=CACHE_CAP {
            app.inline_blame.remember(
                (
                    None,
                    BlameSpot {
                        path: dir.join("f.rs"),
                        line: i,
                        revision: 0,
                    },
                ),
                format!("n{i}"),
            );
        }
        assert_eq!(app.inline_blame.cache.len(), 1);

        // start_inline_blame_if_rested with owed=true and at=None
        app.inline_blame.owed = true;
        app.inline_blame.at = None;
        app.inline_blame.job = None;
        app.start_inline_blame_if_rested(Instant::now());

        // start_inline_blame_if_rested with `/` (no parent/file_name) clears owed
        app.inline_blame.owed = true;
        app.inline_blame.rest = Duration::ZERO;
        app.inline_blame.at = Some((
            BlameSpot {
                path: PathBuf::from("/"),
                line: 0,
                revision: 0,
            },
            Instant::now(),
        ));
        app.start_inline_blame_if_rested(Instant::now());
        assert!(!app.inline_blame.owed);

        // land_inline_blame when worker channel disconnected
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        app.inline_blame.job = Some(BlameJob {
            spot: BlameSpot {
                path: dir.join("f.rs"),
                line: 0,
                revision: 0,
            },
            rx,
        });
        app.land_inline_blame(false);
        assert!(app.inline_blame.job.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

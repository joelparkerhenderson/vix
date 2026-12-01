//! Git commands that may fetch, off the UI thread (T800f).
//!
//! In a **partial clone** (`git clone --filter=blob:none`) the blobs of past
//! revisions are not on disk; git fetches each one from the promisor remote
//! the first time a command needs it. **Git → Blame Line**, **File History**
//! (`git log --follow` compares contents to find renames), a commit's diff
//! opened from it, and **Open File at Revision…** can then wait on the
//! network: blaming an old line of the fixture's hot file in
//! `spec/git-monorepos` made 297 separate fetches and took 44 s even from a
//! local remote. So in a partial clone these run on a worker and the status
//! line says *Fetching…*; the result is installed by [`App::poll_git_fetch`]
//! (from [`App::tick`]) as the synchronous path would have installed it. In a
//! full clone nothing is fetched and they stay synchronous, as before.
//!
//! One command runs at a time; a newer request replaces the one in flight,
//! whose answer is then dropped. Whether a directory's repository is a partial
//! clone is asked once (`vix_git::is_partial_clone`) and remembered.
//! Owning spec: `crates/vix-git/spec/index.md` ("Partial clones").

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
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};

use super::App;

/// The most directories whose answer is remembered; past this it starts again.
const PARTIAL_CAP: usize = 1024;

/// A git command that may fetch missing objects.
#[derive(Clone, Debug)]
pub(crate) enum FetchAsk {
    /// `git blame -L line,line` of `name` in `dir` (**Git → Blame Line**).
    Blame {
        /// The directory holding the file.
        dir: PathBuf,
        /// The file's name inside `dir`.
        name: String,
        /// The 1-based line.
        line: usize,
        /// The buffer's text when it has unsaved edits.
        contents: Option<String>,
    },
    /// `git log --follow` of `rel` (**Git → File History**).
    History {
        /// The workspace root.
        dir: PathBuf,
        /// The file, relative to `dir`.
        rel: String,
    },
    /// One commit's diff, limited to `rel` when given (Enter in the log or
    /// the graph).
    CommitDiff {
        /// The workspace root.
        dir: PathBuf,
        /// The commit.
        sha: String,
        /// Its abbreviation, for an error.
        abbrev: String,
        /// The file the log is scoped to, if any.
        rel: Option<String>,
        /// The tab's title.
        title: String,
        /// The panel it was opened from, closed when the diff opens.
        from: DiffFrom,
    },
    /// `git show revision:rel` (**Git → Open File at Revision…**).
    AtRevision {
        /// The workspace root.
        dir: PathBuf,
        /// The revision typed.
        revision: String,
        /// The file, relative to `dir`.
        rel: String,
        /// The file's name, for the tab title.
        name: String,
    },
}

impl FetchAsk {
    /// The directory the command runs in (whose repository may be partial).
    fn dir(&self) -> &Path {
        match self {
            Self::Blame { dir, .. }
            | Self::History { dir, .. }
            | Self::CommitDiff { dir, .. }
            | Self::AtRevision { dir, .. } => dir,
        }
    }

    /// Run the command (on whichever thread calls this).
    fn run(self) -> Fetched {
        match self {
            Self::Blame {
                dir,
                name,
                line,
                contents,
            } => Fetched::Blame {
                line,
                blame: crate::git::blame_line(&dir, &name, line, contents.as_deref()),
            },
            Self::History { dir, rel } => Fetched::History {
                entries: crate::git::file_log(&dir, &rel, 200),
                rel,
            },
            Self::CommitDiff {
                dir,
                sha,
                abbrev,
                rel,
                title,
                from,
            } => Fetched::CommitDiff {
                patch: crate::git::show_commit(&dir, &sha, rel.as_deref()),
                abbrev,
                title,
                from,
            },
            Self::AtRevision {
                dir,
                revision,
                rel,
                name,
            } => {
                let content = crate::git::show_file_at(&dir, &revision, &rel);
                let abbrev = content
                    .as_ref()
                    .and_then(|_| crate::git::resolve_short_sha(&dir, &revision));
                Fetched::AtRevision {
                    revision,
                    name,
                    content,
                    abbrev,
                }
            }
        }
    }
}

/// The panel a commit's diff was opened from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiffFrom {
    /// The Git log (or File History) panel.
    Log,
    /// The commit graph.
    Graph,
}

/// What a [`FetchAsk`] found.
pub(crate) enum Fetched {
    /// The blamed line and its commit, if git had one.
    Blame {
        /// The 1-based line.
        line: usize,
        /// The line's commit.
        blame: Option<crate::git::BlameLine>,
    },
    /// The file's history.
    History {
        /// The file, relative to the root.
        rel: String,
        /// Its commits, newest first.
        entries: Vec<crate::git::LogEntry>,
    },
    /// A commit's diff.
    CommitDiff {
        /// The commit's abbreviation.
        abbrev: String,
        /// The tab's title.
        title: String,
        /// The panel it was opened from.
        from: DiffFrom,
        /// The diff, `None` when `git show` failed.
        patch: Option<String>,
    },
    /// A file's content at a revision.
    AtRevision {
        /// The revision typed.
        revision: String,
        /// The file's name.
        name: String,
        /// The content, `None` when the revision or path does not resolve.
        content: Option<String>,
        /// The revision's short hash.
        abbrev: Option<String>,
    },
}

/// Fetching-command state kept by the [`App`].
#[derive(Default)]
pub(crate) struct GitFetch {
    /// The command running on a worker, if any.
    job: Option<mpsc::Receiver<Fetched>>,
    /// Whether each directory's repository is a partial clone, once asked.
    pub(crate) partial: HashMap<PathBuf, bool>,
    /// How many commands have been sent to a worker (tests and the probe).
    pub(crate) started: usize,
}

impl App {
    /// Run `ask` now when its repository holds every object, or on a worker
    /// with a *Fetching…* status when it is a partial clone (T800f).
    pub(super) fn run_git_fetching(&mut self, ask: FetchAsk) {
        if self.is_partial_clone(ask.dir()) {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                // A newer request may have replaced this one: nobody waits then.
                let _ = tx.send(ask.run());
            });
            self.git_fetch.job = Some(rx);
            self.git_fetch.started = self.git_fetch.started.saturating_add(1);
            self.status = t!("status.git_fetching").to_string();
        } else {
            let fetched = ask.run();
            self.apply_fetched(fetched);
        }
    }

    /// Whether `dir`'s repository is a partial clone, asked once per directory.
    fn is_partial_clone(&mut self, dir: &Path) -> bool {
        if let Some(&known) = self.git_fetch.partial.get(dir) {
            return known;
        }
        let partial = crate::git::is_partial_clone(dir);
        if self.git_fetch.partial.len() >= PARTIAL_CAP {
            self.git_fetch.partial.clear();
        }
        self.git_fetch.partial.insert(dir.to_path_buf(), partial);
        partial
    }

    /// Install the command in flight if it has finished (or, with `block`,
    /// once it does). Called from [`App::tick`]; never waits otherwise.
    pub(super) fn land_git_fetch(&mut self, block: bool) {
        let Some(rx) = self.git_fetch.job.take() else {
            return;
        };
        let got = if block {
            rx.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            rx.try_recv()
        };
        match got {
            Ok(fetched) => {
                // The *Fetching…* status is done; an answer that sets none
                // (a panel or tab opening) leaves the line empty.
                if self.status == t!("status.git_fetching") {
                    self.status.clear();
                }
                self.apply_fetched(fetched);
            }
            Err(TryRecvError::Empty) => self.git_fetch.job = Some(rx),
            Err(TryRecvError::Disconnected) => {
                self.status = t!("status.git_fetch_failed").to_string();
            }
        }
    }

    /// Install the fetching command in flight if it has finished, without
    /// blocking; once per loop iteration.
    pub fn poll_git_fetch(&mut self) {
        self.land_git_fetch(false);
    }

    /// Whether a fetching command is running, so the loop ticks soon enough
    /// to install its answer.
    #[must_use]
    pub fn git_fetch_busy(&self) -> bool {
        self.git_fetch.job.is_some()
    }

    /// Block until the fetching command in flight (if any) is installed: for
    /// tests and probes.
    pub fn wait_for_git_fetch(&mut self) {
        self.land_git_fetch(true);
    }

    /// Show what a fetching command found, the same way whichever thread ran it.
    fn apply_fetched(&mut self, fetched: Fetched) {
        match fetched {
            Fetched::Blame { line, blame } => self.show_blame_line(line, blame),
            Fetched::History { rel, entries } => self.show_file_history(rel, entries),
            Fetched::CommitDiff {
                abbrev,
                title,
                from,
                patch,
            } => self.show_commit_diff(&abbrev, &title, from, patch),
            Fetched::AtRevision {
                revision,
                name,
                content,
                abbrev,
            } => self.show_file_at_revision(&revision, &name, content, abbrev),
        }
    }
}

#[cfg(test)]
#[path = "git_fetch_tests.rs"]
mod tests;

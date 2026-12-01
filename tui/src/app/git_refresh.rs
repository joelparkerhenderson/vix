//! Git refreshes run in the background (T830, T800a).
//!
//! [`App::refresh_git`] shells out to `git` three times (repo?, branch,
//! status), which costs tens of milliseconds and grows with the repository
//! (404 ms on the 100,000-file fixture of `spec/git-monorepos`).
//! [`App::start`] does not pay that on the UI thread: it calls
//! [`App::start_git_refresh`], which runs the same three commands on a worker
//! thread and posts a [`GitSnapshot`] on a channel; [`App::poll_git_refresh`]
//! (from [`App::tick`]) installs it, so the status-bar branch and the change
//! gutter fill in a frame or two after the first one.
//!
//! A save, a rename and a finished command call [`App::request_git_refresh`]
//! (T800a): it only marks a refresh as wanted, and the next tick starts one
//! once none is in flight, so a burst (Save All, a rebase's commands) costs
//! one run, or two when the burst began while one was already running.
//! Anything that needs git state at once (opening the Git panel, a git
//! action) still calls [`App::refresh_git`], which supersedes both.
//! Owning spec: `crates/vix-git/spec/index.md` ("When git state is read").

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

use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};

use super::App;

/// What one git refresh found: the state [`App::refresh_git`] keeps.
#[cfg_attr(
    not(feature = "git"),
    allow(dead_code, reason = "only the git capability takes snapshots")
)]
pub(crate) struct GitSnapshot {
    /// Whether the workspace root is inside a git working tree.
    pub(crate) repo: bool,
    /// The current branch (or a detached HEAD's short hash).
    pub(crate) branch: Option<String>,
    /// The changed files, as `git status --porcelain` reports them.
    pub(crate) status: Vec<crate::git::FileStatus>,
    /// Set when that status took longer than the slow-status threshold and
    /// `core.fsmonitor` is unset (T800h): [`App::apply_git_snapshot`]
    /// then posts the file-system monitor hint, once per repository.
    pub(crate) slow_without_fsmonitor: Option<SlowStatus>,
}

/// A whole-repository `git status` that was slow in a repository without a
/// file-system monitor (T800h).
#[cfg_attr(
    not(feature = "git"),
    allow(dead_code, reason = "only the git capability takes snapshots")
)]
pub(crate) struct SlowStatus {
    /// The repository's top level as `git rev-parse --show-toplevel` prints
    /// it: the key of the once-per-repository hint.
    pub(crate) repo: String,
    /// How long the status took.
    pub(crate) took: std::time::Duration,
}

/// How long a whole-repository `git status` may take before Vix suggests a
/// file-system monitor (T800h). The 100,000-file fixture of
/// `spec/git-monorepos` takes 359 ms without one and 38 ms with one.
pub(crate) const SLOW_GIT_STATUS: std::time::Duration = std::time::Duration::from_millis(200);

/// A background git refresh in flight.
pub(crate) struct GitRefreshJob {
    /// The snapshot, sent once.
    rx: mpsc::Receiver<GitSnapshot>,
    /// The workspace root it reads; a snapshot of another root is dropped.
    root: PathBuf,
}

impl App {
    /// Read the git state on a worker thread (T830); [`App::poll_git_refresh`]
    /// installs it when it lands. A refresh already in flight is replaced,
    /// and a wanted one ([`App::request_git_refresh`]) is satisfied.
    /// Without the `git` capability this does nothing.
    pub fn start_git_refresh(&mut self) {
        self.git_refresh_wanted = false;
        #[cfg(feature = "git")]
        {
            let root = self.root.clone();
            let worker_root = root.clone();
            let slow = self.git_slow_status;
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                // The App may have dropped the job (a newer refresh): nobody
                // is waiting for this one then.
                let _ = tx.send(GitSnapshot::take(&worker_root, slow));
            });
            self.git_refresh_job = Some(GitRefreshJob { rx, root });
        }
        #[cfg(not(feature = "git"))]
        {
            self.git_refresh_job = None;
        }
    }

    /// Ask for the git state to be read again in the background (T800a):
    /// after a save, a rename or a finished command, which must not wait
    /// for a whole-repository `git status`. Nothing runs here; the next
    /// [`App::poll_git_refresh`] starts the refresh once no other is in
    /// flight, so requests made before then share one run. One already
    /// running may have read the tree before the change that asked, so
    /// another starts after it lands. Without the `git` capability this
    /// does nothing.
    ///
    /// The gutter's non-HEAD base texts (the saved file, the index, a
    /// branch) are dropped here, at once, so a gutter against `disk` or
    /// `index` never compares with what the file was before the change;
    /// the HEAD blobs go when the new snapshot lands, as after any refresh.
    pub fn request_git_refresh(&mut self) {
        self.git_refresh_wanted = cfg!(feature = "git");
        #[cfg(feature = "git")]
        {
            self.git_gutter_base_cache.clear();
            self.git_gutter_cache_key = None;
        }
    }

    /// Block until no git refresh is wanted or in flight, installing its
    /// answer: for tests, benches and probes that save and then read the git
    /// state, as the event loop would a frame or two later. A wanted refresh
    /// is read synchronously ([`App::refresh_git`]).
    pub fn wait_for_git_refresh(&mut self) {
        if self.git_refresh_wanted {
            self.refresh_git();
            return;
        }
        let Some(job) = self.git_refresh_job.take() else {
            return;
        };
        if let Ok(snapshot) = job.rx.recv()
            && job.root == self.root
        {
            self.apply_git_snapshot(snapshot);
        }
    }

    /// Install a finished background git refresh, then start a wanted one
    /// ([`App::request_git_refresh`]) if none is in flight. Called once per
    /// event-loop iteration; cheap when none is running. A snapshot of a
    /// workspace root the App has since left is dropped.
    pub fn poll_git_refresh(&mut self) {
        self.land_git_refresh();
        if self.git_refresh_wanted && self.git_refresh_job.is_none() {
            self.start_git_refresh();
        }
    }

    /// Install the background refresh's snapshot if it has landed.
    fn land_git_refresh(&mut self) {
        let Some(job) = self.git_refresh_job.as_ref() else {
            return;
        };
        let snapshot = match job.rx.try_recv() {
            Ok(snapshot) => snapshot,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                // The worker died; the next save or git action refreshes.
                self.git_refresh_job = None;
                return;
            }
        };
        let same_root = job.root == self.root;
        self.git_refresh_job = None;
        if same_root {
            self.apply_git_snapshot(snapshot);
        }
    }

    /// Whether a background git refresh is running or wanted (so the event
    /// loop ticks soon enough to start and install it).
    #[must_use]
    pub fn git_refresh_busy(&self) -> bool {
        self.git_refresh_job.is_some() || self.git_refresh_wanted
    }
}

#[cfg(all(test, feature = "git"))]
mod tests {
    use crate::app::git::tests::{git, repo};
    use crate::app::{App, AppFlags};
    use crate::settings::Settings;
    use std::path::PathBuf;

    /// Tick until the background refresh lands.
    fn wait(app: &mut App) {
        let start = std::time::Instant::now();
        while app.git_refresh_busy() {
            assert!(
                start.elapsed().as_secs() < 60,
                "background git refresh never landed"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            app.tick();
        }
    }

    /// How many file-system monitor hints the Messages dock holds (T800h).
    fn fsmonitor_hints(app: &App) -> usize {
        app.messages
            .items
            .iter()
            .filter(|m| m.text.contains("core.fsmonitor true"))
            .count()
    }

    /// Whether `core.fsmonitor` is already set for `d` by the user's own
    /// global or system git configuration, which the hint test can't undo.
    fn fsmonitor_preset(d: &std::path::Path) -> bool {
        crate::git::run(d, &["config", "--get", "core.fsmonitor"]).is_ok()
    }

    #[test]
    fn a_slow_status_without_fsmonitor_hints_once_per_repository() {
        let d = repo("fsm-hint", &[("a.txt", "one\n")]);
        if fsmonitor_preset(&d) {
            eprintln!("skipped: core.fsmonitor is set outside the test repository");
            return;
        }
        let mut app = App::new(d.clone(), Settings::default());
        // Every status counts as slow.
        app.git_slow_status = std::time::Duration::ZERO;
        app.refresh_git();
        assert_eq!(fsmonitor_hints(&app), 1, "one hint after a slow status");
        let hint = app.messages.items.last().unwrap();
        assert!(matches!(hint.level, vix_right_dock::Level::Advice));
        assert!(hint.text.contains("core.untrackedCache true"));
        // Again, synchronously and in the background: still one.
        app.refresh_git();
        app.start_git_refresh();
        wait(&mut app);
        assert_eq!(fsmonitor_hints(&app), 1, "once per repository");
        // The hint never changes the configuration.
        assert!(!fsmonitor_preset(&d));
        assert!(crate::git::run(&d, &["config", "--get", "core.untrackedCache"]).is_err());
        // Another repository gets its own hint.
        let other = repo("fsm-hint-other", &[("b.txt", "two\n")]);
        app.root.clone_from(&other);
        app.refresh_git();
        assert_eq!(
            fsmonitor_hints(&app),
            2,
            "a second repository, a second hint"
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_slow_status_with_fsmonitor_set_posts_no_hint() {
        let d = repo("fsm-set", &[("a.txt", "one\n")]);
        // Any value is the user's choice, `false` included (and it starts
        // no daemon in the test).
        git(&d, &["config", "core.fsmonitor", "false"]);
        let mut app = App::new(d.clone(), Settings::default());
        app.git_slow_status = std::time::Duration::ZERO;
        app.refresh_git();
        app.start_git_refresh();
        wait(&mut app);
        assert_eq!(fsmonitor_hints(&app), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_fast_status_posts_no_hint() {
        let d = repo("fsm-fast", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.git_slow_status = std::time::Duration::MAX;
        app.refresh_git();
        assert_eq!(fsmonitor_hints(&app), 0);
        assert_eq!(app.git_slow_status, std::time::Duration::MAX);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_new_app_knows_nothing_until_the_background_refresh_lands() {
        let d = repo("bg-refresh", &[("a.txt", "one\n")]);
        std::fs::write(d.join("b.txt"), "new\n").unwrap();
        let mut app = App::new(d.clone(), Settings::default());
        assert_eq!(app.git_branch, None, "nothing read on the UI thread");
        assert!(!app.flags.contains(AppFlags::GIT_REPO));
        app.start_git_refresh();
        assert!(app.git_refresh_busy());
        assert!(app.poll_interval() <= std::time::Duration::from_millis(50));
        wait(&mut app);
        assert!(app.flags.contains(AppFlags::GIT_REPO));
        assert_eq!(app.git_branch.as_deref(), Some("main"));
        assert!(app.git_dirty(), "the untracked file counts");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_synchronous_refresh_supersedes_the_background_one() {
        let d = repo("bg-start", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.start_git_refresh();
        assert!(app.git_refresh_busy());
        // Anything that needs git now reads it now; the older answer is dropped.
        git(&d, &["checkout", "-q", "-b", "topic"]);
        app.refresh_git();
        assert!(!app.git_refresh_busy());
        assert_eq!(app.git_branch.as_deref(), Some("topic"));
        app.tick();
        assert_eq!(app.git_branch.as_deref(), Some("topic"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_snapshot_of_a_root_the_app_left_is_dropped() {
        let d = repo("bg-reroot", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.start_git_refresh();
        app.root = PathBuf::from("/nonexistent-git-refresh");
        wait(&mut app);
        assert_eq!(app.git_branch, None);
        assert!(!app.flags.contains(AppFlags::GIT_REPO));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outside_a_repository_the_refresh_lands_as_no_repo() {
        let d = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-bg-norepo-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut app = App::new(d.clone(), Settings::default());
        app.start_git_refresh();
        wait(&mut app);
        assert!(!app.flags.contains(AppFlags::GIT_REPO));
        assert_eq!(app.git_branch, None);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// The diff gutter's mark count on the active tab.
    fn marks(app: &App) -> usize {
        app.editor
            .active_tab()
            .and_then(|t| t.editor.gutter_marks().map(Vec::len))
            .unwrap_or(0)
    }

    #[test]
    fn a_save_asks_for_a_refresh_and_does_not_run_git_itself() {
        let d = repo("bg-save", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.refresh_git();
        app.open_initial(&d.join("a.txt"));
        assert!(!app.git_dirty());
        app.on_key(vix_input::KeyEvent::new(
            vix_input::KeyCode::Char('x'),
            vix_input::KeyModifiers::NONE,
        ));
        app.run_action("file.save");
        // Nothing read yet: the save returned without a `git status`.
        assert!(app.git_refresh_job.is_none(), "no worker before the tick");
        assert!(app.git_refresh_busy(), "the loop ticks soon");
        assert!(!app.git_dirty(), "still the snapshot from before the save");
        assert!(app.poll_interval() <= std::time::Duration::from_millis(50));
        wait(&mut app);
        assert!(app.git_dirty(), "the saved change is listed once it lands");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_burst_of_requests_costs_one_run() {
        let d = repo("bg-burst", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        // Save All over three files, a rebase's commands: one request each.
        for _ in 0..3 {
            app.request_git_refresh();
        }
        app.poll_git_refresh();
        assert!(app.git_refresh_job.is_some(), "one run started");
        assert!(!app.git_refresh_wanted, "every request shares it");
        app.wait_for_git_refresh();
        app.poll_git_refresh();
        assert!(!app.git_refresh_busy(), "nothing else starts");
        assert!(app.flags.contains(AppFlags::GIT_REPO));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_request_while_a_refresh_runs_reads_again_after_it() {
        let d = repo("bg-again", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        // A refresh in flight that read the tree before the change below.
        let (tx, rx) = std::sync::mpsc::channel();
        app.git_refresh_job = Some(super::GitRefreshJob {
            rx,
            root: d.clone(),
        });
        std::fs::write(d.join("b.txt"), "new\n").unwrap();
        app.request_git_refresh();
        app.poll_git_refresh();
        assert!(app.git_refresh_wanted, "waits for the running one");
        tx.send(super::GitSnapshot {
            repo: true,
            branch: Some("main".into()),
            status: Vec::new(),
            slow_without_fsmonitor: None,
        })
        .unwrap();
        app.poll_git_refresh();
        assert!(!app.git_dirty(), "the first, older answer is installed");
        assert!(app.git_refresh_job.is_some(), "and a second run started");
        assert!(!app.git_refresh_wanted);
        wait(&mut app);
        assert!(app.git_dirty(), "the second run saw the new file");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_synchronous_refresh_satisfies_a_wanted_one() {
        let d = repo("bg-sync", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.request_git_refresh();
        app.refresh_git();
        assert!(!app.git_refresh_busy());
        app.poll_git_refresh();
        assert!(app.git_refresh_job.is_none(), "nothing left to run");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A commit made outside a git action (a terminal command, the user's own
    /// shell): once the refresh the finished command asked for lands, the
    /// gutter compares with the new HEAD, not the one before the commit.
    #[test]
    fn the_gutter_follows_a_commit_once_the_refresh_lands() {
        let d = repo("bg-gutter", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.refresh_git();
        app.open_initial(&d.join("a.txt"));
        app.on_key(vix_input::KeyEvent::new(
            vix_input::KeyCode::Char('x'),
            vix_input::KeyModifiers::NONE,
        ));
        app.run_action("file.save");
        app.refresh_git_gutter();
        assert_eq!(marks(&app), 1, "the saved edit differs from HEAD");
        git(&d, &["commit", "-q", "-am", "edit"]);
        app.request_git_refresh();
        wait(&mut app);
        app.refresh_git_gutter();
        assert_eq!(marks(&app), 0, "the new HEAD holds the edit");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A gutter against the saved file sees the save at once, before the
    /// background refresh lands.
    #[test]
    fn a_disk_gutter_sees_the_save_before_the_refresh_lands() {
        let d = repo("bg-disk", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());
        app.refresh_git();
        app.set_gutter_base("disk");
        app.open_initial(&d.join("a.txt"));
        app.on_key(vix_input::KeyEvent::new(
            vix_input::KeyCode::Char('x'),
            vix_input::KeyModifiers::NONE,
        ));
        app.refresh_git_gutter();
        assert_eq!(marks(&app), 1, "the unsaved edit");
        app.run_action("file.save");
        assert!(app.git_refresh_busy(), "the refresh has not landed");
        app.refresh_git_gutter();
        assert_eq!(marks(&app), 0, "compared with what was just saved");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn l1_git_refresh_wanted_and_disconnected_edges() {
        let d = repo("l1-git-ref", &[("a.txt", "one\n")]);
        let mut app = App::new(d.clone(), Settings::default());

        // wait_for_git_refresh with git_refresh_wanted == true runs synchronous refresh (L136-137)
        app.git_refresh_wanted = true;
        app.wait_for_git_refresh();
        assert!(!app.git_refresh_wanted);

        // wait_for_git_refresh with a dropped worker channel (L146)
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        app.git_refresh_job = Some(super::GitRefreshJob {
            root: d.clone(),
            rx,
        });
        app.wait_for_git_refresh();
        assert!(app.git_refresh_job.is_none());

        // land_git_refresh with a disconnected worker channel (L171-172)
        let (disc_tx, disc_rx) = std::sync::mpsc::channel();
        drop(disc_tx);
        app.git_refresh_job = Some(super::GitRefreshJob {
            root: d.clone(),
            rx: disc_rx,
        });
        app.land_git_refresh();
        assert!(app.git_refresh_job.is_none());

        let _ = std::fs::remove_dir_all(&d);
    }
}

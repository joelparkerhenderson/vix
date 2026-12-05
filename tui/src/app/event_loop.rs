//! The front-end-neutral half of startup and of the event loop. Both front
//! ends — the terminal loop in `src/main.rs` and the desktop GUI (`gui/`) —
//! call [`App::start`] once after constructing the `App`, then, per loop
//! iteration, [`App::tick`] before drawing and wait at most
//! [`App::poll_interval`] for the next input event. So startup and background
//! work (streamed commands, LSP/DAP traffic, async reparses, file watching,
//! auto-save, DB queries, …) behave identically in both; only reading input
//! and presenting a frame differ.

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

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use super::App;
use crate::cli::Cli;

impl App {
    /// Everything between [`App::new`] and the first frame that both front
    /// ends share: scripts and their trust prompt, key overrides, the
    /// first-run welcome screen, then whatever the command line asked to open
    /// (the tutor, file arguments, `-` for stdin, `--diff`) — or, with no file
    /// given, the previous session for this workspace.
    ///
    /// Git state is read in the background, not here: `refresh_git` shells
    /// out to `git` (T122: ~82ms of a ~96ms cold start), so this only starts
    /// [`App::start_git_refresh`] and [`App::tick`] installs its answer when
    /// it lands (T830). `App`'s git fields default to "no repo", which renders
    /// correctly in the meantime.
    ///
    /// # Errors
    /// Returns an error only when `-` was given and stdin could not be read.
    pub fn start(&mut self, cli: &Cli) -> io::Result<()> {
        self.load_scripts();
        self.maybe_prompt_script_trust();
        self.reload_project_env_quietly();
        self.refresh_cmake_segment();
        // T627: a trusted workspace's `.vix/settings.toml`, before any buffer
        // opens so the first ones already see it.
        self.load_project_settings();
        // Built-in language servers, for a workspace already trusted: only
        // an app actually started looks for them on PATH.
        self.lsp_probe.get_or_insert(super::trust::on_path);
        self.add_builtin_lsp_servers();
        self.resolve_key_overrides();
        // First-run welcome screen (no-op after it has been seen once).
        self.maybe_show_welcome();
        // What's New, once after a version change (T826); after the
        // welcome so a first launch shows only the welcome.
        self.maybe_show_whats_new();

        // Optional file argument(s): open each, focusing the last. A single `-`
        // reads stdin into a scratch buffer instead of opening a file named
        // "-". With no file given, reopen the previous session for this
        // workspace (if enabled).
        // Debugger breakpoints come back whatever was opened (T617).
        self.restore_breakpoints();
        // So do the bookmarks and their mnemonics (T936).
        self.restore_bookmarks();
        if cli.tutor {
            self.open_tutor();
        } else if cli.files.is_empty() {
            self.restore_session();
        } else if cli.files == [PathBuf::from("-")] {
            let mut content = String::new();
            io::Read::read_to_string(&mut io::stdin(), &mut content)?;
            self.open_stdin_buffer(&content);
        } else {
            for path in &cli.files {
                self.open_initial(path);
            }
        }

        // `--diff OLD NEW`: an editable side-by-side comparison (T660) — the
        // shape a `git difftool` driver invokes with. `num_args = 2` on the arg
        // guarantees exactly two paths here.
        if let Some(paths) = &cli.diff
            && let [old, new] = paths.as_slice()
        {
            self.open_compare_files(old, new);
        }
        // Show the restored breakpoints in the opened file's gutter.
        self.refresh_debug_markers();
        // Untitled buffers a crash or forced quit left behind (T629).
        self.offer_untitled_recovery();
        // A crash report the last run saved (`spec/crash-reports`).
        self.notice_crash_report();
        // Branch, changed files and the change gutter, off the UI thread (T830).
        self.start_git_refresh();
        Ok(())
    }

    /// Drain every background source into `App` state, ready for the next
    /// frame. Call once per loop iteration, before drawing.
    pub fn tick(&mut self) {
        // Drain any streamed output from a running command into the bottom dock,
        // and any finished dashboard metrics into the dashboard panel.
        self.poll_command();
        // Problems matched in task output, inline on the active buffer (T632).
        self.refresh_task_problem_texts();
        self.poll_editor_drag();
        self.poll_ai_replace();
        self.poll_acp();
        #[cfg(feature = "ai-agents")]
        self.poll_native_agents();
        self.poll_dashboard();
        self.poll_pomodoro();
        // PDF tabs (T803): finished opens, renders and text; renders to start.
        self.poll_pdf();
        self.poll_terminal();
        self.refresh_inline_blame();
        self.refresh_outline_dock();
        self.refresh_word_highlight();
        self.refresh_backlinks_follow();
        // Drain language-server messages (diagnostics, hover/definition/completion
        // responses) and sync the active document.
        self.poll_lsp();
        // A cleanup before commit whose language-server step timed out (T938).
        self.poll_commit_cleanup();
        // Inline ghost text (T618): debounce, request and collect.
        self.poll_ghost();
        // Code lenses (T726): notice edits, refresh when due, resolve visible.
        self.poll_code_lens();
        // Document colors and links (T621).
        self.poll_doc_extras();
        self.poll_dap();
        // Install any completed background reparse (large-file async highlighting).
        self.poll_parse();
        // While the undo tree previews a state (T638), that text is not the
        // user's: don't reload under it, save it, or back it up.
        if !self.undo_tree_previewing() {
            // Reload files changed on disk by another process (throttled internally).
            self.poll_file_changes();
            // Periodically save the active buffer when auto-save is on.
            self.poll_auto_save();
            // Back up unsaved buffers; show a pending recovery offer (T629).
            self.poll_hot_exit();
        }
        // Drain a finished HTTP response into a new tab.
        self.poll_http();
        // Drain a finished HL7 send's reply into a read-only tab.
        self.poll_hl7();
        // Drive a Cowork session: edits out, edits in, guests, presence.
        self.poll_cowork();
        // Drain a finished asynchronous DB query into the workbench.
        self.poll_db_query();
        // Drain a finished asynchronous DB connect/reconnect (Run H, T531).
        self.poll_db_connect();
        self.poll_db_reconnect();
        // Drain IM connection events into the inbox (T752).
        self.poll_im();
        // Kernel events: outputs into the dock, state into the status bar (T734c).
        self.poll_jupyter();
        // Finish a background remote connect or reconnect (T713).
        self.poll_remote();
        // The Large File Viewer's search result or pending goto (T733).
        self.poll_large_file();
        // Install a finished background file index (T845).
        self.poll_file_index();
        // Install the background git refresh `start` began (T830).
        self.poll_git_refresh();
        // A blame, file history or revision fetched in a partial clone (T800f).
        self.poll_git_fetch();
        // Hits of the background workspace search (T869).
        self.poll_workspace_search();
        // A workspace replace planned on a worker (T972).
        self.poll_replace_plan();
        // Screen-reader mode: keep the status message just shown.
        self.keep_status_message();
    }

    /// Whether something is streaming or in flight, so its output may land
    /// on any tick: the loop then waits 50 ms instead of 500 ms
    /// and draws every pass (T893).
    #[must_use]
    pub fn busy(&self) -> bool {
        #[cfg(feature = "ai-agents")]
        if self
            .native_panel
            .as_ref()
            .is_some_and(|p| p.panel.busy || p.active())
        {
            return true;
        }
        self.command_running()
            || self.ai_replace_running()
            || self.dashboard_loading()
            || self.lsp_busy()
            || self.commit_cleanup_pending()
            || self.pomodoro_running()
            || self.terminal_running()
            || self.dap_busy()
            || self.parse_busy()
            || self.http_running()
            || self.hl7_running()
            || self.cowork_active()
            || self.db_query_running()
            || self.db_connect_running()
            || self.db_reconnect_running()
            || self.editor_drag_active()
            || self.im_connected()
            || self.jupyter_busy()
            || self.large_file_busy()
            || self.file_index_busy()
            || self.git_refresh_busy()
            || self.inline_blame_busy()
            || self.git_fetch_busy()
            || self.workspace_search_busy()
            || self.replace_plan_job.is_some()
    }

    /// How long the loop may wait for input before ticking again: short
    /// while something is streaming or in flight (so its output appears
    /// promptly), otherwise just often enough to notice files changed on
    /// disk, auto-save and the clock box's seconds.
    #[must_use]
    pub fn poll_interval(&self) -> Duration {
        if self.busy() { BUSY_WAIT } else { IDLE_WAIT }
    }

    /// A cheap fingerprint of what idle work can change on screen, compared
    /// by [`crate::frame_gate`] after each tick so an idle wake that changed
    /// nothing draws nothing (T893): the status line, the Messages count,
    /// which overlays are open, every tab's text revision, dirty flag, path,
    /// cursor and scroll, the clock box's time while it shows, and
    /// [`App::request_frame`]'s count. Input and busy work draw anyway, so
    /// only what changes with neither needs to be here.
    #[must_use]
    pub fn frame_stamp(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.frame_requests.hash(&mut h);
        self.status.hash(&mut h);
        self.messages.items.len().hash(&mut h);
        self.visible.bits().hash(&mut h);
        for overlay in super::overlays::OVERLAYS {
            (overlay.open)(self).hash(&mut h);
        }
        self.editor.active.hash(&mut h);
        self.editor.tabs.len().hash(&mut h);
        for tab in &self.editor.tabs {
            tab.editor.revision().hash(&mut h);
            tab.dirty.hash(&mut h);
            tab.path.hash(&mut h);
            tab.editor.get_cursor().hash(&mut h);
            tab.editor.top_line().hash(&mut h);
        }
        if self.visible.contains(super::Visible::CLOCK) {
            for row in self.clock.rows(&crate::clock::now_local()) {
                row.value.ok().hash(&mut h);
            }
        }
        h.finish()
    }

    /// Ask for the next frame: a background answer (a language server or
    /// debug adapter event, an agent message, a rendered PDF page, a ghost
    /// suggestion, a remote connect) changed what is shown in a way
    /// [`App::frame_stamp`] does not otherwise see (T893).
    pub fn request_frame(&mut self) {
        self.frame_requests = self.frame_requests.wrapping_add(1);
    }
}

/// [`App::poll_interval`] while something is in flight.
pub(crate) const BUSY_WAIT: Duration = Duration::from_millis(50);

/// [`App::poll_interval`] with nothing in flight.
pub(crate) const IDLE_WAIT: Duration = Duration::from_millis(500);

#[cfg(test)]
mod l1_event_loop_tests {
    use crate::app::cov4::{app_at, temp};
    use clap::Parser as _;

    #[test]
    fn l1_start_cli_tutor_and_diff_branches() {
        let dir = temp("l1-evloop");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, "one\n").expect("write a");
        std::fs::write(&b, "two\n").expect("write b");

        // cli.tutor == true (L70) + cli.diff == Some([a, b]) (L87, L89)
        let mut app = app_at(&dir).with_session_path(dir.join("sess.toml"));
        let cli = crate::cli::Cli::try_parse_from([
            "vix",
            "--tutor",
            "--diff",
            &a.to_string_lossy(),
            &b.to_string_lossy(),
        ])
        .expect("parse cli");
        app.start(&cli).expect("start ok");
        assert!(app.compare.is_some());
        let tutor = app.tutor.take().expect("tutor opened");
        let _ = std::fs::remove_dir_all(&tutor.dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

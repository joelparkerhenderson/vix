//! Session and settings: persisting/loading `App`'s settings and
//! per-workspace session (`with_settings_path`/`with_session_path` for
//! test/embedder isolation), restoring a session on startup, capturing
//! and saving it, project-field bookkeeping, and the workspace chooser.
//!
//! Moved out of `app.rs` verbatim (T141, slice 5); mostly contiguous
//! (unlike git/scripts), plus a few outliers (`ensure_project_session_loaded`/
//! `fill_project_fields`, `open_workspace_chooser` and its
//! key/mouse handlers, `open_settings_file`). `App::new`/`build_core`
//! (the constructor itself) deliberately stayed in `app.rs`.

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

use crate::app::chooser::ChooserSlot;
use crate::geo::Geo;
use std::path::{Path, PathBuf};

use vix_input::{KeyCode, KeyEvent, MouseEvent};

use super::{
    App, AppFlags, Focus, ProjectHistory, Prompt, PromptKind, WorkspaceChooser, node_to_pane,
    pane_to_node,
};
use crate::explorer::Explorer;
use crate::settings::Settings;

impl App {
    /// Persist settings to [`App::settings_path`] when one is set, else to the
    /// user's config directory. Every in-app settings write goes through here so
    /// a run pointed at another config file never touches the user's.
    pub(super) fn store_settings(&self) -> Result<(), confy::ConfyError> {
        // With a project layer in effect, only the user's own settings and
        // in-app changes reach the user file, never the project's (T627).
        let settings = self.user_settings();
        match &self.settings_path {
            Some(path) => settings.save_to(path),
            None => settings.save(),
        }
    }

    /// [`App::store_settings`], but push a warning message instead of
    /// returning the error — for sites where the in-memory change already
    /// took effect and should be kept regardless of whether it could be
    /// persisted (Run H, T545: several such sites used to discard the
    /// error entirely via `let _ = self.store_settings();`).
    pub(super) fn store_settings_or_warn(&mut self) {
        if let Err(e) = self.store_settings() {
            self.messages.push(
                crate::messages::Level::Warn,
                t!("msg.settings_save_failed", error = e).to_string(),
            );
        }
    }

    /// Report that `Settings::try_load` failed before this `App` existed, so
    /// `main` can hand off what it caught (Run H, T537). `App::new` already
    /// received `Settings::default()` in that case (the caller's own
    /// fallback) — this only queues the message explaining why, called once,
    /// right after construction, before the first frame.
    pub fn warn_settings_load_failed(&mut self, error: &str) {
        self.messages.push(
            crate::messages::Level::Warn,
            t!("msg.settings_load_failed", error = error).to_string(),
        );
    }

    /// Persist this app's settings to `path` instead of the user's config
    /// directory. Builder form of `App::settings_path`, for tests and
    /// embedders that need an isolated config file.
    #[must_use]
    pub fn with_settings_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.settings_path = Some(path.into());
        self
    }

    /// Load the session from [`App::session_path`] when one is set, else
    /// from the user's config directory. Every in-app session read goes
    /// through here so a run pointed at another session file never touches
    /// the user's (same shape as [`App::store_settings`]).
    pub(super) fn load_session(&self) -> crate::session::Session {
        match &self.session_path {
            Some(path) => crate::session::Session::load_from(path),
            None => crate::session::Session::load(),
        }
    }

    /// [`App::store_session`], but surface a failure as a warning message.
    pub(super) fn store_session_or_warn(&mut self, session: &crate::session::Session) {
        if let Err(e) = self.store_session(session) {
            self.messages.push(
                crate::messages::Level::Warn,
                t!("msg.session_save_failed", error = e).to_string(),
            );
        }
    }

    /// Persist `session` to [`App::session_path`] when one is set, else to
    /// the user's config directory.
    pub(super) fn store_session(
        &self,
        session: &crate::session::Session,
    ) -> Result<(), confy::ConfyError> {
        match &self.session_path {
            Some(path) => session.save_to(path),
            None => session.save(),
        }
    }

    /// Persist this app's session to `path` instead of the user's config
    /// directory. Builder form of `App::session_path`, for tests and
    /// embedders that need an isolated session file (T132: this is what
    /// keeps a script-trust decision made in a test from ever touching the
    /// real developer's `session.toml`).
    #[must_use]
    pub fn with_session_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.session_path = Some(path.into());
        self
    }

    /// A stable string key for the current workspace root (canonicalized when
    /// possible, so symlinked paths map to one session entry).
    pub(super) fn session_key(&self) -> String {
        // A remote workspace is keyed by its `ssh://` name (T713), so its
        // state never mixes with a local folder of the same path.
        if let Some(key) = self.remote_session_key() {
            return key;
        }
        crate::authority::current()
            .canonicalize(&self.root)
            .unwrap_or_else(|_| self.root.clone())
            .to_string_lossy()
            .into_owned()
    }

    /// Reopen the previous session for this workspace: its open files, focused
    /// tab, and per-file cursor positions. No-op when session restore is
    /// disabled or there is no saved session for this root. Called by `main`
    /// only when no file was given on the command line.
    pub fn restore_session(&mut self) {
        if !self.settings.startup.restore_session {
            return;
        }
        let key = self.session_key();
        let session = self.load_session();
        let Some(ws) = session.workspace(&key).cloned() else {
            return;
        };
        let opened = self.apply_session(&ws);
        if opened > 0 {
            self.status = t!("status.session_restored", count = opened).to_string();
        }
    }

    /// Restore this workspace's saved debugger breakpoints (T617): the line
    /// breakpoints into the breakpoint table and the function breakpoints
    /// into the debugger. Called at startup whether or not files were named
    /// on the command line, so saving the session on exit never drops them.
    pub fn restore_breakpoints(&mut self) {
        let key = self.session_key();
        let Some(ws) = self.load_session().workspace(&key).cloned() else {
            return;
        };
        for rec in &ws.breakpoints {
            let mut bp = crate::dap::SourceBreakpoint::new(rec.line);
            bp.condition.clone_from(&rec.condition);
            bp.hit_condition.clone_from(&rec.hit_condition);
            bp.log_message.clone_from(&rec.log_message);
            self.breakpoints
                .entry(PathBuf::from(&rec.path))
                .or_default()
                .insert(rec.line, bp);
        }
        if !ws.function_breakpoints.is_empty() {
            let list = ws
                .function_breakpoints
                .iter()
                .map(|r| {
                    let mut f = crate::dap::FunctionBreakpoint::new(&r.name);
                    f.condition.clone_from(&r.condition);
                    f
                })
                .collect();
            self.dap.set_function_breakpoints(list);
        }
    }

    /// The breakpoints as session records, in a stable order.
    fn breakpoint_records(&self) -> Vec<crate::session::BreakpointRecord> {
        let mut paths: Vec<_> = self.breakpoints.iter().collect();
        paths.sort_by_key(|&(path, _)| path);
        paths
            .into_iter()
            .flat_map(|(path, points)| {
                points.values().map(|bp| crate::session::BreakpointRecord {
                    path: path.to_string_lossy().into_owned(),
                    line: bp.line,
                    condition: bp.condition.clone(),
                    hit_condition: bp.hit_condition.clone(),
                    log_message: bp.log_message.clone(),
                })
            })
            .collect()
    }

    /// Reopen the files/cursors/active tab described by `ws`, returning how many
    /// files were actually opened. Pure (no config IO) so it can be tested
    /// directly; the fresh app's blank untitled buffer is dropped once at least
    /// one real file is reopened.
    pub fn apply_session(&mut self, ws: &crate::session::WorkspaceSession) -> usize {
        let had_blank = match self.editor.tabs.as_slice() {
            [only] => only.path.is_none() && !only.dirty && only.text().trim().is_empty(),
            _ => false,
        };

        let mut opened = 0usize;
        // The saved files that opened, with their index in `ws.files`.
        let mut reopened: Vec<(usize, PathBuf)> = Vec::new();
        for (i, file) in ws.files.iter().enumerate() {
            let path = PathBuf::from(file);
            // A file that is gone, refused or only asking first (over the
            // size limit) has no tab, so its cursor goes nowhere (T965).
            if !crate::authority::current().is_file(&path) || !self.open_target(&path) {
                continue;
            }
            reopened.push((i, Self::canonical_target(&path)));
            if let Some(t) = self.editor.active_tab_mut() {
                let max = t.editor.code_ref().len_chars();
                let pos = ws.cursors.get(i).copied().unwrap_or(0).min(max);
                t.editor.set_cursor(pos);
                t.editor
                    .set_offset_y(ws.scrolls.get(i).copied().unwrap_or(0));
            }
            opened = opened.plus(1);
        }

        if opened > 0 {
            // The first reopened file normally takes over the blank tab
            // already (`Editor::open`); drop it only if it is still there.
            if had_blank && self.editor.tabs.first().is_some_and(|t| t.path.is_none()) {
                self.editor.tabs.remove(0);
            }
            // The focused file by identity, not position: the next saved one
            // that opened when it did not, else the one before.
            let focus = reopened
                .iter()
                .find(|(i, _)| *i >= ws.active)
                .or_else(|| reopened.last())
                .and_then(|(_, path)| {
                    self.editor.tabs.iter().position(|t| {
                        t.path
                            .as_deref()
                            .is_some_and(|p| &Self::canonical_target(p) == path)
                    })
                });
            if let Some(tab) = focus {
                self.editor.active = tab;
            }
            // Restore the split only when every file reopened cleanly, so the
            // recorded pane index still lines up with the tab order.
            if had_blank && opened == ws.files.len() {
                self.restore_split(ws);
            }
        }
        opened
    }

    /// Rebuild the editor split recorded in `ws`, if any. Leaves index into the
    /// reopened files, which (after a clean restore) match the tab order.
    fn restore_split(&mut self, ws: &crate::session::WorkspaceSession) {
        let Some(s) = ws.split.as_ref() else { return };
        let count = self.editor.tabs.len();
        let tree = node_to_pane(&s.tree, count);
        if tree.leaf_count() < 2 {
            return;
        }
        self.editor.focused_leaf = s.focused.min(tree.leaf_count().minus(1));
        if let Some(tab) = tree.leaf_tab(self.editor.focused_leaf) {
            self.editor.active = tab.min(count.minus(1));
        }
        self.editor.split_root = Some(tree);
    }

    /// Capture the current open files, focused tab, and cursor positions as a
    /// [`WorkspaceSession`](crate::session::WorkspaceSession). Untitled and image
    /// tabs are skipped, and so are files under an `ephemeral_paths` glob
    /// (T662). Pure (no config IO) so it can be tested directly.
    #[must_use]
    pub fn workspace_session(&self) -> crate::session::WorkspaceSession {
        let ephemeral =
            vix_fileops::PathPatterns::new(&self.settings.editor_behavior.ephemeral_paths);
        let mut files = Vec::new();
        let mut cursors = Vec::new();
        let mut scrolls = Vec::new();
        let mut active = 0;
        // Map each editor tab index to its position in `files` (None for skipped
        // untitled/image tabs), so the split's pane index can be translated.
        let mut tab_to_file: Vec<Option<usize>> = Vec::with_capacity(self.editor.tabs.len());
        for (i, tab) in self.editor.tabs.iter().enumerate() {
            let Some(path) = tab.path.as_ref().filter(|p| {
                !tab.is_image() && !tab.is_pdf() && !tab.is_remote() && !ephemeral.matches(p)
            }) else {
                tab_to_file.push(None);
                continue;
            };
            if i == self.editor.active {
                active = files.len();
            }
            tab_to_file.push(Some(files.len()));
            files.push(path.to_string_lossy().into_owned());
            cursors.push(tab.editor.get_cursor());
            scrolls.push(tab.editor.get_offset_y());
        }
        let split = self.editor.split_root.as_ref().and_then(|root| {
            let tree = pane_to_node(root, &tab_to_file)?;
            Some(crate::session::SplitSession {
                tree,
                focused: self.editor.focused_leaf,
            })
        });
        crate::session::WorkspaceSession {
            root: self.session_key(),
            files,
            active,
            cursors,
            scrolls,
            split,
            visits: 0, // filled/incremented by Session::set_workspace
            last_visit: jiff::ZonedDateTime::now().timestamp().as_second(),
            breakpoints: self.breakpoint_records(),
            function_breakpoints: self
                .dap
                .function_breakpoints()
                .iter()
                .map(|f| crate::session::FunctionBreakpointRecord {
                    name: f.name.clone(),
                    condition: f.condition.clone(),
                })
                .collect(),
            // The project.* cache/history fields are filled in by
            // `save_session`, which has the full picture (this run's
            // in-memory copy vs. the prior on-disk save); left at their
            // defaults here.
            ..Default::default()
        }
    }

    /// Capture the current session and persist it to the per-workspace store.
    /// Also carries the project command cache/history forward: unchanged
    /// when this run never loaded it (see
    /// [`App::ensure_project_session_loaded`]), else this run's in-memory
    /// copy.
    ///
    /// # Errors
    ///
    /// Returns the underlying write error (Run H, T544: callers used to
    /// discard it via `let _ = ...`, unlike the identically-shaped
    /// `store_settings`/its own callers, which have always surfaced theirs).
    pub(super) fn save_session(&self) -> Result<(), confy::ConfyError> {
        let mut ws = self.workspace_session();
        let key = self.session_key();
        let mut session = self.load_session();
        if let Some(prior) = session.workspace(&key) {
            Self::carry_forward_project_fields(&mut ws, prior);
        }
        if self.flags.contains(AppFlags::PROJECT_SESSION_LOADED) {
            self.fill_project_fields(&mut ws);
        }
        session.set_workspace(ws);
        self.store_session(&session)?;
        // Bookmarks are a key beside the sessions (T936).
        self.store_bookmarks()
    }

    /// Load this workspace root's persisted project command cache, history,
    /// and last-run command from the session store, at most once per run.
    /// A no-op once already loaded (whether or not a saved session existed).
    pub(super) fn ensure_project_session_loaded(&mut self) {
        if self.flags.contains(AppFlags::PROJECT_SESSION_LOADED) {
            return;
        }
        self.flags.insert(AppFlags::PROJECT_SESSION_LOADED);
        let key = self.session_key();
        let Some(ws) = self.load_session().workspace(&key).cloned() else {
            return;
        };
        self.project_command_cache = crate::tasks::lifecycle::LifecycleCommands {
            configure: ws.project_cmd_configure,
            compile: ws.project_cmd_compile,
            test: ws.project_cmd_test,
            install: ws.project_cmd_install,
            package: ws.project_cmd_package,
            run: ws.project_cmd_run,
        };
        self.project_history = ProjectHistory {
            configure: ws.project_history_configure,
            compile: ws.project_history_compile,
            test: ws.project_history_test,
            install: ws.project_history_install,
            package: ws.project_history_package,
            run: ws.project_history_run,
        };
        self.project_last_command = ws.project_last_command;
        // Only the command string is stored: it runs at the root (T817).
        self.project_last_run = None;
    }

    /// Write this run's in-memory project cache/history/last-command into
    /// `ws`. Only called when `project_session_loaded` — see
    /// [`App::carry_forward_project_fields`].
    fn fill_project_fields(&self, ws: &mut crate::session::WorkspaceSession) {
        ws.project_cmd_configure
            .clone_from(&self.project_command_cache.configure);
        ws.project_cmd_compile
            .clone_from(&self.project_command_cache.compile);
        ws.project_cmd_test
            .clone_from(&self.project_command_cache.test);
        ws.project_cmd_install
            .clone_from(&self.project_command_cache.install);
        ws.project_cmd_package
            .clone_from(&self.project_command_cache.package);
        ws.project_cmd_run
            .clone_from(&self.project_command_cache.run);
        ws.project_history_configure
            .clone_from(&self.project_history.configure);
        ws.project_history_compile
            .clone_from(&self.project_history.compile);
        ws.project_history_test
            .clone_from(&self.project_history.test);
        ws.project_history_install
            .clone_from(&self.project_history.install);
        ws.project_history_package
            .clone_from(&self.project_history.package);
        ws.project_history_run.clone_from(&self.project_history.run);
        ws.project_last_command
            .clone_from(&self.project_last_command);
    }

    /// Open the recent-projects chooser from the saved session, excluding the
    /// current workspace. Reports when there is nowhere else to switch to.
    pub(super) fn open_workspace_chooser(&mut self) {
        let current = self.session_key();
        let now = jiff::ZonedDateTime::now().timestamp().as_second();
        let roots: Vec<String> = self
            .load_session()
            .frecency_ordered(now)
            .into_iter()
            .filter(|r| *r != current)
            .collect();
        if roots.is_empty() {
            self.status = t!("status.no_recent_projects").to_string();
            return;
        }
        self.chooser
            .open_workspace(WorkspaceChooser { roots, selected: 0 });
    }

    /// Handle a key in the workspace chooser: Up/Down move (wrapping), Enter switches to the
    /// highlighted workspace root, Esc closes.
    pub(super) fn workspace_chooser_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.workspace_mut() {
                    let n = c.roots.len();
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.workspace_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, c.roots.len());
                }
            }
            KeyCode::Enter => self.switch_to_selected_workspace(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the workspace chooser: clicking a row switches to that
    /// workspace.
    pub(super) fn workspace_chooser_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.workspace_mut()
            && idx < c.roots.len()
        {
            c.selected = idx;
            self.switch_to_selected_workspace();
        }
    }

    /// Re-root the app at `new_root`: persist the current session, restart the
    /// LSP, rebuild the explorer, reset the tabs, refresh git, and restore the new
    /// workspace's saved session.
    ///
    /// `folders` is the full workspace-folder set to reopen with (T123f) —
    /// pass `&[]` for a plain single-root switch (just `new_root`), or the
    /// whole list from a multi-folder workspace file, so every folder is in
    /// the fresh `Lsp`'s own `initialize` from the start rather than added
    /// one at a time after the fact.
    pub(super) fn switch_workspace(&mut self, new_root: &Path, folders: &[PathBuf]) {
        if let Err(e) = self.save_session() {
            self.messages.push(
                crate::messages::Level::Warn,
                t!("msg.session_save_failed", error = e).to_string(),
            );
        }
        self.reroot_workspace(new_root, folders);
        self.status = t!("status.project_switched", path = new_root.display()).to_string();
    }

    /// [`App::switch_workspace`] without saving the old session first (the
    /// remote open saves it before the authority changes, T713).
    pub(super) fn reroot_workspace(&mut self, new_root: &Path, folders: &[PathBuf]) {
        // Drop the old workspace's project settings layer before the root
        // changes; the new workspace's is merged once it has (T627).
        if self.project_settings.is_some() {
            let user = self.user_settings().into_owned();
            self.project_settings = None;
            let old = self.settings.clone();
            self.apply_settings(&old, user);
        }
        // Another workspace is another context: forget the last FHIR
        // result (T805), and the old project's task commands and
        // breakpoints (T964).
        self.fhir_forget();
        self.forget_project_state();
        self.lsp.shutdown();
        self.lsp_synced.clear();
        self.root = new_root.to_path_buf();
        self.reset_file_index();
        self.workspace_folders = if folders.is_empty() {
            vec![new_root.to_path_buf()]
        } else {
            folders.to_vec()
        };
        self.explorer = Explorer::new(new_root.to_path_buf());
        self.load_project_settings();
        self.lsp = crate::lsp::Lsp::new(
            self.lsp_allowed(),
            self.settings.lsp_servers.clone(),
            &self.workspace_folders,
        );
        self.add_builtin_lsp_servers();
        self.editor.close_all();
        self.refresh_git();
        let key = self.session_key();
        if let Some(ws) = self.load_session().workspace(&key).cloned() {
            self.apply_session(&ws);
        }
        self.restore_bookmarks();
        self.restore_breakpoints();
        self.focus = Focus::Editor;
    }

    /// Drop what belongs to one project: its cached and recent task
    /// commands and its breakpoints. The new project's own are read from its
    /// session entry, so nothing carries over to be saved under it (T964).
    fn forget_project_state(&mut self) {
        self.flags.remove(AppFlags::PROJECT_SESSION_LOADED);
        self.project_command_cache = crate::tasks::lifecycle::LifecycleCommands::default();
        self.project_history = ProjectHistory::default();
        self.project_last_command = None;
        self.project_last_run = None;
        self.breakpoints.clear();
        self.dap.set_function_breakpoints(Vec::new());
    }

    /// Open the user's settings file in the editor. Saves the current settings
    /// first so the file exists (and reflects in-app changes) before opening.
    pub(super) fn open_settings_file(&mut self) {
        let Some(path) = self.settings_file_path() else {
            self.status = t!("status.settings_no_path").to_string();
            return;
        };
        // T545 (Run H): this used to be `let _ = self.store_settings();` --
        // opening the file for editing right after a failed save silently
        // means the file on disk doesn't yet reflect in-app changes, with no
        // indication anything went wrong.
        self.store_settings_or_warn();
        self.with_jump(|s| {
            s.open_path(&path, false);
            s.focus = Focus::Editor;
        });
    }

    /// The settings file this app reads and writes: [`App::settings_path`]
    /// when set, else the user's `config.toml` (`None` when its location
    /// can't be determined).
    pub(super) fn settings_file_path(&self) -> Option<PathBuf> {
        self.settings_path.clone().or_else(Settings::config_path)
    }

    /// Whether `path` names the settings file, comparing canonical paths when
    /// both resolve (so a symlinked config directory still matches).
    pub(super) fn is_settings_file(&self, path: &Path) -> bool {
        let Some(config) = self.settings_file_path() else {
            return false;
        };
        let canon = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        canon(path) == canon(&config)
    }

    /// `vix.reload_settings`, and the hook `App::save` runs after writing the
    /// settings file (T626) or the project settings file (T627): re-read the
    /// user file, merge the project file over it again, and apply it live. A load failure (a
    /// TOML syntax error, say) keeps the current settings and posts an error
    /// message instead of falling back to defaults.
    pub(super) fn reload_settings_from_disk(&mut self) {
        let Some(path) = self.settings_file_path() else {
            self.status = t!("status.settings_no_path").to_string();
            return;
        };
        match Settings::try_load_from(&path) {
            Ok(user) => {
                // T627: the project file (when trusted) layers over it again.
                let new = self.layer_project_settings(user);
                let old = std::mem::take(&mut self.settings);
                self.apply_settings(&old, new);
                self.status = t!("status.settings_reloaded").to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.settings_reload_failed", error = e).to_string()),
        }
    }

    /// Install `new` as the live settings and re-resolve what was derived
    /// from them at startup (T626): theme, keymap, locale and time zone, each
    /// only when its setting changed from `old` (theme and locale are
    /// process-global), the editor's open-size limit (`large_file_mb`) and
    /// read-only path globs, then rebuild the menus.
    pub(super) fn apply_settings(&mut self, old: &Settings, new: Settings) {
        self.settings = new;
        // The editor keeps its own copies of these two (T847).
        self.editor.max_text_bytes = Self::max_text_bytes(&self.settings, self.open_thresholds);
        if old.editor_behavior.read_only_paths != self.settings.editor_behavior.read_only_paths {
            self.editor.read_only_paths =
                vix_fileops::PathPatterns::new(&self.settings.editor_behavior.read_only_paths);
        }
        let themes = Self::available_custom_themes();
        if Self::effective_theme(old) != Self::effective_theme(&self.settings) {
            Self::apply_saved_theme_from(&Self::effective_theme(&self.settings), &themes);
            self.editor.refresh_theme();
            self.theme_preview = None;
        }
        if old.keymap != self.settings.keymap {
            self.validate_keymap();
            self.reset_keymap_modes();
        }
        if old.locale != self.settings.locale
            && let Some(loc) = crate::locale_model::by_code(&self.settings.locale)
        {
            rust_i18n::set_locale(loc.code);
            self.relocalize_scripts();
        }
        if old.time_zone != self.settings.time_zone {
            let _ = crate::time_zone_model::set_active(&self.settings.time_zone);
        }
        if old.clipboard_provider != self.settings.clipboard_provider {
            crate::clipboard::configure(
                crate::clipboard::Provider::parse(&self.settings.clipboard_provider),
                crate::clipboard::Environment::current(),
            );
        }
        crate::menu::set_theme_names(crate::theme_model::theme_names(&themes));
        crate::menu::set_action_filter(crate::capability::is_available);
    }

    /// Open the **Vix → Export Settings…** prompt (T555).
    pub(super) fn open_export_settings_prompt(&mut self) {
        self.prompt = Some(Prompt::new(
            PromptKind::ExportSettings,
            t!("prompt.export_settings").to_string(),
        ));
    }

    /// Open the **Vix → Import Settings…** prompt (T555).
    pub(super) fn open_import_settings_prompt(&mut self) {
        self.prompt = Some(Prompt::new(
            PromptKind::ImportSettings,
            t!("prompt.import_settings").to_string(),
        ));
    }

    /// `PromptKind::ExportSettings`'s accept handler: bundle the current
    /// settings and write them to `input` (resolved relative to the
    /// workspace root). Empty input is a no-op.
    pub(super) fn export_settings(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        let path = self.resolve(input);
        let bundle = crate::settings_bundle::collect(&self.settings);
        match crate::settings_bundle::write(&bundle, &path) {
            Ok(()) => {
                self.status = t!("status.settings_exported", path = path.display()).to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.settings_export_failed", error = e).to_string()),
        }
    }

    /// `PromptKind::ImportSettings`'s accept handler: read a bundle from
    /// `input` (resolved relative to the workspace root) and write every
    /// entry back to its real location (backing up any file it replaces
    /// first). Empty input is a no-op.
    pub(super) fn import_settings(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        let path = self.resolve(input);
        match crate::settings_bundle::read(&path) {
            Ok(bundle) => {
                let outcomes = crate::settings_bundle::apply(&bundle);
                let written = outcomes
                    .iter()
                    .filter(|(_, outcome, _)| {
                        *outcome != crate::settings_bundle::EntryOutcome::Skipped
                    })
                    .count();
                let preserved = outcomes.iter().any(|(_, _, preserved)| *preserved);
                self.status = t!("status.settings_imported", count = written).to_string();
                if preserved {
                    self.messages
                        .warn(t!("msg.settings_import_command_fields_preserved").to_string());
                }
            }
            Err(e) => self
                .messages
                .error(t!("msg.settings_import_failed", error = e).to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::*;
    use crate::messages::Level;
    use ratatui::layout::Rect;

    /// Write `name` under `dir` with `text` and return its path.
    fn file(dir: &Path, name: &str, text: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    /// A path under a regular file, so every write to it fails.
    fn unwritable(dir: &Path) -> PathBuf {
        let blocker = file(dir, "blocker", "x");
        blocker.join("child.toml")
    }

    #[test]
    fn settings_are_stored_to_the_chosen_path_and_a_failed_store_warns() {
        let dir = temp("sess-settings");
        let path = dir.join("cfg").join("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut app = app_at(&dir).with_settings_path(&path);
        app.store_settings().unwrap();
        assert!(path.is_file());
        let before = app.messages.items.len();
        app.store_settings_or_warn();
        assert_eq!(app.messages.items.len(), before, "success is silent");

        let mut bad = app_at(&dir).with_settings_path(unwritable(&dir));
        bad.store_settings_or_warn();
        let m = bad.messages.items.last().expect("a warning");
        assert!(matches!(m.level, Level::Warn));
        assert!(
            m.text.starts_with(
                t!("msg.settings_save_failed", error = "")
                    .to_string()
                    .trim_end()
            )
        );
    }

    #[test]
    fn a_settings_load_failure_is_queued_as_a_warning() {
        let dir = temp("sess-loadfail");
        let mut app = app_at(&dir);
        app.warn_settings_load_failed("bad toml at line 3");
        let m = app.messages.items.last().unwrap();
        assert!(matches!(m.level, Level::Warn));
        assert_eq!(
            m.text,
            t!("msg.settings_load_failed", error = "bad toml at line 3").to_string()
        );
    }

    #[test]
    fn a_session_that_cannot_be_written_warns_and_a_good_one_round_trips() {
        let dir = temp("sess-store");
        let app = app_at(&dir);
        let mut ws = app.workspace_session();
        ws.visits = 0;
        let mut session = crate::session::Session::default();
        session.set_workspace(ws);
        assert!(app.store_session(&session).is_ok());
        assert!(app.load_session().workspace(&app.session_key()).is_some());

        let mut bad = app_at(&dir).with_session_path(unwritable(&dir));
        bad.store_session_or_warn(&session);
        let m = bad.messages.items.last().expect("a warning");
        assert!(matches!(m.level, Level::Warn));
        assert!(
            m.text.starts_with(
                t!("msg.session_save_failed", error = "")
                    .to_string()
                    .trim_end()
            )
        );
    }

    #[test]
    fn the_session_key_is_the_canonical_workspace_root() {
        let dir = temp("sess-key");
        let app = app_at(&dir);
        assert_eq!(
            app.session_key(),
            dunce::canonicalize(&dir).unwrap().to_string_lossy()
        );
    }

    #[test]
    fn a_session_captures_files_cursors_and_the_active_tab_but_skips_untitled_and_ephemeral() {
        let dir = temp("sess-capture");
        let a = file(&dir, "a.txt", "alpha text");
        let b = file(&dir, "b.txt", "bravo text");
        let tmp = file(&dir, "scratch.tmp", "temp");
        let mut s = crate::settings::Settings::default();
        s.editor_behavior.ephemeral_paths = vec!["**/*.tmp".to_string()];
        let mut app = app_with(&dir, s);
        app.open_path(&a, false);
        app.open_path(&tmp, false);
        app.open_path(&b, false);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(4);
        app.editor.new_tab_with_content("untitled");
        let ws = app.workspace_session();
        assert_eq!(
            ws.files,
            vec![
                a.to_string_lossy().into_owned(),
                b.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(ws.cursors, vec![0, 4]);
        assert_eq!(ws.root, app.session_key());
        assert!(ws.split.is_none());
    }

    #[test]
    fn saving_and_restoring_reopens_the_files_with_cursors_and_reports_the_count() {
        let dir = temp("sess-restore");
        let a = file(&dir, "a.txt", "alpha text");
        let b = file(&dir, "b.txt", "bravo text");
        let mut app = app_at(&dir);
        app.open_path(&a, false);
        app.open_path(&b, false);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(3);
        app.save_session().unwrap();

        let mut fresh = app_at(&dir);
        fresh.restore_session();
        assert_eq!(
            fresh.status,
            t!("status.session_restored", count = 2).to_string()
        );
        let paths: Vec<_> = fresh
            .editor
            .tabs
            .iter()
            .filter_map(|t| t.path.clone())
            .collect();
        assert_eq!(paths, vec![a, b]);
        assert_eq!(fresh.editor.tabs.len(), 2, "the blank tab was dropped");
        assert_eq!(
            fresh.editor.active_tab_mut().unwrap().editor.get_cursor(),
            3
        );

        // Restore can be switched off.
        let mut s = crate::settings::Settings::default();
        s.startup.restore_session = false;
        let mut off = app_with(&dir, s);
        off.restore_session();
        assert_eq!(off.editor.tabs.len(), 1);
        assert!(off.editor.tabs[0].path.is_none());
        // With nothing saved for a workspace, restore does nothing.
        let other = temp("sess-restore-none");
        let mut none = app_at(&other);
        let status = none.status.clone();
        none.restore_session();
        assert_eq!(none.status, status);
        assert_eq!(none.editor.tabs.len(), 1);
    }

    #[test]
    fn applying_a_session_skips_missing_files_clamps_cursors_and_active_tab() {
        let dir = temp("sess-apply");
        let a = file(&dir, "a.txt", "short");
        let mut app = app_at(&dir);
        let ws = crate::session::WorkspaceSession {
            root: app.session_key(),
            files: vec![
                a.to_string_lossy().into_owned(),
                dir.join("gone.txt").to_string_lossy().into_owned(),
            ],
            cursors: vec![999],
            scrolls: vec![0],
            active: 9,
            ..Default::default()
        };
        assert_eq!(app.apply_session(&ws), 1);
        assert_eq!(app.editor.tabs.len(), 1);
        assert_eq!(app.editor.active_tab_mut().unwrap().editor.get_cursor(), 5);
        // A session whose files are all gone opens nothing and keeps the blank tab.
        let mut app2 = app_at(&temp("sess-apply-none"));
        let ws2 = crate::session::WorkspaceSession {
            files: vec!["/definitely/not/here.txt".into()],
            ..Default::default()
        };
        assert_eq!(app2.apply_session(&ws2), 0);
        assert_eq!(app2.editor.tabs.len(), 1);
    }

    #[test]
    fn project_commands_and_history_survive_a_session_round_trip() {
        let dir = temp("sess-project");
        let mut app = app_at(&dir);
        app.ensure_project_session_loaded();
        app.ensure_project_session_loaded(); // second call is a no-op
        app.project_command_cache.compile = Some("make all".into());
        app.project_command_cache.test = Some("make check".into());
        app.project_history.run = vec!["./a.out".into()];
        app.project_history.compile = vec!["make".into()];
        app.project_last_command = Some("make all".into());
        app.save_session().unwrap();

        let mut fresh = app_at(&dir);
        fresh.ensure_project_session_loaded();
        assert_eq!(
            fresh.project_command_cache.compile.as_deref(),
            Some("make all")
        );
        assert_eq!(
            fresh.project_command_cache.test.as_deref(),
            Some("make check")
        );
        assert_eq!(fresh.project_history.run, vec!["./a.out".to_string()]);
        assert_eq!(fresh.project_history.compile, vec!["make".to_string()]);
        assert_eq!(fresh.project_last_command.as_deref(), Some("make all"));

        // A run that never loaded the project fields carries the saved ones forward.
        let idle = app_at(&dir);
        idle.save_session().unwrap();
        let mut again = app_at(&dir);
        again.ensure_project_session_loaded();
        assert_eq!(
            again.project_command_cache.compile.as_deref(),
            Some("make all")
        );
        assert_eq!(again.project_last_command.as_deref(), Some("make all"));
    }

    #[test]
    fn the_workspace_chooser_lists_other_recent_roots_and_switches_to_one() {
        let dir = temp("sess-chooser");
        let other = temp("sess-chooser-other");
        file(&other, "marker.txt", "m");
        // Record `other` as a recently-visited workspace.
        let other_app = app_at(&other).with_session_path(dir.join("session.toml"));
        other_app.save_session().unwrap();
        let mut app = app_at(&dir);
        app.open_workspace_chooser();
        let chooser = app.chooser.workspace().expect("chooser opens");
        assert_eq!(
            chooser.roots,
            vec![
                dunce::canonicalize(&other)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            ]
        );

        app.on_key(code(KeyCode::Down));
        app.on_key(code(KeyCode::Up));
        app.on_key(code(KeyCode::Tab));
        assert!(app.chooser.workspace().is_some());
        app.on_key(code(KeyCode::Esc));
        assert!(app.chooser.workspace().is_none());

        app.open_workspace_chooser();
        app.layout.chooser = Rect::new(0, 0, 40, 5);
        app.on_mouse(click(1, 3)); // below the one row: nothing
        assert!(app.chooser.workspace().is_some());
        app.on_mouse(click(1, 0));
        assert!(app.chooser.workspace().is_none());
        assert_eq!(app.root, dunce::canonicalize(&other).unwrap());
        assert_eq!(
            app.status,
            t!(
                "status.project_switched",
                path = dunce::canonicalize(&other).unwrap().display()
            )
            .to_string()
        );
        assert_eq!(app.focus, Focus::Editor);
    }

    #[test]
    fn the_workspace_chooser_reports_when_there_is_nowhere_else_to_go() {
        let dir = temp("sess-chooser-none");
        let mut app = app_at(&dir);
        app.open_workspace_chooser();
        assert_eq!(app.status, t!("status.no_recent_projects").to_string());
        assert!(app.chooser.workspace().is_none());
    }

    #[test]
    fn changing_the_keymap_resets_pending_chord_state() {
        let dir = temp("sess-apply-settings");
        let mut s = crate::settings::Settings::default();
        s.keymap = "emacs".into();
        let mut app = app_with(&dir, s);
        app.emacs_chord = crate::app::EmacsChord::CtrlX;
        app.vim_cmd = Some("w".into());
        let old = app.settings.clone();
        let mut new = old.clone();
        new.keymap = "vi".into();
        app.apply_settings(&old, new);
        assert_eq!(app.settings.keymap, "vi");
        assert_eq!(app.emacs_chord, crate::app::EmacsChord::None);
        assert!(app.vim_cmd.is_none());
    }

    #[test]
    fn export_writes_a_bundle_and_import_reports_a_missing_bundle() {
        let dir = temp("sess-bundle");
        let mut app = app_at(&dir);
        let status = app.status.clone();
        app.export_settings("");
        app.import_settings("");
        assert_eq!(app.status, status);
        app.export_settings("bundle.json");
        let path = dir.join("bundle.json");
        assert!(path.is_file());
        assert_eq!(
            app.status,
            t!("status.settings_exported", path = path.display()).to_string()
        );
        app.export_settings("no-such-dir/sub/bundle.json");
        assert!(
            app.messages.items.last().unwrap().text.starts_with(
                t!("msg.settings_export_failed", error = "")
                    .to_string()
                    .trim_end()
            )
        );
        app.import_settings("missing.json");
        assert!(
            app.messages.items.last().unwrap().text.starts_with(
                t!("msg.settings_import_failed", error = "")
                    .to_string()
                    .trim_end()
            )
        );
    }

    #[test]
    fn the_settings_prompts_open_with_their_kinds() {
        let dir = temp("sess-prompts");
        let mut app = app_at(&dir);
        app.open_export_settings_prompt();
        assert!(matches!(
            app.prompt.as_ref().unwrap().kind,
            PromptKind::ExportSettings
        ));
        app.open_import_settings_prompt();
        assert!(matches!(
            app.prompt.as_ref().unwrap().kind,
            PromptKind::ImportSettings
        ));
    }

    #[test]
    fn a_path_outside_the_config_directory_is_not_the_settings_file() {
        let dir = temp("sess-isfile");
        let app = app_at(&dir);
        assert!(!app.is_settings_file(&dir.join("config.toml")));
        let real = app.settings_file_path().expect("settings path");
        assert!(app.is_settings_file(&real));
    }

    #[test]
    fn import_settings_applies_an_empty_bundle_and_ignores_blank_input() {
        let dir = temp("sess-import-empty");
        let mut app = app_at(&dir);
        let before = app.status.clone();
        app.import_settings("");
        assert_eq!(app.status, before);
        let bundle_path = dir.join("empty.vix-settings");
        std::fs::write(&bundle_path, r#"{"format":1,"entries":{}}"#).unwrap();
        app.import_settings(&bundle_path.display().to_string());
        assert_eq!(
            app.status,
            t!("status.settings_imported", count = 0).to_string()
        );
    }

    #[test]
    fn k4_session_edge_branches() {
        let dir = temp("k4-session");
        // session_key fallback when root does not exist on disk
        let ghost = dir.join("nonexistent-root");
        let mut app = app_at(&ghost);
        assert!(app.session_key().contains("nonexistent-root"));

        // apply_session with 2 open tabs (hits `_ => false` in had_blank)
        app.editor.new_tab_with_content("one");
        app.editor.new_tab_with_content("two");
        let ws = crate::session::WorkspaceSession::default();
        assert_eq!(app.apply_session(&ws), 0);

        // restore_session when workspace session exists on disk with 0 open files (L161)
        let sess_file = dir.join("empty-sess.toml");
        let mut app2 = app_at(&dir).with_session_path(&sess_file);
        let mut empty_sess = crate::session::Session::default();
        let empty_ws = crate::session::WorkspaceSession {
            root: app2.session_key(),
            ..crate::session::WorkspaceSession::default()
        };
        empty_sess.set_workspace(empty_ws);
        app2.store_session(&empty_sess)
            .expect("store empty session");
        app2.restore_session();

        // switch_workspace warning when session_path is a directory
        let sess_dir = dir.join("sess-is-dir");
        std::fs::create_dir_all(&sess_dir).expect("mkdir");
        app2.session_path = Some(sess_dir.clone());
        let before = app2.messages.items.len();
        app2.switch_workspace(&dir, &[]);
        assert!(
            app2.messages.items.len() > before,
            "the session write failure is reported"
        );
        assert!(sess_dir.is_dir());

        // apply_settings when theme and time_zone differ from `old` (restoring defaults!) -> L625
        let mut old = Settings::default();
        old.theme = "light".into();
        old.time_zone = "America/New_York".into();
        let new = Settings::default();
        app2.apply_settings(&old, new);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T964: switching workspaces leaves the old project's task commands and
    /// breakpoints behind, and brings back the new one's own.
    #[test]
    fn task_commands_and_breakpoints_stay_with_their_project() {
        let dir = temp("sess-t964");
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let mut app = app_at(&a).with_session_path(dir.join("session.toml"));
        let source = a.join("x.rs");
        app.breakpoints
            .entry(source.clone())
            .or_default()
            .insert(3, crate::dap::SourceBreakpoint::new(3));
        app.dap
            .set_function_breakpoints(vec![crate::dap::FunctionBreakpoint::new("main")]);
        app.ensure_project_session_loaded();
        app.project_command_cache.test = Some("make a".to_string());
        app.project_history.test = vec!["make a".to_string()];
        app.project_last_command = Some("make a".to_string());
        let none_of_a = |app: &App| {
            assert!(app.breakpoints.is_empty());
            assert_eq!(app.dap.function_breakpoints(), []);
            assert_eq!(app.project_command_cache.test, None);
            assert_eq!(app.project_history.test, Vec::<String>::new());
            assert_eq!(app.project_last_command, None);
        };

        app.switch_workspace(&b, &[]);
        none_of_a(&app);
        app.ensure_project_session_loaded();
        none_of_a(&app);
        app.save_session().unwrap();

        app.switch_workspace(&a, &[]);
        assert!(
            app.breakpoints
                .get(&source)
                .is_some_and(|m| m.contains_key(&3))
        );
        assert_eq!(app.dap.function_breakpoints().len(), 1);
        app.ensure_project_session_loaded();
        assert_eq!(app.project_command_cache.test.as_deref(), Some("make a"));
        assert_eq!(app.project_last_command.as_deref(), Some("make a"));

        app.switch_workspace(&b, &[]);
        none_of_a(&app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The name of the focused tab's file, and its cursor.
    fn focused(app: &mut App) -> (String, usize) {
        let tab = app.editor.active_tab_mut().expect("tab");
        let name = tab
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        (name, tab.editor.get_cursor())
    }

    /// T965: a session file that no longer opens shifts neither the focus
    /// nor another file's cursor, and is not counted.
    #[test]
    fn restore_focuses_the_saved_file_when_another_is_gone() {
        let dir = temp("sess-t965");
        let paths: Vec<String> = ["a.txt", "b.txt", "c.txt"]
            .iter()
            .map(|n| file(&dir, n, "0123456789").to_string_lossy().into_owned())
            .collect();
        let ws = |active| crate::session::WorkspaceSession {
            files: paths.clone(),
            active,
            cursors: vec![1, 2, 3],
            scrolls: vec![0, 0, 0],
            ..Default::default()
        };
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        let mut app = app_at(&dir);
        assert_eq!(app.apply_session(&ws(1)), 2);
        assert_eq!(focused(&mut app), ("b.txt".to_string(), 2));

        // The focused file itself is gone: the next one that opened.
        let mut app = app_at(&dir);
        assert_eq!(app.apply_session(&ws(0)), 2);
        assert_eq!(focused(&mut app), ("b.txt".to_string(), 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T965: a file that only asks (over the size limit) is not counted as
    /// opened, so cancelling leaves the blank tab, and its cursor goes to no
    /// other file.
    #[test]
    fn restore_of_a_file_that_asks_first_keeps_a_tab() {
        let dir = temp("sess-t965-large");
        let big = file(&dir, "big.txt", &"x".repeat(2 * 1024 * 1024));
        let mut settings = crate::settings::Settings::default();
        settings.editor_behavior.large_file_mb = 1;
        let mut app = app_with(&dir, settings);
        let ws = crate::session::WorkspaceSession {
            files: vec![big.to_string_lossy().into_owned()],
            cursors: vec![5],
            ..Default::default()
        };
        assert_eq!(app.apply_session(&ws), 0);
        assert!(app.confirm.is_some());
        app.on_key(key('n'));
        assert_eq!(app.editor.tabs.len(), 1);
        assert_eq!(focused(&mut app), (String::new(), 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

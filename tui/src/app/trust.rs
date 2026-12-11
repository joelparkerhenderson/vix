//! The workspace trust prompt (T132, T627): one persisted decision per
//! workspace that both `.vix/scripts/` and `.vix/settings.toml` wait on.
//!
//! Moved out of `scripts.rs` (T627) so the prompt exists in every build: a
//! build without the `script` capability still has project settings to
//! trust. The script half (`project_script_count`, `load_scripts`) is a
//! no-op in such a build (`scripts_off.rs`).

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

use vix_input::{KeyCode, KeyEvent};

use super::{App, ScriptTrustPrompt};

impl App {
    /// Whether this workspace's project scripts and settings are trusted:
    /// the persisted decision from a prior [`App::accept_script_trust`]/
    /// [`App::decline_script_trust`], or `false` if never yet asked.
    pub(super) fn project_scripts_trusted(&self) -> bool {
        self.load_session()
            .workspace(&self.session_key())
            .is_some_and(|w| w.scripts_trusted == Some(true))
    }

    /// Whether the user explicitly declined to trust this workspace (never
    /// asked is not declined). The VS Code import refuses to save then (T821).
    pub(super) fn project_trust_declined(&self) -> bool {
        self.load_session()
            .workspace(&self.session_key())
            .is_some_and(|w| w.scripts_trusted == Some(false))
    }

    /// Queue the trust prompt if this workspace has project scripts or a
    /// project settings file and it has never been decided either way —
    /// called once at startup ([`App::start`], right after
    /// [`App::load_scripts`]). A prior explicit decline is deliberately
    /// **not** re-asked here (that would defeat the point of persisting "no"
    /// at all, asking again every single launch) — `script.reload` re-checks
    /// even after a decline instead, so a user who changes their mind has a
    /// way to be asked again without every ordinary startup re-asking too. A
    /// no-op when there's nothing to ask about or the answer is already on
    /// file (either way).
    pub fn maybe_prompt_script_trust(&mut self) {
        let decided = self
            .load_session()
            .workspace(&self.session_key())
            .is_some_and(|w| w.scripts_trusted.is_some());
        if !decided {
            self.queue_script_trust_prompt_if_any();
        }
    }

    /// Re-check trust even after a prior explicit decline — called by
    /// `script.reload`, so a user who changes their mind about an already-
    /// declined workspace has a way to be asked again (just reload)
    /// without every ordinary startup re-asking too.
    #[cfg(feature = "script")]
    pub(super) fn maybe_reprompt_script_trust(&mut self) {
        if !self.project_scripts_trusted() {
            self.queue_script_trust_prompt_if_any();
        }
    }

    /// Queue the trust prompt if `.vix/scripts/` has at least one script or
    /// `.vix/settings.toml` exists, unconditionally — the shared tail of
    /// [`App::maybe_prompt_script_trust`]/`maybe_reprompt_script_trust`,
    /// which differ only in *when* they're willing to call this. Never for
    /// a remote workspace, whose project files are not read (T714).
    fn queue_script_trust_prompt_if_any(&mut self) {
        if self.remote_host().is_some() {
            return;
        }
        let count = self.project_script_count();
        let settings = vix_settings::project_settings_path(&self.root).is_file();
        let env = vix_project_env::needs_trust(&self.root, Self::user_env_file().as_deref());
        if count > 0 || settings || env {
            self.script_trust = Some(ScriptTrustPrompt {
                count,
                settings,
                env,
                language_server: None,
            });
            self.script_trust_opened_at = Some(std::time::Instant::now());
        }
    }

    /// Whether `name` is a program on `PATH`, by [`App::lsp_probe`] (never,
    /// when it is unset).
    fn program_on_path(&self, name: &str) -> bool {
        self.lsp_probe.is_some_and(|probe| probe(name))
    }

    /// Whether this workspace gets the built-in language servers
    /// ([`crate::lsp::defaults`]): only a trusted local workspace with
    /// language servers on, since a server like rust-analyzer runs the
    /// project's build scripts.
    fn builtin_lsp_allowed(&self) -> bool {
        self.lsp_allowed() && self.remote_host().is_none() && self.project_scripts_trusted()
    }

    /// The built-in language servers to add for a file with extension `ext`:
    /// those of its languages not looked up yet since the last
    /// [`App::add_builtin_lsp_servers`] (each is marked looked up, found or
    /// not), when this workspace gets built-ins at all. Only that language's
    /// candidates are looked up on `PATH`, each a `stat` per `PATH` entry
    /// (T830).
    ///
    /// Each language's alternatives are tried in order, the `lsp_preferred`
    /// one first; its additions are added when this project configures them
    /// (Ruff, Biome). A language with none of its alternatives installed, or
    /// an addition the project configures but that is not installed, gets a
    /// Messages warning saying how to install it (T907).
    pub(super) fn builtin_lsp_servers_for(&mut self, ext: &str) -> Vec<vix_settings::LspServer> {
        let Some(resolved) = self.builtin_lsp.as_mut() else {
            return Vec::new();
        };
        let fresh: Vec<&'static crate::lsp::defaults::Builtin> =
            crate::lsp::defaults::for_extension(ext)
                .filter(|b| resolved.insert(b.language_id))
                .collect();
        let user = &self.settings.lsp_servers;
        let mut servers: Vec<vix_settings::LspServer> = Vec::new();
        // (language id, program) of each server that is not installed.
        let mut missing: Vec<(&'static str, &'static str)> = Vec::new();
        // T1002: a language the user's own `lsp_servers` covers runs that
        // command; when its program is not there, say so once, here, rather
        // than only in the LSP status panel.
        let mut configured_missing: Vec<(&'static str, String)> = Vec::new();
        for b in fresh.iter().filter(|b| b.covered_by(user)) {
            let programs = user
                .iter()
                .filter(|s| {
                    s.extensions
                        .iter()
                        .any(|e| b.extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
                })
                .filter_map(|s| s.command.first());
            for program in programs {
                let found = if std::path::Path::new(program).components().count() > 1 {
                    std::path::Path::new(program).is_file()
                } else {
                    self.program_on_path(program)
                };
                if !found && !configured_missing.iter().any(|(_, p)| p == program) {
                    configured_missing.push((b.language_id, program.clone()));
                }
            }
        }
        for (language, program) in configured_missing {
            self.messages.warn(
                t!(
                    "msg.lsp_configured_missing",
                    language = language,
                    program = program
                )
                .to_string(),
            );
        }
        for b in fresh.iter().filter(|b| !b.covered_by(user)) {
            let preferred = self
                .settings
                .lsp_preferred
                .get(b.language_id)
                .map(String::as_str);
            match b.resolve_preferring(user, preferred, |p| self.program_on_path(p)) {
                Some(server) => servers.push(server),
                None => missing.push((b.language_id, b.suggested_program(preferred))),
            }
            for a in crate::lsp::defaults::additions_for(b.language_id) {
                if !a.used_in(&self.root) {
                    continue;
                }
                if self.program_on_path(a.program()) {
                    servers.push(a.server());
                } else {
                    missing.push((a.language_id, a.program()));
                }
            }
        }
        for (language, program) in missing {
            let Some(install) = crate::lsp::defaults::install_hint(program) else {
                continue;
            };
            self.messages.warn(
                t!(
                    "msg.lsp_builtin_missing",
                    language = language,
                    program = program,
                    install = install
                )
                .to_string(),
            );
        }
        // A CMake workspace points clangd at its build directory's
        // `compile_commands.json` (T799).
        if servers
            .iter()
            .any(|s| s.command.first().is_some_and(|p| p == "clangd"))
        {
            let args = self.cmake_clangd_args();
            for s in servers
                .iter_mut()
                .filter(|s| s.command.first().is_some_and(|p| p == "clangd"))
            {
                s.command.extend(args.iter().cloned());
            }
        }
        servers
    }

    /// Decide whether this workspace gets the built-in language servers (at
    /// startup, when the trust prompt is accepted, on a workspace switch or a
    /// language-server rebuild) and add those for the files already open.
    ///
    /// Nothing is looked up on `PATH` for a language with no open file:
    /// [`App::add_builtin_lsp_server_for`] adds a language's server when its
    /// first file opens. Looking up all twelve programs at startup cost a
    /// trusted workspace tens of milliseconds on a long `PATH` (T830).
    pub(super) fn add_builtin_lsp_servers(&mut self) {
        self.builtin_lsp = self
            .builtin_lsp_allowed()
            .then(std::collections::HashSet::new);
        if self.builtin_lsp.is_none() {
            return;
        }
        let open: Vec<std::path::PathBuf> = self
            .editor
            .tabs
            .iter()
            .filter_map(|t| t.path.clone())
            .collect();
        for path in open {
            self.add_builtin_lsp_server_for(&path);
        }
    }

    /// Add the built-in language server for `path`'s language, if this
    /// workspace gets built-ins and that language was not looked up yet.
    pub(super) fn add_builtin_lsp_server_for(&mut self, path: &std::path::Path) {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        let servers = self.builtin_lsp_servers_for(ext);
        if !servers.is_empty() {
            self.lsp.add_configs(servers);
        }
    }

    /// Look `path`'s built-in languages up again (LSP → Restart Server, after
    /// installing a server the warning named): forget that they were looked
    /// up and add what is installed now. A server already configured is not
    /// added twice.
    pub(crate) fn refresh_builtin_lsp_servers_for(&mut self, path: &std::path::Path) {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        let Some(resolved) = self.builtin_lsp.as_mut() else {
            return;
        };
        for b in crate::lsp::defaults::for_extension(ext) {
            resolved.remove(b.language_id);
        }
        self.add_builtin_lsp_server_for(path);
    }

    /// Before each language-server poll: add the built-in server for the
    /// active file's language if it was not looked up yet, whatever opened
    /// the file (a session restore, a jump, a script). Allocates nothing
    /// once the language has been looked up.
    pub(super) fn add_builtin_lsp_server_for_active(&mut self) {
        let Some(resolved) = self.builtin_lsp.as_ref() else {
            return;
        };
        let Some(path) = self.editor.active_tab().and_then(|t| t.path.as_deref()) else {
            return;
        };
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        if crate::lsp::defaults::for_extension(ext).all(|b| resolved.contains(b.language_id)) {
            return;
        }
        let path = path.to_path_buf();
        self.add_builtin_lsp_server_for(&path);
    }

    /// After a file opens: if a built-in language server would handle it but
    /// this workspace has no trust decision yet, ask (the prompt names the
    /// server). Nothing starts until the answer is yes.
    pub(super) fn maybe_prompt_lsp_trust(&mut self, path: &std::path::Path) {
        if self.script_trust.is_some()
            || !self.lsp_allowed()
            || self.remote_host().is_some()
            || self
                .load_session()
                .workspace(&self.session_key())
                .is_some_and(|w| w.scripts_trusted.is_some())
        {
            return;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        let Some(server) = crate::lsp::defaults::program_for_preferring(
            &self.settings.lsp_servers,
            &self.settings.lsp_preferred,
            ext,
            |p| self.program_on_path(p),
        ) else {
            return;
        };
        self.script_trust = Some(ScriptTrustPrompt {
            count: self.project_script_count(),
            settings: vix_settings::project_settings_path(&self.root).is_file(),
            env: vix_project_env::needs_trust(&self.root, Self::user_env_file().as_deref()),
            language_server: Some(server),
        });
        self.script_trust_opened_at = Some(std::time::Instant::now());
    }

    /// Trust this workspace: persist the decision, then load its project
    /// scripts and apply its project settings (both were skipped so far,
    /// since [`App::project_scripts_trusted`] was false until now).
    fn accept_script_trust(&mut self) {
        if self.script_trust.take().is_none() {
            return;
        }
        self.set_scripts_trusted(Some(true));
        self.reload_project_env_quietly();
        self.load_scripts();
        self.resolve_key_overrides();
        self.load_project_settings();
        self.add_builtin_lsp_servers();
        self.status = t!("status.scripts_trusted").to_string();
    }

    /// Decline this workspace's project scripts and settings: persist the
    /// decision (so startup doesn't ask again every launch) and leave them
    /// unloaded.
    fn decline_script_trust(&mut self) {
        if self.script_trust.take().is_none() {
            return;
        }
        self.set_scripts_trusted(Some(false));
        self.status = t!("status.scripts_not_trusted").to_string();
    }

    /// Persist this workspace's trust decision to the session store,
    /// without disturbing anything else already saved for it (open files,
    /// project command history, …) or counting as a workspace "open".
    fn set_scripts_trusted(&mut self, trusted: Option<bool>) {
        let key = self.session_key();
        let mut session = self.load_session();
        session.set_scripts_trusted(&key, trusted);
        self.store_session_or_warn(&session);
    }

    /// Keys for the trust prompt: only an explicit `y` trusts and loads;
    /// `n`/`Esc` declines; anything else (Enter included) is ignored. Keys
    /// within [`SCRIPT_TRUST_KEY_GUARD`](super::SCRIPT_TRUST_KEY_GUARD) of the
    /// prompt opening are dropped too (T655): the prompt appears at startup
    /// or on reload, so an Enter or `y` typed ahead of it must not approve a
    /// hostile clone's `.vix/scripts/` or `.vix/settings.toml`.
    pub(super) fn script_trust_key(&mut self, key: KeyEvent) {
        // The keymap's quit chord quits without answering (T932): no
        // decision is recorded, so nothing is trusted and the question comes
        // back next time; the usual unsaved-changes prompt still runs. Not
        // guarded, since quitting approves nothing.
        if self.is_quit_chord(&key) {
            self.script_trust = None;
            self.script_trust_opened_at = None;
            self.run_action("file.quit");
            return;
        }
        if self
            .script_trust_opened_at
            .is_some_and(|t| t.elapsed() < super::SCRIPT_TRUST_KEY_GUARD)
        {
            return;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => self.accept_script_trust(),
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.decline_script_trust(),
            _ => {}
        }
    }
}

/// The real [`App::lsp_probe`]: a program on the authority's `PATH`.
pub(super) fn on_path(name: &str) -> bool {
    crate::authority::current().which(name).is_some()
}

//! Format Document and format-on-save through the user's own Prettier
//! (T683). Pure process plumbing lives in `vix_format_tool::prettier`; this
//! file decides *when* it applies and writes the result back to the buffer.
//!
//! A project-local `node_modules/.bin/prettier` is project-controlled code,
//! so it is used only in a workspace the user trusted (the same persisted
//! decision that gates project scripts, T132). Otherwise only a `PATH`
//! Prettier is considered.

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

use std::path::{Path, PathBuf};

use vix_format_tool::prettier::{self, PrettierError};

use super::App;

/// What [`App::prettier_format_active`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PrettierOutcome {
    /// Prettier is not configured for this file; the caller should fall back
    /// to the language server.
    NotApplicable,
    /// Prettier ran and the buffer now holds its output.
    Formatted,
    /// Prettier was wanted but could not run; the status line says why.
    Failed,
}

impl App {
    /// Whether this workspace's project-local tools are trusted (the
    /// persisted script-trust decision, T132).
    pub(super) fn workspace_trusted(&self) -> bool {
        // A remote workspace also needs its own trust (T714).
        !self.remote_untrusted()
            && self
                .load_session()
                .workspace(&self.session_key())
                .is_some_and(|w| w.scripts_trusted == Some(true))
    }

    /// The configured Prettier path for `path`, or why there is none.
    fn prettier_binary(&self, path: &Path) -> Result<PathBuf, PrettierError> {
        // Even a globally installed `prettier` executes project-local JS
        // configs and plugins (`.prettierrc.js`, `prettier.config.mjs`, etc.)
        // in the file's directory, so never run Prettier in an untrusted
        // workspace.
        let trusted = self.workspace_trusted();
        if !trusted {
            return Err(PrettierError::NotFound);
        }
        prettier::resolve_binary(path, std::env::var_os("PATH").as_deref(), trusted)
            .ok_or(PrettierError::NotFound)
    }

    /// Format the active buffer with Prettier when `save.prettier_languages`
    /// lists its language. Sets the status line on every outcome.
    pub(super) fn prettier_format_active(&mut self) -> PrettierOutcome {
        let Some(path) = self.active_path() else {
            return PrettierOutcome::NotApplicable;
        };
        if !prettier::is_enabled_for(&path, &self.settings.save.prettier_languages) {
            return PrettierOutcome::NotApplicable;
        }
        let text = self
            .editor
            .active_tab()
            .map_or_default(crate::editor::Tab::text);
        match self.prettier_format_text(&path, &text) {
            Ok(out) => {
                self.apply_prettier_output(&out);
                self.status = t!("status.formatted").to_string();
                PrettierOutcome::Formatted
            }
            Err(e) => {
                self.status = match e {
                    PrettierError::NotFound if !self.workspace_trusted() => {
                        t!("status.prettier_missing_untrusted").to_string()
                    }
                    PrettierError::NotFound => t!("status.prettier_missing").to_string(),
                    PrettierError::TimedOut => t!("status.prettier_timeout").to_string(),
                    other => t!("status.prettier_failed", error = other.to_string()).to_string(),
                };
                PrettierOutcome::Failed
            }
        }
    }

    /// Run Prettier on `text`, the content of `path`; the caller has
    /// checked that `save.prettier_languages` lists the file's language.
    /// Also used by the cleanup before commit (T938) on files not open.
    pub(super) fn prettier_format_text(
        &self,
        path: &Path,
        text: &str,
    ) -> Result<String, PrettierError> {
        self.prettier_binary(path).and_then(|bin| {
            #[cfg(feature = "tasks")]
            {
                prettier::format(&bin, path, text, prettier::TIMEOUT)
            }
            #[cfg(not(feature = "tasks"))]
            {
                let _ = (bin, text);
                Err(PrettierError::NotFound)
            }
        })
    }

    /// Replace the active buffer with `out`, keeping the caret in range.
    fn apply_prettier_output(&mut self, out: &str) {
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        if t.text() == out {
            return;
        }
        let caret = t.editor.get_cursor().min(out.chars().count());
        t.editor.set_content(out);
        t.editor.set_cursor(caret);
        t.dirty = true;
        t.preview = false;
    }

    /// Format-on-save through Prettier. Returns `true` when Prettier owns
    /// this file (success or failure), so the language-server path is
    /// skipped; the plain save already wrote the file, so on success the
    /// formatted buffer is written once more.
    pub(super) fn prettier_format_on_save(&mut self) -> bool {
        match self.prettier_format_active() {
            PrettierOutcome::NotApplicable => false,
            PrettierOutcome::Failed => true,
            PrettierOutcome::Formatted => {
                if self.editor.active_tab().is_some_and(|t| t.dirty) {
                    self.write_active_to_disk();
                    self.status = t!("status.formatted").to_string();
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod k4_prettier_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn k4_prettier_edge_branches() {
        let dir = temp("k4-prettier");
        let mut app = app_at(&dir);

        // No active path -> NotApplicable
        app.editor.new_tab_with_content("let x = 1;\n");
        assert_eq!(app.prettier_format_active(), PrettierOutcome::NotApplicable);

        // apply_prettier_output when output matches buffer -> no-op (not dirty)
        app.editor.active_tab_mut().expect("tab").dirty = false;
        app.apply_prettier_output("let x = 1;\n");
        assert!(!app.editor.active_tab().expect("tab").dirty);

        // apply_prettier_output with no active tab -> no-op
        app.editor.tabs.clear();
        app.apply_prettier_output("abc");

        // prettier_format_on_save when enabled and untrusted (PrettierOutcome::Failed -> true)
        let js = dir.join("app.js");
        std::fs::write(&js, "const a=1;\n").expect("write");
        app.open_path(&js, false);
        app.settings.save.prettier_languages = vec!["javascript".into()];
        assert!(app.prettier_format_on_save());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

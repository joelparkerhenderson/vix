//! Project environment activation (T667): resolve the workspace's venv /
//! direnv / mise environment and publish it for everything Vix spawns.
//!
//! Trust gate: `direnv`/`mise` run project-controlled code, so they are
//! resolved only when the workspace's trust decision (T132, persisted in the
//! session store) is a recorded "yes". See `crates/vix-project-env/spec`.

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

impl App {
    /// The status-bar segment naming the active environment source (T667),
    /// empty when none is active.
    pub(crate) fn project_env_segment(&self) -> String {
        self.project_env_source
            .zip(self.project_env_label.as_deref())
            .map_or_default(|(_, label)| {
                format!("{}   ", t!("ui.project_env_indicator", source = label))
            })
    }

    /// The user-level detector file (`env.toml` beside the settings file).
    pub(crate) fn user_env_file() -> Option<std::path::PathBuf> {
        vix_settings::Settings::config_path().and_then(|p| p.parent().map(|d| d.join("env.toml")))
    }

    /// Resolve and publish the environment; returns what was blocked, if
    /// anything, so the caller can say so.
    fn resolve_project_env(&mut self) -> Option<vix_project_env::Source> {
        let user_file = Self::user_env_file();
        let resolved =
            vix_project_env::resolve(&self.root, self.workspace_trusted(), user_file.as_deref());
        self.project_env_source = resolved.env.as_ref().map(|e| e.source);
        self.project_env_extra = resolved
            .env
            .as_ref()
            .map_or_default(|e| e.command_env.keys().cloned().collect::<Vec<_>>().join(", "));
        self.project_env_label = resolved.env.as_ref().map(|e| e.label().to_string());
        vix_project_env::set_active(resolved.env);
        resolved.blocked
    }

    /// Startup / trust-accepted variant: no status message unless something
    /// was activated.
    pub(crate) fn reload_project_env_quietly(&mut self) {
        self.resolve_project_env();
    }

    /// Format the status message for `project.reload_env`.
    fn project_env_status_text(
        source: Option<vix_project_env::Source>,
        blocked: Option<vix_project_env::Source>,
        label: &str,
        extra: &str,
    ) -> String {
        match (source, blocked) {
            (_, Some(source)) => {
                t!("status.project_env_untrusted", source = source.label()).to_string()
            }
            (Some(_), None) if !extra.is_empty() => t!(
                "status.project_env_active_extra",
                source = label,
                names = extra
            )
            .to_string(),
            (Some(_), None) => t!("status.project_env_active", source = label).to_string(),
            (None, None) => t!("status.project_env_none").to_string(),
        }
    }

    /// `project.reload_env`: re-resolve the environment for later spawns and
    /// report the outcome.
    pub(crate) fn reload_project_env(&mut self) {
        let blocked = self.resolve_project_env();
        let label = self.project_env_label.clone().unwrap_or_default();
        self.status = Self::project_env_status_text(
            self.project_env_source,
            blocked,
            &label,
            &self.project_env_extra,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_env_status_text_covers_every_outcome() {
        let s = vix_project_env::Source::Venv;
        assert_ne!(App::project_env_status_text(None, Some(s), "", ""), "");
        assert!(App::project_env_status_text(Some(s), None, ".venv", "direnv").contains("direnv"));
        assert!(App::project_env_status_text(Some(s), None, ".venv", "").contains(".venv"));
        assert_ne!(App::project_env_status_text(None, None, "", ""), "");

        let dir = crate::app::cov4::temp("l1-proj-env");
        let mut app = crate::app::cov4::app_at(&dir);
        app.project_env_source = Some(s);
        app.project_env_label = Some(".venv".to_string());
        assert!(app.project_env_segment().contains(".venv"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

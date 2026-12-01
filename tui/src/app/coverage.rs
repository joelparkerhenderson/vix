//! Tools → Load Coverage File… / Toggle Coverage Gutter (T210): parse an
//! LCOV or Cobertura XML coverage report (`vix-coverage`) and paint
//! covered/uncovered/partial bars in the editor's gutter-sign column, reusing
//! the git diff gutter's `(line, Color)` mark mechanism
//! (`Editor::set_gutter_marks`). The two share that one column, so only one
//! shows at a time: while the coverage gutter is visible, `refresh_git_gutter`
//! is skipped for the active tab (see `src/ui.rs`'s call site).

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

use super::{App, Prompt, PromptKind};

impl App {
    /// Open the **Tools → Load Coverage File…** prompt, pre-filled from the
    /// `coverage_path` setting when one is configured.
    pub(super) fn open_load_coverage_prompt(&mut self) {
        let prefill = self.settings.coverage_path.clone();
        self.prompt = Some(
            Prompt::new(
                PromptKind::LoadCoverageFile,
                t!("prompt.load_coverage_file").to_string(),
            )
            .with_input(prefill),
        );
    }

    /// `PromptKind::LoadCoverageFile`'s accept handler: read and parse
    /// `input` (resolved relative to the workspace root), then show the
    /// coverage gutter for the active tab. Empty input is a no-op.
    pub(super) fn load_coverage_file(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        let path = self.resolve(input);
        match crate::authority::current().read_to_string(&path) {
            Ok(text) => {
                let report = vix_coverage::parse(&text);
                let files = report.file_count();
                self.coverage = Some(report);
                self.visible.set(crate::app::Visible::COVERAGE, true);
                self.refresh_coverage_gutter();
                self.status = t!("status.coverage_loaded", files = files).to_string();
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.coverage_load_failed", error = e).to_string());
            }
        }
    }

    /// **Tools → Toggle Coverage Gutter**: show/hide the gutter for the
    /// already-loaded report without re-parsing it. A no-op status message
    /// when nothing has been loaded yet.
    pub(super) fn toggle_coverage_gutter(&mut self) {
        if self.coverage.is_none() {
            self.status = t!("status.coverage_not_loaded").to_string();
            return;
        }
        self.visible.toggle(crate::app::Visible::COVERAGE);
        if self.visible.contains(crate::app::Visible::COVERAGE) {
            self.refresh_coverage_gutter();
            self.status = t!("status.coverage_shown").to_string();
        } else {
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.clear_gutter_marks();
            }
            self.status = t!("status.coverage_hidden").to_string();
        }
    }

    /// Whether a coverage report is currently loaded (regardless of whether
    /// the gutter is shown or has been toggled off).
    #[must_use]
    pub fn has_coverage(&self) -> bool {
        self.coverage.is_some()
    }

    /// Whether the coverage gutter should be drawn right now: a report is
    /// loaded and it hasn't been toggled off. `src/ui.rs`'s per-frame refresh
    /// checks this to decide between the coverage gutter and the git diff
    /// gutter -- they share one gutter-sign column, so only one shows.
    #[must_use]
    pub fn coverage_gutter_active(&self) -> bool {
        self.visible.contains(crate::app::Visible::COVERAGE) && self.coverage.is_some()
    }

    /// [`Self::refresh_coverage_gutter`] for the per-frame call in
    /// `ui::draw`: does nothing unless the active tab or its content changed
    /// since the last refresh (T597). Loading a report or toggling the gutter
    /// calls `refresh_coverage_gutter` directly, which always recomputes.
    pub fn refresh_coverage_gutter_if_stale(&mut self) {
        if self.coverage_key == self.active_revision_key() {
            return;
        }
        self.refresh_coverage_gutter();
    }

    /// Recompute the coverage gutter for the active tab from the loaded
    /// report. No-op when the gutter isn't visible (`src/ui.rs`'s call site
    /// only calls this when it is) or the active tab's path isn't in the
    /// report.
    pub fn refresh_coverage_gutter(&mut self) {
        if !self.visible.contains(crate::app::Visible::COVERAGE) {
            return;
        }
        self.coverage_key = self.active_revision_key();
        let Some(report) = &self.coverage else {
            return;
        };
        let signs: Vec<(usize, std::borrow::Cow<'static, str>, &'static str)> = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .and_then(|t| t.path.as_deref())
            .and_then(|p| report.lines_for(p))
            .map_or_default(|lines| {
                lines
                    .iter()
                    .filter_map(|(&line, &hit)| {
                        let (hex, glyph) = coverage_sign(hit);
                        line.checked_sub(1).map(|i| (i, hex, glyph))
                    })
                    .collect()
            });
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.set_gutter_signs(
                signs
                    .iter()
                    .map(|(line, hex, glyph)| (*line, hex.as_ref(), *glyph))
                    .collect(),
            );
        }
    }
}

/// The gutter sign for a coverage-gutter line hit: its color (green
/// covered, red uncovered, yellow partial -- the git diff gutter's
/// added/deleted/modified colors, theme state colors included, so the two
/// gutters share one palette) and a glyph that tells the hits apart without
/// color: the plain bar covered, `~` partial, `!` uncovered
/// (`spec/accessibility`).
fn coverage_sign(hit: vix_coverage::Hit) -> (std::borrow::Cow<'static, str>, &'static str) {
    use crate::theme::Semantic;
    match hit {
        vix_coverage::Hit::Covered => (super::state_hex(Semantic::Added, "#3fb950"), "\u{258e}"),
        vix_coverage::Hit::Uncovered => (super::state_hex(Semantic::Deleted, "#f85149"), "!"),
        vix_coverage::Hit::Partial => (super::state_hex(Semantic::Modified, "#d29922"), "~"),
    }
}

#[cfg(test)]
mod k4_coverage_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn k4_coverage_edge_branches() {
        let glyphs = [
            vix_coverage::Hit::Covered,
            vix_coverage::Hit::Partial,
            vix_coverage::Hit::Uncovered,
        ]
        .map(|h| coverage_sign(h).1);
        assert_eq!(glyphs, ["\u{258e}", "~", "!"], "told apart without color");

        let dir = temp("k4-cov");
        let mut app = app_at(&dir);

        // refresh_coverage_gutter when COVERAGE is hidden -> L114
        app.visible.remove(crate::app::Visible::COVERAGE);
        app.refresh_coverage_gutter();

        // refresh_coverage_gutter when COVERAGE is shown but report is None -> L118
        app.visible.insert(crate::app::Visible::COVERAGE);
        app.coverage = None;
        app.refresh_coverage_gutter();

        // refresh_coverage_gutter with a report and no active tab -> L134
        app.coverage = Some(vix_coverage::Report::default());
        app.editor.tabs.clear();
        app.refresh_coverage_gutter();

        // toggle_coverage_gutter turning OFF with no active tab -> L76
        app.visible.insert(crate::app::Visible::COVERAGE);
        app.toggle_coverage_gutter();
        assert!(!app.visible.contains(crate::app::Visible::COVERAGE));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! FHIR client (T684): the request prompt and the Bundle viewer overlay. The
//! networking half lives in `fhir_http.rs` (feature `http`); everything here is
//! terminal state only and compiles without it, so a minimal build inspects a
//! local Bundle (T811).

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

use vix_input::{KeyCode, KeyEvent, MouseEvent};

use super::picker_panels::{list_panel_click_index, list_panel_full_nav_key};
use super::{App, Focus, Prompt, PromptKind};

/// A Bundle's rows, read when its reply arrived, and the reply tab they
/// belong to (T814): the tab's position, edit revision and byte length when
/// the rows were read. Any edit or other tab changes the key, and the rows are
/// then read from the buffer again.
pub(super) struct FhirRows {
    /// `(tab index, revision, bytes)` of the reply tab.
    key: (usize, u64, usize),
    /// The rows (`parse_bundle_lazy`).
    bundle: crate::fhir::Bundle,
}

impl App {
    /// Dispatch the FHIR actions. Returns `true` if handled. Only
    /// `tools.http_fhir_request` is under the `http` capability gate in
    /// `run_action`; the Bundle viewer and Clear are local and run in every
    /// build (T811), under their own ids and the older `tools.http_*` ones
    /// kept for saved keybindings.
    pub(super) fn run_fhir_action(&mut self, action: &str) -> bool {
        match action {
            "tools.http_fhir_request" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::FhirRequest,
                    t!("prompt.fhir_request").to_string(),
                ));
            }
            "tools.fhir_bundle" | "tools.http_fhir_bundle" => self.fhir_open_bundle(),
            "tools.fhir_clear" | "tools.http_fhir_clear" => {
                self.fhir_forget();
                self.status = t!("status.fhir_cleared").to_string();
            }
            _ => return false,
        }
        true
    }

    /// Forget the last FHIR result (T805): the last response body, the rows
    /// read from it, the open Bundle viewer, the versions seen per resource
    /// and a private Vi register a result tab left. Tools -> Clear Last FHIR
    /// Bundle, and on every change of context (another workspace, another
    /// server). Open result tabs stay until they are closed.
    pub(super) fn fhir_forget(&mut self) {
        self.fhir_last = None;
        self.fhir_rows = None;
        self.fhir_bundle = None;
        self.fhir_retention = crate::editor::Retention::Ordinary;
        self.modal_private_unnamed = None;
        self.fhir_net_forget();
    }

    /// Open the Bundle viewer on the active buffer if it holds a Bundle,
    /// otherwise on the last FHIR response.
    ///
    /// Rows are read with `parse_bundle_lazy` (T814): each resource stays text
    /// until its entry is opened, which keeps a large Bundle's memory close to
    /// the size of its text. A buffer holding a Bundle whose JSON stops early
    /// says so rather than falling back to an older response.
    pub(super) fn fhir_open_bundle(&mut self) {
        let key = self.fhir_active_key();
        if key.is_some()
            && self.fhir_rows.as_ref().map(|r| Some(r.key)) == Some(key)
            && let Some(rows) = self.fhir_rows.take()
        {
            // The rows of a reply tab: a sensitive result (T805).
            self.fhir_retention = crate::editor::Retention::MemoryOnly;
            self.fhir_bundle = Some(crate::fhir::BundlePanel::open(rows.bundle));
            return;
        }
        let active = self.editor.active_tab().map(|t| (t.text(), t.retention));
        if let Some((text, retention)) = active {
            match crate::fhir::parse_bundle_lazy(&text) {
                Ok(b) => {
                    // Remembered (in memory only) so the viewer can be reopened
                    // after an entry has taken over the active tab; its
                    // entries keep the buffer's lifetime (T805).
                    self.fhir_last = Some(text);
                    self.fhir_retention = retention;
                    self.fhir_bundle = Some(crate::fhir::BundlePanel::open(b));
                    return;
                }
                Err(crate::fhir::FhirError::Incomplete) if text.contains("\"Bundle\"") => {
                    self.status = t!("status.fhir_bundle_incomplete").to_string();
                    return;
                }
                Err(_) => {}
            }
        }
        match self
            .fhir_last
            .as_deref()
            .and_then(|text| crate::fhir::parse_bundle_lazy(text).ok())
        {
            Some(b) => self.fhir_bundle = Some(crate::fhir::BundlePanel::open(b)),
            None => self.status = t!("status.fhir_no_bundle").to_string(),
        }
    }

    /// The active tab's `(index, revision, bytes)` when it is an unsaved
    /// buffer, which is what a reply tab is.
    fn fhir_active_key(&self) -> Option<(usize, u64, usize)> {
        let tab = self.editor.active_tab().filter(|t| t.path.is_none())?;
        Some((
            self.editor.active,
            tab.editor.revision(),
            tab.editor.code_ref().len_bytes(),
        ))
    }

    /// Remember `bundle`'s rows for the reply tab that just became active.
    #[cfg(feature = "http")]
    pub(super) fn fhir_keep_rows(&mut self, bundle: crate::fhir::Bundle) {
        self.fhir_rows = self.fhir_active_key().map(|key| FhirRows { key, bundle });
    }

    /// Keys for the Bundle viewer: arrows/page/Home/End move (Home and End
    /// matter on a Bundle of tens of thousands of rows, T814), Enter opens the entry,
    /// `n` follows the `next` link, Esc closes.
    pub(super) fn fhir_bundle_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.fhir_bundle.height)).max(1);
        if list_panel_full_nav_key(self.fhir_bundle.as_mut(), key.code, page) {
            return;
        }
        match key.code {
            KeyCode::Enter => self.fhir_open_selected_entry(),
            KeyCode::Char('n') => self.fhir_follow_next(),
            KeyCode::Esc => self.fhir_bundle = None,
            _ => {}
        }
    }

    /// A click selects a row; a click on the highlighted row opens it.
    pub(super) fn fhir_bundle_mouse(&mut self, mouse: MouseEvent) {
        let Some(idx) =
            list_panel_click_index(self.fhir_bundle.as_ref(), self.layout.fhir_bundle, mouse)
        else {
            return;
        };
        let already = self.fhir_bundle.as_ref().is_some_and(|p| p.selected == idx);
        if let Some(p) = self.fhir_bundle.as_mut()
            && p.select_index(idx)
            && already
        {
            self.fhir_open_selected_entry();
        }
    }

    /// Open the highlighted entry's resource, pretty-printed, in a JSON tab
    /// (the viewer closes; Tools -> FHIR Bundle reopens it on the same Bundle).
    /// The tab has the Bundle's lifetime (T805): an entry of a reply lives in
    /// memory only, like the reply.
    fn fhir_open_selected_entry(&mut self) {
        let Some(text) = self
            .fhir_bundle
            .as_ref()
            .and_then(crate::fhir::BundlePanel::selected_entry)
            .and_then(crate::fhir::Entry::resource_pretty)
        else {
            return;
        };
        self.fhir_bundle = None;
        if self.fhir_retention == crate::editor::Retention::MemoryOnly {
            self.editor
                .new_memory_only_tab(&text, Some("resource.json"));
        } else {
            self.editor
                .new_tab_with_content_as(&text, Some("resource.json"));
        }
        self.focus = Focus::Editor;
    }
}

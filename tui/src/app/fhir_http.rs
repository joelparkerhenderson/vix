//! FHIR client networking (T684, feature `http`): load the profile, send the
//! request on a background thread through `vix-fhir`'s network layer (which
//! rides on `vix-http-client`), and show the reply.
//!
//! Privacy: nothing here logs, caches or persists a response. Replies open in
//! unsaved tabs, the last Bundle is kept in memory only, and status/error
//! messages name the interaction and HTTP status, never a URL, body or token.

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

use crate::fhir::net::BodyState;
use crate::fhir::{
    BuiltRequest, Content, FhirError, MAX_REPLY_BYTES, OperationOutcome, Profile, Spec, classify,
    net, parse_bundle_lazy, parse_operation_outcome, pretty,
};

use super::{App, Focus};

/// A finished exchange, handed from the worker thread to the event loop.
pub(super) struct Reply {
    /// HTTP status code.
    status: u16,
    /// Response body.
    body: String,
    /// Whether this answers a Bundle paging link (replace the open viewer).
    paging: bool,
    /// Whether the body arrived whole (T814).
    state: BodyState,
}

/// The process environment, for the profile's `*_env` secret references.
fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

impl App {
    /// Load `.vix/fhir.json`. On failure the reason is already in the status
    /// line or message log.
    fn fhir_profile(&mut self) -> Option<Profile> {
        let path = self.root.join(".vix").join("fhir.json");
        let text = match crate::authority::current().read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.status = t!("status.fhir_no_profile").to_string();
                return None;
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.fhir_error", error = e.to_string()).to_string());
                return None;
            }
        };
        match Profile::parse(&text) {
            Ok(p) => Some(p),
            Err(e) => {
                self.fhir_report(&e);
                None
            }
        }
    }

    /// Put a typed FHIR error in the message log.
    fn fhir_report(&mut self, e: &FhirError) {
        self.messages
            .error(t!("msg.fhir_error", error = e.to_string()).to_string());
    }

    /// Run the line typed at the FHIR Request prompt: build the request (a
    /// Create/Update sends the active buffer as its body) and send it.
    pub(super) fn fhir_send(&mut self, input: &str) {
        let mut spec = match Spec::parse_command(input) {
            Ok(s) => s,
            Err(e) => {
                self.fhir_report(&e);
                return;
            }
        };
        if spec.needs_body() {
            let text = self.editor.active_tab().map(crate::editor::Tab::text);
            spec.body = text;
        }
        let Some(profile) = self.fhir_profile() else {
            return;
        };
        match spec.build(&profile) {
            Ok(built) => self.fhir_spawn(profile, built, false),
            Err(e) => self.fhir_report(&e),
        }
    }

    /// Fetch the open Bundle's `next` page.
    pub(super) fn fhir_follow_next(&mut self) {
        let Some(link) = self
            .fhir_bundle
            .as_ref()
            .and_then(|p| p.next_link().map(String::from))
        else {
            self.status = t!("status.fhir_no_next").to_string();
            return;
        };
        let Some(profile) = self.fhir_profile() else {
            return;
        };
        match profile.link_request(&link) {
            Ok(built) => self.fhir_spawn(profile, built, true),
            Err(e) => self.fhir_report(&e),
        }
    }

    /// Send `built` on a background thread.
    fn fhir_spawn(&mut self, profile: Profile, built: BuiltRequest, paging: bool) {
        // One outstanding exchange: replacing the receiver would hide a completed
        // write and invite the user to repeat it.
        if self.fhir_rx.is_some() {
            self.status = t!("status.fhir_busy").to_string();
            return;
        }
        self.status = t!("status.fhir_sending").to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                net::execute_capped(&profile, &built, &process_env, MAX_REPLY_BYTES).map(|r| {
                    Reply {
                        status: r.response.status,
                        body: r.response.body,
                        paging,
                        state: r.state,
                    }
                });
            let _ = tx.send(result);
        });
        self.fhir_rx = Some(rx);
    }

    /// Drain a finished FHIR exchange. Called from `poll_http` each iteration.
    pub(super) fn poll_fhir(&mut self) {
        let result = {
            let Some(rx) = self.fhir_rx.as_ref() else {
                return;
            };
            match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(FhirError::Transport),
            }
        };
        self.fhir_rx = None;
        match result {
            Ok(reply) => self.fhir_show(reply),
            Err(e) => self.fhir_report(&e),
        }
    }

    /// Present a reply: a paging reply replaces the Bundle viewer's content;
    /// anything else opens in a tab (JSON for resources and Bundles; for an
    /// `OperationOutcome`, its JSON in one tab and its issue lines in another).
    ///
    /// A reply that is too large, cut short, or not JSON text is its own
    /// result (T814): it never reaches the Bundle viewer or `fhir_last`, and
    /// the status line and message log say which it is.
    fn fhir_show(&mut self, reply: Reply) {
        self.focus = Focus::Editor;
        match reply.state {
            BodyState::Complete => {}
            BodyState::TooLarge { limit } => {
                let mib = limit.checked_div(1024 * 1024).unwrap_or(0);
                self.fhir_result_state(
                    t!("status.fhir_too_large", status = reply.status, limit = mib).to_string(),
                );
                return;
            }
            BodyState::Interrupted { received } => {
                self.fhir_partial(&reply, received);
                return;
            }
            // Not UTF-8, or a state this build does not know: never a result.
            _ => {
                self.fhir_unreadable(&reply);
                return;
            }
        }
        if reply.paging {
            match parse_bundle_lazy(&reply.body) {
                Ok(b) => {
                    self.fhir_last = Some(reply.body);
                    self.fhir_bundle = Some(crate::fhir::BundlePanel::open(b));
                    self.status = t!("status.fhir_done", status = reply.status).to_string();
                }
                Err(FhirError::Incomplete) => {
                    let received = u64::try_from(reply.body.len()).unwrap_or(u64::MAX);
                    self.fhir_partial(&reply, received);
                }
                Err(e) => self.fhir_report(&e),
            }
            return;
        }
        if reply.body.trim().is_empty() {
            self.status = t!("status.fhir_done", status = reply.status).to_string();
            return;
        }
        match classify(&reply.body) {
            Err(FhirError::Incomplete) => {
                let received = u64::try_from(reply.body.len()).unwrap_or(u64::MAX);
                self.fhir_partial(&reply, received);
                return;
            }
            Err(FhirError::NotJson) => {
                self.fhir_unreadable(&reply);
                return;
            }
            Ok(Content::OperationOutcome) => {
                self.fhir_show_outcome(&reply);
                return;
            }
            Ok(Content::Bundle) => {
                // Read once (T814): the count now, the viewer's rows later.
                let rows = parse_bundle_lazy(&reply.body).ok();
                let count = rows.as_ref().map_or(0, |b| b.entries.len());
                let json = pretty(&reply.body).unwrap_or_else(|_| reply.body.clone());
                self.editor
                    .new_tab_with_content_as(&json, Some("bundle.json"));
                drop(json);
                self.fhir_rows = None;
                if let Some(rows) = rows {
                    self.fhir_keep_rows(rows);
                }
                self.fhir_last = Some(reply.body);
                self.status = t!("status.fhir_bundle", count = count).to_string();
                return;
            }
            Ok(Content::Resource(_)) => {
                let json = pretty(&reply.body).unwrap_or_else(|_| reply.body.clone());
                self.editor
                    .new_tab_with_content_as(&json, Some("resource.json"));
            }
            Err(_) => self.editor.new_tab_with_content(&reply.body),
        }
        self.status = t!("status.fhir_done", status = reply.status).to_string();
    }

    /// An `OperationOutcome` (T806): the JSON opens on its own, exactly as
    /// pretty-printed, so the whole tab can go to a JSON tool or be saved as a
    /// `.json` file; the readable issue lines open in a separate plain-text
    /// tab beside it (made active), never mixed into the JSON. An outcome
    /// with no issues opens only the JSON.
    fn fhir_show_outcome(&mut self, reply: &Reply) {
        let (issues, summary) = parse_operation_outcome(&reply.body)
            .map_or((0, String::new()), |oo| {
                (oo.issues.len(), outcome_text(&oo))
            });
        let mut json = pretty(&reply.body).unwrap_or_else(|_| reply.body.clone());
        if !json.ends_with('\n') {
            json.push('\n');
        }
        self.editor
            .new_tab_with_content_as(&json, Some("outcome.json"));
        if summary.is_empty() {
            self.status = t!("status.fhir_done", status = reply.status).to_string();
            return;
        }
        self.editor
            .new_tab_with_content_as(&summary, Some("outcome-issues.txt"));
        self.status = t!("status.fhir_outcome", status = reply.status, count = issues).to_string();
    }

    /// Report a reply that is not a usable result: on the status line, and
    /// in the message log so it outlives the next status.
    fn fhir_result_state(&mut self, text: String) {
        self.messages.warn(text.clone());
        self.status = text;
    }

    /// A reply cut short: what arrived opens as plain text (an unsaved tab,
    /// no JSON highlighting) for inspection; the status line and message log
    /// say it is incomplete, and nothing reads it as a result.
    fn fhir_partial(&mut self, reply: &Reply, received: u64) {
        self.editor
            .new_tab_with_content_as(&reply.body, Some("incomplete-response.txt"));
        self.fhir_result_state(
            t!(
                "status.fhir_incomplete",
                status = reply.status,
                bytes = received
            )
            .to_string(),
        );
    }

    /// A whole reply that is not JSON text: shown as plain text.
    fn fhir_unreadable(&mut self, reply: &Reply) {
        self.editor
            .new_tab_with_content_as(&reply.body, Some("unreadable-response.txt"));
        self.fhir_result_state(t!("status.fhir_unreadable", status = reply.status).to_string());
    }
}

/// An `OperationOutcome` as readable lines: `severity (code): detail`, with an
/// indented `at <expression>` line for each location.
fn outcome_text(oo: &OperationOutcome) -> String {
    let mut out = String::new();
    for issue in &oo.issues {
        out.push_str(&t!(
            "msg.fhir_issue",
            severity = issue.severity,
            code = issue.code
        ));
        if !issue.detail.is_empty() {
            out.push_str(": ");
            out.push_str(&issue.detail);
        }
        out.push('\n');
        for expr in &issue.expression {
            out.push_str("    ");
            out.push_str(&t!("msg.fhir_issue_at", expression = expr));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
#[path = "fhir_http_tests_r4.rs"]
mod tests_r4;

#[cfg(test)]
mod l1_fhir_http_tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn l1_fhir_env_build_err_and_busy_edges() {
        // process_env exercises env lookup (L39-41)
        let _ = process_env("PATH");

        let dir = temp("l1-fhir");
        std::fs::create_dir_all(dir.join(".vix")).expect("mkdir .vix");
        std::fs::write(
            dir.join(".vix/fhir.json"),
            r#"{"base_url":"https://example.org/fhir"}"#,
        )
        .expect("write profile");
        let mut app = app_at(&dir);

        // Spec build error: create without active tab body hits Err arm (L94)
        app.editor.tabs.clear();
        app.fhir_send("create Patient");

        // Busy guard: existing fhir_rx blocks second spawn (L122-123)
        let (_tx, rx) = std::sync::mpsc::channel();
        app.fhir_rx = Some(rx);
        app.fhir_send("read Patient/1");
        assert_eq!(app.status, t!("status.fhir_busy").to_string());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

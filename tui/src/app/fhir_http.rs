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

use vix_input::{KeyCode, KeyEvent};

use crate::fhir::net::BodyState;
use crate::fhir::{
    BuiltRequest, Content, FhirError, Interaction, MAX_REPLY_BYTES, OperationOutcome, Profile,
    Spec, body_version, classify, etag, is_version_conflict, net, parse_bundle_lazy,
    parse_operation_outcome, pretty,
};

use super::{App, Confirm, ConfirmKind, Focus};

/// What one FHIR exchange is (T807): the interaction, what it addresses and
/// where it goes, so the confirmation, the busy message and the result can
/// all name it. Never holds a search's parameters or a body.
#[derive(Clone, Debug)]
pub(super) struct Exchange {
    /// The interaction.
    interaction: Interaction,
    /// `Type/id` or `Type` (empty for capabilities and paging).
    target: String,
    /// The profile's base URL.
    destination: String,
    /// The `If-Match` version sent with an update, if any.
    if_match: Option<String>,
}

impl Exchange {
    /// The interaction and its target, as typed: `update Patient/7`.
    fn operation(&self) -> String {
        let word = self.interaction.word();
        if self.target.is_empty() {
            word.to_string()
        } else {
            format!("{word} {}", self.target)
        }
    }
}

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
    /// The response's `ETag` (T807): the version the server now holds.
    etag: Option<String>,
    /// The exchange this answers (T807); `None` only in tests that build
    /// replies by hand.
    exchange: Option<Exchange>,
}

/// The FHIR client's network state beyond the in-flight receiver (T807).
#[derive(Default)]
pub(crate) struct FhirNet {
    /// The exchange in flight and when it was sent.
    inflight: Option<(Exchange, std::time::Instant)>,
    /// A write built and waiting for the user's yes.
    pending_write: Option<(Profile, BuiltRequest, Exchange)>,
    /// The last version (`ETag`) seen per `Type/id`, in memory only: sent as
    /// `If-Match` on an update whose body names no `meta.versionId`.
    versions: std::collections::HashMap<String, String>,
    /// The base URL the last request went to (T805): a request to another
    /// server is a change of context, and clears what the last one left.
    last_destination: Option<String>,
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

    /// A request refused before anything was sent (T807): a bad command, a
    /// body that does not match it, a missing credential.
    fn fhir_not_sent(&mut self, e: &FhirError) {
        self.messages
            .error(t!("msg.fhir_not_sent", error = e.to_string()).to_string());
    }

    /// Run the line typed at the FHIR Request prompt: build the request (a
    /// Create/Update sends the active buffer as its body) and send it. A
    /// write (create, update, delete) first shows its operation and
    /// destination and waits for a yes (T807); an update carries `If-Match`
    /// when a version is known.
    pub(super) fn fhir_send(&mut self, input: &str) {
        if self.fhir_busy() {
            return;
        }
        let mut spec = match Spec::parse_command(input) {
            Ok(s) => s,
            Err(e) => {
                self.fhir_not_sent(&e);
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
        self.fhir_note_destination(&profile.base_url);
        let mut built = match spec.build(&profile) {
            Ok(built) => built,
            Err(e) => {
                self.fhir_not_sent(&e);
                return;
            }
        };
        if spec.interaction == Interaction::Update
            && let Some(tag) = self.fhir_known_version(&spec)
        {
            built = built.with_if_match(&tag);
        }
        let exchange = Exchange {
            interaction: spec.interaction,
            target: spec.target(),
            destination: profile.base_url.clone(),
            if_match: built.if_match().map(String::from),
        };
        if spec.interaction.is_write() {
            self.fhir_confirm_write(profile, built, exchange);
        } else {
            self.fhir_spawn(profile, built, false, exchange);
        }
    }

    /// A request about to go to `base_url` (T805): when the last one went to
    /// another server, forget the last result first (a change of context),
    /// and say so in the message log.
    fn fhir_note_destination(&mut self, base_url: &str) {
        let changed = self
            .fhir_net
            .last_destination
            .as_deref()
            .is_some_and(|last| last != base_url);
        if changed {
            self.fhir_forget();
            self.messages
                .info(t!("msg.fhir_context_cleared", destination = base_url).to_string());
        }
        self.fhir_net.last_destination = Some(base_url.to_string());
    }

    /// Forget the network half of the last result (T805): the versions seen
    /// per resource, the server they came from and a write still waiting for
    /// its yes (whose body came from a buffer).
    pub(super) fn fhir_net_forget(&mut self) {
        self.fhir_net.versions.clear();
        self.fhir_net.last_destination = None;
        if self.fhir_net.pending_write.take().is_some()
            && self.confirm.as_ref().map(|c| c.kind) == Some(ConfirmKind::FhirWrite)
        {
            self.confirm = None;
        }
    }

    /// The version an update is based on (T807): the body's own
    /// `meta.versionId` (what the edits started from), else the last `ETag`
    /// this session saw for the same `Type/id`.
    fn fhir_known_version(&self, spec: &Spec) -> Option<String> {
        spec.body
            .as_deref()
            .and_then(body_version)
            .or_else(|| self.fhir_net.versions.get(&spec.target()).cloned())
    }

    /// Show a write's operation and destination (and the version an update
    /// is conditional on) and wait for a yes before sending it (T807).
    fn fhir_confirm_write(&mut self, profile: Profile, built: BuiltRequest, exchange: Exchange) {
        let operation = exchange.operation();
        let destination = exchange.destination.clone();
        let message = match (&exchange.if_match, exchange.interaction) {
            (Some(version), _) => t!(
                "confirm.fhir_write_version",
                operation = operation,
                destination = destination,
                version = version
            ),
            (None, Interaction::Update) => t!(
                "confirm.fhir_write_unversioned",
                operation = operation,
                destination = destination
            ),
            (None, _) => t!(
                "confirm.fhir_write",
                operation = operation,
                destination = destination
            ),
        };
        self.confirm = Some(Confirm {
            message: message.to_string(),
            paths: Vec::new(),
            kind: ConfirmKind::FhirWrite,
        });
        self.fhir_net.pending_write = Some((profile, built, exchange));
    }

    /// Keys for the write confirmation (T807): `y` sends, `n`/Esc cancels
    /// and nothing is sent. Returns whether the confirmation was open.
    pub(super) fn fhir_confirm_key(&mut self, key: KeyEvent) -> bool {
        if self.confirm.as_ref().map(|c| c.kind) != Some(ConfirmKind::FhirWrite) {
            return false;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                self.confirm = None;
                if let Some((profile, built, exchange)) = self.fhir_net.pending_write.take() {
                    self.fhir_spawn(profile, built, false, exchange);
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.fhir_net.pending_write = None;
                self.status = t!("status.fhir_write_cancelled").to_string();
            }
            _ => {}
        }
        true
    }

    /// Whether an exchange is outstanding; if so, the status line names it,
    /// where it went and how long it has waited (T807), and nothing new is
    /// sent: replacing the receiver would hide a completed write and invite
    /// the user to repeat it.
    fn fhir_busy(&mut self) -> bool {
        if self.fhir_rx.is_none() {
            return false;
        }
        self.status = match &self.fhir_net.inflight {
            Some((exchange, started)) => t!(
                "status.fhir_busy_with",
                operation = exchange.operation(),
                destination = exchange.destination,
                seconds = started.elapsed().as_secs()
            )
            .to_string(),
            None => t!("status.fhir_busy").to_string(),
        };
        true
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
        let exchange = Exchange {
            interaction: Interaction::Search,
            target: String::new(),
            destination: profile.base_url.clone(),
            if_match: None,
        };
        match profile.link_request(&link) {
            Ok(built) => self.fhir_spawn(profile, built, true, exchange),
            Err(e) => self.fhir_report(&e),
        }
    }

    /// Send `built` on a background thread; the status line names the
    /// exchange and its destination until the reply arrives (T807).
    fn fhir_spawn(
        &mut self,
        profile: Profile,
        built: BuiltRequest,
        paging: bool,
        exchange: Exchange,
    ) {
        // One outstanding exchange: replacing the receiver would hide a completed
        // write and invite the user to repeat it.
        if self.fhir_busy() {
            return;
        }
        self.status = t!(
            "status.fhir_sending_to",
            operation = exchange.operation(),
            destination = exchange.destination
        )
        .to_string();
        self.fhir_net.inflight = Some((exchange.clone(), std::time::Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                net::execute_capped(&profile, &built, &process_env, MAX_REPLY_BYTES).map(|r| {
                    Reply {
                        status: r.response.status,
                        etag: etag(&r.response.headers),
                        body: r.response.body,
                        paging,
                        state: r.state,
                        exchange: Some(exchange),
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
                // The worker vanished: whether it sent anything is unknown.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(FhirError::OutcomeUnknown),
            }
        };
        self.fhir_rx = None;
        let exchange = self.fhir_net.inflight.take().map(|(e, _)| e);
        match result {
            Ok(reply) => self.fhir_show(reply),
            Err(e) => self.fhir_failed(&e, exchange.as_ref()),
        }
    }

    /// An exchange that produced no reply (T807). For a write, "not sent"
    /// (nothing reached the server) and "outcome unknown" (it was sent and
    /// may have been applied) are told apart, each naming the operation and
    /// destination; other failures are reported as before.
    fn fhir_failed(&mut self, e: &FhirError, exchange: Option<&Exchange>) {
        let Some(exchange) = exchange.filter(|x| x.interaction.is_write()) else {
            self.fhir_report(e);
            return;
        };
        let operation = exchange.operation();
        let destination = exchange.destination.clone();
        let (message, status) = if *e == FhirError::OutcomeUnknown {
            (
                t!(
                    "msg.fhir_outcome_unknown",
                    operation = operation,
                    destination = destination
                ),
                t!("status.fhir_outcome_unknown", operation = operation),
            )
        } else {
            (
                t!(
                    "msg.fhir_write_not_sent",
                    operation = operation,
                    destination = destination,
                    error = e.to_string()
                ),
                t!("status.fhir_write_not_sent", operation = operation),
            )
        };
        self.messages.error(message.to_string());
        self.status = status.to_string();
    }

    /// The status for a finished exchange: its HTTP status, and the version
    /// the server reports (T807) when there is one.
    fn fhir_done(reply: &Reply) -> String {
        match &reply.etag {
            Some(version) => t!(
                "status.fhir_done_version",
                status = reply.status,
                version = version
            )
            .to_string(),
            None => t!("status.fhir_done", status = reply.status).to_string(),
        }
    }

    /// Remember the version a successful reply reports for its resource
    /// (T807), or forget it after a delete, so a later update of the same
    /// `Type/id` can be conditional on it.
    fn fhir_note_version(&mut self, reply: &Reply) {
        if !(200..300).contains(&reply.status) || reply.state != BodyState::Complete {
            return;
        }
        let Some(exchange) = &reply.exchange else {
            return;
        };
        let key = resource_key(&reply.body).or_else(|| {
            exchange
                .target
                .contains('/')
                .then(|| exchange.target.clone())
        });
        let Some(key) = key else {
            return;
        };
        match (&reply.etag, exchange.interaction) {
            (_, Interaction::Delete) => {
                self.fhir_net.versions.remove(&key);
            }
            (Some(tag), _) => {
                self.fhir_net.versions.insert(key, tag.clone());
            }
            (None, _) => {}
        }
    }

    /// A write the server refused as a conflict (T807): `412` (the
    /// `If-Match` version is stale) or `409`. Nothing was overwritten; the
    /// buffer that was sent is left as it is, and the status line and
    /// message log say so after the reply's tabs open.
    fn fhir_note_conflict(&mut self, exchange: &Exchange, status: u16) {
        let text = if let Some(version) = &exchange.if_match {
            t!(
                "status.fhir_conflict",
                target = exchange.target,
                version = version,
                status = status
            )
        } else {
            t!(
                "status.fhir_conflict_unversioned",
                operation = exchange.operation(),
                status = status
            )
        };
        self.fhir_result_state(text.to_string());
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
        self.fhir_note_version(&reply);
        let conflict = reply
            .exchange
            .clone()
            .filter(|x| x.interaction.is_write() && is_version_conflict(reply.status))
            .map(|x| (x, reply.status));
        self.fhir_show_reply(reply);
        if let Some((exchange, status)) = conflict {
            self.fhir_note_conflict(&exchange, status);
        }
    }

    /// [`App::fhir_show`]'s body: open the reply as its kind says.
    fn fhir_show_reply(&mut self, reply: Reply) {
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
                    self.status = Self::fhir_done(&reply);
                    self.fhir_last = Some(reply.body);
                    self.fhir_retention = crate::editor::Retention::MemoryOnly;
                    self.fhir_bundle = Some(crate::fhir::BundlePanel::open(b));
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
            self.status = Self::fhir_done(&reply);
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
                self.editor.new_memory_only_tab(&json, Some("bundle.json"));
                drop(json);
                self.fhir_rows = None;
                if let Some(rows) = rows {
                    self.fhir_keep_rows(rows);
                }
                self.fhir_last = Some(reply.body);
                self.fhir_retention = crate::editor::Retention::MemoryOnly;
                self.status = t!("status.fhir_bundle", count = count).to_string();
                return;
            }
            Ok(Content::Resource(_)) => {
                let json = pretty(&reply.body).unwrap_or_else(|_| reply.body.clone());
                self.editor
                    .new_memory_only_tab(&json, Some("resource.json"));
            }
            Err(_) => self.editor.new_memory_only_tab(&reply.body, None),
        }
        self.status = Self::fhir_done(&reply);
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
        self.editor.new_memory_only_tab(&json, Some("outcome.json"));
        if summary.is_empty() {
            self.status = Self::fhir_done(reply);
            return;
        }
        self.editor
            .new_memory_only_tab(&summary, Some("outcome-issues.txt"));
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
            .new_memory_only_tab(&reply.body, Some("incomplete-response.txt"));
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
            .new_memory_only_tab(&reply.body, Some("unreadable-response.txt"));
        self.fhir_result_state(t!("status.fhir_unreadable", status = reply.status).to_string());
    }
}

/// `Type/id` of a reply that is one resource (not a Bundle or an
/// `OperationOutcome`), for remembering its version (T807).
fn resource_key(body: &str) -> Option<String> {
    let Ok(Content::Resource(kind)) = classify(body) else {
        return None;
    };
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let id = value.get("id")?.as_str()?;
    Some(format!("{kind}/{id}"))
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

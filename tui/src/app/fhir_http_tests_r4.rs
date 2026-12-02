//! Round-4 behavior tests for `app/fhir_http.rs` (test-only; a child module so
//! it can build replies and feed the worker channel directly, with no
//! network).

use super::*;
use crate::app::cov4::{app_at, buffer_with, temp};
use crate::messages::Level;

const BUNDLE: &str = r#"{"resourceType":"Bundle","type":"searchset","entry":[
    {"resource":{"resourceType":"Patient","id":"a"}},
    {"resource":{"resourceType":"Patient","id":"b"}}],
  "link":[{"relation":"next","url":"http://127.0.0.1:9/fhir/Patient?page=2"}]}"#;

const OUTCOME: &str = r#"{"resourceType":"OperationOutcome","issue":[
    {"severity":"error","code":"invalid","diagnostics":"bad thing","expression":["Patient.name","Patient.id"]},
    {"severity":"warning","code":"informational"}]}"#;

fn reply(status: u16, body: &str, paging: bool) -> Reply {
    with_state(status, body, paging, BodyState::Complete)
}

fn with_state(status: u16, body: &str, paging: bool, state: BodyState) -> Reply {
    Reply {
        status,
        body: body.to_string(),
        paging,
        state,
        etag: None,
        exchange: None,
    }
}

fn warned(app: &App, text: &str) -> bool {
    app.messages
        .items
        .iter()
        .any(|m| m.level == Level::Warn && m.text == text)
}

/// A workspace whose `.vix/fhir.json` holds `profile`.
fn with_profile(tag: &str, profile: &str) -> App {
    let dir = temp(tag);
    std::fs::create_dir_all(dir.join(".vix")).unwrap();
    std::fs::write(dir.join(".vix/fhir.json"), profile).unwrap();
    app_at(&dir)
}

fn errors(app: &App) -> usize {
    app.messages
        .items
        .iter()
        .filter(|m| m.level == Level::Error)
        .count()
}

fn error_text(app: &App, needle: &str) -> bool {
    app.messages
        .items
        .iter()
        .any(|m| m.level == Level::Error && m.text.contains(needle))
}

#[test]
fn a_missing_profile_is_a_status_not_an_error() {
    let mut a = app_at(&temp("r4-fhir-noprofile"));
    let logged = a.messages.items.len();
    assert!(a.fhir_profile().is_none());
    assert_eq!(a.status, t!("status.fhir_no_profile").to_string());
    assert_eq!(a.messages.items.len(), logged);
}

#[test]
fn an_unreadable_or_malformed_profile_is_logged() {
    // A directory where the file should be: readable path, unreadable file.
    let dir = temp("r4-fhir-unreadable");
    std::fs::create_dir_all(dir.join(".vix").join("fhir.json")).unwrap();
    let mut a = app_at(&dir);
    a.status.clear();
    let logged = a.messages.items.len();
    assert!(a.fhir_profile().is_none());
    assert_eq!(a.messages.items.len(), logged + 1, "an error was logged");
    assert!(a.status.is_empty(), "not reported as merely missing");

    let mut bad = with_profile("r4-fhir-malformed", "{not json");
    let before = errors(&bad);
    assert!(bad.fhir_profile().is_none());
    assert_eq!(errors(&bad), before + 1);
    let mut insecure = with_profile(
        "r4-fhir-insecure",
        r#"{"base_url":"http://example.org/fhir","auth":{"type":"bearer","token_env":"FHIR_TOKEN"}}"#,
    );
    let before = errors(&insecure);
    assert!(
        insecure.fhir_profile().is_none(),
        "bearer over plain http is refused"
    );
    assert_eq!(errors(&insecure), before + 1);
}

#[test]
fn a_good_profile_loads() {
    let mut a = with_profile(
        "r4-fhir-good",
        r#"{"base_url":"https://example.org/fhir/"}"#,
    );
    let profile = a.fhir_profile().expect("loads");
    assert_eq!(profile.base_url, "https://example.org/fhir");
}

#[test]
fn bad_commands_and_profiles_stop_before_any_request() {
    let mut a = with_profile(
        "r4-fhir-badcmd",
        r#"{"base_url":"https://example.org/fhir"}"#,
    );
    let before = errors(&a);
    a.fhir_send("frobnicate Patient");
    assert_eq!(errors(&a), before + 1);
    assert!(error_text(&a, "frobnicate"));
    assert!(a.fhir_rx.is_none(), "nothing was sent");

    // No profile at all: the command parses but nothing is sent.
    let mut none = app_at(&temp("r4-fhir-nosend"));
    none.fhir_send("read Patient/1");
    assert_eq!(none.status, t!("status.fhir_no_profile").to_string());
    assert!(none.fhir_rx.is_none());

    // A create takes the active buffer as its body, but still needs a profile.
    let mut create = app_at(&temp("r4-fhir-create"));
    buffer_with(&mut create, r#"{"resourceType":"Patient"}"#, 0);
    create.fhir_send("create Patient");
    assert_eq!(create.status, t!("status.fhir_no_profile").to_string());
}

#[test]
fn following_next_needs_a_bundle_with_a_next_link_and_a_profile() {
    let mut a = app_at(&temp("r4-fhir-next"));
    a.fhir_follow_next();
    assert_eq!(a.status, t!("status.fhir_no_next").to_string());

    // With a bundle that has a next link but no profile: the profile status.
    a.fhir_show(reply(200, BUNDLE, true));
    assert!(a.fhir_bundle.is_some());
    a.status.clear();
    a.fhir_follow_next();
    assert_eq!(a.status, t!("status.fhir_no_profile").to_string());

    // A profile on another host refuses the link instead of sending it.
    let mut other = with_profile(
        "r4-fhir-next-other",
        r#"{"base_url":"https://example.org/fhir"}"#,
    );
    other.fhir_show(reply(200, BUNDLE, true));
    let before = errors(&other);
    other.fhir_follow_next();
    assert!(
        other.fhir_rx.is_none(),
        "a link off the profile's origin is not followed"
    );
    assert_eq!(errors(&other), before + 1);
}

#[test]
fn polling_reports_a_dropped_worker_and_shows_a_finished_one() {
    let mut a = app_at(&temp("r4-fhir-poll"));
    a.poll_fhir(); // nothing in flight

    // Still running: left in place.
    let (tx, rx) = std::sync::mpsc::channel();
    a.fhir_rx = Some(rx);
    a.poll_fhir();
    assert!(a.fhir_rx.is_some());

    // A finished exchange is shown and the receiver dropped.
    tx.send(Ok(reply(
        200,
        r#"{"resourceType":"Patient","id":"x"}"#,
        false,
    )))
    .unwrap();
    a.poll_fhir();
    assert!(a.fhir_rx.is_none());
    assert_eq!(a.status, t!("status.fhir_done", status = 200).to_string());

    // A worker that vanished without answering may have sent its request:
    // the outcome is unknown (T807).
    let (tx, rx) = std::sync::mpsc::channel::<Result<Reply, FhirError>>();
    a.fhir_rx = Some(rx);
    drop(tx);
    a.poll_fhir();
    assert!(a.fhir_rx.is_none());
    assert!(error_text(&a, &FhirError::OutcomeUnknown.to_string()));

    // A failure from the worker is logged too.
    let (tx, rx) = std::sync::mpsc::channel();
    a.fhir_rx = Some(rx);
    tx.send(Err(FhirError::Transport)).unwrap();
    let before = a.messages.items.len();
    a.poll_fhir();
    assert_eq!(a.messages.items.len(), before + 1);
}

#[test]
fn replies_open_in_the_right_kind_of_tab() {
    let mut a = app_at(&temp("r4-fhir-show"));
    let tabs = a.editor.tabs.len();

    // A resource: pretty JSON in an unsaved tab.
    a.fhir_show(reply(200, r#"{"resourceType":"Patient","id":"p1"}"#, false));
    assert_eq!(a.editor.tabs.len(), tabs + 1);
    let text = a.editor.active_tab().unwrap().text();
    assert!(text.contains("\"id\": \"p1\""), "{text}");
    assert!(a.editor.active_tab().unwrap().path.is_none());
    assert_eq!(a.status, t!("status.fhir_done", status = 200).to_string());

    // A Bundle: the count in the status, kept for the viewer.
    a.fhir_show(reply(200, BUNDLE, false));
    assert_eq!(a.status, t!("status.fhir_bundle", count = 2).to_string());
    assert_eq!(a.fhir_last.as_deref(), Some(BUNDLE));

    // An OperationOutcome (T806): its JSON alone in one tab, the readable
    // issue lines in another (active), neither mixed into the other.
    let before = a.editor.tabs.len();
    a.fhir_show(reply(422, OUTCOME, false));
    assert_eq!(a.editor.tabs.len(), before + 2);
    let text = a.editor.active_tab().unwrap().text();
    let first = text.lines().next().unwrap();
    assert!(
        first.contains("error") && first.contains("invalid"),
        "{first}"
    );
    assert!(text.contains(&t!("msg.fhir_issue_at", expression = "Patient.name").to_string()));
    assert!(text.contains(&t!("msg.fhir_issue_at", expression = "Patient.id").to_string()));
    assert!(
        !text.contains("resourceType"),
        "no JSON in the summary: {text}"
    );
    let json = a.editor.tabs[before].text();
    assert!(json.starts_with('{'), "only JSON: {json}");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("the tab is JSON");
    assert_eq!(parsed["resourceType"], "OperationOutcome");
    assert!(a.editor.tabs[before].path.is_none());
    assert!(a.editor.active_tab().unwrap().path.is_none());
    assert_eq!(
        a.status,
        t!("status.fhir_outcome", status = 422, count = 2).to_string()
    );

    // An OperationOutcome with no issues opens only its JSON.
    let before = a.editor.tabs.len();
    a.fhir_show(reply(
        400,
        r#"{"resourceType":"OperationOutcome","issue":[]}"#,
        false,
    ));
    assert_eq!(a.editor.tabs.len(), before + 1);
    assert!(a.editor.active_tab().unwrap().text().starts_with('{'));
    assert_eq!(a.status, t!("status.fhir_done", status = 400).to_string());

    // Not JSON: opened as it came.
    a.fhir_show(reply(500, "plain failure text", false));
    assert_eq!(a.editor.active_tab().unwrap().text(), "plain failure text");

    // An empty body (a successful delete) opens nothing.
    let count = a.editor.tabs.len();
    a.fhir_show(reply(204, "  \n", false));
    assert_eq!(a.editor.tabs.len(), count);
    assert_eq!(a.status, t!("status.fhir_done", status = 204).to_string());
    assert_eq!(a.focus, Focus::Editor);
}

#[test]
fn a_paging_reply_replaces_the_viewer_or_reports_a_bad_bundle() {
    let mut a = app_at(&temp("r4-fhir-paging"));
    let tabs = a.editor.tabs.len();
    a.fhir_show(reply(200, BUNDLE, true));
    assert_eq!(
        a.fhir_bundle.as_ref().map(crate::fhir::BundlePanel::len),
        Some(2)
    );
    assert_eq!(a.editor.tabs.len(), tabs, "paging opens no tab");
    assert_eq!(a.status, t!("status.fhir_done", status = 200).to_string());

    a.fhir_bundle = None;
    let before = errors(&a);
    a.fhir_show(reply(200, "not a bundle", true));
    assert!(a.fhir_bundle.is_none());
    assert_eq!(errors(&a), before + 1);
}

#[test]
fn incomplete_too_large_and_unreadable_replies_are_their_own_results() {
    // T814: none of these is a result: never the viewer, never `fhir_last`.
    let mut a = app_at(&temp("r4-fhir-states"));
    let tabs = a.editor.tabs.len();

    // Over the cap: nothing kept, nothing opened, the limit named.
    a.fhir_show(with_state(
        200,
        "",
        false,
        BodyState::TooLarge {
            limit: MAX_REPLY_BYTES,
        },
    ));
    let too_large = t!("status.fhir_too_large", status = 200, limit = 32).to_string();
    assert_eq!(a.status, too_large);
    assert!(warned(&a, &too_large), "kept in the message log");
    assert_eq!(a.editor.tabs.len(), tabs, "nothing opened");

    // The connection dropped mid-body: what arrived, as text, named partial.
    let cut = BUNDLE.get(..40).unwrap();
    a.fhir_show(with_state(
        200,
        cut,
        false,
        BodyState::Interrupted { received: 40 },
    ));
    assert_eq!(
        a.status,
        t!("status.fhir_incomplete", status = 200, bytes = 40).to_string()
    );
    assert_eq!(a.editor.active_tab().unwrap().text(), cut);
    assert!(
        a.editor.active_tab().unwrap().path.is_none(),
        "never a file"
    );

    // A whole body whose JSON stops early (the server cut it): the same state.
    a.fhir_show(reply(200, cut, false));
    assert_eq!(
        a.status,
        t!("status.fhir_incomplete", status = 200, bytes = 40).to_string()
    );

    // Not UTF-8, or not JSON at all: unreadable, shown as text.
    a.fhir_show(with_state(200, "a\u{fffd}b", false, BodyState::NotUtf8));
    assert_eq!(
        a.status,
        t!("status.fhir_unreadable", status = 200).to_string()
    );
    a.fhir_show(reply(502, "<html>bad gateway</html>", false));
    assert_eq!(
        a.status,
        t!("status.fhir_unreadable", status = 502).to_string()
    );
    assert_eq!(
        a.editor.active_tab().unwrap().text(),
        "<html>bad gateway</html>"
    );
    assert!(a.fhir_last.is_none() && a.fhir_bundle.is_none());

    // A paging reply cut short leaves the open page in place.
    a.fhir_show(reply(200, BUNDLE, true));
    let open = a.fhir_bundle.clone();
    a.fhir_show(reply(200, cut, true));
    assert_eq!(a.fhir_bundle, open, "the earlier page stays");
    assert_eq!(a.fhir_last.as_deref(), Some(BUNDLE));
    assert_eq!(
        a.status,
        t!("status.fhir_incomplete", status = 200, bytes = 40).to_string()
    );
}

#[test]
fn a_bundle_reply_is_read_once_and_its_rows_belong_to_its_tab() {
    let mut a = app_at(&temp("r4-fhir-rows"));
    a.fhir_show(reply(200, BUNDLE, false));
    assert!(a.fhir_rows.is_some(), "rows kept with the reply tab");
    a.run_action("tools.http_fhir_bundle");
    assert_eq!(
        a.fhir_bundle.as_ref().map(crate::fhir::BundlePanel::len),
        Some(2)
    );
    assert!(a.fhir_rows.is_none(), "used once");

    // On another tab the kept rows do not apply: the buffer is read, and
    // without a Bundle there the last response is.
    a.fhir_bundle = None;
    a.fhir_show(reply(200, BUNDLE, false));
    buffer_with(&mut a, "prose", 0);
    a.run_action("tools.http_fhir_bundle");
    assert!(a.fhir_rows.is_some(), "not used for a different tab");
    assert_eq!(
        a.fhir_bundle.as_ref().map(crate::fhir::BundlePanel::len),
        Some(2)
    );
}

#[test]
fn outcome_text_lists_issues_with_their_locations() {
    let oo = crate::fhir::parse_operation_outcome(OUTCOME).unwrap();
    let text = outcome_text(&oo);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines[0].ends_with(": bad thing"), "{}", lines[0]);
    assert!(lines[1].starts_with("    ") && lines[2].starts_with("    "));
    assert!(
        !lines[3].starts_with(' ') && !lines[3].contains(": "),
        "no detail, no colon"
    );
}

fn exchange(interaction: Interaction, target: &str) -> Exchange {
    Exchange {
        interaction,
        target: target.to_string(),
        destination: "https://example.org/fhir".to_string(),
        if_match: None,
    }
}

fn answered(status: u16, body: &str, etag: Option<&str>, ex: Exchange) -> Reply {
    Reply {
        status,
        body: body.to_string(),
        paging: false,
        state: BodyState::Complete,
        etag: etag.map(String::from),
        exchange: Some(ex),
    }
}

/// T807: versions are remembered per `Type/id` from successful replies,
/// forgotten after a delete, and an update's body version wins over them.
#[test]
fn versions_are_remembered_per_resource_and_the_body_wins() {
    let mut a = app_at(&temp("r4-fhir-versions"));
    let patient = r#"{"resourceType":"Patient","id":"1"}"#;
    a.fhir_show(answered(
        200,
        patient,
        Some("W/\"2\""),
        exchange(Interaction::Read, "Patient/1"),
    ));
    assert_eq!(
        a.fhir_net.versions.get("Patient/1").map(String::as_str),
        Some("W/\"2\"")
    );
    assert_eq!(
        a.status,
        t!(
            "status.fhir_done_version",
            status = 200,
            version = "W/\"2\""
        )
        .to_string()
    );
    // A failed reply records nothing.
    a.fhir_show(answered(
        404,
        OUTCOME,
        Some("W/\"9\""),
        exchange(Interaction::Read, "Patient/1"),
    ));
    assert_eq!(
        a.fhir_net.versions.get("Patient/1").map(String::as_str),
        Some("W/\"2\"")
    );
    // A created resource is keyed by its own type and id.
    a.fhir_show(answered(
        201,
        r#"{"resourceType":"Patient","id":"new"}"#,
        Some("W/\"1\""),
        exchange(Interaction::Create, "Patient"),
    ));
    assert!(a.fhir_net.versions.contains_key("Patient/new"));

    let spec = |body: &str| {
        Spec::parse_command("update Patient/1")
            .unwrap()
            .with_body(body.to_string())
    };
    assert_eq!(
        a.fhir_known_version(&spec(patient)).as_deref(),
        Some("W/\"2\"")
    );
    assert_eq!(
        a.fhir_known_version(&spec(
            r#"{"resourceType":"Patient","id":"1","meta":{"versionId":"1"}}"#
        ))
        .as_deref(),
        Some("W/\"1\""),
        "the version the edits started from"
    );

    // A delete forgets it.
    a.fhir_show(answered(
        204,
        "",
        None,
        exchange(Interaction::Delete, "Patient/1"),
    ));
    assert!(!a.fhir_net.versions.contains_key("Patient/1"));
    assert_eq!(a.fhir_known_version(&spec(patient)), None);
}

/// T807: a conflict without a version names the operation; a read that
/// fails is reported as before, not as a write.
#[test]
fn conflicts_and_failures_name_what_was_sent() {
    let mut a = app_at(&temp("r4-fhir-conflicts"));
    a.fhir_show(answered(
        409,
        OUTCOME,
        None,
        exchange(Interaction::Create, "Patient"),
    ));
    let text = t!(
        "status.fhir_conflict_unversioned",
        operation = "create Patient",
        status = 409
    )
    .to_string();
    assert_eq!(a.status, text);
    assert!(warned(&a, &text));
    // A 409 on a read is not a write conflict.
    a.fhir_show(answered(
        409,
        OUTCOME,
        None,
        exchange(Interaction::Read, "Patient/1"),
    ));
    assert_ne!(a.status, text);

    a.fhir_failed(
        &FhirError::OutcomeUnknown,
        Some(&exchange(Interaction::Read, "Patient/1")),
    );
    assert!(error_text(&a, &FhirError::OutcomeUnknown.to_string()));
    a.fhir_failed(&FhirError::Transport, None);
    assert!(error_text(&a, &FhirError::Transport.to_string()));

    // A key other than y/n/Esc leaves the write confirmation open.
    a.confirm = Some(crate::app::Confirm {
        message: String::new(),
        paths: Vec::new(),
        kind: ConfirmKind::FhirWrite,
    });
    assert!(a.fhir_confirm_key(KeyEvent::new(
        KeyCode::Char('x'),
        vix_input::KeyModifiers::NONE
    )));
    assert!(a.confirm.is_some());
    // `y` with nothing pending just closes it.
    assert!(a.fhir_confirm_key(KeyEvent::new(
        KeyCode::Char('y'),
        vix_input::KeyModifiers::NONE
    )));
    assert!(a.confirm.is_none());
    assert!(!a.fhir_confirm_key(KeyEvent::new(
        KeyCode::Char('y'),
        vix_input::KeyModifiers::NONE
    )));
}

// ---- T805: result lifetime ----------------------------------------------

/// Every tab opened from tab index `from` on lives in memory only.
fn all_memory_only_from(app: &App, from: usize) -> usize {
    let opened = app.editor.tabs.get(from..).unwrap_or_default();
    assert!(
        opened.iter().all(crate::editor::Tab::is_memory_only),
        "every result tab is memory-only"
    );
    opened.len()
}

#[test]
fn every_kind_of_reply_opens_in_memory_only_tabs() {
    let mut a = app_at(&temp("t805-kinds"));
    let cases: [(u16, &str, BodyState); 6] = [
        (
            200,
            r#"{"resourceType":"Patient","id":"p1"}"#,
            BodyState::Complete,
        ),
        (200, BUNDLE, BodyState::Complete),
        (404, OUTCOME, BodyState::Complete),
        (200, "[1, 2]", BodyState::Complete),
        (
            200,
            r#"{"resourceType":"Patient""#,
            BodyState::Interrupted { received: 24 },
        ),
        (200, "<html>not json</html>", BodyState::Complete),
    ];
    for (status, body, state) in cases {
        let from = a.editor.tabs.len();
        a.fhir_show(with_state(status, body, false, state));
        assert!(all_memory_only_from(&a, from) >= 1, "{body} opened a tab");
    }
    assert_eq!(a.fhir_retention, crate::editor::Retention::MemoryOnly);
}

#[test]
fn entries_keep_the_lifetime_of_their_bundle() {
    let mut a = app_at(&temp("t805-entries"));
    a.fhir_show(reply(200, BUNDLE, false));
    let reply_tab = a.editor.active;
    a.run_action("tools.http_fhir_bundle");
    assert!(a.fhir_bundle.is_some());
    a.fhir_bundle_key(KeyEvent::new(KeyCode::Enter, vix_input::KeyModifiers::NONE));
    let entry = a.editor.active_tab().unwrap();
    assert!(entry.text().contains("\"id\": \"a\""));
    assert!(entry.is_memory_only(), "an entry of a reply is memory-only");

    // A Bundle in an ordinary buffer opens ordinary entries.
    a.editor.new_tab();
    buffer_with(&mut a, BUNDLE, 0);
    a.run_action("tools.http_fhir_bundle");
    assert_eq!(a.fhir_retention, crate::editor::Retention::Ordinary);
    a.fhir_bundle_key(KeyEvent::new(KeyCode::Enter, vix_input::KeyModifiers::NONE));
    assert!(!a.editor.active_tab().unwrap().is_memory_only());

    // The viewer reopened on a reply tab is the reply's again.
    a.editor.active = reply_tab;
    a.run_action("tools.http_fhir_bundle");
    assert_eq!(a.fhir_retention, crate::editor::Retention::MemoryOnly);
}

#[test]
fn clear_last_bundle_forgets_the_result_but_keeps_open_tabs() {
    let mut a = app_at(&temp("t805-clear"));
    let ex = exchange(Interaction::Read, "Patient/a");
    a.fhir_show(answered(
        200,
        r#"{"resourceType":"Patient","id":"a"}"#,
        Some("W/\"1\""),
        ex,
    ));
    let resource_tab = a.editor.active;
    a.fhir_show(reply(200, BUNDLE, false));
    a.run_action("tools.http_fhir_bundle");
    a.fhir_net.last_destination = Some("https://example.org/fhir".to_string());
    assert!(a.fhir_last.is_some() && a.fhir_bundle.is_some());
    assert!(!a.fhir_net.versions.is_empty());
    let tabs = a.editor.tabs.len();

    a.run_action("tools.http_fhir_clear");
    assert!(a.fhir_last.is_none() && a.fhir_bundle.is_none() && a.fhir_rows.is_none());
    assert!(a.fhir_net.versions.is_empty() && a.fhir_net.last_destination.is_none());
    assert_eq!(a.fhir_retention, crate::editor::Retention::Ordinary);
    assert_eq!(a.status, t!("status.fhir_cleared").to_string());
    assert_eq!(a.editor.tabs.len(), tabs, "open result tabs stay");
    // From a tab that is not a Bundle, nothing is left to fall back on.
    a.editor.active = resource_tab;
    a.run_action("tools.http_fhir_bundle");
    assert_eq!(a.status, t!("status.fhir_no_bundle").to_string());
}

#[test]
fn another_server_or_workspace_is_a_change_of_context() {
    let mut a = app_at(&temp("t805-context"));
    a.fhir_show(reply(200, BUNDLE, false));
    a.fhir_note_destination("https://one.example/fhir");
    assert!(a.fhir_last.is_some(), "the first server is no change");
    a.fhir_note_destination("https://one.example/fhir");
    assert!(a.fhir_last.is_some(), "the same server is no change");
    let info = t!(
        "msg.fhir_context_cleared",
        destination = "https://two.example/fhir"
    )
    .to_string();
    a.fhir_note_destination("https://two.example/fhir");
    assert!(a.fhir_last.is_none(), "another server clears it");
    assert!(a.messages.items.iter().any(|m| m.text == info));
    assert_eq!(
        a.fhir_net.last_destination.as_deref(),
        Some("https://two.example/fhir")
    );

    // A write waiting for its yes is dropped with its confirmation.
    a.fhir_show(reply(200, BUNDLE, false));
    let profile = Profile::parse(r#"{"base_url":"https://two.example/fhir"}"#).unwrap();
    let spec = Spec::parse_command("delete Patient/a").unwrap();
    let built = spec.build(&profile).unwrap();
    a.fhir_confirm_write(profile, built, exchange(Interaction::Delete, "Patient/a"));
    assert!(a.confirm.is_some());
    let other = temp("t805-context-other");
    a.reroot_workspace(&other, &[]);
    assert!(a.fhir_last.is_none(), "another workspace clears it");
    assert!(a.fhir_net.pending_write.is_none() && a.confirm.is_none());
}

#[test]
fn a_result_tab_keeps_vi_registers_off_the_system_clipboard() {
    let mut a = app_at(&temp("t805-register"));
    vix_clipboard::set("before").unwrap();
    a.fhir_show(reply(200, r#"{"resourceType":"Patient","id":"p1"}"#, false));
    a.modal_write_register(
        "secret".to_string(),
        vix_modal::register::RegisterKind::Char,
    );
    assert_eq!(vix_clipboard::get().unwrap(), "before", "nothing left Vix");
    assert_eq!(
        a.modal_unnamed_text().as_deref(),
        Some("secret"),
        "p still pastes it"
    );

    // A newer copy anywhere wins, and the private copy is dropped.
    vix_clipboard::set("newer").unwrap();
    assert_eq!(a.modal_unnamed_text().as_deref(), Some("newer"));
    assert!(a.modal_private_unnamed.is_none());

    // From an ordinary buffer the unnamed register is the clipboard.
    a.fhir_show(reply(200, r#"{"resourceType":"Patient","id":"p2"}"#, false));
    a.modal_write_register("again".to_string(), vix_modal::register::RegisterKind::Char);
    a.run_action("tools.http_fhir_clear");
    assert!(a.modal_private_unnamed.is_none(), "clearing forgets it");
    a.editor.new_tab();
    a.modal_write_register("plain".to_string(), vix_modal::register::RegisterKind::Char);
    assert_eq!(vix_clipboard::get().unwrap(), "plain");
    assert!(a.modal_private_unnamed.is_none());
}

#[test]
fn hot_exit_never_backs_up_a_result_tab() {
    let dir = temp("t805-hot-exit");
    let mut a = app_at(&dir).with_backup_dir(dir.join("backup"));
    a.fhir_show(reply(
        200,
        r#"{"resourceType":"Patient","id":"MARK805"}"#,
        false,
    ));
    a.editor.new_tab_with_content("ordinary draft\n");
    a.poll_hot_exit();
    a.flush_hot_exit();
    let files: Vec<_> = std::fs::read_dir(dir.join("backup"))
        .map_or_else(|_| Vec::new(), |d| d.flatten().map(|e| e.path()).collect());
    assert_eq!(files.len(), 1, "only the ordinary draft: {files:?}");
    for f in files {
        let bytes = std::fs::read(f).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("MARK805"));
    }
}

// Offline FHIR Bundle inspection (T811): compiled in every build, so it runs
// under the HTTP build (`cargo test -p vix-tui`) and the minimal build
// (`--no-default-features`) alike.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

const BUNDLE: &str = r#"{
  "resourceType": "Bundle", "type": "searchset", "total": 2,
  "link": [{"relation": "next", "url": "https://fhir.invalid/r4/Patient?page=2"}],
  "entry": [
    {"resource": {"resourceType": "Patient", "id": "a", "name": [{"family": "Smith", "given": ["Ann"]}]}},
    {"resource": {"resourceType": "Patient", "id": "b", "name": [{"family": "Jones"}]}}
  ]
}"#;

const MISSING_HTTP: &str = "msg.capability_missing";

fn new_messages(app: &App, from: usize) -> Vec<String> {
    app.messages.items[from..]
        .iter()
        .map(|m| m.text.clone())
        .collect()
}

fn missing_http() -> String {
    t!(MISSING_HTTP, name = "http").to_string()
}

/// Every action id under `items`, submenus included.
fn walk(items: &[vix::menu::Item], out: &mut Vec<&'static str>) {
    for it in items {
        match it.submenu {
            Some(sub) => walk(sub, out),
            None if !it.action.is_empty() => out.push(it.action),
            None => {}
        }
    }
}

/// A Bundle saved as a file opens in the viewer and an entry opens in a tab,
/// with or without the `http` capability.
#[test]
fn a_saved_bundle_is_inspected_in_every_build() {
    let dir = unique_dir("t811-saved-bundle");
    let file = dir.join("bundle.json");
    fs::write(&file, BUNDLE).unwrap();
    let mut app = app_at(&dir);
    app.open_initial(&file);
    let before = app.messages.items.len();
    app.run_action("tools.fhir_bundle");
    let panel = app.fhir_bundle.as_ref().expect("the viewer opens offline");
    assert_eq!(panel.len(), 2);
    assert_eq!(
        new_messages(&app, before),
        Vec::<String>::new(),
        "no capability warning"
    );
    let screen = draw_frame(&mut app, 120, 40);
    assert!(screen.contains("Patient/a"), "{screen}");
    let hint = if cfg!(feature = "http") {
        t!("ui.fhir_bundle_hint").to_string()
    } else {
        t!("ui.fhir_bundle_hint_local").to_string()
    };
    assert!(screen.contains(&hint), "the hint fits the build: {screen}");

    app.on_key(keycode(KeyCode::Down));
    let tabs = app.editor.tabs.len();
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.fhir_bundle.is_none());
    assert_eq!(app.editor.tabs.len(), tabs + 1);
    let text = app.editor.active_tab().unwrap().text();
    assert!(text.contains("\"id\": \"b\""), "{text}");
    fs::remove_dir_all(&dir).ok();
}

/// The ids before T811 still work for saved keybindings, in every build.
#[test]
fn the_old_ids_still_open_and_clear_the_viewer() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, BUNDLE, 0);
    let before = app.messages.items.len();
    app.run_action("tools.http_fhir_bundle");
    assert_eq!(
        app.fhir_bundle.as_ref().map(vix::fhir::BundlePanel::len),
        Some(2)
    );
    app.run_action("tools.http_fhir_clear");
    assert!(app.fhir_bundle.is_none());
    assert_eq!(app.status, t!("status.fhir_cleared").to_string());
    assert_eq!(new_messages(&app, before), Vec::<String>::new());

    app.run_action("tools.fhir_bundle");
    assert!(app.fhir_bundle.is_some());
    app.run_action("tools.fhir_clear");
    assert!(app.fhir_bundle.is_none());
    assert!(vix::capability::is_available("tools.http_fhir_bundle"));
    assert!(vix::capability::is_available("tools.http_fhir_clear"));
}

/// Sending a request and following a `next` link are remote: they need
/// `http`, and a minimal build says so instead of doing nothing.
#[test]
fn requests_and_paging_follow_the_http_capability() {
    let mut app = app_at(Path::new("."));
    let before = app.messages.items.len();
    app.run_action("tools.http_fhir_request");
    if cfg!(feature = "http") {
        assert!(
            app.prompt
                .as_ref()
                .is_some_and(|p| matches!(p.kind, PromptKind::FhirRequest)),
            "the request prompt opens"
        );
        app.on_key(esc());
    } else {
        assert!(app.prompt.is_none());
        assert_eq!(new_messages(&app, before), vec![missing_http()]);
    }

    if !cfg!(feature = "http") {
        buffer_with(&mut app, BUNDLE, 0);
        app.run_action("tools.fhir_bundle");
        let before = app.messages.items.len();
        app.on_key(key('n'));
        assert_eq!(new_messages(&app, before), vec![missing_http()]);
        assert_eq!(
            app.fhir_bundle.as_ref().map(vix::fhir::BundlePanel::len),
            Some(2),
            "the open page stays"
        );
    }
}

/// The Tools menu lists FHIR Bundle and Clear in every build and FHIR Request
/// exactly when this build can send it.
#[test]
fn the_tools_menu_lists_what_the_build_can_run() {
    let _app = app_at(Path::new("."));
    let mut ids = Vec::new();
    for m in vix::menu::menus() {
        walk(m.items, &mut ids);
    }
    assert!(ids.contains(&"tools.fhir_bundle"));
    assert!(ids.contains(&"tools.fhir_clear"));
    assert_eq!(
        ids.contains(&"tools.http_fhir_request"),
        cfg!(feature = "http")
    );
    assert!(
        !ids.contains(&"tools.http_fhir_bundle"),
        "the old id is an alias, not a second leaf"
    );
}

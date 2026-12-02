// Shared fixtures/helpers live in `common.rs`.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

const BUNDLE: &str = r#"{
  "resourceType": "Bundle", "type": "searchset", "total": 2,
  "link": [{"relation": "next", "url": "NEXT"}],
  "entry": [
    {"resource": {"resourceType": "Patient", "id": "a", "name": [{"family": "Smith", "given": ["Ann"]}]}},
    {"resource": {"resourceType": "Patient", "id": "b", "name": [{"family": "Jones"}]}}
  ]
}"#;

fn active_text(app: &App) -> String {
    app.editor.active_tab().unwrap().text()
}

#[test]
fn bundle_viewer_lists_entries_and_opens_one_in_a_tab() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, &BUNDLE.replace("NEXT", "https://x/next"), 0);
    app.run_action("tools.http_fhir_bundle");
    let panel = app
        .fhir_bundle
        .as_ref()
        .expect("viewer opens on the buffer");
    assert_eq!(panel.len(), 2);
    assert_eq!(panel.bundle.total, Some(2));
    let screen = draw_frame(&mut app, 120, 40);
    assert!(screen.contains("Patient"), "{screen}");
    draw_frame(&mut app, 50, 16);

    app.on_key(keycode(KeyCode::Down));
    assert_eq!(app.fhir_bundle.as_ref().unwrap().selected, 1);
    let tabs_before = app.editor.tabs.len();
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.fhir_bundle.is_none(),
        "Enter opens the entry and closes"
    );
    assert_eq!(app.editor.tabs.len(), tabs_before + 1);
    let text = active_text(&app);
    assert!(
        text.contains("\"id\": \"b\""),
        "pretty-printed resource: {text}"
    );
    assert!(
        app.editor.active_tab().unwrap().path.is_none(),
        "never a file"
    );

    // The Bundle is remembered (in memory) so the viewer reopens from the
    // entry tab.
    app.run_action("tools.http_fhir_bundle");
    assert!(app.fhir_bundle.is_some());
    app.on_key(esc());
    assert!(app.fhir_bundle.is_none());
}

/// Synthetic records for T815: one name from two sources (same `Type/id`),
/// a single-part name and a right-to-left name with supplied text.
const WORLDWIDE: &str = r##"{
  "resourceType": "Bundle", "type": "searchset",
  "entry": [
    {"fullUrl": "https://a.example/fhir/Patient/p1", "resource": {"resourceType": "Patient", "id": "p1",
      "meta": {"source": "#clinic-a"},
      "identifier": [{"type": {"text": "MRN"}, "system": "https://a.example/mrn", "value": "A-100"}],
      "name": [{"family": "García", "given": ["Lucía"]}]}},
    {"fullUrl": "https://b.example/fhir/Patient/p1", "resource": {"resourceType": "Patient", "id": "p1",
      "meta": {"source": "#clinic-b"},
      "identifier": [{"type": {"text": "MRN"}, "value": "B-200"}],
      "name": [{"family": "García", "given": ["Lucía"]}]}},
    {"resource": {"resourceType": "Patient", "id": "m", "name": [{"given": ["Sukarno"]}]}},
    {"resource": {"resourceType": "Patient", "id": "r",
      "name": [{"family": "عبد الله", "given": ["محمد"], "text": "محمد عبد الله"}]}}
  ]
}"##;

#[test]
fn same_name_records_are_told_apart_by_keyboard_in_a_narrow_terminal() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, WORLDWIDE, 0);
    app.run_action("tools.http_fhir_bundle");
    assert_eq!(app.fhir_bundle.as_ref().unwrap().len(), 4);

    // Wide: parts are labelled, never joined as "family, given".
    let wide = draw_frame(&mut app, 120, 40);
    assert!(wide.contains("García (family), Lucía (given)"), "{wide}");
    assert!(wide.contains("MRN A-100"), "{wide}");
    assert!(!wide.contains("García, Lucía"), "{wide}");

    // 40 columns: the highlighted record's identifiers, system and source.
    let first = draw_frame(&mut app, 40, 20);
    assert!(first.contains("A-100"), "{first}");
    assert!(first.contains("#clinic-a"), "{first}");
    assert!(first.contains("a.example/mrn"), "{first}");
    for line in first.lines() {
        assert!(line.chars().count() <= 40, "{line}");
    }

    app.on_key(keycode(KeyCode::Down));
    let second = draw_frame(&mut app, 40, 20);
    assert!(second.contains("B-200"), "{second}");
    assert!(second.contains("(no system)"), "{second}");
    assert!(second.contains("#clinic-b"), "{second}");
    assert!(!second.contains("#clinic-a"), "{second}");

    // A single-part name is that one part, labelled.
    app.on_key(keycode(KeyCode::Down));
    let mono = draw_frame(&mut app, 40, 20);
    assert!(mono.contains("Sukarno (given)"), "{mono}");

    // Right-to-left: the supplied text, as written.
    app.on_key(keycode(KeyCode::Down));
    let rtl = draw_frame(&mut app, 40, 20);
    assert!(rtl.contains("محمد عبد الله"), "{rtl}");
    assert!(!rtl.contains("عبد الله, محمد"), "{rtl}");

    // Back up to the second record and open it: the one selected opens.
    app.on_key(keycode(KeyCode::Up));
    app.on_key(keycode(KeyCode::Up));
    app.on_key(keycode(KeyCode::Enter));
    let text = active_text(&app);
    assert!(text.contains("B-200"), "{text}");
    assert!(text.contains("#clinic-b"), "{text}");
}

#[test]
fn a_buffer_whose_bundle_stops_early_says_so() {
    let mut app = app_at(Path::new("."));
    let full = BUNDLE.replace("NEXT", "https://x/next");
    buffer_with(&mut app, full.get(..full.len() / 2).unwrap(), 0);
    app.run_action("tools.http_fhir_bundle");
    assert!(app.fhir_bundle.is_none());
    assert_eq!(app.status, t!("status.fhir_bundle_incomplete").to_string());
}

#[test]
fn bundle_viewer_without_a_bundle_says_so() {
    let mut app = app_at(Path::new("."));
    buffer_with(&mut app, "just prose", 0);
    app.run_action("tools.http_fhir_bundle");
    assert!(app.fhir_bundle.is_none());
    assert!(!app.status.is_empty(), "explains why nothing opened");
}

#[test]
fn request_without_a_profile_reports_it_and_sends_nothing() {
    let dir = unique_dir("fhir-noprofile");
    let mut app = app_at(&dir);
    app.run_action("tools.http_fhir_request");
    type_str(&mut app, "read Patient/1\n");
    assert!(!app.http_running());
    assert!(app.status.contains("fhir.json"), "{}", app.status);
}

#[test]
fn a_bad_command_is_refused_before_any_network_use() {
    let dir = unique_dir("fhir-badcmd");
    fs::create_dir_all(dir.join(".vix")).unwrap();
    fs::write(
        dir.join(".vix/fhir.json"),
        r#"{"base_url":"http://127.0.0.1:9"}"#,
    )
    .unwrap();
    let mut app = app_at(&dir);
    app.run_action("tools.http_fhir_request");
    type_str(&mut app, "frobnicate Patient\n");
    assert!(!app.http_running());
}

mod net {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// A loopback server answering each request in turn; returns the base URL
    /// and a handle yielding the request lines it saw.
    fn serve(replies: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut lines = Vec::new();
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0_u8; 8192];
                let n = stream.read(&mut buf).unwrap();
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                lines.push(text.lines().next().unwrap_or("").to_string());
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/fhir+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            lines
        });
        (base, handle)
    }

    fn workspace(base: &str) -> PathBuf {
        // The port makes the directory unique per test (tests run in parallel).
        let tag: String = base.chars().filter(char::is_ascii_digit).collect();
        let dir = unique_dir(&format!("fhir-net-{tag}"));
        fs::create_dir_all(dir.join(".vix")).unwrap();
        fs::write(
            dir.join(".vix/fhir.json"),
            format!(r#"{{"base_url":"{base}/fhir"}}"#),
        )
        .unwrap();
        dir
    }

    fn finish(app: &mut App) {
        wait_until(
            app,
            App::poll_http,
            |a| !a.http_running(),
            Duration::from_secs(10),
        );
    }

    #[test]
    fn search_shows_json_then_the_viewer_pages_through_next() {
        let (base, server) = serve_pages();
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "search Patient name=smith\n");
        assert!(app.http_running());
        finish(&mut app);

        let text = active_text(&app);
        assert!(text.contains("\"resourceType\": \"Bundle\""), "{text}");
        assert!(app.status.contains('2'), "count in status: {}", app.status);

        app.run_action("tools.http_fhir_bundle");
        assert_eq!(app.fhir_bundle.as_ref().unwrap().len(), 2);
        app.on_key(key('n'));
        assert!(app.http_running());
        finish(&mut app);
        let panel = app.fhir_bundle.as_ref().expect("viewer shows page two");
        assert_eq!(panel.len(), 1);
        assert!(panel.next_link().is_none());

        let lines = server.join().unwrap();
        assert!(
            lines[0].starts_with("GET /fhir/Patient?name=smith HTTP/1.1"),
            "{lines:?}"
        );
        assert!(lines[1].contains("_getpages=p2"), "{lines:?}");
    }

    /// T812: the App reads a shared-secret OAuth profile under its name,
    /// `oauth_client_secret`, and under the earlier `smart_backend`: both get
    /// as far as reading the client id (unset here, so nothing is sent), and
    /// neither is an invalid profile.
    #[test]
    fn shared_secret_oauth_profiles_load_under_both_names() {
        for kind in ["oauth_client_secret", "smart_backend"] {
            let dir = unique_dir(&format!("fhir-oauth-{kind}"));
            fs::create_dir_all(dir.join(".vix")).unwrap();
            fs::write(
                dir.join(".vix/fhir.json"),
                format!(
                    r#"{{"base_url":"http://127.0.0.1:9/fhir","auth":{{"type":"{kind}",
                    "token_url":"http://127.0.0.1:9/token",
                    "client_id_env":"FHIR_T812_NEVER_SET_ID",
                    "client_secret_env":"FHIR_T812_NEVER_SET_SECRET"}}}}"#
                ),
            )
            .unwrap();
            let mut app = app_at(&dir);
            let before = app.messages.items.len();
            app.run_action("tools.http_fhir_request");
            type_str(&mut app, "read Patient/1\n");
            finish(&mut app);
            let new: Vec<&str> = app.messages.items[before..]
                .iter()
                .map(|m| m.text.as_str())
                .collect();
            assert!(
                new.iter()
                    .any(|m| m.contains("FHIR_T812_NEVER_SET_ID is not set")),
                "{kind}: {new:?}"
            );
            assert!(
                !new.iter().any(|m| m.contains("invalid FHIR profile")),
                "{kind}: {new:?}"
            );
        }
    }

    /// Two pages served from one listener whose port the first page's `next`
    /// link must name.
    fn serve_pages() -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let next = format!("{base}/fhir?_getpages=p2");
        let pages = vec![
            BUNDLE.replace("NEXT", &next),
            r#"{"resourceType":"Bundle","type":"searchset","entry":[{"resource":{"resourceType":"Patient","id":"c"}}]}"#
                .to_string(),
        ];
        let handle = std::thread::spawn(move || {
            let mut lines = Vec::new();
            for body in pages {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0_u8; 8192];
                let n = stream.read(&mut buf).unwrap();
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                lines.push(text.lines().next().unwrap_or("").to_string());
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            lines
        });
        (base, handle)
    }

    #[test]
    fn an_operation_outcome_is_rendered_as_readable_lines() {
        let oo = r#"{"resourceType":"OperationOutcome","issue":[{"severity":"error","code":"not-found","diagnostics":"Resource Patient/zz is not known"}]}"#;
        let (base, server) = serve(vec![(404, oo.to_string())]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "read Patient/zz\n");
        finish(&mut app);
        // T806: the readable lines are their own tab; the JSON tab beside
        // it holds nothing else, so it parses whole and exports as JSON.
        let text = active_text(&app);
        assert!(
            text.contains("error (not-found): Resource Patient/zz is not known"),
            "{text}"
        );
        assert!(!text.contains("resourceType"), "no JSON in the summary");
        let json_tab = app.editor.active - 1;
        let json = app.editor.tabs[json_tab].text();
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("the whole tab is JSON");
        assert_eq!(parsed["resourceType"], "OperationOutcome");
        assert_eq!(
            app.status,
            t!("status.fhir_outcome", status = 404, count = 1).to_string()
        );

        // Explicit export: Save As writes exactly that JSON.
        app.editor.active = json_tab;
        let target = dir.join("outcome-export.json");
        save_as(&mut app, &target);
        let saved = fs::read_to_string(&target).unwrap();
        assert_eq!(saved, json);
        serde_json::from_str::<serde_json::Value>(&saved).expect("the export is JSON");
        server.join().unwrap();
    }

    /// Run Save As on the active tab with `target` as the prompt's input:
    /// the one deliberate way a reply leaves memory.
    fn save_as(app: &mut App, target: &Path) {
        app.run_action("file.save_as");
        app.prompt.as_mut().unwrap().input = target.display().to_string();
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    }

    /// Decimal tokens and their units (T806): an integer, one and two
    /// trailing zeros, and a fraction longer than a 64-bit float keeps.
    const QUANTITIES: [(&str, &str); 4] = [
        ("2", "mg"),
        ("2.0", "mmol/L"),
        ("2.00", "%"),
        ("3.14159265358979323846264338327950288", "10*3/uL"),
    ];

    fn quantity(value: &str, unit: &str) -> String {
        format!(r#"{{"value":{value},"unit":"{unit}"}}"#)
    }

    /// Every `(value, unit)` pair appears in `text` as written, the value
    /// token on its own line and its unit on the next.
    fn assert_quantities(text: &str, pairs: &[(&str, &str)]) {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (value, unit) in pairs {
            let at = lines
                .iter()
                .position(|l| *l == format!(r#""value": {value},"#))
                .unwrap_or_else(|| panic!("value {value} not shown as written: {text}"));
            assert_eq!(
                lines.get(at + 1).copied(),
                Some(format!(r#""unit": "{unit}""#).as_str()),
                "unit of {value}: {text}"
            );
        }
    }

    /// T806: decimals keep their exact tokens and units through the response
    /// tab, what the screen draws, the Bundle drill-down and an explicit
    /// export (Save As).
    #[test]
    fn decimals_keep_their_tokens_through_tab_bundle_and_export() {
        let components: Vec<String> = QUANTITIES
            .iter()
            .map(|(v, u)| {
                format!(
                    r#"{{"code":{{"text":"c"}},"valueQuantity":{}}}"#,
                    quantity(v, u)
                )
            })
            .collect();
        let observation = format!(
            r#"{{"resourceType":"Observation","id":"d","status":"final","code":{{"text":"Decimals"}},"component":[{}]}}"#,
            components.join(",")
        );
        let entries: Vec<String> = QUANTITIES
            .iter()
            .enumerate()
            .map(|(i, (v, u))| {
                format!(
                    r#"{{"resource":{{"resourceType":"Observation","id":"q{i}","code":{{"text":"Q{i}"}},"valueQuantity":{}}}}}"#,
                    quantity(v, u)
                )
            })
            .collect();
        let bundle = format!(
            r#"{{"resourceType":"Bundle","type":"searchset","entry":[{}]}}"#,
            entries.join(",")
        );
        let (base, server) = serve(vec![(200, observation), (200, bundle)]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);

        // The response tab, and what the screen draws of it.
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "read Observation/d\n");
        finish(&mut app);
        let text = active_text(&app);
        assert_quantities(&text, &QUANTITIES);
        let screen = draw_frame(&mut app, 160, 80);
        for (value, unit) in QUANTITIES {
            assert!(
                screen.contains(&format!(r#""value": {value},"#)),
                "{value}: {screen}"
            );
            assert!(
                screen.contains(&format!(r#""unit": "{unit}""#)),
                "{unit}: {screen}"
            );
        }

        // Explicit export of the response tab.
        let target = dir.join("observation.json");
        save_as(&mut app, &target);
        assert_quantities(&fs::read_to_string(&target).unwrap(), &QUANTITIES);

        // The Bundle drill-down: each entry opens with its own token and unit.
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "search Observation\n");
        finish(&mut app);
        for (i, pair) in QUANTITIES.iter().enumerate() {
            app.run_action("tools.http_fhir_bundle");
            for _ in 0..i {
                app.on_key(keycode(KeyCode::Down));
            }
            app.on_key(keycode(KeyCode::Enter));
            let text = active_text(&app);
            assert!(text.contains(&format!(r#""id": "q{i}""#)), "{text}");
            assert_quantities(&text, std::slice::from_ref(pair));
            let target = dir.join(format!("entry-{i}.json"));
            save_as(&mut app, &target);
            assert_quantities(
                &fs::read_to_string(&target).unwrap(),
                std::slice::from_ref(pair),
            );
        }
        server.join().unwrap();
    }

    /// One reply whose `Content-Length` claims `claimed` bytes while only
    /// `body` is written before the connection closes.
    fn serve_raw(claimed: usize, body: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0_u8; 8192];
            let _ = stream.read(&mut buf);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(body.as_bytes());
        });
        base
    }

    /// T814: a reply cut short by the connection is its own result, not a
    /// Bundle and not a parse error: the status says incomplete, what arrived
    /// is shown as text, and the viewer has nothing to open.
    #[test]
    fn a_reply_cut_short_is_reported_as_incomplete() {
        let full = BUNDLE.replace("NEXT", "https://x/next");
        let half = full.get(..full.len() / 2).unwrap().to_string();
        let base = serve_raw(full.len(), half.clone());
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "search Patient\n");
        finish(&mut app);
        assert_eq!(
            app.status,
            t!("status.fhir_incomplete", status = 200, bytes = half.len()).to_string()
        );
        assert_eq!(active_text(&app), half);
        app.run_action("tools.http_fhir_bundle");
        assert!(
            app.fhir_bundle.is_none(),
            "an incomplete reply is not a Bundle"
        );
    }

    /// T814: a reply over `MAX_REPLY_BYTES` is refused whole: nothing opens,
    /// nothing is kept, and the status names the cap.
    #[test]
    fn a_reply_over_the_cap_is_too_large_and_opens_nothing() {
        let cap = usize::try_from(vix::fhir::MAX_REPLY_BYTES).unwrap();
        let body = format!(
            r#"{{"resourceType":"Bundle","type":"searchset","note":"{}"}}"#,
            "x".repeat(cap)
        );
        let base = serve_raw(body.len(), body);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        let tabs = app.editor.tabs.len();
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "search Patient\n");
        finish(&mut app);
        let mib = vix::fhir::MAX_REPLY_BYTES / (1024 * 1024);
        assert_eq!(
            app.status,
            t!("status.fhir_too_large", status = 200, limit = mib).to_string()
        );
        assert_eq!(app.editor.tabs.len(), tabs, "nothing opened");
    }

    /// T814: a large Bundle reply is read once; the viewer opens on the reply
    /// tab without reading it again, every row is there, and the last entry
    /// opens with its decimal intact.
    #[test]
    fn a_large_bundle_reply_opens_in_the_viewer_with_every_row() {
        const N: usize = 5_000;
        let entries: Vec<String> = (0..N)
            .map(|i| {
                format!(
                    r#"{{"resource":{{"resourceType":"Observation","id":"o{i}","code":{{"text":"Glucose"}},"valueQuantity":{{"value":5.10,"unit":"mmol/L"}}}},"search":{{"mode":"match"}}}}"#
                )
            })
            .collect();
        let body = format!(
            r#"{{"resourceType":"Bundle","type":"searchset","entry":[{}]}}"#,
            entries.join(",")
        );
        let (base, server) = serve(vec![(200, body)]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "search Observation\n");
        finish(&mut app);
        assert_eq!(app.status, t!("status.fhir_bundle", count = N).to_string());
        app.run_action("tools.http_fhir_bundle");
        let panel = app.fhir_bundle.as_ref().expect("the viewer opens");
        assert_eq!(panel.len(), N);
        assert!(
            panel.bundle.entries[0].resource.is_null(),
            "rows only: resources stay text"
        );
        let screen = draw_frame(&mut app, 100, 30);
        assert!(screen.contains("Observation/o0"), "{screen}");
        app.on_key(keycode(KeyCode::End));
        assert_eq!(app.fhir_bundle.as_ref().unwrap().selected, N - 1);
        let screen = draw_frame(&mut app, 100, 30);
        assert!(
            screen.contains(&format!("Observation/o{}", N - 1)),
            "{screen}"
        );
        app.on_key(keycode(KeyCode::Enter));
        let text = active_text(&app);
        assert!(text.contains(&format!("\"id\": \"o{}\"", N - 1)), "{text}");
        assert!(text.contains("\"value\": 5.10"), "{text}");
        server.join().unwrap();
    }
}

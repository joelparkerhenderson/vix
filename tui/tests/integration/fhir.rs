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

    /// Read one whole HTTP request: the head, then `Content-Length` body bytes.
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0_u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            data.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&data).to_string();
            let Some(end) = text.find("\r\n\r\n") else {
                if n == 0 {
                    return text;
                }
                continue;
            };
            let len = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if data.len() >= end + 4 + len || n == 0 {
                return text;
            }
        }
    }

    /// One scripted answer of [`serve_writes`].
    struct Answer {
        status: &'static str,
        etag: Option<&'static str>,
        body: String,
        delay: Duration,
    }

    fn answer(status: &'static str, etag: Option<&'static str>, body: &str) -> Answer {
        Answer {
            status,
            etag,
            body: body.to_string(),
            delay: Duration::ZERO,
        }
    }

    /// A loopback server giving each answer in turn (after its delay), then
    /// counting any further connection for half a second; the handle yields
    /// the whole requests it saw, extra connections included.
    fn serve_writes(answers: Vec<Answer>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for a in answers {
                let (mut stream, _) = listener.accept().unwrap();
                seen.push(read_request(&mut stream));
                std::thread::sleep(a.delay);
                let etag = a
                    .etag
                    .map_or_else(String::new, |t| format!("ETag: {t}\r\n"));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {}\r\n{etag}Content-Type: application/fhir+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    a.status,
                    a.body.len(),
                    a.body
                );
            }
            listener.set_nonblocking(true).unwrap();
            let until = std::time::Instant::now() + Duration::from_millis(500);
            while std::time::Instant::now() < until {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream.set_nonblocking(false).unwrap();
                    seen.push(read_request(&mut stream));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            seen
        });
        (base, handle)
    }

    fn errors_now(app: &App, from: usize) -> Vec<String> {
        app.messages.items[from..]
            .iter()
            .map(|m| m.text.clone())
            .collect()
    }

    /// T807: a write shows its operation and destination and waits for a
    /// yes; `n` sends nothing, `y` sends it.
    #[test]
    fn a_write_names_its_destination_and_waits_for_yes() {
        let created = r#"{"resourceType":"Patient","id":"new1","meta":{"versionId":"1"}}"#;
        let (base, server) = serve_writes(vec![answer("201 Created", Some("W/\"1\""), created)]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        buffer_with(
            &mut app,
            r#"{"resourceType":"Patient","name":[{"text":"Ann"}]}"#,
            0,
        );

        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "create Patient\n");
        let confirm = app.confirm.as_ref().expect("a write asks first");
        assert_eq!(
            confirm.message,
            t!(
                "confirm.fhir_write",
                operation = "create Patient",
                destination = format!("{base}/fhir")
            )
            .to_string()
        );
        assert!(!app.http_running(), "nothing is sent before the yes");
        let screen = draw_frame(&mut app, 160, 30);
        assert!(screen.contains("create Patient"), "{screen}");
        app.on_key(key('n'));
        assert!(app.confirm.is_none());
        assert!(!app.http_running());
        assert_eq!(app.status, t!("status.fhir_write_cancelled").to_string());

        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "create Patient\n");
        app.on_key(key('y'));
        assert!(app.http_running());
        assert_eq!(
            app.status,
            t!(
                "status.fhir_sending_to",
                operation = "create Patient",
                destination = format!("{base}/fhir")
            )
            .to_string()
        );
        finish(&mut app);
        assert_eq!(
            app.status,
            t!(
                "status.fhir_done_version",
                status = 201,
                version = "W/\"1\""
            )
            .to_string()
        );
        let seen = server.join().unwrap();
        assert_eq!(seen.len(), 1, "one write: {seen:?}");
        assert!(
            seen[0].starts_with("POST /fhir/Patient HTTP/1.1"),
            "{}",
            seen[0]
        );
    }

    /// T807: the `ETag` of a read is kept and sent back as `If-Match` on an
    /// update whose body names no version; when the server says the version
    /// is stale, the conflict is on the status line and in Messages, and the
    /// edited buffer is untouched.
    #[test]
    fn a_stale_version_is_a_visible_conflict_that_keeps_the_edits() {
        let read = r#"{"resourceType":"Patient","id":"7","name":[{"text":"Ann"}]}"#;
        let oo = r#"{"resourceType":"OperationOutcome","issue":[{"severity":"error","code":"conflict","diagnostics":"version mismatch"}]}"#;
        let (base, server) = serve_writes(vec![
            answer("200 OK", Some("W/\"1\""), read),
            answer("412 Precondition Failed", None, oo),
        ]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "read Patient/7\n");
        finish(&mut app);
        assert_eq!(
            app.status,
            t!(
                "status.fhir_done_version",
                status = 200,
                version = "W/\"1\""
            )
            .to_string()
        );

        let edited = r#"{"resourceType":"Patient","id":"7","name":[{"text":"Ann B."}]}"#;
        buffer_with(&mut app, edited, 0);
        let edited_tab = app.editor.active;
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "update Patient/7\n");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.message.clone()),
            Some(
                t!(
                    "confirm.fhir_write_version",
                    operation = "update Patient/7",
                    destination = format!("{base}/fhir"),
                    version = "W/\"1\""
                )
                .to_string()
            )
        );
        app.on_key(key('y'));
        let logged = app.messages.items.len();
        finish(&mut app);
        let conflict = t!(
            "status.fhir_conflict",
            target = "Patient/7",
            version = "W/\"1\"",
            status = 412
        )
        .to_string();
        assert_eq!(app.status, conflict);
        assert!(errors_now(&app, logged).contains(&conflict));
        assert_eq!(app.editor.tabs[edited_tab].text(), edited, "edits intact");
        let seen = server.join().unwrap();
        assert!(
            seen[1].starts_with("PUT /fhir/Patient/7 HTTP/1.1"),
            "{}",
            seen[1]
        );
        assert!(
            seen[1].to_ascii_lowercase().contains("if-match: w/\"1\""),
            "{}",
            seen[1]
        );
    }

    /// T807: an update whose body carries `meta.versionId` is conditional on
    /// that version; one with no version known says it replaces whatever the
    /// server holds.
    #[test]
    fn an_update_is_conditional_on_the_body_version_or_says_it_is_not() {
        let dir = unique_dir("fhir-unversioned");
        fs::create_dir_all(dir.join(".vix")).unwrap();
        fs::write(
            dir.join(".vix/fhir.json"),
            r#"{"base_url":"http://127.0.0.1:9/fhir"}"#,
        )
        .unwrap();
        let mut app = app_at(&dir);
        buffer_with(
            &mut app,
            r#"{"resourceType":"Patient","id":"7","meta":{"versionId":"5"}}"#,
            0,
        );
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "update Patient/7\n");
        let message = app.confirm.as_ref().unwrap().message.clone();
        assert!(message.contains("W/\"5\""), "{message}");
        app.on_key(esc());

        buffer_with(&mut app, r#"{"resourceType":"Patient","id":"7"}"#, 0);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "update Patient/7\n");
        assert_eq!(
            app.confirm.as_ref().map(|c| c.message.clone()),
            Some(
                t!(
                    "confirm.fhir_write_unversioned",
                    operation = "update Patient/7",
                    destination = "http://127.0.0.1:9/fhir"
                )
                .to_string()
            )
        );
        app.on_key(esc());
        assert!(!app.http_running());
    }

    /// T807, the delayed loopback: a write submitted twice while the first is
    /// in flight reaches the server once; the second attempt is refused with
    /// the outstanding exchange's operation and destination, and the first
    /// result is the one shown.
    #[test]
    fn submitting_twice_sends_one_write_and_shows_the_first_result() {
        let created = r#"{"resourceType":"Patient","id":"once"}"#;
        let mut slow = answer("201 Created", None, created);
        slow.delay = Duration::from_millis(600);
        let (base, server) = serve_writes(vec![slow]);
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        buffer_with(&mut app, r#"{"resourceType":"Patient"}"#, 0);

        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "create Patient\n");
        app.on_key(key('y'));
        assert!(app.http_running());

        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "create Patient\n");
        assert!(app.confirm.is_none(), "no second write is offered");
        let busy = t!(
            "status.fhir_busy_with",
            operation = "create Patient",
            destination = format!("{base}/fhir"),
            seconds = 0
        )
        .to_string();
        assert_eq!(app.status, busy);

        finish(&mut app);
        assert_eq!(app.status, t!("status.fhir_done", status = 201).to_string());
        assert!(active_text(&app).contains("\"id\": \"once\""));
        let seen = server.join().unwrap();
        assert_eq!(seen.len(), 1, "the server received one write: {seen:?}");
    }

    /// T807: a write that reached the server but got no reply is an unknown
    /// outcome; one that never connected was not sent. Each names the
    /// operation and destination.
    #[test]
    fn unknown_outcome_and_not_sent_are_told_apart() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream)
        });
        let dir = workspace(&base);
        let mut app = app_at(&dir);
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "delete Patient/7\n");
        app.on_key(key('y'));
        let logged = app.messages.items.len();
        finish(&mut app);
        assert!(server.join().unwrap().starts_with("DELETE /fhir/Patient/7"));
        let destination = format!("{base}/fhir");
        assert!(
            errors_now(&app, logged).contains(
                &t!(
                    "msg.fhir_outcome_unknown",
                    operation = "delete Patient/7",
                    destination = destination
                )
                .to_string()
            ),
            "{:?}",
            errors_now(&app, logged)
        );
        assert_eq!(
            app.status,
            t!(
                "status.fhir_outcome_unknown",
                operation = "delete Patient/7"
            )
            .to_string()
        );

        // Port 1 is privileged, so nothing listens there: refused, never sent.
        let destination = "http://127.0.0.1:1/fhir".to_string();
        fs::write(
            dir.join(".vix/fhir.json"),
            format!(r#"{{"base_url":"{destination}"}}"#),
        )
        .unwrap();
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "delete Patient/7\n");
        app.on_key(key('y'));
        let logged = app.messages.items.len();
        finish(&mut app);
        assert!(
            errors_now(&app, logged).contains(
                &t!(
                    "msg.fhir_write_not_sent",
                    operation = "delete Patient/7",
                    destination = destination,
                    error = vix::fhir::FhirError::Transport.to_string()
                )
                .to_string()
            ),
            "{:?}",
            errors_now(&app, logged)
        );
        assert_eq!(
            app.status,
            t!("status.fhir_write_not_sent", operation = "delete Patient/7").to_string()
        );
    }

    /// T807: a body that does not match the command is rejected locally,
    /// and says nothing was sent.
    #[test]
    fn a_mismatched_body_is_rejected_locally_and_not_sent() {
        let dir = unique_dir("fhir-mismatch");
        fs::create_dir_all(dir.join(".vix")).unwrap();
        fs::write(
            dir.join(".vix/fhir.json"),
            r#"{"base_url":"http://127.0.0.1:9/fhir"}"#,
        )
        .unwrap();
        let mut app = app_at(&dir);
        buffer_with(&mut app, r#"{"resourceType":"Patient","id":"8"}"#, 0);
        let logged = app.messages.items.len();
        app.run_action("tools.http_fhir_request");
        type_str(&mut app, "update Patient/7\n");
        assert!(app.confirm.is_none());
        assert!(!app.http_running());
        assert!(
            errors_now(&app, logged).contains(
                &t!(
                    "msg.fhir_not_sent",
                    error = vix::fhir::FhirError::BodyIdMismatch.to_string()
                )
                .to_string()
            )
        );
    }

    // ---- T805: sensitive results are not retained ------------------------

    /// An app whose every store (session, settings, hot-exit backups, local
    /// history) is inside `state`, the isolated application storage.
    fn isolated(root: &Path, state: &Path) -> App {
        let mut app = App::new(root.to_path_buf(), Settings::default())
            .with_session_path(state.join("session.toml"))
            .with_settings_path(state.join("config.toml"))
            .with_backup_dir(state.join("backup"));
        app.local_history_root = Some(state.join("history"));
        app.layout.editor = Rect::new(0, 0, 80, 24);
        app
    }

    /// Every file under `dir` whose bytes contain `marker`.
    fn files_holding(dir: &Path, marker: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(at) = todo.pop() {
            for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else if fs::read(&path)
                    .is_ok_and(|b| b.windows(marker.len()).any(|w| w == marker.as_bytes()))
                {
                    found.push(path);
                }
            }
        }
        found
    }

    /// Fetch a search Bundle, open one of its entries, and read a resource
    /// the server answers with an `OperationOutcome` (an error view).
    fn open_results(app: &mut App) {
        app.run_action("tools.http_fhir_request");
        type_str(app, "search Patient name=synthetic\n");
        finish(app);
        app.run_action("tools.http_fhir_bundle");
        app.on_key(keycode(KeyCode::Down));
        app.on_key(keycode(KeyCode::Enter));
        app.run_action("tools.http_fhir_request");
        type_str(app, "read Patient/zz\n");
        finish(app);
    }

    /// T805 acceptance: synthetic results carrying a unique marker are opened
    /// (a Bundle, an entry drilled into, an error view) beside an ordinary
    /// unsaved document; through an idle pass, a crash and restart, and a
    /// quit and restart, the isolated application storage and the recovery
    /// prompt never hold the marker, while the ordinary document is
    /// recovered each time.
    #[test]
    fn sensitive_results_are_not_retained_but_ordinary_work_is_recovered() {
        let marker = format!("SYNTH-T805-{}", std::process::id());
        let bundle = format!(
            r#"{{"resourceType":"Bundle","type":"searchset","entry":[
                {{"resource":{{"resourceType":"Patient","id":"s1","name":[{{"text":"{marker} Alpha"}}]}}}},
                {{"resource":{{"resourceType":"Observation","id":"o1","valueString":"{marker} value"}}}}]}}"#
        );
        let outcome = format!(
            r#"{{"resourceType":"OperationOutcome","issue":[{{"severity":"error","code":"not-found","diagnostics":"{marker} unknown"}}]}}"#
        );
        let (base, server) = serve(vec![
            (200, bundle.clone()),
            (404, outcome.clone()),
            (200, bundle),
            (404, outcome),
        ]);
        let dir = workspace(&base);
        let state = dir.join("state");
        let draft = "ordinary unsaved draft\n";

        // Idle, then a crash.
        let mut app = isolated(&dir, &state);
        app.open_stdin_buffer(draft);
        open_results(&mut app);
        let results = app
            .editor
            .tabs
            .iter()
            .filter(|t| t.text().contains(&marker))
            .count();
        assert_eq!(results, 4, "Bundle, entry, outcome JSON and its issues");
        assert!(
            app.editor
                .tabs
                .iter()
                .filter(|t| t.text().contains(&marker))
                .all(vix::editor::Tab::is_memory_only)
        );
        app.poll_hot_exit();
        assert_eq!(fs::read_dir(state.join("backup")).unwrap().count(), 1);
        assert_eq!(files_holding(&dir, &marker), Vec::<PathBuf>::new());
        drop(app);

        // Restart: only the ordinary document is offered back.
        let mut app = isolated(&dir, &state);
        app.offer_untitled_recovery();
        let offer = app.confirm.as_ref().expect("the draft is offered back");
        assert!(!offer.message.contains(&marker));
        let screen = draw_frame(&mut app, 100, 30);
        assert!(!screen.contains(&marker), "{screen}");
        app.on_key(key('r'));
        assert!(!app.recovery_pending());
        assert_eq!(app.editor.active_tab().unwrap().text(), draft);
        assert!(app.editor.tabs.iter().all(|t| !t.text().contains(&marker)));

        // The same results again, then a quit.
        open_results(&mut app);
        app.poll_hot_exit();
        app.on_exit();
        drop(app);
        assert_eq!(files_holding(&dir, &marker), Vec::<PathBuf>::new());

        // Restart: the draft (still unsaved) comes back once more.
        let mut app = isolated(&dir, &state);
        app.offer_untitled_recovery();
        assert!(app.recovery_pending() || app.confirm.is_some());
        app.on_key(key('r'));
        assert!(app.editor.tabs.iter().any(|t| t.text() == draft));
        assert!(app.editor.tabs.iter().all(|t| !t.text().contains(&marker)));
        assert_eq!(files_holding(&dir, &marker), Vec::<PathBuf>::new());
        assert_eq!(server.join().unwrap().len(), 4);
    }
}

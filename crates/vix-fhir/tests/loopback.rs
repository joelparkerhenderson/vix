//! The network layer against a loopback `TcpListener` stand-in server. No real
//! FHIR server is ever contacted.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::io::{Read, Write};
use std::net::TcpListener;

use vix_fhir::net::{BodyState, execute, execute_capped, fetch_token};
use vix_fhir::{Profile, Spec, parse_bundle};

/// Read one full HTTP request (headers, then `Content-Length` body bytes).
fn read_request(stream: &mut std::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut buf = [0_u8; 4096];
    loop {
        let n = stream.read(&mut buf).unwrap();
        data.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&data).to_string();
        if let Some(end) = text.find("\r\n\r\n") {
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
        } else if n == 0 {
            return text;
        }
    }
}

/// Serve each `(status line, body)` in turn on a loopback port; returns the
/// base URL and a handle yielding the raw requests received.
fn serve(replies: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, body) in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            seen.push(request);
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/fhir+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        seen
    });
    (base, handle)
}

fn no_env(_: &str) -> Option<String> {
    None
}

#[test]
fn search_returns_a_parseable_bundle_with_fhir_accept() {
    let bundle = r#"{"resourceType":"Bundle","type":"searchset","entry":[{"resource":{"resourceType":"Patient","id":"1"}}]}"#;
    let (base, server) = serve(vec![("200 OK", bundle.to_string())]);
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}/fhir"}}"#)).unwrap();
    let built = Spec::parse_command("search Patient name=Smith")
        .unwrap()
        .build(&profile)
        .unwrap();
    let resp = execute(&profile, &built, &no_env).unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(parse_bundle(&resp.body).unwrap().entries.len(), 1);
    let seen = server.join().unwrap();
    assert!(
        seen[0].starts_with("GET /fhir/Patient?name=Smith HTTP/1.1"),
        "{}",
        seen[0]
    );
    assert!(
        seen[0]
            .to_ascii_lowercase()
            .contains("accept: application/fhir+json")
    );
    assert!(!seen[0].to_ascii_lowercase().contains("authorization"));
}

#[test]
fn error_status_is_a_response_not_an_error() {
    let oo =
        r#"{"resourceType":"OperationOutcome","issue":[{"severity":"error","code":"not-found"}]}"#;
    let (base, server) = serve(vec![("404 Not Found", oo.to_string())]);
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}"}}"#)).unwrap();
    let built = Spec::parse_command("read Patient/nope")
        .unwrap()
        .build(&profile)
        .unwrap();
    let resp = execute(&profile, &built, &no_env).unwrap();
    assert_eq!(resp.status, 404);
    server.join().unwrap();
}

#[test]
fn bearer_token_is_sent_from_the_environment() {
    let (base, server) = serve(vec![(
        "200 OK",
        r#"{"resourceType":"Patient"}"#.to_string(),
    )]);
    let profile = Profile::parse(&format!(
        r#"{{"base_url":"{base}","auth":{{"type":"bearer","token_env":"FHIR_TOKEN"}}}}"#
    ))
    .unwrap();
    let built = Spec::parse_command("read Patient/1")
        .unwrap()
        .build(&profile)
        .unwrap();
    let env = |n: &str| (n == "FHIR_TOKEN").then(|| "s3cret".to_string());
    execute(&profile, &built, &env).unwrap();
    let seen = server.join().unwrap();
    assert!(
        seen[0].contains("uthorization: Bearer s3cret"),
        "{}",
        seen[0]
    );
}

#[test]
fn oauth_client_secret_fetches_a_token_then_uses_it() {
    let (base, server) = serve(vec![
        (
            "200 OK",
            r#"{"access_token":"tok123","token_type":"bearer"}"#.to_string(),
        ),
        ("200 OK", r#"{"resourceType":"Patient"}"#.to_string()),
    ]);
    let profile = Profile::parse(&format!(
        r#"{{"base_url":"{base}/fhir","auth":{{"type":"oauth_client_secret","token_url":"{base}/token",
        "client_id_env":"FHIR_ID","client_secret_env":"FHIR_SECRET","scope":"system/*.read"}}}}"#
    ))
    .unwrap();
    let env = |n: &str| match n {
        "FHIR_ID" => Some("cid".to_string()),
        "FHIR_SECRET" => Some("csec".to_string()),
        _ => None,
    };
    let built = Spec::parse_command("read Patient/1")
        .unwrap()
        .build(&profile)
        .unwrap();
    execute(&profile, &built, &env).unwrap();
    let seen = server.join().unwrap();
    assert!(seen[0].starts_with("POST /token"), "{}", seen[0]);
    assert!(seen[0].contains("grant_type=client_credentials"));
    // Basic base64("cid:csec") = Y2lkOmNzZWM=
    assert!(seen[0].contains("Basic Y2lkOmNzZWM="), "{}", seen[0]);
    assert!(seen[1].contains("Bearer tok123"), "{}", seen[1]);
}

/// Also a profile written with the earlier name `smart_backend` (T812).
#[test]
fn token_failure_surfaces_as_a_typed_error() {
    let (base, server) = serve(vec![(
        "401 Unauthorized",
        r#"{"error":"invalid_client"}"#.to_string(),
    )]);
    let profile = Profile::parse(&format!(
        r#"{{"base_url":"{base}","auth":{{"type":"smart_backend","token_url":"{base}/token",
        "client_id_env":"FHIR_ID","client_secret_env":"FHIR_SECRET"}}}}"#
    ))
    .unwrap();
    let env = |_: &str| Some("x".to_string());
    assert_eq!(
        fetch_token(&profile, &env),
        Err(vix_fhir::FhirError::BadTokenResponse)
    );
    server.join().unwrap();
}

#[test]
fn unreachable_server_is_a_transport_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}"}}"#)).unwrap();
    let built = Spec::parse_command("capabilities")
        .unwrap()
        .build(&profile)
        .unwrap();
    assert_eq!(
        execute(&profile, &built, &no_env).unwrap_err(),
        vix_fhir::FhirError::Transport
    );
}

#[test]
fn a_capped_reply_says_whether_its_body_is_whole() {
    let bundle = r#"{"resourceType":"Bundle","type":"searchset","entry":[]}"#.to_string();
    let (base, handle) = serve(vec![("200 OK", bundle.clone()), ("200 OK", bundle.clone())]);
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}/fhir"}}"#)).unwrap();
    let built = Spec::parse_command("search Observation")
        .unwrap()
        .build(&profile)
        .unwrap();
    let whole = execute_capped(&profile, &built, &no_env, 1024).unwrap();
    assert_eq!(whole.state, BodyState::Complete);
    assert_eq!(whole.response.body, bundle);
    let over = execute_capped(&profile, &built, &no_env, 10).unwrap();
    assert_eq!(over.state, BodyState::TooLarge { limit: 10 });
    assert_eq!(over.response.body, "", "nothing past the cap is kept");
    handle.join().unwrap();
}

/// T807: a version-aware update sends `If-Match`; the server's `ETag` comes
/// back in the response headers; a stale version is a `412` response (a
/// conflict the caller shows), not a transport error.
#[test]
fn a_versioned_update_sends_if_match_and_reads_the_etag() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, etag) in [
            ("200 OK", "W/\"4\""),
            ("412 Precondition Failed", "W/\"5\""),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            seen.push(read_request(&mut stream));
            let body = r#"{"resourceType":"Patient","id":"7","meta":{"versionId":"4"}}"#;
            write!(
                stream,
                "HTTP/1.1 {status}\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        seen
    });
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}/fhir"}}"#)).unwrap();
    let body = r#"{"resourceType":"Patient","id":"7","meta":{"versionId":"3"}}"#;
    let tag = vix_fhir::body_version(body).unwrap();
    let built = Spec::parse_command("update Patient/7")
        .unwrap()
        .with_body(body.into())
        .build(&profile)
        .unwrap()
        .with_if_match(&tag);
    let ok = execute_capped(&profile, &built, &no_env, 1 << 20).unwrap();
    assert_eq!(ok.response.status, 200);
    assert_eq!(
        vix_fhir::etag(&ok.response.headers).as_deref(),
        Some("W/\"4\"")
    );
    let stale = execute_capped(&profile, &built, &no_env, 1 << 20).unwrap();
    assert!(vix_fhir::is_version_conflict(stale.response.status));
    let seen = server.join().unwrap();
    assert!(
        seen[0].starts_with("PUT /fhir/Patient/7 HTTP/1.1"),
        "{}",
        seen[0]
    );
    assert!(
        seen[0].to_ascii_lowercase().contains("if-match: w/\"3\""),
        "{}",
        seen[0]
    );
}

/// T807: a server that takes the request and closes without a reply may
/// have applied it: the outcome is unknown, never "not sent".
#[test]
fn a_reply_that_never_comes_is_an_unknown_outcome() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream)
    });
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}"}}"#)).unwrap();
    let built = Spec::parse_command("delete Patient/7")
        .unwrap()
        .build(&profile)
        .unwrap();
    let err = execute_capped(&profile, &built, &no_env, 1 << 20).unwrap_err();
    assert_eq!(err, vix_fhir::FhirError::OutcomeUnknown);
    assert!(server.join().unwrap().starts_with("DELETE /Patient/7"));

    // Refused before anything was written: not sent.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}"}}"#)).unwrap();
    let built = Spec::parse_command("delete Patient/7")
        .unwrap()
        .build(&profile)
        .unwrap();
    assert_eq!(
        execute_capped(&profile, &built, &no_env, 1 << 20).unwrap_err(),
        vix_fhir::FhirError::Transport
    );
}

/// T807: a server that accepts the request and stays silent past the read
/// timeout leaves the outcome unknown.
#[test]
fn a_silent_server_past_the_read_timeout_is_an_unknown_outcome() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_request(&mut stream);
        // Hold the connection open, silent, until the client gives up.
        let _ = done_rx.recv_timeout(std::time::Duration::from_secs(10));
        request
    });
    let profile = Profile::parse(&format!(r#"{{"base_url":"{base}"}}"#)).unwrap();
    let body = r#"{"resourceType":"Patient"}"#;
    let built = Spec::parse_command("create Patient")
        .unwrap()
        .with_body(body.into())
        .build(&profile)
        .unwrap();
    let timeouts = vix_fhir::net::Timeouts::new(
        std::time::Duration::from_secs(5),
        std::time::Duration::from_millis(200),
    );
    let err = vix_fhir::net::execute_capped_with(&profile, &built, &no_env, 1 << 20, timeouts)
        .unwrap_err();
    done_tx.send(()).unwrap();
    assert_eq!(err, vix_fhir::FhirError::OutcomeUnknown);
    assert!(server.join().unwrap().starts_with("POST /Patient"));
}

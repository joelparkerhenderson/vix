//! Round-3 tests of the HL7 view and MLLP send glue. Sends go to a loopback
//! listener on an ephemeral 127.0.0.1 port; nothing leaves the machine.

#[cfg(feature = "http")]
use std::io::{Read, Write};
#[cfg(feature = "http")]
use std::net::TcpListener;

use ratatui::layout::Rect;
use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::app::cov4::{app_at, buffer_with, temp};
#[cfg(feature = "http")]
use crate::app::cov4::{content, key};
use crate::app::{App, Focus};

const MSG: &str =
    "MSH|^~\\&|APP|FAC|DEST|FAC|20260101||ADT^A01|CTRL1|P|2.5\rPID|1||123||DOE^JOHN\r";

fn press(app: &mut App, code: KeyCode) {
    app.hl7_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn left_click(col: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// Accept one connection, read the MLLP frame, answer with `reply` (framed)
/// or just hang up when `None`. Returns what the client sent.
#[cfg(feature = "http")]
fn mllp_server(reply: Option<&'static str>) -> (u16, std::thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 1024];
        while !got.ends_with(&[0x1C, 0x0D]) {
            let n = stream.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            got.extend_from_slice(&buf[..n]);
        }
        if let Some(text) = reply {
            stream
                .write_all(&vix_hl7::mllp::frame(&vix_hl7::mllp::to_wire(text)))
                .unwrap();
        }
        got
    });
    (port, handle)
}

#[cfg(feature = "http")]
fn settle(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.hl7_running() {
        app.poll_hl7();
        assert!(std::time::Instant::now() < deadline, "no outcome");
        std::thread::yield_now();
    }
}

#[cfg(feature = "http")]
fn error_text(app: &App) -> String {
    app.messages.items.last().map_or_default(|m| m.text.clone())
}

#[test]
fn viewing_needs_an_msh_and_the_panel_keys_navigate_and_jump() {
    let mut app = app_at(&temp("hl7-view"));
    assert!(!app.run_hl7_action("tools.nothing"));
    buffer_with(&mut app, "just prose", 0);
    assert!(app.run_hl7_action("tools.hl7_view"));
    assert_eq!(app.status, t!("status.hl7_no_message").to_string());
    assert!(app.hl7_panel.is_none());

    buffer_with(&mut app, MSG, 0);
    app.run_hl7_action("tools.hl7_view");
    let total = app.hl7_panel.as_ref().expect("panel opens").len();
    assert!(total > 2);
    app.layout.hl7_panel = Rect::new(0, 0, 60, 4);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::PageDown);
    press(&mut app, KeyCode::PageUp);
    // Filter by typing, then edit it with Backspace.
    for c in "pid".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let filtered = app.hl7_panel.as_ref().unwrap().matches().len();
    assert!(filtered > 0 && filtered < total, "{filtered} of {total}");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Tab); // ignored
    press(&mut app, KeyCode::Enter);
    assert!(app.hl7_panel.is_none(), "Enter closes the panel");
    assert_eq!(app.focus, Focus::Editor);
    // The cursor landed on a PID line (line 2 of the message).
    assert_eq!(app.editor.cursor_line(), 1);

    app.run_hl7_action("tools.hl7_view");
    press(&mut app, KeyCode::Esc);
    assert!(app.hl7_panel.is_none());
    press(&mut app, KeyCode::Down); // no panel: ignored
}

#[test]
fn clicking_a_panel_row_jumps_but_other_mouse_events_do_not() {
    let mut app = app_at(&temp("hl7-mouse"));
    buffer_with(&mut app, MSG, 0);
    app.run_hl7_action("tools.hl7_view");
    app.layout.hl7_panel = Rect::new(2, 2, 60, 6);
    let moved = MouseEvent {
        kind: MouseEventKind::Moved,
        ..left_click(3, 3)
    };
    app.hl7_mouse(moved);
    assert!(app.hl7_panel.is_some());
    app.hl7_mouse(left_click(0, 0)); // outside the panel
    assert!(app.hl7_panel.is_some());
    app.hl7_mouse(left_click(3, 4)); // third row
    assert!(app.hl7_panel.is_none(), "a click on a row jumps and closes");
    assert_eq!(app.focus, Focus::Editor);
    app.hl7_mouse(left_click(3, 4)); // no panel any more
}

#[cfg(feature = "http")]
#[test]
fn sending_asks_for_an_endpoint_and_refuses_bad_input() {
    let mut app = app_at(&temp("hl7-prompt"));
    buffer_with(&mut app, "plain text", 0);
    app.run_hl7_action("tools.hl7_send");
    assert_eq!(app.status, t!("status.hl7_no_message").to_string());
    assert!(app.prompt.is_none());

    buffer_with(&mut app, MSG, 0);
    app.run_hl7_action("tools.hl7_send");
    assert!(app.prompt.is_some(), "the endpoint prompt opens");
    app.prompt = None;

    app.accept_hl7_send("no-port-here");
    assert_eq!(app.status, t!("status.hl7_bad_endpoint").to_string());
    buffer_with(&mut app, "plain text", 0);
    app.accept_hl7_send("127.0.0.1:9");
    assert_eq!(app.status, t!("status.hl7_no_message").to_string());
    assert!(!app.hl7_running());
}

#[cfg(feature = "http")]
#[test]
fn an_accepted_message_opens_the_reply_in_a_read_only_tab() {
    let (port, server) = mllp_server(Some(
        "MSH|^~\\&|DEST|FAC|APP|FAC|20260101||ACK|A1|P|2.5\rMSA|AA|CTRL1\r",
    ));
    let mut app = app_at(&temp("hl7-accept"));
    buffer_with(&mut app, MSG, 0);
    let endpoint = format!("127.0.0.1:{port}");
    app.accept_hl7_send(&endpoint);
    assert!(app.hl7_running());
    assert_eq!(app.hl7_endpoint, endpoint, "remembered for next time");
    assert_eq!(
        app.status,
        t!("status.hl7_sending", endpoint = endpoint.as_str()).to_string()
    );
    // A second send while one is in flight is refused.
    app.run_hl7_action("tools.hl7_send");
    assert_eq!(app.status, t!("status.hl7_busy").to_string());
    settle(&mut app);
    let sent = server.join().unwrap();
    assert_eq!(
        sent,
        vix_hl7::mllp::frame(&vix_hl7::mllp::to_wire(MSG)),
        "the message went out MLLP-framed"
    );
    let tab = app.editor.active_tab().unwrap();
    assert!(tab.read_only, "the reply tab is read-only");
    assert!(content(&mut app).contains("CTRL1"));
    assert_eq!(
        app.status,
        t!("status.hl7_reply_accept", code = "AA").to_string()
    );
}

#[cfg(feature = "http")]
#[test]
fn rejections_and_other_replies_are_worded_by_their_code() {
    for (code, key) in [
        ("AE", "status.hl7_reply_nak"),
        ("CA", "status.hl7_reply_commit"),
    ] {
        let text: &'static str = Box::leak(
            format!("MSH|^~\\&|D|F|A|F|20260101||ACK|A1|P|2.5\rMSA|{code}|CTRL1\r")
                .into_boxed_str(),
        );
        let (port, server) = mllp_server(Some(text));
        let mut app = app_at(&temp("hl7-codes"));
        buffer_with(&mut app, MSG, 0);
        app.accept_hl7_send(&format!("127.0.0.1:{port}"));
        settle(&mut app);
        server.join().unwrap();
        assert_eq!(app.status, t!(key, code = code).to_string(), "{code}");
    }
    // A reply that is not an acknowledgement at all.
    let (port, server) = mllp_server(Some("PID|1||x\r"));
    let mut app = app_at(&temp("hl7-noack"));
    buffer_with(&mut app, MSG, 0);
    app.accept_hl7_send(&format!("127.0.0.1:{port}"));
    settle(&mut app);
    server.join().unwrap();
    assert_eq!(app.status, t!("ui.hl7_ack_none").to_string());
    assert!(content(&mut app).starts_with(&t!("ui.hl7_ack_none").to_string()));
    let _ = key('x');
}

#[cfg(feature = "http")]
#[test]
fn send_failures_say_why_without_echoing_message_content() {
    // Nobody listening: connect error.
    let mut app = app_at(&temp("hl7-connect"));
    buffer_with(&mut app, MSG, 0);
    app.accept_hl7_send("127.0.0.1:1");
    settle(&mut app);
    assert!(
        error_text(&app).contains(&t!("msg.hl7_err_connect").to_string()),
        "{}",
        error_text(&app)
    );
    assert!(!error_text(&app).contains("DOE"));

    // The peer hangs up without a reply: closed.
    let (port, server) = mllp_server(None);
    let mut app = app_at(&temp("hl7-closed"));
    buffer_with(&mut app, MSG, 0);
    app.accept_hl7_send(&format!("127.0.0.1:{port}"));
    settle(&mut app);
    server.join().unwrap();
    assert!(
        error_text(&app).contains(&t!("msg.hl7_err_closed").to_string()),
        "{}",
        error_text(&app)
    );

    // The sender thread vanishing reads as closed too.
    let mut app = app_at(&temp("hl7-vanish"));
    let (tx, rx) = std::sync::mpsc::channel();
    drop(tx);
    app.hl7_rx = Some(super::Hl7Pending {
        endpoint: "x:1".into(),
        control_id: None,
        rx,
    });
    app.poll_hl7();
    assert!(!app.hl7_running());
    assert!(error_text(&app).contains(&t!("msg.hl7_err_closed").to_string()));
    app.poll_hl7(); // nothing pending: no-op
}

#[cfg(feature = "http")]
#[test]
fn poll_hl7_maps_every_send_error_and_ack_variant() {
    use crate::hl7::mllp::MllpError;
    use crate::hl7::net::SendError;
    use std::io::ErrorKind;

    let mut app = app_at(&temp("hl7-variants"));
    let mut said = Vec::new();
    for err in [
        SendError::Resolve,
        SendError::Connect(ErrorKind::ConnectionRefused),
        SendError::Timeout,
        SendError::Closed,
        SendError::Framing(MllpError::TooLarge),
        SendError::Write(ErrorKind::BrokenPipe),
    ] {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Err(err)).unwrap();
        app.hl7_rx = Some(super::Hl7Pending {
            endpoint: "x:1".into(),
            control_id: Some("ID1".into()),
            rx,
        });
        let before = app.messages.items.len();
        app.poll_hl7();
        assert!(!app.hl7_running());
        assert_eq!(
            app.messages.items.len(),
            before + 1,
            "each failure is logged once"
        );
        said.push(app.messages.items.last().unwrap().text.clone());
    }
    // Each failure gets its own explanation (Write is the generic I/O one).
    for (i, a) in said.iter().enumerate() {
        assert_ne!(a, "");
        assert!(!said[i + 1..].contains(a), "{a:?} said twice: {said:?}");
    }
    let mut acks = Vec::new();

    for (ctrl_id, msa) in [
        ("EXPECTED", "MSA|AA|WRONG\r"),
        ("ID1", "MSA|CA|ID1\r"),
        ("ID1", "MSA|AA|ID1\r"),
        ("ID1", "MSA|AE|ID1\r"),
        ("ID1", "MSA|ZZ|ID1\r"),
        ("ID1", "PID|1||P1\r"),
    ] {
        let reply = format!("MSH|^~\\&|A|B|C|D|2026||ACK|R1|P|2.5\r{msa}");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok((reply.into_bytes(), None))).unwrap();
        app.hl7_rx = Some(super::Hl7Pending {
            endpoint: "x:1".into(),
            control_id: Some(ctrl_id.into()),
            rx,
        });
        app.status.clear();
        app.poll_hl7();
        assert_ne!(app.status, "");
        acks.push(app.status.clone());
    }
    // A positive and a negative acknowledgement read differently, and so
    // does an ACK for some other message.
    assert_ne!(acks[2], acks[3], "AA vs AE");
    assert_ne!(acks[0], acks[2], "wrong control id vs AA");
}

/// The outcome lines for a sent message with no `MSH-10` (nothing to check)
/// and for a code HL7 does not define (both stages unknown), T808.
#[cfg(feature = "http")]
#[test]
fn outcome_lines_cover_an_unchecked_id_and_an_unrecognized_code() {
    let mut app = app_at(&temp("hl7-outcome"));
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(Ok((
        b"MSH|^~\\&|A|B|C|D|2026||ACK|R1|P|2.5\rMSA|ZZ|X7\r".to_vec(),
        None,
    )))
    .unwrap();
    app.hl7_rx = Some(super::Hl7Pending {
        endpoint: "x:1".into(),
        control_id: None,
        rx,
    });
    app.poll_hl7();
    let text = content(&mut app);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines.get(1).copied(),
        Some(t!("ui.hl7_ack_id_unchecked", got = "X7").as_ref()),
        "{text}"
    );
    let unknown = t!("ui.hl7_stage_unrecognized").to_string();
    assert_eq!(
        lines.get(2).copied(),
        Some(t!("ui.hl7_ack_commit", outcome = unknown.as_str()).as_ref())
    );
    assert_eq!(
        lines.get(3).copied(),
        Some(t!("ui.hl7_ack_application", outcome = unknown.as_str()).as_ref())
    );
    // Nothing to check against is never reported as success.
    assert_eq!(
        app.status,
        t!("status.hl7_reply_mismatch", expected = "-", got = "X7").to_string()
    );
}

/// The reply tab says a plaintext send was not encrypted (T810).
#[cfg(feature = "http")]
#[test]
fn a_plaintext_reply_names_its_transport() {
    let mut app = app_at(&temp("hl7-transport"));
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(Ok((
        b"MSH|^~\\&|A|B|C|D|2026||ACK|R1|P|2.5\rMSA|AA|X7\r".to_vec(),
        None,
    )))
    .unwrap();
    app.hl7_rx = Some(super::Hl7Pending {
        endpoint: "x:1".into(),
        control_id: Some("X7".into()),
        rx,
    });
    app.poll_hl7();
    let text = content(&mut app);
    assert!(
        text.lines()
            .any(|l| l == t!("ui.hl7_transport_plain").as_ref()),
        "{text}"
    );
}

/// `hl7.require_tls` keeps plaintext on loopback: another host is refused
/// before anything is sent (T810).
#[cfg(feature = "http")]
#[test]
fn require_tls_refuses_plaintext_to_another_host() {
    let mut app = app_at(&temp("hl7-require-tls"));
    buffer_with(&mut app, MSG, 0);
    app.settings.hl7.require_tls = true;
    app.accept_hl7_send("192.0.2.1:2575");
    assert!(!app.hl7_running());
    assert_eq!(
        app.status,
        t!("status.hl7_tls_required", endpoint = "192.0.2.1:2575").to_string()
    );
    // An unknown scheme is a bad target, not a plaintext send.
    app.accept_hl7_send("https://192.0.2.1:2575");
    assert!(!app.hl7_running());
    assert_eq!(app.status, t!("status.hl7_bad_endpoint").to_string());
}

/// Unusable TLS settings are reported by name and nothing is sent (T810).
#[cfg(feature = "http")]
#[test]
fn unusable_tls_settings_are_named_and_nothing_is_sent() {
    let dir = temp("hl7-tls-settings");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("junk.pem"), "not a certificate").unwrap();
    let mut app = app_at(&dir);
    buffer_with(&mut app, MSG, 0);
    let target = "mllps://192.0.2.1:2575";

    app.settings.hl7.tls_ca_file = "missing.pem".into();
    app.accept_hl7_send(target);
    assert!(!app.hl7_running());
    assert_eq!(
        app.status,
        t!(
            "status.hl7_tls_unreadable",
            setting = "hl7.tls_ca_file",
            path = dir.join("missing.pem").display().to_string()
        )
        .to_string()
    );

    app.settings.hl7.tls_ca_file = "junk.pem".into();
    app.accept_hl7_send(target);
    assert_eq!(
        app.status,
        t!("status.hl7_tls_unusable", setting = "hl7.tls_ca_file").to_string()
    );

    app.settings.hl7.tls_ca_file = String::new();
    app.settings.hl7.tls_pin_sha256 = "12:34".into();
    app.accept_hl7_send(target);
    assert_eq!(
        app.status,
        t!("status.hl7_tls_unusable", setting = "hl7.tls_pin_sha256").to_string()
    );

    app.settings.hl7.tls_pin_sha256 = String::new();
    app.settings.hl7.tls_client_cert = "junk.pem".into();
    app.accept_hl7_send(target);
    assert_eq!(
        app.status,
        t!("status.hl7_tls_client_incomplete").to_string()
    );

    app.settings.hl7.tls_client_key = "junk.pem".into();
    app.accept_hl7_send(target);
    assert_eq!(
        app.status,
        t!("status.hl7_tls_unusable", setting = "hl7.tls_client_cert").to_string()
    );
    assert!(!app.hl7_running());
    // The target is remembered with its scheme for the next prompt.
    assert_eq!(app.hl7_endpoint, target);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each TLS failure code has its own translated message (T810).
#[cfg(feature = "http")]
#[test]
fn tls_failures_are_reported_by_kind() {
    use crate::hl7::tls::TlsFailure;
    let mut app = app_at(&temp("hl7-tls-errors"));
    for (failure, key) in [
        (TlsFailure::Certificate, "msg.hl7_err_tls_certificate"),
        (TlsFailure::Refused, "msg.hl7_err_tls_refused"),
        (TlsFailure::Handshake, "msg.hl7_err_tls_handshake"),
        (TlsFailure::PinMismatch, "msg.hl7_err_tls_pin"),
        (TlsFailure::ServerName, "msg.hl7_err_tls_server_name"),
    ] {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Err(crate::hl7::net::SendError::Tls(failure)))
            .unwrap();
        let tabs = app.editor.tabs.len();
        app.hl7_rx = Some(super::Hl7Pending {
            endpoint: "mllps://x:1".into(),
            control_id: None,
            rx,
        });
        app.poll_hl7();
        assert_eq!(app.editor.tabs.len(), tabs, "no reply tab for {key}");
        let want = t!("msg.hl7_error", error = t!(key)).to_string();
        assert!(app.messages.items.iter().any(|m| m.text == want), "{key}");
    }
}

/// Paths in `[hl7]` resolve from the home directory, as given, or from the
/// workspace root (T810).
#[cfg(feature = "http")]
#[test]
fn hl7_setting_paths_resolve() {
    let root = std::path::Path::new("/work");
    assert_eq!(
        super::hl7_setting_path(root, "certs/ca.pem"),
        root.join("certs/ca.pem")
    );
    let abs = std::env::temp_dir().join("ca.pem");
    assert_eq!(super::hl7_setting_path(root, abs.to_str().unwrap()), abs);
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if let Some(home) = home {
        assert_eq!(
            super::hl7_setting_path(root, "~/ca.pem"),
            std::path::PathBuf::from(home).join("ca.pem")
        );
    }
}

// Tools → HL7 View / HL7 Send (T685).
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;

const MESSAGE: &str = "MSH|^~\\&|SEND|FAC|RECV|FAC|202401011200||ADT^A01|MSG0001|P|2.5\nPID|1||12345^^^HOSP^MR||DOE^JANE\nPV1|1|I|ICU^101";

fn enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
}

#[test]
fn hl7_view_opens_filters_and_jumps_to_the_field() {
    let mut app = app_at(Path::new("."));
    app.editor.new_tab_with_content(MESSAGE);
    app.run_action("tools.hl7_view");
    assert!(
        app.hl7_panel.is_some(),
        "Tools → HL7 View opens the overlay"
    );
    let screen = draw_frame(&mut app, 120, 40);
    assert!(screen.contains("PID"), "{screen}");
    draw_frame(&mut app, 50, 16);

    for c in "doe".chars() {
        app.on_key(key(c));
    }
    app.on_key(enter());
    assert!(app.hl7_panel.is_none(), "Enter jumps and closes");
    assert_eq!(
        app.editor.cursor_line(),
        1,
        "the cursor lands on the PID segment"
    );

    // Esc closes the overlay without moving.
    app.run_action("tools.hl7_view");
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.hl7_panel.is_none());
}

#[test]
fn hl7_view_refuses_a_buffer_without_msh() {
    let mut app = app_at(Path::new("."));
    type_str(&mut app, "just some prose\n");
    app.run_action("tools.hl7_view");
    assert!(app.hl7_panel.is_none());
    assert!(app.status.contains("MSH"), "{}", app.status);
}

#[cfg(feature = "http")]
mod send {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn hl7_send_requires_a_port() {
        let mut app = app_at(Path::new("."));
        app.editor.new_tab_with_content(MESSAGE);
        app.run_action("tools.hl7_send");
        assert!(app.prompt.is_some(), "the endpoint is asked for");
        for c in "localhost".chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        assert!(!app.hl7_running(), "nothing was sent without a port");
        assert!(app.status.contains("host:port"), "{}", app.status);
    }

    #[test]
    fn hl7_send_refuses_a_non_hl7_buffer() {
        let mut app = app_at(Path::new("."));
        type_str(&mut app, "not hl7\n");
        app.run_action("tools.hl7_send");
        assert!(app.prompt.is_none());
        assert!(!app.hl7_running());
    }

    #[test]
    fn hl7_send_shows_the_ack_in_a_read_only_tab() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut deframer = vix::hl7::mllp::Deframer::new(1 << 16);
            let mut buf = [0u8; 1024];
            let payload = loop {
                let n = conn.read(&mut buf).unwrap();
                assert!(n > 0);
                if let Some(p) = deframer.push(&buf[..n]).unwrap().into_iter().next() {
                    break p;
                }
            };
            conn.write_all(&vix::hl7::mllp::frame(
                b"MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5\rMSA|AA|MSG0001",
            ))
            .unwrap();
            payload
        });

        let mut app = app_at(Path::new("."));
        app.editor.new_tab_with_content(MESSAGE);
        let tabs_before = app.editor.tabs.len();
        app.run_action("tools.hl7_send");
        for c in format!("127.0.0.1:{port}").chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        assert!(app.hl7_running(), "the send runs in the background");

        wait_until(
            &mut app,
            App::poll_hl7,
            |a| !a.hl7_running(),
            Duration::from_secs(10),
        );
        let sent = server.join().unwrap();
        assert!(
            sent.starts_with(b"MSH|^~\\&|SEND"),
            "segments go out CR-separated"
        );
        assert!(!sent.contains(&b'\n'));

        assert_eq!(
            app.editor.tabs.len(),
            tabs_before + 1,
            "the reply opens a tab"
        );
        let tab = app.editor.active_tab().unwrap();
        assert!(tab.read_only, "the ACK tab is read-only");
        let text = tab.text();
        assert!(text.contains("AA") && text.contains("MSG0001"), "{text}");
        assert!(
            text.contains("MSA-1"),
            "the reply is shown field by field: {text}"
        );
        assert!(app.status.contains("AA"), "{}", app.status);
    }

    /// Serve one MLLP exchange on 127.0.0.1: return the port and a handle
    /// yielding the received payload; the reply is written back framed.
    fn serve_once(reply: Vec<u8>) -> (u16, std::thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut deframer = vix::hl7::mllp::Deframer::new(1 << 16);
            let mut buf = [0u8; 1024];
            let payload = loop {
                let n = conn.read(&mut buf).unwrap();
                assert!(n > 0);
                if let Some(p) = deframer.push(&buf[..n]).unwrap().into_iter().next() {
                    break p;
                }
            };
            conn.write_all(&vix::hl7::mllp::frame(&reply)).unwrap();
            payload
        });
        (port, server)
    }

    /// Tools → HL7 Send… to 127.0.0.1:port and wait for the outcome.
    fn send_to(app: &mut App, port: u16) {
        app.run_action("tools.hl7_send");
        for c in format!("127.0.0.1:{port}").chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        wait_until(
            app,
            App::poll_hl7,
            |a| !a.hl7_running(),
            Duration::from_secs(10),
        );
    }

    const LATIN1: &str = "MSH|^~\\&|SEND|FAC|RECV|FAC|202401011200||ADT^A01|MSG0002|P|2.5||||||8859/1\nPID|1||12345^^^HOSP^MR||MÜLLER^JOSÉ";

    #[test]
    fn hl7_send_writes_and_reads_a_declared_legacy_charset() {
        // The ACK is itself in 8859/1: "Reçu" has c, cedilla (0xE7).
        let ack: &[u8] =
            b"MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5||||||8859/1\rMSA|AA|MSG0002|Re\xe7u M\xdcLLER";
        let (port, server) = serve_once(ack.to_vec());
        let mut app = app_at(Path::new("."));
        app.editor.new_tab_with_content(LATIN1);
        send_to(&mut app, port);
        let sent = server.join().unwrap();
        assert!(
            sent.ends_with(b"||M\xdcLLER^JOS\xc9\r"),
            "the accented name goes out in 8859/1, one byte per letter: {sent:x?}"
        );
        let text = app.editor.active_tab().unwrap().text();
        assert!(
            text.contains("Reçu MÜLLER"),
            "decoded by its own MSH-18: {text}"
        );
        assert!(text.contains("8859/1"), "the tab names the set: {text}");
        assert!(
            text.contains(&vix::hl7::hex_dump(ack)),
            "the original bytes are kept for inspection: {text}"
        );
        assert!(!text.contains('\u{FFFD}'), "{text}");
        assert!(app.status.contains("AA"), "{}", app.status);
    }

    #[test]
    fn hl7_send_refuses_an_unsupported_charset_by_name() {
        let mut app = app_at(Path::new("."));
        app.editor
            .new_tab_with_content(&LATIN1.replace("8859/1", "ISO IR87"));
        app.run_action("tools.hl7_send");
        for c in "127.0.0.1:9".chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        assert!(!app.hl7_running(), "nothing is sent");
        assert!(
            app.status.contains("ISO IR87") && app.status.contains("8859/15"),
            "the diagnostic names the set and what is supported: {}",
            app.status
        );
    }

    #[test]
    fn hl7_send_refuses_a_character_the_declared_set_cannot_write() {
        let mut app = app_at(Path::new("."));
        app.editor
            .new_tab_with_content(&LATIN1.replace("8859/1", "ASCII"));
        app.run_action("tools.hl7_send");
        for c in "127.0.0.1:9".chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        assert!(!app.hl7_running(), "nothing is sent");
        assert!(app.status.contains("ASCII"), "{}", app.status);
        assert_eq!(app.editor.cursor_line(), 1, "the cursor is put on it");
    }

    #[test]
    fn hl7_reply_in_an_unsupported_charset_keeps_its_bytes() {
        let (port, server) = serve_once(
            b"MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5||||||BIG-5\rMSA|AA|MSG0001|\xa4\xa4"
                .to_vec(),
        );
        let mut app = app_at(Path::new("."));
        app.editor.new_tab_with_content(MESSAGE);
        send_to(&mut app, port);
        server.join().unwrap();
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("BIG-5"), "{text}");
        assert!(text.contains("a4 a4"), "original bytes shown: {text}");
    }

    /// The acknowledgement outcome matrix through the real App (T808): each
    /// reply comes back over a loopback socket, and the reply tab labels the
    /// `MSA-2` check, the commit stage and the application stage on separate
    /// lines while the status line says the one thing that matters most.
    #[test]
    fn hl7_reply_tab_labels_the_ack_outcome_matrix() {
        let accepted = t!("ui.hl7_stage_accepted").to_string();
        let error = t!("ui.hl7_stage_error").to_string();
        let rejected = t!("ui.hl7_stage_rejected").to_string();
        let commit_none = t!("ui.hl7_stage_commit_not_reported").to_string();
        let app_none = t!("ui.hl7_stage_application_not_reported").to_string();
        let id_match = t!("ui.hl7_ack_id_match", id = "MSG0001").to_string();
        let id_missing = t!("ui.hl7_ack_id_missing", expected = "MSG0001").to_string();
        let id_differs = t!(
            "ui.hl7_ack_id_differs",
            got = "MSG9999",
            expected = "MSG0001"
        )
        .to_string();
        let accept = |c: &str| t!("status.hl7_reply_accept", code = c).to_string();
        let nak = |c: &str| t!("status.hl7_reply_nak", code = c).to_string();
        let cases: Vec<(&str, &str, &str, &str, String)> = vec![
            // (MSA, MSA-2 line, commit, application, status)
            (
                "MSA|AA|MSG0001",
                &id_match,
                &commit_none,
                &accepted,
                accept("AA"),
            ),
            (
                "MSA|AA",
                &id_missing,
                &commit_none,
                &accepted,
                t!("status.hl7_reply_unnamed", expected = "MSG0001").to_string(),
            ),
            (
                "MSA|AA|MSG9999",
                &id_differs,
                &commit_none,
                &accepted,
                t!(
                    "status.hl7_reply_mismatch",
                    expected = "MSG0001",
                    got = "MSG9999"
                )
                .to_string(),
            ),
            (
                "MSA|AE|MSG0001|bad",
                &id_match,
                &commit_none,
                &error,
                nak("AE"),
            ),
            (
                "MSA|AR|MSG0001",
                &id_match,
                &commit_none,
                &rejected,
                nak("AR"),
            ),
            (
                "MSA|CA|MSG0001",
                &id_match,
                &accepted,
                &app_none,
                t!("status.hl7_reply_commit", code = "CA").to_string(),
            ),
            ("MSA|CE|MSG0001", &id_match, &error, &app_none, nak("CE")),
            ("MSA|CR|MSG0001", &id_match, &rejected, &app_none, nak("CR")),
        ];
        for (msa, id_line, commit, application, status) in cases {
            let (port, server) = serve_once(
                format!("MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5\r{msa}").into_bytes(),
            );
            let mut app = app_at(Path::new("."));
            app.editor.new_tab_with_content(MESSAGE);
            send_to(&mut app, port);
            server.join().unwrap();
            let text = app.editor.active_tab().unwrap().text();
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.get(1).copied(), Some(id_line), "{msa}: {text}");
            assert_eq!(
                lines.get(2).copied(),
                Some(t!("ui.hl7_ack_commit", outcome = commit).as_ref()),
                "{msa}: {text}"
            );
            assert_eq!(
                lines.get(3).copied(),
                Some(t!("ui.hl7_ack_application", outcome = application).as_ref()),
                "{msa}: {text}"
            );
            assert_eq!(app.status, status, "{msa}");
        }
    }

    /// A peer that takes the message and never answers: the send gives up
    /// after the reply timeout, says so, and opens no tab (T808).
    #[test]
    fn hl7_send_times_out_on_a_silent_peer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            // Hold the connection open, silent, until the test has its answer.
            let _ = done_rx.recv_timeout(Duration::from_secs(20));
            drop(conn);
        });
        let mut app = app_at(Path::new("."));
        app.hl7_send_options.reply_timeout = Duration::from_millis(300);
        app.hl7_send_options.io_timeout = Duration::from_millis(300);
        app.editor.new_tab_with_content(MESSAGE);
        let tabs_before = app.editor.tabs.len();
        send_to(&mut app, port);
        let _ = done_tx.send(());
        holder.join().unwrap();
        assert!(!app.hl7_running());
        assert_eq!(app.editor.tabs.len(), tabs_before, "no reply tab");
        let last = app.messages.items.last().map(|m| m.text.clone());
        assert_eq!(
            last,
            Some(t!("msg.hl7_error", error = t!("msg.hl7_err_timeout")).to_string()),
        );
        assert!(!last.unwrap_or_default().contains("DOE"), "no PHI echoed");
    }

    #[test]
    fn hl7_send_reports_a_refused_connection() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let mut app = app_at(Path::new("."));
        app.editor.new_tab_with_content(MESSAGE);
        let tabs_before = app.editor.tabs.len();
        app.run_action("tools.hl7_send");
        for c in format!("127.0.0.1:{port}").chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        wait_until(
            &mut app,
            App::poll_hl7,
            |a| !a.hl7_running(),
            Duration::from_secs(10),
        );
        assert_eq!(
            app.editor.tabs.len(),
            tabs_before,
            "no reply tab on failure"
        );
    }
}

/// TLS-wrapped MLLP through the real `App` (T810): an in-test rustls server
/// on 127.0.0.1 with a throwaway CA, trusted through `hl7.tls_ca_file`.
#[cfg(feature = "http")]
mod tls {
    #![allow(
        clippy::unwrap_used,
        reason = "the certificate and server helpers fail the test loudly on a broken fixture"
    )]

    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    /// A throwaway CA PEM and a server certificate and key it signed for
    /// 127.0.0.1.
    fn pki() -> (String, String, String) {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_key = KeyPair::generate().unwrap();
        let ca = params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(params, ca_key);
        let key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["127.0.0.1".to_string()])
            .unwrap()
            .signed_by(&key, &issuer)
            .unwrap();
        (ca.pem(), leaf.pem(), key.serialize_pem())
    }

    /// Serve one TLS MLLP exchange; the handle yields the payload received,
    /// if any.
    fn serve(cert_pem: &str, key_pem: &str) -> (u16, std::thread::JoinHandle<Option<Vec<u8>>>) {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let certs = CertificateDer::pem_slice_iter(cert_pem.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).unwrap();
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(certs, key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            // Never block for ever: a send refused before connecting is
            // "nothing received".
            let deadline = Instant::now() + Duration::from_secs(10);
            let tcp = loop {
                match listener.accept() {
                    Ok((tcp, _)) => break tcp,
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return None,
                }
            };
            tcp.set_nonblocking(false).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut stream =
                rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), tcp);
            let mut deframer = vix::hl7::mllp::Deframer::new(1 << 16);
            let mut buf = [0u8; 1024];
            let payload = loop {
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => {
                        if let Some(p) = deframer.push(&buf[..n]).unwrap().into_iter().next() {
                            break p;
                        }
                    }
                    _ => return None,
                }
            };
            stream
                .write_all(&vix::hl7::mllp::frame(
                    b"MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5\rMSA|AA|MSG0001",
                ))
                .unwrap();
            stream.conn.send_close_notify();
            let _ = stream.flush();
            Some(payload)
        });
        (port, server)
    }

    /// Tools → HL7 Send… to `target` (replacing the remembered one) and
    /// wait for the outcome.
    fn send_to(app: &mut App, target: &str) {
        app.run_action("tools.hl7_send");
        app.prompt
            .as_mut()
            .expect("the target is asked for")
            .input
            .clear();
        for c in target.chars() {
            app.on_key(key(c));
        }
        app.on_key(enter());
        wait_until(
            app,
            App::poll_hl7,
            |a| !a.hl7_running(),
            Duration::from_secs(10),
        );
    }

    #[test]
    fn hl7_send_over_mllps_verifies_the_server_and_shows_the_transport() {
        let dir = unique_dir("hl7-tls-e2e");
        let (ca, cert, key) = pki();
        fs::write(dir.join("partner-ca.pem"), &ca).unwrap();
        let (port, server) = serve(&cert, &key);
        let mut app = app_at(&dir);
        app.settings.hl7.tls_ca_file = "partner-ca.pem".into();
        app.editor.new_tab_with_content(MESSAGE);
        let message_tab = app.editor.active;
        let tabs = app.editor.tabs.len();
        send_to(&mut app, &format!("mllps://127.0.0.1:{port}"));
        let sent = server.join().unwrap().expect("the server got the message");
        assert!(sent.starts_with(b"MSH|^~\\&|SEND"));
        assert_eq!(app.editor.tabs.len(), tabs + 1, "the reply opens a tab");
        let tab = app.editor.active_tab().unwrap();
        assert!(tab.read_only);
        assert!(tab.title().contains("127.0.0.1"), "{}", tab.title());
        let text = tab.text();
        assert!(text.contains("TLS 1.3, X25519"), "{text}");
        assert!(
            text.contains(t!("ui.hl7_tls_trust_ca").as_ref()),
            "verified by the configured CA: {text}"
        );
        assert!(
            !text.contains(t!("ui.hl7_transport_plain").as_ref()),
            "{text}"
        );
        assert!(app.status.contains("AA"), "{}", app.status);

        // Pin the certificate just seen: the same server is accepted again.
        let sha = text
            .lines()
            .find_map(|l| l.rsplit_once("SHA-256 ").map(|(_, h)| h.to_string()))
            .expect("the fingerprint is shown");
        app.settings.hl7.tls_pin_sha256.clone_from(&sha);
        app.editor.active = message_tab;
        let (port, server) = serve(&cert, &key);
        send_to(&mut app, &format!("mllps://127.0.0.1:{port}"));
        assert!(server.join().unwrap().is_some());
        assert!(
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .contains(t!("ui.hl7_tls_pin_matched").as_ref())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hl7_send_over_mllps_stops_an_unapproved_peer_before_sending() {
        let dir = unique_dir("hl7-tls-e2e-refused");
        let (ca, cert, key) = pki();
        fs::write(dir.join("partner-ca.pem"), &ca).unwrap();
        let mut app = app_at(&dir);
        app.settings.hl7.tls_ca_file = "partner-ca.pem".into();
        app.settings.hl7.tls_pin_sha256 = "00".repeat(32);
        app.editor.new_tab_with_content(MESSAGE);
        let tabs = app.editor.tabs.len();
        let (port, server) = serve(&cert, &key);
        send_to(&mut app, &format!("mllps://127.0.0.1:{port}"));
        assert_eq!(server.join().unwrap(), None, "the message never left");
        assert_eq!(app.editor.tabs.len(), tabs, "no reply tab");
        let last = app.messages.items.last().map(|m| m.text.clone());
        assert_eq!(
            last.as_deref(),
            Some(t!("msg.hl7_error", error = t!("msg.hl7_err_tls_pin")).as_ref())
        );

        // Without the CA setting, the bundled web roots do not trust it.
        app.settings.hl7 = vix::settings::Hl7Settings::default();
        let (port, server) = serve(&cert, &key);
        send_to(&mut app, &format!("mllps://127.0.0.1:{port}"));
        assert_eq!(server.join().unwrap(), None);
        let last = app.messages.items.last().map(|m| m.text.clone());
        assert_eq!(
            last.as_deref(),
            Some(t!("msg.hl7_error", error = t!("msg.hl7_err_tls_certificate")).as_ref())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

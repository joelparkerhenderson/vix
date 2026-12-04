//! TLS loopback tests (T810): an in-test rustls server on 127.0.0.1 with
//! throwaway certificates minted by rcgen, checking server verification
//! against a private CA, host-name checks, mutual TLS, the certificate pin
//! and that a failed check never lets the message out.
#![cfg(feature = "net")]
#![allow(
    clippy::unwrap_used,
    reason = "the certificate and server helpers fail the test loudly on a broken fixture"
)]

use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use vix_hl7::mllp;
use vix_hl7::net::{Endpoint, SendError, SendOptions};
use vix_hl7::tls::{TlsFailure, TlsMaterial, TlsPolicy, TlsSetupError, send_tls};

const MESSAGE: &[u8] =
    b"MSH|^~\\&|SEND|FAC|RECV|FAC|2024||ADT^A01|MSG0001|P|2.5\rPID|1||1^^^H^MR||DOE^JANE";
const ACK: &[u8] = b"MSH|^~\\&|RECV|FAC|SEND|FAC|2024||ACK|9|P|2.5\rMSA|AA|MSG0001";

fn fast() -> SendOptions {
    SendOptions {
        connect_timeout: Duration::from_secs(2),
        io_timeout: Duration::from_secs(2),
        reply_timeout: Duration::from_secs(5),
        max_reply: 4096,
    }
}

/// A throwaway CA and the certificates it signs.
struct Pki {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

/// A leaf certificate and its key, both PEM.
struct Leaf {
    cert_pem: String,
    key_pem: String,
}

impl Pki {
    fn new() -> Pki {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().unwrap();
        let ca = params.self_signed(&key).unwrap();
        Pki {
            ca_pem: ca.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    fn leaf(&self, names: &[&str]) -> Leaf {
        let names: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
        let params = CertificateParams::new(names).unwrap();
        let key = KeyPair::generate().unwrap();
        let cert = params.signed_by(&key, &self.issuer).unwrap();
        Leaf {
            cert_pem: cert.pem(),
            key_pem: key.serialize_pem(),
        }
    }
}

fn certs(pem: &str) -> Vec<CertificateDer<'static>> {
    CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<Result<_, _>>()
        .unwrap()
}

/// What the server saw: the payload (if a whole frame arrived) and whether
/// the client offered a certificate.
type Seen = (Option<Vec<u8>>, bool);

/// Serve one TLS connection with the given server certificate; with a client
/// CA, a client certificate signed by it is required.
fn serve(server: &Leaf, client_ca: Option<&Pki>) -> (Endpoint, thread::JoinHandle<Seen>) {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .unwrap();
    let builder = match client_ca {
        None => builder.with_no_client_auth(),
        Some(pki) => {
            let mut roots = rustls::RootCertStore::empty();
            roots.add_parsable_certificates(certs(&pki.ca_pem));
            let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
                Arc::new(roots),
                provider,
            )
            .build()
            .unwrap();
            builder.with_client_cert_verifier(verifier)
        }
    };
    let key = PrivateKeyDer::from_pem_slice(server.key_pem.as_bytes()).unwrap();
    let config = Arc::new(
        builder
            .with_single_cert(certs(&server.cert_pem), key)
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (tcp, _) = listener.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let conn = rustls::ServerConnection::new(config).unwrap();
        let mut stream = rustls::StreamOwned::new(conn, tcp);
        let payload = read_frame(&mut stream).ok();
        let offered = stream.conn.peer_certificates().is_some();
        if payload.is_some() {
            let _ = stream.write_all(&mllp::frame(ACK));
            stream.conn.send_close_notify();
            let _ = stream.flush();
        }
        (payload, offered)
    });
    let ep = Endpoint {
        host: "127.0.0.1".into(),
        port,
    };
    (ep, handle)
}

fn read_frame(stream: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut deframer = mllp::Deframer::new(1 << 16);
    let mut buf = [0u8; 1024];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let frames = deframer
            .push(&buf[..n])
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        if let Some(p) = frames.into_iter().next() {
            return Ok(p);
        }
    }
}

fn trusting(pki: &Pki) -> TlsMaterial {
    TlsMaterial::new().with_ca_pem(pki.ca_pem.clone().into_bytes())
}

fn policy(material: &TlsMaterial) -> TlsPolicy {
    TlsPolicy::new(material).unwrap()
}

#[test]
fn sends_over_tls_verified_by_a_private_ca() {
    let pki = Pki::new();
    let (ep, server) = serve(&pki.leaf(&["localhost", "127.0.0.1"]), None);
    let (reply, session) = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap();
    assert_eq!(reply, ACK);
    let (seen, offered) = server.join().unwrap();
    assert_eq!(seen.as_deref(), Some(MESSAGE));
    assert!(!offered, "no client certificate was configured");
    assert_eq!(session.protocol, "TLS 1.3");
    // The post-quantum hybrid, negotiated with a peer that has it.
    assert_eq!(session.key_exchange, "X25519MLKEM768");
    assert!(session.private_ca && !session.client_certificate && !session.pinned);
    assert_eq!(
        session.peer_sha256.len(),
        32 * 3 - 1,
        "{}",
        session.peer_sha256
    );
}

#[test]
fn the_pin_admits_the_right_server_and_stops_any_other_before_sending() {
    let pki = Pki::new();
    let leaf = pki.leaf(&["127.0.0.1"]);
    let (ep, server) = serve(&leaf, None);
    let (_, first) = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap();
    server.join().unwrap();

    let pinned = policy(&trusting(&pki).with_pin_sha256(&first.peer_sha256));
    let (ep, server) = serve(&leaf, None);
    let (_, session) = send_tls(&ep, MESSAGE, &fast(), &pinned).unwrap();
    assert!(session.pinned);
    assert_eq!(server.join().unwrap().0.as_deref(), Some(MESSAGE));

    // Another certificate from the same CA: valid, but not the approved peer.
    let (ep, server) = serve(&pki.leaf(&["127.0.0.1"]), None);
    let err = send_tls(&ep, MESSAGE, &fast(), &pinned).unwrap_err();
    assert_eq!(err, SendError::Tls(TlsFailure::PinMismatch));
    assert_eq!(server.join().unwrap().0, None, "the message never left");
}

#[test]
fn an_untrusted_or_misnamed_server_certificate_is_refused_before_sending() {
    let pki = Pki::new();
    // The bundled web roots do not know a private CA.
    let (ep, server) = serve(&pki.leaf(&["127.0.0.1"]), None);
    let err = send_tls(&ep, MESSAGE, &fast(), &policy(&TlsMaterial::new())).unwrap_err();
    assert_eq!(err, SendError::Tls(TlsFailure::Certificate));
    assert_eq!(server.join().unwrap().0, None);

    // Trusted CA, but the certificate names another host.
    let (ep, server) = serve(&pki.leaf(&["partner.example"]), None);
    let err = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap_err();
    assert_eq!(err, SendError::Tls(TlsFailure::Certificate));
    assert_eq!(server.join().unwrap().0, None);
}

#[test]
fn mutual_tls_offers_the_client_certificate() {
    let server_pki = Pki::new();
    let client_pki = Pki::new();
    let client = client_pki.leaf(&["vix-client.example"]);
    let (ep, server) = serve(&server_pki.leaf(&["127.0.0.1"]), Some(&client_pki));
    let mutual = policy(
        &trusting(&server_pki)
            .with_client_pem(client.cert_pem.into_bytes(), client.key_pem.into_bytes()),
    );
    let (reply, session) = send_tls(&ep, MESSAGE, &fast(), &mutual).unwrap();
    assert_eq!(reply, ACK);
    assert!(session.client_certificate);
    let (seen, offered) = server.join().unwrap();
    assert_eq!(seen.as_deref(), Some(MESSAGE));
    assert!(offered);
}

#[test]
fn a_server_requiring_a_client_certificate_refuses_a_client_without_one() {
    let pki = Pki::new();
    let (ep, server) = serve(&pki.leaf(&["127.0.0.1"]), Some(&pki));
    let err = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap_err();
    assert!(
        matches!(
            err,
            SendError::Tls(TlsFailure::Refused | TlsFailure::Handshake) | SendError::Closed
        ),
        "{err:?}"
    );
    assert_eq!(
        server.join().unwrap().0,
        None,
        "the server accepted nothing"
    );
}

#[test]
fn a_client_key_that_is_not_the_certificates_is_refused() {
    let pki = Pki::new();
    let a = pki.leaf(&["a.example"]);
    let b = pki.leaf(&["b.example"]);
    let err = TlsPolicy::new(
        &trusting(&pki).with_client_pem(a.cert_pem.into_bytes(), b.key_pem.into_bytes()),
    )
    .unwrap_err();
    assert_eq!(err, TlsSetupError::ClientMismatch);
    let err = TlsPolicy::new(
        &trusting(&pki).with_client_pem(pki.ca_pem.clone().into_bytes(), b"no key".to_vec()),
    )
    .unwrap_err();
    assert_eq!(err, TlsSetupError::ClientKey);
}

#[test]
fn a_plaintext_peer_fails_the_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ep = Endpoint {
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
    };
    let server = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = conn.read(&mut buf);
        let _ = conn.write_all(&mllp::frame(ACK));
    });
    let pki = Pki::new();
    let err = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap_err();
    assert!(
        matches!(
            err,
            SendError::Tls(TlsFailure::Handshake) | SendError::Closed
        ),
        "{err:?}"
    );
    server.join().unwrap();
}

#[test]
fn an_unusable_server_name_is_refused() {
    let pki = Pki::new();
    let ep = Endpoint {
        host: "bad_name!".into(),
        port: 1,
    };
    let err = send_tls(&ep, MESSAGE, &fast(), &policy(&trusting(&pki))).unwrap_err();
    assert_eq!(err, SendError::Tls(TlsFailure::ServerName));
}

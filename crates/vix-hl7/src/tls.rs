//! TLS-wrapped MLLP (T810, feature `net`): the same one-message exchange as
//! [`crate::net::send`], inside a TLS session whose server certificate is
//! verified for the host typed, with an optional client certificate (mutual
//! TLS) and an optional SHA-256 pin on the server's certificate.
//!
//! The handshake, the certificate checks and the pin all complete *before*
//! the first byte of the message is written, so a peer that fails any of
//! them never receives the message. Nothing here logs or keeps the payload.
//! Certificates are checked by `rustls` (with `ring`), against either the
//! bundled web roots or the CA bundle the caller supplies.

use std::fmt;
use std::io::{self, ErrorKind, Write};
use std::sync::Arc;
use std::time::Instant;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use sha2::{Digest, Sha256};

use crate::mllp;
use crate::net::{
    Endpoint, EndpointError, SendError, SendOptions, connect, is_timeout, read_reply,
};

/// Where a message goes and over which transport: `host:port` (plaintext
/// MLLP) or `mllps://host:port` (MLLP inside TLS).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Target {
    /// The host and port to dial.
    pub endpoint: Endpoint,
    /// Whether the exchange runs inside TLS.
    pub tls: bool,
}

/// The URL-style prefixes [`Target::parse`] reads, and whether each means TLS.
const SCHEMES: &[(&str, bool)] = &[
    ("mllps://", true),
    ("tls://", true),
    ("mllp://", false),
    ("tcp://", false),
];

impl Target {
    /// Read a target: `mllps://host:port` or `tls://host:port` for TLS,
    /// `host:port`, `mllp://host:port` or `tcp://host:port` for plaintext. The
    /// prefix is matched case-insensitively; one trailing `/` is ignored. The port
    /// is always required.
    ///
    /// # Errors
    /// [`EndpointError::UnknownScheme`] for any other `scheme://` prefix, or
    /// the endpoint's own [`EndpointError`].
    pub fn parse(text: &str) -> Result<Target, EndpointError> {
        let text = text.trim();
        let (rest, tls) = match text.split_once("://") {
            None => (text, false),
            Some((scheme, rest)) => {
                let Some(&(_, tls)) = SCHEMES.iter().find(|(prefix, _)| {
                    prefix
                        .strip_suffix("://")
                        .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
                }) else {
                    return Err(EndpointError::UnknownScheme);
                };
                (rest, tls)
            }
        };
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        Ok(Target {
            endpoint: Endpoint::parse(rest)?,
            tls,
        })
    }

    /// Whether the host is a loopback name or address (`localhost`, `127.0.0.0/8`,
    /// `::1`): the local end of a managed tunnel, never another machine.
    #[must_use]
    pub fn is_loopback(&self) -> bool {
        let host = self.endpoint.host.as_str();
        host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    }
}

impl fmt::Display for Target {
    /// `mllps://host:port` for TLS, plain `host:port` otherwise, so the result
    /// parses back to the same target.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tls {
            write!(f, "mllps://{}", self.endpoint)
        } else {
            write!(f, "{}", self.endpoint)
        }
    }
}

/// The PEM material a [`TlsPolicy`] is built from. Every part is optional:
/// with none, the server is verified against the bundled web roots and no
/// client certificate is offered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TlsMaterial {
    /// PEM certificates to trust *instead of* the bundled web roots (a
    /// pilot's private CA).
    pub ca_pem: Option<Vec<u8>>,
    /// The client certificate chain (PEM, leaf first) for mutual TLS.
    pub client_cert_pem: Option<Vec<u8>>,
    /// The client's private key (unencrypted PEM: PKCS#8, PKCS#1 or SEC1).
    pub client_key_pem: Option<Vec<u8>>,
    /// The expected SHA-256 of the server's certificate, in hex (colons,
    /// spaces and case are ignored).
    pub pin_sha256: Option<String>,
}

impl TlsMaterial {
    /// No material: web roots, no client certificate, no pin.
    #[must_use]
    pub fn new() -> TlsMaterial {
        TlsMaterial::default()
    }

    /// Trust the CA certificates in `pem` instead of the web roots.
    #[must_use]
    pub fn with_ca_pem(mut self, pem: Vec<u8>) -> TlsMaterial {
        self.ca_pem = Some(pem);
        self
    }

    /// Offer this client certificate chain and key (mutual TLS).
    #[must_use]
    pub fn with_client_pem(mut self, cert: Vec<u8>, key: Vec<u8>) -> TlsMaterial {
        self.client_cert_pem = Some(cert);
        self.client_key_pem = Some(key);
        self
    }

    /// Require the server certificate's SHA-256 to be `hex`.
    #[must_use]
    pub fn with_pin_sha256(mut self, hex: &str) -> TlsMaterial {
        self.pin_sha256 = Some(hex.to_string());
        self
    }
}

/// Why TLS material could not be used. Nothing is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TlsSetupError {
    /// The CA bundle holds no usable certificate.
    Ca,
    /// The client certificate chain holds no usable certificate.
    ClientCert,
    /// The client key is not a usable unencrypted PEM private key.
    ClientKey,
    /// Only one of the client certificate and key was given.
    ClientIncomplete,
    /// The client key does not belong to the certificate, or its algorithm is
    /// not supported.
    ClientMismatch,
    /// The pin is not 32 bytes of hex.
    Pin,
}

impl TlsSetupError {
    /// A short stable code for the error class (for choosing a translation).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            TlsSetupError::Ca => "ca",
            TlsSetupError::ClientCert => "client_cert",
            TlsSetupError::ClientKey => "client_key",
            TlsSetupError::ClientIncomplete => "client_incomplete",
            TlsSetupError::ClientMismatch => "client_mismatch",
            TlsSetupError::Pin => "pin",
        }
    }
}

impl fmt::Display for TlsSetupError {
    /// A generic message plus the stable [`TlsSetupError::code`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unusable TLS material ({})", self.code())
    }
}

impl std::error::Error for TlsSetupError {}

/// Why a TLS session could not be used (inside [`SendError::Tls`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TlsFailure {
    /// The host is not a valid TLS server name.
    ServerName,
    /// The server's certificate is untrusted, expired or not valid for the
    /// host.
    Certificate,
    /// The server refused the handshake with an alert (for example, it
    /// requires a client certificate, or refused the one offered).
    Refused,
    /// The handshake failed otherwise (no common version or cipher, or the
    /// peer does not speak TLS).
    Handshake,
    /// The server's certificate is valid but its SHA-256 is not the pinned
    /// one.
    PinMismatch,
}

impl TlsFailure {
    /// A short stable code for the failure (for choosing a translation).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            TlsFailure::ServerName => "tls_server_name",
            TlsFailure::Certificate => "tls_certificate",
            TlsFailure::Refused => "tls_refused",
            TlsFailure::Handshake => "tls_handshake",
            TlsFailure::PinMismatch => "tls_pin",
        }
    }
}

/// A ready TLS client configuration: the trust anchors, the optional client
/// certificate and the optional pin. Build once, use for many sends.
#[derive(Debug, Clone)]
pub struct TlsPolicy {
    /// The `rustls` client configuration.
    config: Arc<rustls::ClientConfig>,
    /// The pinned SHA-256 of the server certificate, when one is required.
    pin: Option<[u8; 32]>,
    /// Whether a client certificate is offered.
    client_auth: bool,
    /// Whether the trust anchors are the caller's CA bundle (not web roots).
    private_ca: bool,
}

impl TlsPolicy {
    /// Build a policy from PEM material.
    ///
    /// # Errors
    /// A [`TlsSetupError`] naming the unusable part.
    pub fn new(material: &TlsMaterial) -> Result<TlsPolicy, TlsSetupError> {
        let pin = material.pin_sha256.as_deref().map(parse_pin).transpose()?;
        let mut roots = rustls::RootCertStore::empty();
        let private_ca = material.ca_pem.is_some();
        match &material.ca_pem {
            Some(pem) => {
                let certs = certificates(pem).ok_or(TlsSetupError::Ca)?;
                let (added, _) = roots.add_parsable_certificates(certs);
                if added == 0 {
                    return Err(TlsSetupError::Ca);
                }
            }
            None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let builder = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| TlsSetupError::ClientMismatch)?
            .with_root_certificates(roots);
        let (config, client_auth) = match (&material.client_cert_pem, &material.client_key_pem) {
            (None, None) => (builder.with_no_client_auth(), false),
            (Some(cert), Some(key)) => {
                let chain = certificates(cert).ok_or(TlsSetupError::ClientCert)?;
                let key =
                    PrivateKeyDer::from_pem_slice(key).map_err(|_| TlsSetupError::ClientKey)?;
                let config = builder
                    .with_client_auth_cert(chain, key)
                    .map_err(|_| TlsSetupError::ClientMismatch)?;
                (config, true)
            }
            _ => return Err(TlsSetupError::ClientIncomplete),
        };
        Ok(TlsPolicy {
            config: Arc::new(config),
            pin,
            client_auth,
            private_ca,
        })
    }
}

/// Every certificate in a PEM text, or `None` when there is none or one is
/// malformed.
fn certificates(pem: &[u8]) -> Option<Vec<CertificateDer<'static>>> {
    let certs = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (!certs.is_empty()).then_some(certs)
}

/// Read a SHA-256 pin written in hex, ignoring colons, spaces and case.
fn parse_pin(text: &str) -> Result<[u8; 32], TlsSetupError> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|b| !matches!(b, b':' | b' ' | b'\t'))
        .map(|b| match b {
            b'0'..=b'9' => b.checked_sub(b'0'),
            b'a'..=b'f' => b.checked_sub(b'a').and_then(|v| v.checked_add(10)),
            b'A'..=b'F' => b.checked_sub(b'A').and_then(|v| v.checked_add(10)),
            _ => None,
        })
        .collect::<Option<_>>()
        .ok_or(TlsSetupError::Pin)?;
    let mut pin = [0u8; 32];
    let (pairs, rest) = digits.as_chunks::<2>();
    if pairs.len() != pin.len() || !rest.is_empty() {
        return Err(TlsSetupError::Pin);
    }
    for (slot, [hi, lo]) in pin.iter_mut().zip(pairs) {
        *slot = hi
            .checked_mul(16)
            .and_then(|h| h.checked_add(*lo))
            .ok_or(TlsSetupError::Pin)?;
    }
    Ok(pin)
}

/// What was learned about the TLS session, for the reply tab: never message
/// content.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TlsSession {
    /// The key exchange group, such as `X25519MLKEM768`, the post-quantum
    /// hybrid. A peer without it falls back to a classical group such as
    /// `X25519`, and the connection still succeeds, so it is shown.
    pub key_exchange: String,
    /// The protocol version, such as `TLS 1.3`.
    pub protocol: String,
    /// The negotiated cipher suite, such as `TLS13_AES_256_GCM_SHA384`.
    pub cipher_suite: String,
    /// The SHA-256 of the server's certificate, as colon-separated upper-case
    /// hex (the form most tools print).
    pub peer_sha256: String,
    /// Whether a client certificate was offered (mutual TLS).
    pub client_certificate: bool,
    /// Whether the server certificate was checked against a pin.
    pub pinned: bool,
    /// Whether it was verified against the caller's CA bundle rather than the
    /// web roots.
    pub private_ca: bool,
}

/// Format bytes as colon-separated upper-case hex.
fn colon_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Map an I/O error from a TLS stream to the send error it means.
fn classify(e: &io::Error, otherwise: SendError) -> SendError {
    if let Some(tls) = e.get_ref().and_then(|i| i.downcast_ref::<rustls::Error>()) {
        return SendError::Tls(match tls {
            rustls::Error::InvalidCertificate(_) => TlsFailure::Certificate,
            rustls::Error::AlertReceived(_) => TlsFailure::Refused,
            _ => TlsFailure::Handshake,
        });
    }
    if is_timeout(e.kind()) {
        SendError::Timeout
    } else {
        otherwise
    }
}

/// Send one message inside TLS to `ep` and return the reply frame's
/// payload with what was learned about the session.
///
/// The handshake (bounded by `opts.reply_timeout` as well as the socket
/// timeouts), the certificate check and the pin all complete before the
/// message is written.
///
/// # Errors
/// A [`SendError`]: [`SendError::Tls`] for a TLS failure, otherwise the
/// same errors as [`crate::net::send`].
pub fn send_tls(
    ep: &Endpoint,
    payload: &[u8],
    opts: &SendOptions,
    policy: &TlsPolicy,
) -> Result<(Vec<u8>, TlsSession), SendError> {
    let name = ServerName::try_from(ep.host.clone())
        .map_err(|_| SendError::Tls(TlsFailure::ServerName))?;
    let mut tcp = connect(ep, opts)?;
    let mut conn = rustls::ClientConnection::new(Arc::clone(&policy.config), name)
        .map_err(|_| SendError::Tls(TlsFailure::Handshake))?;
    let deadline = Instant::now().checked_add(opts.reply_timeout);
    while conn.is_handshaking() {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Err(SendError::Timeout);
        }
        match conn.complete_io(&mut tcp) {
            Ok((0, 0)) if conn.is_handshaking() => {
                return Err(SendError::Tls(TlsFailure::Handshake));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(classify(&e, SendError::Tls(TlsFailure::Handshake))),
        }
    }
    let digest: [u8; 32] = conn
        .peer_certificates()
        .and_then(<[CertificateDer<'_>]>::first)
        .map(|leaf| Sha256::digest(leaf.as_ref()).into())
        .ok_or(SendError::Tls(TlsFailure::Certificate))?;
    if policy.pin.is_some_and(|pin| pin != digest) {
        // The peer is not the one approved: the message is never written.
        conn.send_close_notify();
        let _ = conn.complete_io(&mut tcp);
        return Err(SendError::Tls(TlsFailure::PinMismatch));
    }
    let session = TlsSession {
        protocol: match conn.protocol_version() {
            Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3".to_string(),
            Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2".to_string(),
            Some(other) => format!("{other:?}"),
            None => "-".to_string(),
        },
        key_exchange: conn
            .negotiated_key_exchange_group()
            .map_or_else(|| "-".to_string(), |g| format!("{:?}", g.name())),
        cipher_suite: conn
            .negotiated_cipher_suite()
            .map_or_else(|| "-".to_string(), |s| format!("{:?}", s.suite())),
        peer_sha256: colon_hex(&digest),
        client_certificate: policy.client_auth,
        pinned: policy.pin.is_some(),
        private_ca: policy.private_ca,
    };
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    stream
        .write_all(&mllp::frame(payload))
        .and_then(|()| stream.flush())
        .map_err(|e| classify(&e, SendError::Write(e.kind())))?;
    let reply = read_reply(&mut stream, opts, |e| {
        classify(e, SendError::Read(e.kind()))
    })?;
    stream.conn.send_close_notify();
    let _ = stream.flush();
    Ok((reply, session))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_targets() {
        let t = Target::parse("mllps://example.org:2575").unwrap();
        assert!(t.tls);
        assert_eq!(t.endpoint.host, "example.org");
        assert_eq!(t.to_string(), "mllps://example.org:2575");
        assert!(Target::parse("TLS://h:1/").unwrap().tls);
        let plain = Target::parse(" h:1 ").unwrap();
        assert!(!plain.tls);
        assert_eq!(plain.to_string(), "h:1");
        assert!(!Target::parse("mllp://h:1").unwrap().tls);
        assert!(!Target::parse("tcp://[::1]:9").unwrap().tls);
        assert_eq!(
            Target::parse("https://h:1"),
            Err(EndpointError::UnknownScheme)
        );
        assert_eq!(Target::parse("mllps://h"), Err(EndpointError::MissingPort));
        let back = Target::parse(&Target::parse("mllps://[::1]:7").unwrap().to_string());
        assert_eq!(back.unwrap().endpoint.host, "::1");
    }

    #[test]
    fn knows_loopback_hosts() {
        for (text, loopback) in [
            ("localhost:1", true),
            ("LOCALHOST:1", true),
            ("127.0.0.1:1", true),
            ("127.9.9.9:1", true),
            ("[::1]:1", true),
            ("10.0.0.1:1", false),
            ("example.org:1", false),
        ] {
            assert_eq!(
                Target::parse(text).unwrap().is_loopback(),
                loopback,
                "{text}"
            );
        }
    }

    #[test]
    fn parses_pins() {
        let hex = "ab".repeat(32);
        assert_eq!(parse_pin(&hex), Ok([0xAB; 32]));
        let colons = vec!["0F"; 32].join(":");
        assert_eq!(parse_pin(&colons), Ok([0x0F; 32]));
        assert_eq!(parse_pin("ab"), Err(TlsSetupError::Pin));
        assert_eq!(parse_pin(&"zz".repeat(32)), Err(TlsSetupError::Pin));
        assert_eq!(parse_pin(&"a".repeat(65)), Err(TlsSetupError::Pin));
        assert_eq!(colon_hex(&[0xAB, 0x01]), "AB:01");
    }

    #[test]
    fn refuses_unusable_material() {
        let bad = |m: TlsMaterial| TlsPolicy::new(&m).unwrap_err();
        assert_eq!(
            bad(TlsMaterial::new().with_ca_pem(b"nothing".to_vec())),
            TlsSetupError::Ca
        );
        assert_eq!(
            bad(TlsMaterial::new().with_pin_sha256("12")),
            TlsSetupError::Pin
        );
        let mut half = TlsMaterial::new();
        half.client_cert_pem = Some(b"x".to_vec());
        assert_eq!(bad(half), TlsSetupError::ClientIncomplete);
        assert_eq!(
            bad(TlsMaterial::new().with_client_pem(b"x".to_vec(), b"y".to_vec())),
            TlsSetupError::ClientCert
        );
        for e in [
            TlsSetupError::Ca,
            TlsSetupError::ClientCert,
            TlsSetupError::ClientKey,
            TlsSetupError::ClientIncomplete,
            TlsSetupError::ClientMismatch,
            TlsSetupError::Pin,
        ] {
            assert!(e.to_string().contains(e.code()));
        }
        let policy = TlsPolicy::new(&TlsMaterial::new()).unwrap();
        assert!(!policy.private_ca && !policy.client_auth && policy.pin.is_none());
    }

    #[test]
    fn classifies_tls_errors() {
        let wrap = |e: rustls::Error| io::Error::new(ErrorKind::InvalidData, e);
        let other = SendError::Read(ErrorKind::Other);
        assert_eq!(
            classify(
                &wrap(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::Expired
                )),
                other
            ),
            SendError::Tls(TlsFailure::Certificate)
        );
        assert_eq!(
            classify(
                &wrap(rustls::Error::AlertReceived(
                    rustls::AlertDescription::CertificateRequired
                )),
                other
            ),
            SendError::Tls(TlsFailure::Refused)
        );
        assert_eq!(
            classify(&wrap(rustls::Error::HandshakeNotComplete), other),
            SendError::Tls(TlsFailure::Handshake)
        );
        assert_eq!(
            classify(&ErrorKind::TimedOut.into(), other),
            SendError::Timeout
        );
        assert_eq!(classify(&ErrorKind::Other.into(), other), other);
        for f in [
            TlsFailure::ServerName,
            TlsFailure::Certificate,
            TlsFailure::Refused,
            TlsFailure::Handshake,
            TlsFailure::PinMismatch,
        ] {
            assert!(f.code().starts_with("tls"));
            assert_eq!(SendError::Tls(f).code(), f.code());
        }
    }
}

//! The Noise handshake: `Noise_NKpsk0_25519_ChaChaPoly_BLAKE2s`.
//!
//! - **N**: the initiator (guest) has no static key.
//! - **K**: the responder's (host's) static key is known to the initiator in
//!   advance, from the invite, so the guest authenticates the host: a man in
//!   the middle without the host's private key cannot complete the handshake.
//! - **psk0**: the invite's secret is mixed in before the first message, so
//!   the host authenticates the guest as holder of an unspent invite; a
//!   stranger who reaches the port cannot get past the first message.
//!
//! Both sides get forward secrecy from fresh ephemeral keys. The connection
//! opens with a 13-byte plaintext preamble (magic, version, public token id)
//! so the host knows which secret to use; it carries nothing secret.
//!
//! The preamble id is also bound into the Noise *prologue*, so a man in the
//! middle who rewrites the id breaks the handshake rather than redirecting it.
//! After the two handshake messages both sides switch to a *stateless*
//! transport state: the caller supplies explicit nonces (see `link`), which
//! lets the send and receive halves live on different threads. Failures on the
//! host side are silent (the socket is dropped) so scanners learn nothing.
//! Spec: `crates/vix-cowork-net/spec/index.md`.

use crate::error::NetError;
use crate::invite::{ID_LEN, Invite, InviteTable};
use crate::link::{Link, LinkReader, read_frame, split, write_frame};
use snow::{Builder, Keypair};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The Noise protocol name; fixes pattern, DH, cipher and hash.
const PARAMS: &str = "Noise_NKpsk0_25519_ChaChaPoly_BLAKE2s";
/// First four bytes of every connection; lets the host reject non-Cowork
/// traffic (HTTP probes, port scanners) before spending any crypto.
const MAGIC: &[u8; 4] = b"VXCW";
/// The transport framing version, sent in the preamble.
pub const WIRE_VERSION: u8 = 1;
/// A first handshake message is about 48 bytes; anything near this is not one.
const MAX_HANDSHAKE_FRAME: usize = 1024;

/// The Noise prologue: a protocol label plus the public token id. Both sides
/// must agree on it byte for byte or the handshake fails authentication.
fn prologue(id: [u8; ID_LEN]) -> Vec<u8> {
    let mut p = b"vix-cowork/1".to_vec();
    p.extend_from_slice(&id);
    p
}

/// A Noise builder for [`PARAMS`]. Parsing the constant cannot realistically
/// fail; it is mapped to [`NetError::Crypto`] rather than unwrapped.
fn builder() -> Result<Builder<'static>, NetError> {
    let params = PARAMS.parse().map_err(|_| NetError::Crypto)?;
    Ok(Builder::new(params))
}

/// A fresh static keypair for one hosted session.
pub(crate) fn new_keypair() -> Result<Keypair, NetError> {
    Ok(builder()?.generate_keypair()?)
}

/// Connect to the host named in `invite` and complete the handshake.
///
/// # Errors
///
/// [`NetError::Io`] / [`NetError::Timeout`] if the host cannot be reached;
/// [`NetError::Crypto`] if the host is not the one the invite pins or the
/// invite is spent (the host simply closes the connection).
pub fn connect(invite: &Invite, timeout: Duration) -> Result<(Link, LinkReader), NetError> {
    let addr = invite
        .addr
        .to_socket_addrs()?
        .next()
        .ok_or(NetError::BadInvite)?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    // Preamble: 4 magic + 1 version + 8 token id = 13 bytes, plaintext.
    let mut pre = Vec::with_capacity(13);
    pre.extend_from_slice(MAGIC);
    pre.push(WIRE_VERSION);
    pre.extend_from_slice(&invite.id);
    std::io::Write::write_all(&mut stream, &pre)?;

    let pro = prologue(invite.id);
    let mut hs = builder()?
        .remote_public_key(&invite.host_key)?
        .psk(0, &invite.secret)?
        .prologue(&pro)?
        .build_initiator()?;
    // NK message 1 (`-> e, es`) carries no payload, so it is tiny.
    let mut buf = [0u8; 1024];
    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, buf.get(..n).ok_or(NetError::Crypto)?)?;

    // Message 2 (`<- e, ee`) completes the handshake; a wrong host key or a
    // spent invite makes the host close instead, which shows up here as an
    // error from `read_frame`/`read_message`.
    let reply = read_frame(&mut stream)?;
    if reply.len() > MAX_HANDSHAKE_FRAME {
        return Err(NetError::Protocol);
    }
    let mut payload = [0u8; 1024];
    hs.read_message(&reply, &mut payload)?;
    if !hs.is_handshake_finished() {
        return Err(NetError::Protocol);
    }
    let state = hs.into_stateless_transport_mode()?;
    split(state, &stream)
}

/// Answer one incoming connection. On success the invite is consumed.
///
/// A failed handshake is charged against the token (`record_failure`), so
/// three bad attempts revoke it. The token is consumed only *after* the
/// handshake succeeds, so a stranger who knows only the public id cannot burn
/// someone's invite without holding the secret.
///
/// # Errors
///
/// Any failure, after which the caller drops the socket without a reply: a
/// scanner or a wrong-secret guest learns nothing about which part failed.
pub(crate) fn accept_stream(
    mut stream: TcpStream,
    keypair: &Keypair,
    invites: &InviteTable,
    timeout: Duration,
) -> Result<(Link, LinkReader), NetError> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(timeout))?;
    // Enforce a cumulative deadline across the entire handshake so a slowloris
    // peer trickling 1 byte every `timeout - ε` cannot pin a handshake slot.
    let deadline = std::time::Instant::now().checked_add(timeout);
    let set_remaining = |s: &TcpStream| -> Result<(), NetError> {
        if let Some(dl) = deadline {
            let now = std::time::Instant::now();
            if now >= dl {
                return Err(NetError::Io(std::io::ErrorKind::TimedOut));
            }
            let remaining = dl.saturating_duration_since(now);
            s.set_read_timeout(Some(remaining))?;
        } else {
            s.set_read_timeout(Some(timeout))?;
        }
        Ok(())
    };
    let read_exact_bounded = |s: &mut TcpStream, buf: &mut [u8]| -> Result<(), NetError> {
        let mut filled = 0usize;
        while filled < buf.len() {
            set_remaining(s)?;
            let slice = buf.get_mut(filled..).ok_or(NetError::Protocol)?;
            let n = std::io::Read::read(s, slice)?;
            if n == 0 {
                return Err(NetError::Io(std::io::ErrorKind::UnexpectedEof));
            }
            filled = filled.checked_add(n).ok_or(NetError::Protocol)?;
        }
        Ok(())
    };

    // Cheap checks first: wrong magic or version never reaches the crypto.
    let mut pre = [0u8; 13];
    read_exact_bounded(&mut stream, &mut pre)?;
    if &pre[..4] != MAGIC || pre[4] != WIRE_VERSION {
        return Err(NetError::Protocol);
    }
    let mut id = [0u8; ID_LEN];
    id.copy_from_slice(&pre[5..]);
    let secret = invites.lookup(&id).ok_or(NetError::UnknownInvite)?;

    // Run the handshake in a closure so every failure path funnels through the
    // single `record_failure` below.
    let result: Result<snow::StatelessTransportState, NetError> = (|| {
        let pro = prologue(id);
        let mut hs = builder()?
            .local_private_key(&keypair.private)?
            .psk(0, &secret)?
            .prologue(&pro)?
            .build_responder()?;
        let mut len_buf = [0u8; 2];
        read_exact_bounded(&mut stream, &mut len_buf)?;
        let len = usize::from(u16::from_be_bytes(len_buf));
        if len > MAX_HANDSHAKE_FRAME {
            return Err(NetError::Protocol);
        }
        let mut first = vec![0u8; len];
        read_exact_bounded(&mut stream, &mut first)?;
        let mut payload = [0u8; 1024];
        hs.read_message(&first, &mut payload)?;
        let mut buf = [0u8; 1024];
        let n = hs.write_message(&[], &mut buf)?;
        write_frame(&mut stream, buf.get(..n).ok_or(NetError::Crypto)?)?;
        if !hs.is_handshake_finished() {
            return Err(NetError::Protocol);
        }
        Ok(hs.into_stateless_transport_mode()?)
    })();
    match result {
        Ok(state) => {
            // Only now is the token spent; a concurrent holder of the same
            // invite that also completed loses here.
            if !invites.consume(&id) {
                return Err(NetError::UnknownInvite);
            }
            split(state, &stream)
        }
        Err(e) => {
            invites.record_failure(&id);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::net::TcpListener;

    fn mint_invite(
        invites: &InviteTable,
        addr: std::net::SocketAddr,
        host_key: [u8; 32],
    ) -> Invite {
        let (id, secret) = invites.mint(Duration::from_secs(30)).unwrap();
        Invite {
            addr: addr.to_string(),
            id,
            secret,
            host_key,
        }
    }

    #[test]
    fn handshake_frame_limits_eof_and_timeouts() {
        let kp = new_keypair().unwrap();
        let mut pub_key = [0u8; 32];
        pub_key.copy_from_slice(&kp.public);
        let table = InviteTable::default();

        // 1. Server sends an oversized handshake reply -> NetError::Protocol (line 101).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let invite = mint_invite(&table, addr, pub_key);
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut pre = [0u8; 13];
            std::io::Read::read_exact(&mut s, &mut pre).unwrap();
            let _ = read_frame(&mut s).unwrap();
            let huge = vec![0u8; MAX_HANDSHAKE_FRAME + 1];
            write_frame(&mut s, &huge).unwrap();
        });
        assert!(matches!(
            connect(&invite, Duration::from_secs(2)),
            Err(NetError::Protocol)
        ));
        srv.join().unwrap();

        // 2. Client connects and closes immediately -> UnexpectedEof (line 154).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cli = std::thread::spawn(move || {
            let _ = TcpStream::connect(addr).unwrap();
        });
        let (srv_stream, _) = listener.accept().unwrap();
        assert!(matches!(
            accept_stream(srv_stream, &kp, &table, Duration::from_secs(2)),
            Err(NetError::Io(std::io::ErrorKind::UnexpectedEof))
        ));
        cli.join().unwrap();

        // 3. Tiny timeout hits deadline / read timeout immediately -> TimedOut / WouldBlock.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _cli = TcpStream::connect(addr).unwrap();
        let (srv_stream, _) = listener.accept().unwrap();
        let got = accept_stream(srv_stream, &kp, &table, Duration::from_nanos(1));
        assert!(
            matches!(
                got,
                Err(NetError::Timeout
                    | NetError::Io(std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock))
            ),
            "{:?}",
            got.err()
        );

        // 4a. Duration::MAX overflows Instant::checked_add (line 143 fallback).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cli = std::thread::spawn(move || {
            let _ = TcpStream::connect(addr).unwrap();
        });
        let (srv_stream, _) = listener.accept().unwrap();
        assert!(accept_stream(srv_stream, &kp, &table, Duration::MAX).is_err());
        cli.join().unwrap();

        // 4b. Oversized first frame triggers NetError::Protocol (line 184).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let oversized = mint_invite(&table, addr, pub_key);
        let id = oversized.id;
        let cli = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            let mut pre = Vec::with_capacity(15);
            pre.extend_from_slice(MAGIC);
            pre.push(WIRE_VERSION);
            pre.extend_from_slice(&id);
            let bad_len = u16::try_from(MAX_HANDSHAKE_FRAME + 1).unwrap();
            pre.extend_from_slice(&bad_len.to_be_bytes());
            s.write_all(&pre).unwrap();
        });
        let (srv_stream, _) = listener.accept().unwrap();
        assert!(matches!(
            accept_stream(srv_stream, &kp, &table, Duration::from_secs(2)),
            Err(NetError::Protocol)
        ));
        cli.join().unwrap();
    }

    #[test]
    fn handshake_rejects_invite_consumed_concurrently() {
        let kp = new_keypair().unwrap();
        let mut pub_key = [0u8; 32];
        pub_key.copy_from_slice(&kp.public);
        let table = std::sync::Arc::new(InviteTable::default());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let raced = mint_invite(&table, addr, pub_key);
        let (pre_tx, pre_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel();
        let table_for_srv = std::sync::Arc::clone(&table);
        let srv = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            accept_stream(s, &kp, &table_for_srv, Duration::from_secs(5))
        });
        let cli = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            let mut pre = Vec::with_capacity(13);
            pre.extend_from_slice(MAGIC);
            pre.push(WIRE_VERSION);
            pre.extend_from_slice(&raced.id);
            s.write_all(&pre).unwrap();
            s.flush().unwrap();
            let pro = prologue(raced.id);
            let mut hs = builder()
                .unwrap()
                .remote_public_key(&raced.host_key)
                .unwrap()
                .psk(0, &raced.secret)
                .unwrap()
                .prologue(&pro)
                .unwrap()
                .build_initiator()
                .unwrap();
            let mut buf = [0u8; 1024];
            let n = hs.write_message(&[], &mut buf).unwrap();
            pre_tx.send(()).unwrap();
            go_rx.recv().unwrap();
            write_frame(&mut s, &buf[..n]).unwrap();
            let _ = read_frame(&mut s);
        });
        pre_rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(40));
        assert!(table.consume(&raced.id));
        go_tx.send(()).unwrap();
        assert!(matches!(srv.join().unwrap(), Err(NetError::UnknownInvite)));
        cli.join().unwrap();
    }
}

//! An established, encrypted connection and its framing.
//!
//! After the Noise handshake every byte is a frame: a big-endian `u16`
//! ciphertext length, then one Noise transport message. A logical
//! [`Message`] larger than one frame is split into chunks; each chunk's
//! plaintext starts with a flag byte (`1` = last chunk) and each uses the next
//! nonce, so reordering, dropping or replaying a frame fails authentication.
//! Reassembly is capped at [`MAX_MESSAGE_BYTES`].
//!
//! Each direction has its own monotonically increasing nonce counter (the
//! transport is a snow *stateless* state, so nonces are explicit); the
//! counters are never reused, and a counter at `u64::MAX` is refused as a
//! [`NetError::Crypto`] rather than wrapping. Spec:
//! `crates/vix-cowork-net/spec/index.md`.

use crate::error::NetError;
use snow::StatelessTransportState;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vix_cowork::wire::{self, MAX_MESSAGE_BYTES, Message};

/// Plaintext bytes per chunk (plus one flag byte and a 16-byte tag stays under
/// the 65,535-byte Noise limit).
const CHUNK: usize = 60_000;
/// Poly1305 tag length.
const TAG: usize = 16;

/// The send side's mutable state, behind one `Mutex` so concurrent `send`s
/// serialize and nonces are assigned in the order frames hit the wire.
struct Writer {
    /// A clone of the socket used only for writing.
    stream: TcpStream,
    /// The next outgoing Noise nonce.
    nonce: u64,
}

/// The sending half of a connection. Cheap to clone; sends are serialized.
#[derive(Clone)]
pub struct Link {
    /// Shared with the reader half; stateless, so `&self` suffices to encrypt.
    state: Arc<StatelessTransportState>,
    writer: Arc<Mutex<Writer>>,
    /// Remote address captured at connect time (it may be unavailable later).
    peer: Option<SocketAddr>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

/// The receiving half of a connection.
pub struct LinkReader {
    state: Arc<StatelessTransportState>,
    /// A clone of the socket used only for reading.
    stream: TcpStream,
    /// The next expected incoming Noise nonce; a mismatch fails decryption.
    nonce: u64,
}

impl std::fmt::Debug for LinkReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkReader").finish_non_exhaustive()
    }
}

/// What a forwarder thread reports.
#[derive(Debug)]
pub enum LinkEvent {
    /// A message arrived.
    Message(Message),
    /// The connection ended (cleanly or not); nothing follows.
    Closed(NetError),
}

/// Build both halves from a finished handshake and its socket.
pub(crate) fn split(
    state: StatelessTransportState,
    stream: &TcpStream,
) -> Result<(Link, LinkReader), NetError> {
    let state = Arc::new(state);
    let peer = stream.peer_addr().ok();
    let link = Link {
        state: Arc::clone(&state),
        writer: Arc::new(Mutex::new(Writer {
            stream: stream.try_clone()?,
            nonce: 0,
        })),
        peer,
    };
    let reader = LinkReader {
        state,
        stream: stream.try_clone()?,
        nonce: 0,
    };
    Ok((link, reader))
}

/// Write one raw frame (big-endian `u16` length prefix + body) and flush.
/// Errors with [`NetError::TooLarge`] if `body` does not fit in a `u16`.
pub(crate) fn write_frame(stream: &mut TcpStream, body: &[u8]) -> Result<(), NetError> {
    let len = u16::try_from(body.len()).map_err(|_| NetError::TooLarge)?;
    let mut out = Vec::new();
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(body);
    stream.write_all(&out)?;
    stream.flush()?;
    Ok(())
}

/// Read one raw frame. The length prefix is a `u16`, so the allocation is
/// bounded at 64 KiB per frame regardless of what the peer claims.
pub(crate) fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>, NetError> {
    let mut len = [0u8; 2];
    stream.read_exact(&mut len)?;
    let mut body = vec![0u8; usize::from(u16::from_be_bytes(len))];
    stream.read_exact(&mut body)?;
    Ok(body)
}

impl Link {
    /// The peer's socket address, if known.
    #[must_use]
    pub const fn peer_addr(&self) -> Option<SocketAddr> {
        self.peer
    }

    /// Encrypt and send one message.
    ///
    /// # Errors
    ///
    /// [`NetError::TooLarge`] for a message over [`MAX_MESSAGE_BYTES`], or an
    /// I/O error.
    pub fn send(&self, msg: &Message) -> Result<(), NetError> {
        self.send_encoded(&msg.encode())
    }

    /// Encrypt and send a payload that is already encoded. [`send`](Self::send)
    /// is the normal door; this one exists so a message family this build
    /// does not model yet (the reserved chat tags, T756) can be carried and
    /// tested. The receiver decodes and validates it like any other message.
    ///
    /// # Errors
    ///
    /// As [`send`](Self::send).
    pub fn send_encoded(&self, data: &[u8]) -> Result<(), NetError> {
        if data.len() > MAX_MESSAGE_BYTES {
            return Err(NetError::TooLarge);
        }
        // Hold the lock across the whole message so chunks of two concurrent
        // sends can never interleave on the wire.
        let mut w = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        // An empty message still needs one (empty, final) chunk.
        let chunks: Vec<&[u8]> = if data.is_empty() {
            vec![&[][..]]
        } else {
            data.chunks(CHUNK).collect()
        };
        let last = chunks.len().saturating_sub(1);
        for (i, chunk) in chunks.into_iter().enumerate() {
            if w.nonce == u64::MAX {
                return Err(NetError::Crypto);
            }
            // Flag byte: 1 marks the final chunk of the message.
            let mut plain = Vec::new();
            plain.push(u8::from(i == last));
            plain.extend_from_slice(chunk);
            let mut ct = vec![0u8; plain.len().checked_add(TAG).ok_or(NetError::TooLarge)?];
            let n = self.state.write_message(w.nonce, &plain, &mut ct)?;
            w.nonce = w.nonce.checked_add(1).ok_or(NetError::Crypto)?;
            write_frame(&mut w.stream, ct.get(..n).ok_or(NetError::Crypto)?)?;
        }
        Ok(())
    }

    /// Close the connection; a blocked [`LinkReader::recv`] returns.
    pub fn close(&self) {
        let w = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        // Shutting down the shared socket (not just our clone) is what wakes a
        // reader blocked in `recv` on the other half. Errors mean already closed.
        let _ = w.stream.shutdown(Shutdown::Both);
    }
}

impl LinkReader {
    /// Bound how long [`recv`](Self::recv) waits (`None` = forever). A timeout
    /// mid-message is fatal to the connection: partial frames are not resumed.
    ///
    /// # Errors
    ///
    /// When the socket rejects the timeout.
    pub fn set_timeout(&self, timeout: Option<Duration>) -> Result<(), NetError> {
        self.stream.set_read_timeout(timeout)?;
        Ok(())
    }

    /// Receive the next message, blocking.
    ///
    /// # Errors
    ///
    /// [`NetError::Closed`] at end of stream, [`NetError::Timeout`],
    /// [`NetError::Crypto`] for a frame that fails authentication,
    /// [`NetError::TooLarge`] for an oversized message, or
    /// [`NetError::Cowork`] for a decrypted payload that is not a message.
    /// A message in a reserved family (see
    /// `vix_cowork::wire::RESERVED_CHAT_TAGS`) is skipped, not an error, so a
    /// newer peer's chat does not end an older peer's session.
    pub fn recv(&mut self) -> Result<Message, NetError> {
        self.recv_inner(None)
    }

    /// Receive the next message within a **cumulative** `timeout` across all
    /// chunks and skipped reserved frames, then clear the socket read timeout
    /// so subsequent [`recv`](Self::recv) calls wait indefinitely.
    ///
    /// # Errors
    ///
    /// As [`Self::recv`], returning [`NetError::Timeout`] if the cumulative
    /// budget expires before a complete non-reserved message arrives.
    pub fn recv_with_timeout(&mut self, timeout: Duration) -> Result<Message, NetError> {
        let res = self.recv_inner(Some((Instant::now(), timeout)));
        let _ = self.set_timeout(None);
        res
    }

    /// Shared implementation of [`Self::recv`] and [`Self::recv_with_timeout`].
    fn recv_inner(&mut self, budget: Option<(Instant, Duration)>) -> Result<Message, NetError> {
        let mut assembled: Vec<u8> = Vec::new();
        loop {
            if let Some((started, limit)) = budget {
                let Some(rem) = limit
                    .checked_sub(started.elapsed())
                    .filter(|r| !r.is_zero())
                else {
                    return Err(NetError::Timeout);
                };
                self.set_timeout(Some(rem))?;
            }
            let ct = read_frame(&mut self.stream)?;
            // A valid frame holds at least the flag byte plus the auth tag.
            if ct.len() < TAG + 1 {
                return Err(NetError::Crypto);
            }
            if self.nonce == u64::MAX {
                return Err(NetError::Crypto);
            }
            let mut plain = vec![0u8; ct.len()];
            let n = self.state.read_message(self.nonce, &ct, &mut plain)?;
            self.nonce = self.nonce.checked_add(1).ok_or(NetError::Crypto)?;
            let (flag, body) = plain
                .get(..n)
                .and_then(<[u8]>::split_first)
                .ok_or(NetError::Crypto)?;
            if assembled
                .len()
                .checked_add(body.len())
                .is_none_or(|total| total > MAX_MESSAGE_BYTES)
            {
                return Err(NetError::TooLarge);
            }
            assembled.extend_from_slice(body);
            match flag {
                // Final chunk: decode. A reserved (future chat) family is dropped
                // so a newer peer cannot end an older peer's session.
                1 => match wire::decode(&assembled) {
                    Err(e) if e.is_reserved_message() => assembled.clear(),
                    decoded => return Ok(decoded?),
                },
                // Continuation chunks must carry payload bytes; rejecting empty
                // continuation frames prevents a peer from trickling infinite
                // zero-byte chunks without advancing toward `MAX_MESSAGE_BYTES`.
                0 if !body.is_empty() => {}
                _ => return Err(NetError::Protocol),
            }
        }
    }

    /// Run a reader thread that forwards every message, tagged with `tag`,
    /// into `tx`, and ends with [`LinkEvent::Closed`]. The thread also ends
    /// silently if the receiving end of `tx` is dropped. `tag` identifies the
    /// connection when many readers share one channel (the host's guests).
    pub fn spawn<K>(mut self, tag: K, tx: Sender<(K, LinkEvent)>) -> JoinHandle<()>
    where
        K: Clone + Send + 'static,
    {
        std::thread::spawn(move || {
            loop {
                match self.recv() {
                    Ok(msg) => {
                        if tx.send((tag.clone(), LinkEvent::Message(msg))).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send((tag, LinkEvent::Closed(e)));
                        return;
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::{accept_stream, connect, new_keypair};
    use crate::invite::{Invite, InviteTable};
    use std::net::TcpListener;

    fn connected_pair() -> ((Link, LinkReader), (Link, LinkReader)) {
        let kp = new_keypair().unwrap();
        let mut pub_key = [0u8; 32];
        pub_key.copy_from_slice(&kp.public);
        let invites = InviteTable::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (id, secret) = invites.mint(Duration::from_secs(30)).unwrap();
        let invite = Invite {
            addr: addr.to_string(),
            id,
            secret,
            host_key: pub_key,
        };
        let cli = std::thread::spawn(move || connect(&invite, Duration::from_secs(2)).unwrap());
        let (s, _) = listener.accept().unwrap();
        let host = accept_stream(s, &kp, &invites, Duration::from_secs(2)).unwrap();
        let guest = cli.join().unwrap();
        (host, guest)
    }

    fn send_raw_chunk(link: &Link, flag: u8, body: &[u8]) {
        let mut w = link.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut plain = Vec::with_capacity(body.len() + 1);
        plain.push(flag);
        plain.extend_from_slice(body);
        let mut ct = vec![0u8; plain.len() + TAG];
        let n = link.state.write_message(w.nonce, &plain, &mut ct).unwrap();
        w.nonce += 1;
        write_frame(&mut w.stream, &ct[..n]).unwrap();
    }

    #[test]
    fn empty_send_multichunk_and_error_guards() {
        // Multi-chunk message (> CHUNK bytes) hits continuation arm (flag 0, non-empty).
        let ((host_tx, _host_rx), (_guest_tx, mut guest_rx)) = connected_pair();
        let big = Message::Update {
            path: vix_cowork::SharedPath::parse("a.txt").unwrap(),
            bytes: vec![b'x'; CHUNK + 128],
        };
        let sender = std::thread::spawn(move || {
            host_tx.send(&big).unwrap();
            host_tx
        });
        assert!(matches!(guest_rx.recv().unwrap(), Message::Update { .. }));
        let host_tx = sender.join().unwrap();

        // Expired timeout budget returns Timeout.
        assert!(matches!(
            guest_rx.recv_with_timeout(Duration::ZERO),
            Err(NetError::Timeout)
        ));

        // Empty send_encoded produces one empty final chunk, which fails wire decode.
        host_tx.send_encoded(&[]).unwrap();
        assert!(matches!(guest_rx.recv(), Err(NetError::Cowork(_))));

        // Empty continuation chunk (flag 0, empty body) is rejected as Protocol.
        send_raw_chunk(&host_tx, 0, &[]);
        assert!(matches!(guest_rx.recv(), Err(NetError::Protocol)));

        // Nonce exhaustion on send returns Crypto.
        host_tx.writer.lock().unwrap().nonce = u64::MAX;
        assert!(matches!(
            host_tx.send(&Message::Leave),
            Err(NetError::Crypto)
        ));
    }

    #[test]
    fn short_frame_reader_nonce_exhaustion_and_too_large_reassembly() {
        // Short frame (< TAG + 1) returns Crypto.
        let ((host_tx, _host_rx), (_guest_tx, mut guest_rx)) = connected_pair();
        {
            let mut w = host_tx.writer.lock().unwrap();
            write_frame(&mut w.stream, &[1, 2, 3]).unwrap();
        }
        assert!(matches!(guest_rx.recv(), Err(NetError::Crypto)));

        // Reader nonce exhaustion returns Crypto.
        let ((host_tx, _host_rx), (_guest_tx, mut guest_rx)) = connected_pair();
        guest_rx.nonce = u64::MAX;
        host_tx.send(&Message::Leave).unwrap();
        assert!(matches!(guest_rx.recv(), Err(NetError::Crypto)));

        // Continuation chunks exceeding MAX_MESSAGE_BYTES return TooLarge.
        let ((host_tx, _host_rx), (guest_tx, mut guest_rx)) = connected_pair();
        let pusher = std::thread::spawn(move || {
            let chunk = vec![b'a'; CHUNK];
            let count = (MAX_MESSAGE_BYTES / CHUNK) + 2;
            for _ in 0..count {
                let mut w = host_tx.writer.lock().unwrap();
                let mut plain = Vec::with_capacity(chunk.len() + 1);
                plain.push(0);
                plain.extend_from_slice(&chunk);
                let mut ct = vec![0u8; plain.len() + TAG];
                let n = host_tx
                    .state
                    .write_message(w.nonce, &plain, &mut ct)
                    .unwrap();
                w.nonce += 1;
                if write_frame(&mut w.stream, &ct[..n]).is_err() {
                    break;
                }
            }
        });
        assert!(matches!(guest_rx.recv(), Err(NetError::TooLarge)));
        guest_tx.close();
        drop((guest_tx, guest_rx));
        pusher.join().unwrap();
    }
}

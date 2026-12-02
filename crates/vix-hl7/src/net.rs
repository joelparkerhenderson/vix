//! The blocking MLLP sender (feature `net`): one connection, one message, one
//! reply, with timeouts on every step. It dials only the endpoint it is given
//! and keeps nothing -- no log, no cache -- since the payload may be PHI.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::mllp::{self, Deframer, MllpError};

/// An explicit `host:port` the user supplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The host name or IP address (brackets of an IPv6 literal removed).
    pub host: String,
    /// The TCP port (never 0).
    pub port: u16,
}

/// Why an endpoint string was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EndpointError {
    /// The text is empty.
    Empty,
    /// There is no `:port` part.
    MissingPort,
    /// The port is not a number in 1..=65535.
    BadPort,
    /// The host is empty or contains whitespace or control characters.
    BadHost,
    /// A `scheme://` prefix other than `mllp`, `tcp`, `mllps` or `tls`
    /// (see `crate::tls::Target::parse`).
    UnknownScheme,
}

impl fmt::Display for EndpointError {
    /// Renders a short lowercase reason, suitable for a status-line message.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            EndpointError::Empty => "empty endpoint",
            EndpointError::MissingPort => "missing port",
            EndpointError::BadPort => "bad port",
            EndpointError::BadHost => "bad host",
            EndpointError::UnknownScheme => "unknown scheme",
        })
    }
}

impl std::error::Error for EndpointError {}

impl Endpoint {
    /// Read `host:port` or `[ipv6]:port`. The port is required: nothing is
    /// ever sent to a default.
    ///
    /// # Errors
    /// An [`EndpointError`] naming what is wrong with the text.
    pub fn parse(text: &str) -> Result<Endpoint, EndpointError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EndpointError::Empty);
        }
        let (host, port) = text.rsplit_once(':').ok_or(EndpointError::MissingPort)?;
        let host = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(EndpointError::BadHost);
        }
        match port.parse::<u16>() {
            Ok(p) if p > 0 => Ok(Endpoint {
                host: host.to_string(),
                port: p,
            }),
            _ => Err(EndpointError::BadPort),
        }
    }
}

impl fmt::Display for Endpoint {
    /// Renders `host:port`, bracketing IPv6 literals (`[::1]:2575`) so the result parses back through the endpoint parser.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// Timeouts and limits for [`send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendOptions {
    /// Per-address connect timeout.
    pub connect_timeout: Duration,
    /// Per-read and per-write timeout.
    pub io_timeout: Duration,
    /// How long to wait in total for the reply frame.
    pub reply_timeout: Duration,
    /// The largest reply frame accepted, in bytes.
    pub max_reply: usize,
}

impl Default for SendOptions {
    /// Defaults: 5 s to connect, 10 s per write, 30 s for the peer's acknowledgement, and a 1 MiB cap on the reply frame so a hostile peer cannot make us buffer without bound.
    fn default() -> Self {
        SendOptions {
            connect_timeout: Duration::from_secs(5),
            io_timeout: Duration::from_secs(10),
            reply_timeout: Duration::from_secs(30),
            max_reply: 1 << 20,
        }
    }
}

/// Why a send failed. Carries error *kinds* only, never message content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendError {
    /// The host name did not resolve.
    Resolve,
    /// No address accepted the connection.
    Connect(ErrorKind),
    /// A timeout elapsed while connecting, writing or waiting for the reply.
    Timeout,
    /// Writing the message failed.
    Write(ErrorKind),
    /// Reading the reply failed.
    Read(ErrorKind),
    /// The peer closed the connection before a whole reply frame arrived.
    Closed,
    /// The reply was not well-framed.
    Framing(MllpError),
    /// The TLS session could not be used (T810; see `crate::tls::send_tls`).
    Tls(crate::tls::TlsFailure),
}

impl SendError {
    /// A short stable code for the error class (for choosing a translation).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            SendError::Resolve => "resolve",
            SendError::Connect(_) => "connect",
            SendError::Timeout => "timeout",
            SendError::Write(_) | SendError::Read(_) => "io",
            SendError::Closed => "closed",
            SendError::Framing(_) => "framing",
            SendError::Tls(failure) => failure.code(),
        }
    }
}

impl fmt::Display for SendError {
    /// Renders a generic message plus the stable [`SendError::code`] so UI text can be keyed off the code.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MLLP send failed ({})", self.code())
    }
}

impl std::error::Error for SendError {}

/// Both `WouldBlock` and `TimedOut` mean a socket read/write timeout fired (which one the OS reports differs by platform).
pub(crate) fn is_timeout(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// Send one message (`payload`, segments separated by `\r`) and return the
/// reply frame's payload.
///
/// # Errors
/// A [`SendError`] describing which step failed.
pub fn send(ep: &Endpoint, payload: &[u8], opts: &SendOptions) -> Result<Vec<u8>, SendError> {
    let mut stream = connect(ep, opts)?;
    stream
        .write_all(&mllp::frame(payload))
        .and_then(|()| stream.flush())
        .map_err(|e| {
            if is_timeout(e.kind()) {
                SendError::Timeout
            } else {
                SendError::Write(e.kind())
            }
        })?;
    read_reply(&mut stream, opts, plain_read_error)
}

/// A plaintext read error: a timeout, or the I/O kind.
fn plain_read_error(e: &std::io::Error) -> SendError {
    if is_timeout(e.kind()) {
        SendError::Timeout
    } else {
        SendError::Read(e.kind())
    }
}

/// Resolve `ep` and connect to the first address that answers, with the
/// connect timeout per address and the I/O timeouts set on the stream.
///
/// # Errors
/// [`SendError::Resolve`], [`SendError::Connect`] or [`SendError::Timeout`].
pub(crate) fn connect(ep: &Endpoint, opts: &SendOptions) -> Result<TcpStream, SendError> {
    let addrs = (ep.host.as_str(), ep.port)
        .to_socket_addrs()
        .map_err(|_| SendError::Resolve)?;
    let mut last = ErrorKind::NotFound;
    let mut stream = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, opts.connect_timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) if is_timeout(e.kind()) => last = ErrorKind::TimedOut,
            Err(e) => last = e.kind(),
        }
    }
    let Some(stream) = stream else {
        return Err(if last == ErrorKind::TimedOut {
            SendError::Timeout
        } else {
            SendError::Connect(last)
        });
    };
    let _ = stream.set_read_timeout(Some(opts.io_timeout));
    let _ = stream.set_write_timeout(Some(opts.io_timeout));
    Ok(stream)
}

/// Read from `stream` until the first complete MLLP frame arrives and return its payload.
///
/// The overall `reply_timeout` is enforced with a deadline in addition to the
/// per-read socket timeout, so a peer that trickles bytes cannot keep us waiting
/// forever. Anything after the first frame is ignored. A read error other
/// than an interruption or an early end is mapped by `on_error`.
pub(crate) fn read_reply(
    stream: &mut impl Read,
    opts: &SendOptions,
    on_error: impl Fn(&std::io::Error) -> SendError,
) -> Result<Vec<u8>, SendError> {
    // A timeout too long to be a deadline leaves no overall deadline; the
    // per-read socket timeout still applies.
    let deadline = Instant::now().checked_add(opts.reply_timeout);
    let mut deframer = Deframer::new(opts.max_reply);
    let mut chunk = [0u8; 4096];
    loop {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(SendError::Timeout);
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(SendError::Closed),
            Ok(n) => {
                #[expect(
                    clippy::indexing_slicing,
                    reason = "RCA-EXC-2: read returns at most the buffer length, so n is at most chunk.len()"
                )]
                let received = &chunk[..n];
                let frames = deframer.push(received).map_err(SendError::Framing)?;
                if let Some(first) = frames.into_iter().next() {
                    return Ok(first);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            // A TLS peer that hangs up without `close_notify`.
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Err(SendError::Closed),
            Err(e) => return Err(on_error(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_endpoints() {
        let e = Endpoint::parse(" example.org:2575 ").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("example.org", 2575));
        let v6 = Endpoint::parse("[::1]:2575").unwrap();
        assert_eq!(v6.host, "::1");
        assert_eq!(v6.to_string(), "[::1]:2575");
    }

    #[test]
    fn refuses_incomplete_endpoints() {
        assert_eq!(Endpoint::parse(""), Err(EndpointError::Empty));
        assert_eq!(Endpoint::parse("host"), Err(EndpointError::MissingPort));
        assert_eq!(Endpoint::parse("host:0"), Err(EndpointError::BadPort));
        assert_eq!(Endpoint::parse("host:99999"), Err(EndpointError::BadPort));
        assert_eq!(Endpoint::parse(":2575"), Err(EndpointError::BadHost));
        assert_eq!(Endpoint::parse("a b:1"), Err(EndpointError::BadHost));
        for e in [
            EndpointError::Empty,
            EndpointError::MissingPort,
            EndpointError::BadPort,
            EndpointError::BadHost,
        ] {
            assert_ne!(e.to_string(), "");
        }
        assert_eq!(Endpoint::parse("h:1").unwrap().to_string(), "h:1");
        for (se, want) in [
            (SendError::Resolve, "resolve"),
            (SendError::Connect(ErrorKind::ConnectionRefused), "connect"),
            (SendError::Timeout, "timeout"),
            (SendError::Write(ErrorKind::BrokenPipe), "io"),
            (SendError::Read(ErrorKind::UnexpectedEof), "io"),
            (SendError::Closed, "closed"),
            (SendError::Framing(MllpError::TooLarge), "framing"),
        ] {
            assert_eq!(se.code(), want);
            assert!(se.to_string().contains(want));
        }
        // Unresolvable host returns `SendError::Resolve`.
        let ep = Endpoint {
            host: "nonexistent.invalid.host.vix.test".into(),
            port: 1,
        };
        let opts = SendOptions {
            connect_timeout: Duration::from_millis(50),
            io_timeout: Duration::from_millis(50),
            reply_timeout: Duration::from_millis(50),
            max_reply: 1024,
        };
        let err = send(&ep, b"MSH|^~\\&\r", &opts).unwrap_err();
        assert!(matches!(err, SendError::Resolve | SendError::Connect(_)));
    }

    #[test]
    fn read_reply_handles_split_frames_deadlines_and_io_errors() {
        struct ChunkedReader(Vec<std::io::Result<Vec<u8>>>);
        impl Read for ChunkedReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                let next = self.0.remove(0)?;
                let n = next.len().min(buf.len());
                buf[..n].copy_from_slice(&next[..n]);
                Ok(n)
            }
        }

        let opts = SendOptions {
            connect_timeout: Duration::from_secs(1),
            io_timeout: Duration::from_secs(1),
            reply_timeout: Duration::from_secs(5),
            max_reply: 1024,
        };

        // Frame split across two reads exercises the empty-frames continuation loop.
        let framed = mllp::frame(b"MSA|AA|1\r");
        let mid = framed.len() / 2;
        let mut reader =
            ChunkedReader(vec![Ok(framed[..mid].to_vec()), Ok(framed[mid..].to_vec())]);
        assert_eq!(
            read_reply(&mut reader, &opts, plain_read_error).unwrap(),
            b"MSA|AA|1\r"
        );

        // Non-timeout read error maps to SendError::Read.
        let mut err_reader = ChunkedReader(vec![Err(std::io::Error::new(
            ErrorKind::BrokenPipe,
            "pipe broken",
        ))]);
        assert_eq!(
            read_reply(&mut err_reader, &opts, plain_read_error),
            Err(SendError::Read(ErrorKind::BrokenPipe))
        );

        // A TLS peer's early end reads as a closed connection; a timeout as a timeout.
        let mut eof = ChunkedReader(vec![Err(ErrorKind::UnexpectedEof.into())]);
        assert_eq!(
            read_reply(&mut eof, &opts, plain_read_error),
            Err(SendError::Closed)
        );
        let mut slow = ChunkedReader(vec![Err(ErrorKind::WouldBlock.into())]);
        assert_eq!(
            read_reply(&mut slow, &opts, plain_read_error),
            Err(SendError::Timeout)
        );

        // Zero reply_timeout hits the overall deadline immediately.
        let zero_opts = SendOptions {
            reply_timeout: Duration::ZERO,
            ..opts
        };
        let mut empty = ChunkedReader(Vec::new());
        assert_eq!(
            read_reply(&mut empty, &zero_opts, plain_read_error),
            Err(SendError::Timeout)
        );
    }
}

//! The connection (feature `net`): one background thread per account that
//! dials TCP with a timeout, wraps it in TLS (`rustls`, certificates checked
//! against `webpki-roots`) unless the account says `tls = false`, runs the
//! [`Client`] state machine, and talks to the App over std channels.
//!
//! Nothing here logs: not message text, not credentials. Reconnecting is
//! left to the App (v1).

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::io::{self, ErrorKind as IoKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustls::pki_types::ServerName;

use crate::client::{Client, Command, Config, Event};

/// Longest line accepted from a server: 512 bytes plus 8191 for IRCv3 tags.
/// A longer line is discarded rather than buffered without bound.
const MAX_RECV_LINE: usize = 512 + 8191;

/// Where and how to connect.
#[derive(Debug, Clone)]
pub struct ConnectOptions {
    /// The server host name (also the TLS server name) or IP address.
    pub host: String,
    /// The TCP port (6697 is the usual TLS port, 6667 plaintext).
    pub port: u16,
    /// Use TLS. `false` sends everything in the clear; the App shows a
    /// warning in the conversation when it is off.
    pub tls: bool,
    /// Who to register as.
    pub client: Config,
    /// Limit for the TCP connect (per resolved address).
    pub connect_timeout: Duration,
    /// Socket read timeout: how often the thread wakes to check for App
    /// commands, and so how quickly [`Handle::close`] returns.
    pub poll_interval: Duration,
}

impl ConnectOptions {
    /// Options with a 10 s connect timeout and a 100 ms poll interval.
    #[must_use]
    pub fn new(host: &str, port: u16, tls: bool, client: Config) -> ConnectOptions {
        ConnectOptions {
            host: host.to_string(),
            port,
            tls,
            client,
            connect_timeout: Duration::from_secs(10),
            poll_interval: Duration::from_millis(100),
        }
    }
}

/// A message from the App to the connection thread.
enum Request {
    /// Run a client command (join, message, ...).
    Command(Command),
    /// Send `QUIT` and end the thread.
    Close,
}

/// The App's side of a connection.
#[derive(Debug)]
pub struct Handle {
    /// Requests to the connection thread.
    tx: Sender<Request>,
    /// Events from the connection thread, polled by the App.
    rx: Receiver<Event>,
    /// The connection thread; taken when joined so shutdown is idempotent.
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Request {
    /// Prints only the variant name, so passwords or message text carried by a command never reach logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Request::Command(_) => "Command",
            Request::Close => "Close",
        })
    }
}

/// Start connecting in the background. Returns at once; progress arrives as
/// events ([`Event::Connected`] on success, [`Event::Disconnected`] when the
/// connection fails or ends).
#[must_use]
pub fn connect(options: ConnectOptions) -> Handle {
    let (tx, requests) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("vix-im-irc".to_string())
        .spawn(move || run(options, &requests, &events))
        .map_err(|e| e.to_string());
    let thread = match thread {
        Ok(t) => Some(t),
        Err(reason) => {
            // No thread: report it through the same channel the App reads.
            let (events, rx2) = mpsc::channel();
            let _ = events.send(Event::Disconnected { reason });
            return Handle {
                tx,
                rx: rx2,
                thread: None,
            };
        }
    };
    Handle { tx, rx, thread }
}

impl Handle {
    /// Queue a command for the connection. `false` when the connection
    /// thread has already ended.
    #[must_use = "false means the connection has ended"]
    pub fn send(&self, command: Command) -> bool {
        self.tx.send(Request::Command(command)).is_ok()
    }

    /// The next event, if one is waiting. Never blocks.
    #[must_use]
    pub fn try_recv(&self) -> Option<Event> {
        self.rx.try_recv().ok()
    }

    /// Whether the connection thread has finished (after its final
    /// [`Event::Disconnected`]).
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Send `QUIT`, close the socket and wait for the thread (at most about
    /// one poll interval plus the time to write the quit line). Events still
    /// queued, including the final [`Event::Disconnected`], are returned.
    #[must_use]
    pub fn close(mut self) -> Vec<Event> {
        self.shutdown();
        self.rx.try_iter().collect()
    }

    /// Ask the thread to close and wait for it to exit. Idempotent: the join handle is taken, so a second call does nothing.
    fn shutdown(&mut self) {
        let _ = self.tx.send(Request::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Handle {
    /// Dropping the handle closes the connection and joins the thread, so no thread outlives its owner.
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A plaintext or TLS stream.
enum Transport {
    /// An unencrypted connection.
    Plain(TcpStream),
    /// A TLS connection; boxed to keep the enum small.
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for Transport {
    /// Read from the underlying plain or TLS stream.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Transport::Plain(s) => s.read(buf),
            Transport::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Transport {
    /// Write to the underlying plain or TLS stream.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Transport::Plain(s) => s.write(buf),
            Transport::Tls(s) => s.write(buf),
        }
    }

    /// Flush the underlying plain or TLS stream.
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Transport::Plain(s) => s.flush(),
            Transport::Tls(s) => s.flush(),
        }
    }
}

impl Transport {
    /// The raw TCP socket under either variant (for timeouts and shutdown).
    fn tcp(&self) -> &TcpStream {
        match self {
            Transport::Plain(s) => s,
            Transport::Tls(s) => s.get_ref(),
        }
    }
}

/// Open a TCP connection, trying each resolved address in turn with the configured connect timeout; returns the last error if all fail.
fn dial(options: &ConnectOptions) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (options.host.as_str(), options.port)
        .to_socket_addrs()?
        .collect();
    let mut last = io::Error::new(IoKind::NotFound, "no address for host");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, options.connect_timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Build the TLS client configuration: the bundled Mozilla roots (`webpki-roots`, so no OS trust store is needed), the `aws-lc-rs` crypto provider (hybrid `X25519MLKEM768` first), safe default protocol versions and no client certificate.
fn tls_config() -> io::Result<Arc<rustls::ClientConfig>> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Connect and, if requested, complete the TLS handshake, returning the ready [`Transport`].
///
/// The TLS handshake runs under the connect timeout so a certificate problem is
/// reported before registration starts. The write timeout is a fixed 10 s so a
/// stalled server cannot block `close`; the steady-state read timeout is the
/// poll interval so the thread wakes regularly to service requests.
fn open(options: &ConnectOptions) -> io::Result<Transport> {
    let tcp = dial(options)?;
    tcp.set_nodelay(true)?;
    // Writes get a fixed bound so a stalled server cannot hang `close`.
    tcp.set_write_timeout(Some(Duration::from_secs(10)))?;
    if !options.tls {
        tcp.set_read_timeout(Some(options.poll_interval))?;
        return Ok(Transport::Plain(tcp));
    }
    let name = ServerName::try_from(options.host.clone())
        .map_err(|e| io::Error::new(IoKind::InvalidInput, e))?;
    let conn = rustls::ClientConnection::new(tls_config()?, name).map_err(io::Error::other)?;
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    // Finish the handshake under the connect timeout, so a certificate
    // problem is reported before registration starts.
    stream
        .sock
        .set_read_timeout(Some(options.connect_timeout))?;
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    stream.sock.set_read_timeout(Some(options.poll_interval))?;
    Ok(Transport::Tls(Box::new(stream)))
}

/// Write each line followed by CRLF and flush once at the end.
fn write_lines(stream: &mut Transport, lines: &[String]) -> io::Result<()> {
    for line in lines {
        stream.write_all(line.as_bytes())?;
        stream.write_all(b"\r\n")?;
    }
    stream.flush()
}

/// Forward a step's events; `false` when the App has dropped its receiver.
fn forward(events: &Sender<Event>, step: Vec<Event>) -> bool {
    step.into_iter().all(|e| events.send(e).is_ok())
}

/// Thread body: run the session and always finish by sending [`Event::Disconnected`] with the reason, whether it ended cleanly or with an error.
fn run(options: ConnectOptions, requests: &Receiver<Request>, events: &Sender<Event>) {
    let reason = match session(options, requests, events) {
        Ok(reason) => reason,
        Err(e) => e.to_string(),
    };
    let _ = events.send(Event::Disconnected { reason });
}

/// Run one connection to its end; the `Ok` value is the disconnect reason.
fn session(
    options: ConnectOptions,
    requests: &Receiver<Request>,
    events: &Sender<Event>,
) -> io::Result<String> {
    let mut stream = open(&options)?;
    // Move the config (and its password) into the client, which wipes the
    // password once SASL is done; no copy is left behind here.
    let mut client = Client::new(options.client);
    let mut start = client
        .start()
        .map_err(|e| io::Error::new(IoKind::InvalidInput, e))?;
    let start_res = write_lines(&mut stream, &start.send);
    start.zeroize_send();
    start_res?;

    let mut pending: Vec<u8> = Vec::new();
    let mut overlong = false;
    let mut buf = [0u8; 4096];
    loop {
        // App requests first, so a close is never stuck behind a busy read.
        loop {
            match requests.try_recv() {
                Ok(Request::Command(cmd)) => {
                    let quitting = matches!(cmd, Command::Quit(_));
                    let mut step = client.command(cmd);
                    let cmd_res = write_lines(&mut stream, &step.send);
                    step.zeroize_send();
                    cmd_res?;
                    if !forward(events, step.events) {
                        return Ok("closed".to_string());
                    }
                    if quitting {
                        let _ = stream.tcp().shutdown(std::net::Shutdown::Both);
                        return Ok("quit".to_string());
                    }
                }
                Ok(Request::Close) | Err(TryRecvError::Disconnected) => {
                    let step = client.command(Command::Quit(None));
                    let _ = write_lines(&mut stream, &step.send);
                    let _ = stream.tcp().shutdown(std::net::Shutdown::Both);
                    return Ok("closed".to_string());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        let n = match stream.read(&mut buf) {
            Ok(0) => return Ok("connection closed by server".to_string()),
            Ok(n) => n,
            Err(e) if matches!(e.kind(), IoKind::WouldBlock | IoKind::TimedOut) => continue,
            Err(e) if e.kind() == IoKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        #[expect(
            clippy::indexing_slicing,
            reason = "RCA-EXC-2: read returns at most the buffer length, so n is at most buf.len()"
        )]
        let received = &buf[..n];
        for &byte in received {
            if byte == b'\n' {
                if !overlong {
                    let text = String::from_utf8_lossy(&pending);
                    let mut step = client.handle_line(&text);
                    let write_res = write_lines(&mut stream, &step.send);
                    // Scrub outgoing wire lines (e.g. base64 SASL AUTHENTICATE)
                    // immediately after writing to the socket.
                    step.zeroize_send();
                    write_res?;
                    if !forward(events, step.events) {
                        return Ok("closed".to_string());
                    }
                }
                pending.clear();
                overlong = false;
            } else if pending.len() < MAX_RECV_LINE {
                pending.push(byte);
            } else {
                overlong = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Password;
    use std::net::TcpListener;

    fn config(nick: &str) -> Config {
        Config {
            nick: nick.into(),
            user: "ana".into(),
            realname: "Ana".into(),
            channels: Vec::new(),
            sasl: Some(crate::client::Sasl {
                user: "ana".into(),
                password: Password::new("pw".into()),
            }),
        }
    }

    fn local_options(listener: &TcpListener, nick: &str) -> ConnectOptions {
        let port = listener.local_addr().unwrap().port();
        let mut o = ConnectOptions::new("127.0.0.1", port, false, config(nick));
        o.connect_timeout = Duration::from_secs(2);
        o.poll_interval = Duration::from_millis(20);
        o
    }

    #[test]
    fn request_debug_names_only_the_variant() {
        let cmd = Request::Command(Command::Privmsg {
            target: "#vix".into(),
            text: "secret words".into(),
        });
        assert_eq!(format!("{cmd:?}"), "Command");
        assert_eq!(format!("{:?}", Request::Close), "Close");
    }

    #[test]
    fn session_with_unusable_nick_fails_before_writing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let opts = local_options(&listener, "bad nick");
        let (_tx, rx) = mpsc::channel();
        let (events, _events_rx) = mpsc::channel();
        let err = session(opts, &rx, &events).unwrap_err();
        assert_eq!(err.kind(), IoKind::InvalidInput);
    }

    #[test]
    fn session_ends_when_the_app_drops_its_event_receiver() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let opts = local_options(&listener, "ana");
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.write_all(b":srv 001 ana :hi\r\n").unwrap();
            // Hold the socket open until the client hangs up.
            let mut sink = Vec::new();
            let _ = sock.read_to_end(&mut sink);
        });
        let (_tx, rx) = mpsc::channel();
        let (events, events_rx) = mpsc::channel();
        drop(events_rx);
        let reason = session(opts, &rx, &events).unwrap();
        assert_eq!(reason, "closed");
        server.join().unwrap();
    }

    #[test]
    fn session_ends_when_a_command_event_cannot_be_delivered() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let opts = local_options(&listener, "ana");
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut sink = Vec::new();
            let _ = sock.read_to_end(&mut sink);
        });
        let (tx, rx) = mpsc::channel();
        // Refused before registration, so it yields an Error event to deliver.
        tx.send(Request::Command(Command::Privmsg {
            target: "#vix".into(),
            text: "hi".into(),
        }))
        .unwrap();
        let (events, events_rx) = mpsc::channel();
        drop(events_rx);
        let reason = session(opts, &rx, &events).unwrap();
        assert_eq!(reason, "closed");
        server.join().unwrap();
    }

    #[test]
    fn overlong_server_lines_are_dropped_not_parsed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let opts = local_options(&listener, "ana");
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut junk = vec![b'x'; MAX_RECV_LINE + 100];
            junk.extend_from_slice(b"\r\n:srv 001 ana :hi\r\n");
            sock.write_all(&junk).unwrap();
            let mut sink = Vec::new();
            let _ = sock.read_to_end(&mut sink);
        });
        let (tx, rx) = mpsc::channel();
        let (events, events_rx) = mpsc::channel();
        let h = thread::spawn(move || session(opts, &rx, &events));
        // The only event is the welcome that follows the dropped overlong line.
        assert_eq!(
            events_rx.recv().unwrap(),
            Event::Connected { nick: "ana".into() }
        );
        drop(events_rx);
        drop(tx);
        let _ = h.join().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn tls_transport_delegates_io_and_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            // Send non-TLS bytes and close so TLS read/write/flush all exercise their arms.
            let _ = sock.write_all(b"not-tls\r\n");
            let _ = sock.shutdown(std::net::Shutdown::Both);
        });
        let tcp = TcpStream::connect(addr).unwrap();
        let name = ServerName::try_from("example.com".to_string()).unwrap();
        let conn = rustls::ClientConnection::new(tls_config().unwrap(), name).unwrap();
        let mut transport = Transport::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)));
        // The raw socket under the TLS layer is the one we connected.
        assert_eq!(transport.tcp().peer_addr().unwrap(), addr);
        let _ = transport.write(b"PING\r\n");
        let _ = transport.flush();
        let mut buf = [0u8; 16];
        // The server answered in plain text, so the handshake fails: the
        // read is an error, and its bytes never reach the caller as if they
        // had been decrypted.
        let read = transport.read(&mut buf);
        assert!(read.is_err(), "{read:?}");
        assert_eq!(buf, [0u8; 16]);
        server.join().unwrap();
    }
}

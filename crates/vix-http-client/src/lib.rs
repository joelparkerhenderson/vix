//! A minimal HTTP client driven by a `.http`-style buffer, sent with the
//! pure-Rust `ureq` client.
//!
//! The buffer format (a common "REST client" shape):
//!
//! ```text
//! POST https://api.example.com/things
//! Content-Type: application/json
//! Authorization: Bearer TOKEN
//!
//! {"name": "widget"}
//! ```
//!
//! The first non-blank, non-comment line is `METHOD url` (the method is optional
//! and defaults to `GET`); following lines up to a blank line are `Header: value`;
//! everything after the blank line is the request body. Lines starting with `#`
//! or `//` are comments. Parsing is pure and unit-tested; [`send`] performs the
//! (blocking) request and is meant to be called from a background thread.
//!
//! Also parsed (see [`parse_request`]): `@name = value` variable-definition
//! lines before the request line are skipped here (substitution is handled by
//! [`mod@env`]), a trailing `HTTP/x.y` token on the request line is dropped, and
//! `?a=1` / `&b=2` continuation lines extend the URL's query.
//!
//! Submodules: [`mod@env`] (environment files and `{{var}}` substitution), [`aad`]
//! (Azure AD token acquisition) and [`rest`] (the REST-client workbench model).
//! Only `http`/`https` URLs are ever sent, see [`send_response`].
//!
//! Owning spec: `crates/vix-http-client/spec/index.md`.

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

pub mod aad;
pub mod env;
pub mod rest;
mod xpath;

/// A parsed HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// HTTP method (upper-cased; defaults to `GET`).
    pub method: String,
    /// Request URL.
    pub url: String,
    /// `(name, value)` header pairs, in order.
    pub headers: Vec<(String, String)>,
    /// Request body (may be empty).
    pub body: String,
}

/// Parse a `.http`-style buffer into a [`Request`]. Returns `None` if there is no
/// request line with a URL.
///
/// The URL must be absolute (contain `://`); this keeps stray prose from being
/// mistaken for a request. Header lines without a `:` are silently ignored.
///
/// # Examples
///
/// ```
/// let req = vix_http_client::parse_request(
///     "POST https://e.com/x\nAccept: */*\n\n{\"a\":1}\n",
/// ).unwrap();
/// assert_eq!(req.method, "POST");
/// assert_eq!(req.headers, vec![("Accept".to_string(), "*/*".to_string())]);
/// assert_eq!(req.body, "{\"a\":1}");
/// // The method is optional and defaults to GET.
/// assert_eq!(vix_http_client::parse_request("https://e.com").unwrap().method, "GET");
/// ```
#[must_use]
pub fn parse_request(text: &str) -> Option<Request> {
    let mut lines = text.lines().peekable();

    // First meaningful line: `[METHOD] URL`.
    let mut request_line = None;
    for line in lines.by_ref() {
        let t = line.trim();
        // `@name = value` lines define variables; they precede the request
        // line in the `.http` convention and are not part of the request.
        if t.is_empty() || t.starts_with('#') || t.starts_with("//") || t.starts_with('@') {
            continue;
        }
        request_line = Some(t);
        break;
    }
    let request_line = request_line?;
    // An optional trailing `HTTP/1.1` is the protocol version, not part of the URL.
    let request_line = match request_line.rsplit_once(char::is_whitespace) {
        Some((head, tail)) if tail.to_ascii_uppercase().starts_with("HTTP/") => head.trim_end(),
        _ => request_line,
    };
    let mut parts = request_line.split_whitespace();
    let first = parts.next()?;
    // If the first token looks like a URL (it contains "://"), the method was
    // omitted; otherwise it's the method and the next token is the URL. (A
    // leading "/" does NOT count: only absolute URLs are accepted below.)
    let (method, mut url) = if first.contains("://") {
        ("GET".to_string(), first.to_string())
    } else {
        (first.to_ascii_uppercase(), parts.next()?.to_string())
    };
    // Require an absolute URL (with a scheme) so ordinary prose isn't mistaken for
    // a request line.
    if !url.contains("://") {
        return None;
    }

    // A query may continue on following lines that start with `?` or `&`.
    while let Some(next) = lines.peek().map(|l| l.trim()) {
        if next.starts_with('?') || next.starts_with('&') {
            url.push_str(next);
            lines.next();
        } else {
            break;
        }
    }

    // Headers until a blank line.
    let mut headers = Vec::new();
    for line in lines.by_ref() {
        let t = line.trim();
        if t.is_empty() {
            break;
        }
        if t.starts_with('#') || t.starts_with("//") {
            continue;
        }
        if let Some((name, value)) = t.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }

    // Everything remaining is the body, kept verbatim (including `#`/`//`
    // lines, which are comments only before the blank line).
    let body = lines.collect::<Vec<_>>().join("\n");
    Some(Request {
        method,
        url,
        headers,
        body: body.trim_end().to_string(),
    })
}

/// Why [`send`] couldn't complete a request (T673).
#[derive(Debug)]
#[non_exhaustive]
pub enum HttpError {
    /// The URL isn't `http`/`https`; holds the URL.
    UnsupportedScheme(String),
    /// The request couldn't be built (a malformed method, URL or header).
    InvalidRequest(String),
    /// The request got no reply, and it may have reached the server: the
    /// connection broke or was refused after it was made. A failure before
    /// any connection is [`HttpError::NotConnected`] (T807).
    Transport(String),
    /// A connect or read timeout (see [`Timeouts`]) ran out (T848).
    Timeout(String),
    /// No connection was made, so no byte of the request was sent (T807):
    /// the host was not found, the connection was refused or failed, or a
    /// TLS or proxy requirement stopped it.
    NotConnected(String),
    /// The request carries a `Cookie` header over plain `http://` and the
    /// [`PlainCookiePolicy`] does not allow it (T930); nothing was sent.
    PlainHttpCookie(PlainCookieRefusal),
}

/// Whether a `Cookie` header may travel over plain `http://` (T930).
///
/// A cookie is usually a session credential, and plain HTTP shows it to
/// everything on the path. HTTPS is never affected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PlainCookiePolicy {
    /// Refuse every plain-`http://` request that carries a `Cookie` header:
    /// the default, and what [`send_response_with`] and
    /// [`send_response_capped`] use.
    #[default]
    Refuse,
    /// Allow one when the host is explicitly local: `localhost`, an address
    /// in `127.0.0.0/8`, or `::1` (see [`is_loopback_host`]). The user's
    /// explicit opt-in (`[http] allow_local_cookie` in Vix's settings).
    AllowLoopback,
}

/// Why a plain-`http://` request with a `Cookie` header is refused (T930).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlainCookieRefusal {
    /// The opt-in is off ([`PlainCookiePolicy::Refuse`]).
    NotOptedIn,
    /// The opt-in is on, but the host is not loopback; holds the host as the
    /// URL names it (empty when the URL has none).
    NotLoopback(String),
}

impl std::fmt::Display for PlainCookieRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOptedIn => f.write_str(
                "not sent: a Cookie header over plain http:// is off; to send one to this \
                 machine, set allow_local_cookie = true in the [http] settings, or use https://",
            ),
            Self::NotLoopback(host) => write!(
                f,
                "not sent: a Cookie header over plain http:// may go only to this machine \
                 (localhost, 127.0.0.0/8 or ::1), not '{host}'; use https://"
            ),
        }
    }
}

/// Whether `host` (a URL's host, IPv6 in brackets or not) is explicitly
/// local: `localhost` (any case), an IPv4 address in `127.0.0.0/8`, or the
/// IPv6 `::1` (T930). Nothing else counts: not a `*.localhost` or `.local`
/// name, a private (RFC 1918) or link-local address, or an IPv4-mapped
/// loopback, since each of those can reach another machine.
///
/// # Examples
///
/// ```
/// use vix_http_client::is_loopback_host;
/// assert!(is_loopback_host("localhost"));
/// assert!(is_loopback_host("127.0.0.1"));
/// assert!(is_loopback_host("[::1]"));
/// assert!(!is_loopback_host("192.168.1.2"));
/// assert!(!is_loopback_host("localhost.example.com"));
/// ```
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.eq_ignore_ascii_case("localhost")
        || bare
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Why `req` may not be sent under `policy`, or `None` when it may (T930):
/// a request that carries a `Cookie` header (any case) to a plain
/// `http://` URL is refused unless `policy` is
/// [`PlainCookiePolicy::AllowLoopback`] and the URL's host is loopback
/// ([`is_loopback_host`]). A request without a `Cookie` header, or to an
/// `https://` URL, is never refused here.
///
/// # Examples
///
/// ```
/// use vix_http_client::{PlainCookiePolicy, PlainCookieRefusal, parse_request, plain_cookie_refusal};
/// let local = parse_request("GET http://127.0.0.1:8080/\nCookie: s=1\n").unwrap();
/// assert_eq!(plain_cookie_refusal(&local, PlainCookiePolicy::Refuse), Some(PlainCookieRefusal::NotOptedIn));
/// assert_eq!(plain_cookie_refusal(&local, PlainCookiePolicy::AllowLoopback), None);
/// let tls = parse_request("GET https://example.com/\nCookie: s=1\n").unwrap();
/// assert_eq!(plain_cookie_refusal(&tls, PlainCookiePolicy::Refuse), None);
/// ```
#[must_use]
pub fn plain_cookie_refusal(
    req: &Request,
    policy: PlainCookiePolicy,
) -> Option<PlainCookieRefusal> {
    let has_cookie = req
        .headers
        .iter()
        .any(|(name, _)| name.trim().eq_ignore_ascii_case("cookie"));
    let url = req.url.trim_start();
    let plain = url
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    if !has_cookie || !plain {
        return None;
    }
    if policy == PlainCookiePolicy::Refuse {
        return Some(PlainCookieRefusal::NotOptedIn);
    }
    let host = url
        .parse::<ureq::http::Uri>()
        .ok()
        .and_then(|uri| uri.host().map(str::to_owned))
        .unwrap_or_default();
    if is_loopback_host(&host) {
        None
    } else {
        Some(PlainCookieRefusal::NotLoopback(host))
    }
}

impl HttpError {
    /// Whether the request certainly never reached the server (T807): it was
    /// refused before sending ([`HttpError::UnsupportedScheme`],
    /// [`HttpError::InvalidRequest`]), no connection was made
    /// ([`HttpError::NotConnected`]), or the connect timeout ran out
    /// (resolving the host or opening the connection).
    ///
    /// `false` means the server may have received the request, so a write
    /// may have been applied: a [`HttpError::Transport`] failure, or a
    /// timeout after the connection was made. The answer errs that way: a
    /// failure that cannot be placed counts as possibly sent.
    #[must_use]
    pub fn not_sent(&self) -> bool {
        match self {
            Self::UnsupportedScheme(_)
            | Self::InvalidRequest(_)
            | Self::NotConnected(_)
            | Self::PlainHttpCookie(_) => true,
            Self::Timeout(stage) => {
                *stage == ureq::Timeout::Resolve.to_string()
                    || *stage == ureq::Timeout::Connect.to_string()
            }
            Self::Transport(_) => false,
        }
    }
}

/// Whether `e` happened before any connection was made (T807), so nothing
/// of the request was written. Anything else may have reached the server.
fn never_connected(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::BadUri(_)
        | ureq::Error::Http(_)
        | ureq::Error::InvalidProxyUrl
        | ureq::Error::RequireHttpsOnly(_)
        | ureq::Error::TlsRequired
        | ureq::Error::ConnectProxyFailed(_) => true,
        ureq::Error::Io(io) => matches!(
            io.kind(),
            std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::AddrNotAvailable
                | std::io::ErrorKind::NetworkUnreachable
                | std::io::ErrorKind::HostUnreachable
        ),
        _ => false,
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedScheme(url) => {
                write!(f, "unsupported URL scheme (only http/https): {url}")
            }
            Self::InvalidRequest(why) | Self::Transport(why) | Self::NotConnected(why) => {
                f.write_str(why)
            }
            Self::Timeout(why) => write!(f, "timed out: {why}"),
            Self::PlainHttpCookie(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for HttpError {}

/// How long to connect, and then to wait for each stage of the reply (T848).
///
/// [`send_response`] uses [`Timeouts::DEFAULT`]; a request block overrides
/// either with `# @timeout` / `# @connection-timeout` lines (see
/// [`rest::timeouts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Timeouts {
    /// Resolving the host and opening the connection (TCP and TLS).
    pub connect: std::time::Duration,
    /// The longest the server may stay silent: each wait to send to it or
    /// to read from it (the response headers, then every piece of the
    /// body) restarts this clock, so a long download that keeps flowing is
    /// not cut off, but a server that accepts and never answers is.
    pub read: std::time::Duration,
}

/// The default connect timeout: 10 seconds.
pub const DEFAULT_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// The default read timeout: 60 seconds.
pub const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl Timeouts {
    /// [`DEFAULT_CONNECT_TIMEOUT`] and [`DEFAULT_READ_TIMEOUT`].
    pub const DEFAULT: Self = Self {
        connect: DEFAULT_CONNECT_TIMEOUT,
        read: DEFAULT_READ_TIMEOUT,
    };

    /// Timeouts of `connect` and `read`.
    #[must_use]
    pub const fn new(connect: std::time::Duration, read: std::time::Duration) -> Self {
        Self { connect, read }
    }
}

impl Default for Timeouts {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A received HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Status code.
    pub status: u16,
    /// Reason phrase (may be empty).
    pub reason: String,
    /// Protocol version, e.g. `HTTP/1.1`.
    pub version: String,
    /// `(name, value)` header pairs, in order.
    pub headers: Vec<(String, String)>,
    /// Body as text.
    pub body: String,
}

impl Response {
    /// The response as readable text: a status line, headers, a blank line,
    /// then the body.
    #[must_use]
    pub fn format(&self) -> String {
        use std::fmt::Write as _;
        let mut out = format!("{} {} {}\n", self.version, self.status, self.reason);
        for (name, value) in &self.headers {
            let _ = writeln!(out, "{name}: {value}");
        }
        out.push('\n');
        out.push_str(&self.body);
        out
    }
}

/// Perform `req` (blocking) and format the response as text: a status line, the
/// response headers, a blank line, then the body. On a transport error, returns
/// `Err` with the message; on an HTTP error status (4xx/5xx), returns the
/// formatted error response as `Ok` (it is still a real response to show).
///
/// Call from a background thread — this blocks on network I/O.
///
/// # Errors
/// See [`send_response`].
pub fn send(req: &Request) -> Result<String, HttpError> {
    send_response(req).map(|r| r.format())
}

/// Perform `req` (blocking) with [`Timeouts::DEFAULT`] and return the
/// structured [`Response`].
///
/// # Errors
/// See [`send_response_with`].
pub fn send_response(req: &Request) -> Result<Response, HttpError> {
    send_response_with(req, Timeouts::DEFAULT)
}

/// Perform `req` (blocking) with `timeouts` and return the structured
/// [`Response`].
///
/// # Errors
/// [`HttpError::UnsupportedScheme`] for a non-`http(s)` URL,
/// [`HttpError::InvalidRequest`] when the request can't be built, and
/// [`HttpError::Transport`] when it can't be completed (DNS, connection, TLS),
/// and [`HttpError::Timeout`] when a timeout runs out. An HTTP error
/// *status* is not an error here: the error response is returned as `Ok`.
pub fn send_response_with(req: &Request, timeouts: Timeouts) -> Result<Response, HttpError> {
    send_response_with_policy(req, timeouts, PlainCookiePolicy::Refuse)
}

/// Perform `req` (blocking) like [`send_response_with`], with `policy`
/// deciding whether a `Cookie` header may go over plain `http://` (T930).
///
/// # Errors
/// As [`send_response_with`], and [`HttpError::PlainHttpCookie`] when
/// [`plain_cookie_refusal`] refuses the request; then nothing is sent.
pub fn send_response_with_policy(
    req: &Request,
    timeouts: Timeouts,
    policy: PlainCookiePolicy,
) -> Result<Response, HttpError> {
    run_request(req, timeouts, policy).map(read_response)
}

/// Send `req` and wait for the response head; the body is still unread.
fn run_request(
    req: &Request,
    timeouts: Timeouts,
    policy: PlainCookiePolicy,
) -> Result<ureq::http::Response<ureq::Body>, HttpError> {
    // A cookie over plain HTTP only with the opt-in, and only to this
    // machine (T930): refused here, before any connection is made.
    if let Some(why) = plain_cookie_refusal(req, policy) {
        return Err(HttpError::PlainHttpCookie(why));
    }
    // Only http(s) may be requested. A `.http` buffer can be an opened file, so
    // restricting the scheme keeps a crafted request from reaching other URL
    // handlers (e.g. `file://`); ureq itself doesn't implement such schemes, but
    // rejecting them explicitly is defense-in-depth and a clear error.
    if !scheme_is_http(&req.url) {
        return Err(HttpError::UnsupportedScheme(req.url.clone()));
    }
    // An HTTP error *status* carries a response worth showing, so it must not
    // surface as an `Err`.
    // Callers run this on a background thread so a slow server never blocks
    // the UI, but ureq itself would wait forever (T848): the lookup and the
    // connection get `timeouts.connect`, and every transport read and write
    // after that gets `timeouts.read` (an inactivity bound, not a total).
    // Avoid leaking custom secret headers (Cookie, X-API-Key, etc.) across
    // cross-origin redirects; ureq strips `Authorization` automatically, but
    // custom credential headers would otherwise be forwarded to the redirect
    // target.
    let has_custom_secret_header = req.headers.iter().any(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "cookie" | "x-api-key" | "api-key" | "x-auth-token" | "proxy-authorization"
        )
    });
    let mut cfg = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_resolve(Some(timeouts.connect))
        .timeout_connect(Some(timeouts.connect))
        .timeout_per_read(Some(timeouts.read))
        .timeout_per_write(Some(timeouts.read))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                // `aws-lc-rs`, which offers the hybrid `X25519MLKEM768` first
                // (spec/post-quantum-cryptography/vix.md).
                .unversioned_rustls_crypto_provider(std::sync::Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        );
    if has_custom_secret_header {
        cfg = cfg.max_redirects(0);
    }
    let agent: ureq::Agent = cfg.build().into();
    let mut builder = ureq::http::Request::builder()
        .method(req.method.as_str())
        .uri(&req.url);
    for (name, value) in &req.headers {
        builder = builder.header(name, value);
    }
    let request = builder
        .body(req.body.clone())
        .map_err(|e| HttpError::InvalidRequest(e.to_string()))?;
    match agent.run(request) {
        Ok(resp) => Ok(resp),
        Err(ureq::Error::Timeout(stage)) => Err(HttpError::Timeout(stage.to_string())),
        Err(e) if never_connected(&e) => Err(HttpError::NotConnected(e.to_string())),
        Err(e) => Err(HttpError::Transport(e.to_string())),
    }
}

/// How much of a response body [`send_response_capped`] read (T814).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BodyState {
    /// The whole body arrived and is UTF-8 text.
    Complete,
    /// The body is longer than the cap. Reading stopped one byte past
    /// `limit` and nothing of it is kept: the response's `body` is empty.
    TooLarge {
        /// The cap that was exceeded, in bytes.
        limit: u64,
    },
    /// The stream failed or ended before the body was complete (a dropped
    /// connection, a body shorter than its `Content-Length`, a broken chunk).
    /// The response's `body` holds what arrived, as lossy UTF-8.
    Interrupted {
        /// Bytes received before the failure.
        received: u64,
    },
    /// The whole body arrived but is not UTF-8; the response's `body` is a
    /// lossy conversion (invalid sequences become U+FFFD).
    NotUtf8,
}

/// A response read under a size cap, with how much of its body arrived (T814).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CappedResponse {
    /// Status, headers and the body text (see [`BodyState`] for what it holds).
    pub response: Response,
    /// Whether the body is whole.
    pub state: BodyState,
}

/// Perform `req` (blocking) like [`send_response_with`], but read at most
/// `max_body` bytes of the body and say how the read ended, instead of
/// folding a failure into the body text (T814).
///
/// [`send_response_with`] reads through `ureq`'s convenience reader, which
/// stops at 10 MiB and puts `<failed to read body: …>` in the body; a caller
/// that parses the body (the FHIR client) needs to know the body is not whole.
///
/// # Errors
/// As [`send_response_with`]: no reply at all is an `Err`; a reply whose body
/// is too large, cut short or not UTF-8 is an `Ok` with that [`BodyState`].
pub fn send_response_capped(
    req: &Request,
    timeouts: Timeouts,
    max_body: u64,
) -> Result<CappedResponse, HttpError> {
    let resp = run_request(req, timeouts, PlainCookiePolicy::Refuse)?;
    Ok(read_capped(resp, max_body))
}

/// Read `resp`'s body up to `max_body` bytes into a [`CappedResponse`].
fn read_capped(resp: ureq::http::Response<ureq::Body>, max_body: u64) -> CappedResponse {
    use std::io::Read as _;
    let (status, reason, version, headers) = head_of(&resp);
    let reader = resp.into_body().into_with_config().limit(u64::MAX).reader();
    let mut bytes = Vec::new();
    let read = reader
        .take(max_body.saturating_add(1))
        .read_to_end(&mut bytes);
    let received = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let (body, state) = if received > max_body {
        (String::new(), BodyState::TooLarge { limit: max_body })
    } else if read.is_err() {
        (
            String::from_utf8_lossy(&bytes).into_owned(),
            BodyState::Interrupted { received },
        )
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => (text, BodyState::Complete),
            Err(e) => (
                String::from_utf8_lossy(e.as_bytes()).into_owned(),
                BodyState::NotUtf8,
            ),
        }
    };
    CappedResponse {
        response: Response {
            status,
            reason,
            version,
            headers,
            body,
        },
        state,
    }
}

/// Whether `url` begins with a permitted (`http`/`https`) scheme, case-insensitively.
fn scheme_is_http(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Read a `ureq` response into a [`Response`]. Consumes `resp` to read its body.
fn read_response(resp: ureq::http::Response<ureq::Body>) -> Response {
    let (status, reason, version, headers) = head_of(&resp);
    let body = match resp.into_body().read_to_string() {
        Ok(body) => body,
        // A body read failure (bad encoding, truncated stream) still yields the
        // status and headers; the failure is shown in place of the body.
        Err(e) => format!("<failed to read body: {e}>"),
    };
    Response {
        status,
        reason,
        version,
        headers,
        body,
    }
}

/// Status code, reason phrase, protocol version and headers of `resp`.
fn head_of(
    resp: &ureq::http::Response<ureq::Body>,
) -> (u16, String, String, Vec<(String, String)>) {
    let status = resp.status();
    // `Debug` of `http::Version` renders as `HTTP/1.1`, the status-line form.
    let version = format!("{:?}", resp.version());
    let headers = resp
        .headers()
        .iter()
        // Header values that are not valid UTF-8 text are dropped rather than
        // lossily converted.
        .filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_string())))
        .collect();
    (
        status.as_u16(),
        status.canonical_reason().unwrap_or("").to_string(),
        version,
        headers,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_method_url_headers_and_body() {
        let text = "POST https://e.com/x\nContent-Type: application/json\n\n{\"a\":1}\n";
        let req = parse_request(text).unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.url, "https://e.com/x");
        assert_eq!(
            req.headers,
            vec![("Content-Type".to_string(), "application/json".to_string())]
        );
        assert_eq!(req.body, "{\"a\":1}");
    }

    #[test]
    fn method_defaults_to_get_and_skips_comments() {
        let req = parse_request("# fetch it\nhttps://e.com/y\n").unwrap();
        assert_eq!(req.method, "GET");
        assert_eq!(req.url, "https://e.com/y");
        assert_eq!(
            req.headers,
            [] as [(std::string::String, std::string::String); 0]
        );
        assert_eq!(req.body, "");
    }

    #[test]
    fn empty_or_urlless_input_is_none() {
        assert!(parse_request("").is_none());
        assert!(parse_request("# only a comment\n").is_none());
        assert!(parse_request("GET\n").is_none());
    }

    #[test]
    fn strips_the_http_version_and_joins_query_continuations() {
        let req =
            parse_request("@x = 1\nGET https://e.com/s HTTP/1.1\n  ?a=1\n  &b=2\nAccept: */*\n")
                .unwrap();
        assert_eq!(req.method, "GET");
        assert_eq!(req.url, "https://e.com/s?a=1&b=2");
        assert_eq!(req.headers.len(), 1);
    }

    #[test]
    fn formats_a_response_as_status_headers_body() {
        let r = Response {
            status: 404,
            reason: "Not Found".into(),
            version: "HTTP/1.1".into(),
            headers: vec![("A".into(), "b".into())],
            body: "nope".into(),
        };
        assert_eq!(r.format(), "HTTP/1.1 404 Not Found\nA: b\n\nnope");
    }

    #[test]
    fn parses_put_with_header_and_body() {
        let req = parse_request("PUT https://e.com/z\nX-Key: 9\n\nhello").unwrap();
        assert_eq!(req.method, "PUT");
        assert_eq!(req.url, "https://e.com/z");
        assert_eq!(req.headers, vec![("X-Key".to_string(), "9".to_string())]);
        assert_eq!(req.body, "hello");
    }

    #[test]
    fn only_http_schemes_are_permitted() {
        assert!(scheme_is_http("http://e.com/x"));
        assert!(scheme_is_http("HTTPS://E.com/x"));
        assert!(!scheme_is_http("file:///etc/passwd"));
        assert!(!scheme_is_http("gopher://x/"));
        assert!(!scheme_is_http("ftp://x/"));
        // `send` refuses a non-http request without performing any I/O.
        let req = parse_request("GET file:///etc/passwd\n").unwrap();
        assert!(send(&req).is_err());
    }

    // ---- property-based ("fuzz") tests ------------------------------------

    use proptest::prelude::*;

    proptest! {
        // Parsing an arbitrary buffer never panics; any request it yields keeps
        // the "url has a scheme" invariant `send` relies on.
        #[test]
        fn parse_request_never_panics(text in ".*") {
            if let Some(req) = parse_request(&text) {
                prop_assert!(req.url.contains("://"), "url without scheme: {:?}", req.url);
            }
        }

        // A parsed request whose URL is not http(s) is always refused by `send`
        // (this runs no real I/O because the guard rejects before the request).
        #[test]
        fn non_http_urls_are_refused(scheme in "[a-z]{2,6}", rest in "[a-z0-9./]{1,10}") {
            let url = format!("{scheme}://{rest}");
            let req = Request {
                method: "GET".into(),
                url: url.clone(),
                headers: vec![],
                body: String::new(),
            };
            if !scheme_is_http(&url) {
                prop_assert!(
                    matches!(send(&req), Err(HttpError::UnsupportedScheme(_))),
                    "non-http not refused: {url}"
                );
            }
        }
    }
}

#[cfg(test)]
mod net_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serve `reply` (raw bytes) to the first connection on a local port, then
    /// hang up. Returns the URL and the thread to join (it yields the request).
    fn serve(reply: &'static [u8]) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/path", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buf = [0u8; 1024];
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = sock.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
            }
            sock.write_all(reply).unwrap();
            String::from_utf8_lossy(&seen).into_owned()
        });
        (url, handle)
    }

    fn get(url: &str) -> Request {
        Request {
            method: "GET".into(),
            url: url.into(),
            headers: vec![("X-Test".into(), "yes".into())],
            body: String::new(),
        }
    }

    #[test]
    fn a_local_server_reply_becomes_a_structured_response() {
        let (url, server) = serve(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        );
        let resp = send_response(&get(&url)).unwrap();
        let seen = server.join().unwrap();
        assert!(seen.starts_with("GET /path HTTP/1.1"), "{seen}");
        assert!(seen.to_ascii_lowercase().contains("x-test: yes"));
        assert_eq!(resp.status, 200);
        assert_eq!(resp.reason, "OK");
        assert_eq!(resp.version, "HTTP/1.1");
        assert_eq!(resp.body, "hello");
        assert!(
            resp.headers
                .iter()
                .any(|(n, v)| n == "content-type" && v == "text/plain")
        );
    }

    #[test]
    fn an_error_status_is_a_response_not_an_error() {
        let (url, server) =
            serve(b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope");
        let text = send(&get(&url)).unwrap();
        server.join().unwrap();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\n"), "{text}");
        assert!(text.ends_with("\n\nnope"));
    }

    #[test]
    fn a_truncated_body_is_shown_in_place_of_the_body() {
        // Promises 100 bytes, delivers 3, then hangs up.
        let (url, server) =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nabc");
        let resp = send_response(&get(&url)).unwrap();
        server.join().unwrap();
        assert_eq!(resp.status, 200);
        assert!(
            resp.body.starts_with("<failed to read body"),
            "{}",
            resp.body
        );
    }

    #[test]
    fn a_refused_connection_was_never_sent() {
        // Port 1: privileged, so no test can listen there (a port freed by
        // a dropped listener can be taken by a parallel test's server).
        let err = send_response(&get("http://127.0.0.1:1/")).unwrap_err();
        assert!(matches!(err, HttpError::NotConnected(_)), "{err}");
        assert!(err.not_sent(), "T807: refused means nothing was sent");
        assert_ne!(err.to_string(), "");
    }

    /// T807: a server that takes the request and drops the connection
    /// without answering may have acted on it, so the request counts as sent.
    #[test]
    fn a_dropped_connection_after_sending_may_have_been_received() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0_u8; 4096];
            let _ = std::io::Read::read(&mut stream, &mut buf);
        });
        let err = send_response(&get(&url)).unwrap_err();
        server.join().unwrap();
        assert!(!err.not_sent(), "{err:?}");
    }

    #[test]
    fn which_failures_count_as_never_sent() {
        assert!(HttpError::UnsupportedScheme("file:///".into()).not_sent());
        assert!(HttpError::InvalidRequest("bad".into()).not_sent());
        assert!(HttpError::NotConnected("refused".into()).not_sent());
        assert!(HttpError::Timeout(ureq::Timeout::Connect.to_string()).not_sent());
        assert!(HttpError::Timeout(ureq::Timeout::Resolve.to_string()).not_sent());
        assert!(!HttpError::Timeout(ureq::Timeout::RecvResponse.to_string()).not_sent());
        assert!(!HttpError::Timeout(ureq::Timeout::PerRead.to_string()).not_sent());
        assert!(!HttpError::Transport("reset".into()).not_sent());
        assert_eq!(HttpError::NotConnected("why".into()).to_string(), "why");
        assert!(!never_connected(&ureq::Error::Io(std::io::Error::from(
            std::io::ErrorKind::ConnectionReset
        ))));
        assert!(never_connected(&ureq::Error::HostNotFound));
    }

    #[test]
    fn unbuildable_requests_and_foreign_schemes_are_rejected_up_front() {
        let mut bad = get("http://127.0.0.1:1/");
        bad.method = "NOT A METHOD".into();
        bad.headers.push(("X-Api-Key".into(), "secret".into()));
        let err = send_response(&bad).unwrap_err();
        assert!(matches!(err, HttpError::InvalidRequest(_)), "{err}");
        let file = get("file:///etc/passwd");
        let err = send_response(&file).unwrap_err();
        assert!(matches!(err, HttpError::UnsupportedScheme(_)));
        assert!(err.to_string().contains("file:///etc/passwd"));
    }

    #[test]
    fn header_lines_without_a_colon_and_comment_lines_are_ignored() {
        let req = parse_request(
            "GET https://e.com/x\n# comment\n// another\nno colon here\nAccept: */*\n\nbody",
        )
        .unwrap();
        assert_eq!(req.headers, vec![("Accept".to_string(), "*/*".to_string())]);
        assert_eq!(req.body, "body");
    }
}

#[cfg(test)]
mod plain_cookie_tests {
    use super::*;

    fn req(url: &str, headers: &[(&str, &str)]) -> Request {
        Request {
            method: "GET".into(),
            url: url.into(),
            headers: headers
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            body: String::new(),
        }
    }

    #[test]
    fn loopback_hosts_are_localhost_127_slash_8_and_ipv6_one() {
        for host in [
            "localhost",
            "LocalHost",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::1",
        ] {
            assert!(is_loopback_host(host), "{host}");
        }
        for host in [
            "",
            "localhost.",
            "app.localhost",
            "printer.local",
            "localhost.example.com",
            "10.0.0.1",
            "192.168.1.2",
            "169.254.1.1",
            "0.0.0.0",
            "[::]",
            "[::ffff:127.0.0.1]",
            "[fe80::1]",
            "example.com",
            "127.1",
        ] {
            assert!(!is_loopback_host(host), "{host}");
        }
    }

    #[test]
    fn a_plain_http_cookie_needs_the_opt_in() {
        let r = req("http://127.0.0.1:8080/x", &[("Cookie", "s=1")]);
        assert_eq!(
            plain_cookie_refusal(&r, PlainCookiePolicy::Refuse),
            Some(PlainCookieRefusal::NotOptedIn)
        );
        assert_eq!(
            plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
            None
        );
        assert_eq!(PlainCookiePolicy::default(), PlainCookiePolicy::Refuse);
    }

    #[test]
    fn the_opt_in_covers_loopback_hosts_only() {
        for url in [
            "http://localhost:3000/",
            "HTTP://[::1]:8080/",
            "http://user@127.0.0.2/",
        ] {
            let r = req(url, &[("cookie", "s=1")]);
            assert_eq!(
                plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
                None,
                "{url}"
            );
        }
        for (url, host) in [
            ("http://192.168.1.2/", "192.168.1.2"),
            ("http://app.localhost/", "app.localhost"),
            ("http://example.com/", "example.com"),
            ("http://localhost@example.com/", "example.com"),
        ] {
            let r = req(url, &[("COOKIE", "s=1")]);
            assert_eq!(
                plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
                Some(PlainCookieRefusal::NotLoopback(host.to_owned())),
                "{url}"
            );
        }
    }

    #[test]
    fn https_and_cookieless_requests_are_never_refused() {
        let tls = req("https://example.com/", &[("Cookie", "s=1")]);
        assert_eq!(plain_cookie_refusal(&tls, PlainCookiePolicy::Refuse), None);
        let plain = req("http://example.com/", &[("Authorization", "Bearer x")]);
        assert_eq!(
            plain_cookie_refusal(&plain, PlainCookiePolicy::Refuse),
            None
        );
        // A header that merely contains the word is not a cookie.
        let other = req(
            "http://example.com/",
            &[("Set-Cookie", "s=1"), ("X-Cookie-Note", "1")],
        );
        assert_eq!(
            plain_cookie_refusal(&other, PlainCookiePolicy::Refuse),
            None
        );
    }

    #[test]
    fn a_refused_request_is_an_error_that_was_not_sent() {
        let r = req("http://example.com/", &[("Cookie", "s=1")]);
        let err =
            send_response_with_policy(&r, Timeouts::DEFAULT, PlainCookiePolicy::AllowLoopback)
                .expect_err("refused before connecting");
        assert!(matches!(
            err,
            HttpError::PlainHttpCookie(PlainCookieRefusal::NotLoopback(_))
        ));
        assert!(err.not_sent());
        assert!(err.to_string().contains("only to this machine"), "{err}");
        let err = send_response(&r).expect_err("refused without the opt-in");
        assert!(matches!(
            err,
            HttpError::PlainHttpCookie(PlainCookieRefusal::NotOptedIn)
        ));
        assert!(err.to_string().contains("allow_local_cookie"), "{err}");
    }
}

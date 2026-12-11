# HTTP / REST Client

A minimal HTTP client driven by a `.http`-style buffer. Editor action
`tools.http_send`.

Write a request in a `.http`-style buffer -- `METHOD url`, optional `Header: value` lines, a blank line, then the body (method defaults to GET; `#` and `//` are comments; an absolute URL is required) -- and send it. The response (status, headers, body) opens in a new tab.

From **Tools -> Send HTTP Request** or the command palette. Pure parser `crate::http_client::parse_request`; blocking `send` via `ureq` on a background thread; `App::http_send` / `poll_http`.

### REST Client layer (`rest` module)

Several requests per buffer, separated by `###` lines; the action sends the one containing the cursor (the nearest block above when the cursor is on a separator, the first block when it precedes all of them). `@name = value` lines define file variables; `{{name}}`, `{{$guid}}`, `{{$timestamp}}`, `{{$datetime iso8601|rfc1123}}`, `{{$randomInt a b}}`, `{{$processEnv N}}`, `{{$dotenv N}}` and `{{req.response.body.$.path}}` / `.headers.X` are expanded before parsing (`expand`, depth-limited to catch cycles). A `# @name` line makes the response available to later requests; `send_response` returns the structured `Response`, and `send` is its formatted text. Also: `HTTP/x` suffix ignored, `?`/`&` query continuation lines, `< file` bodies confined to the `.http` file's folder (a crafted file must not be able to send an arbitrary local file), Basic-auth shorthand, and `to_curl` export (`tools.http_copy_curl`).

#### Environments (`env` module)

`<workspace>/.vix/http-env.json` is an object of named environments plus an optional `$shared` section; each section maps variable names to scalar values. Variables resolve **environment > the `.http` file's own `@name` > `$shared`** (`Environments::variables` orders them so the last definition wins, matching `Context::vars`). The chosen environment is remembered per workspace in `.vix/http-env.active` (plain name; `read_active` / `write_active`), set from **Tools -> HTTP Environment...** (`tools.http_environment`, a chooser whose first row clears it). A malformed environments file stops the send with a message instead of sending with the wrong values. Secrets: do not write them into the file; use `{{$processEnv NAME}}` as a value, and gitignore both `.vix/` files.

#### System variables added

- `{{$localDatetime iso8601|rfc1123 [n unit]}}`: like `$datetime` in the local zone's offset (`Context::local_offset_min`, filled by the app from the system zone).
- `{{$aadToken [resource] [tenantid:ID]}}`: runs `az account get-access-token --resource R [--tenant T] --query accessToken --output tsv` as an argv array (never a shell; arguments are limited to `[A-Za-z0-9-._:/@]` and may not start with `-`). The token stays in memory: no cache, no log, no disk, and errors carry nothing the CLI printed. A missing `az` is `VarError::AzureCliMissing`, shown as a translated install hint. `az` is stopped after 60 seconds and at most 64 KiB of its output is read (past that the pipe is closed); either is a failure to get a token (T1003, T1004).
- XML chaining: `{{name.response.body.//xpath}}` (any body path starting with `/`) evaluates an XPath subset with `roxmltree` (MIT OR Apache-2.0; DTDs are refused, so no entity expansion): absolute `/` and `//` steps, name tests on the local name, `*`, `.`, `text()`, `@attr`, and the predicates `[n]`, `[@a]`, `[@a='v']`. The result is the first match's text.

Not yet: `$aadToken` blocks the UI thread for the CLI call (about a second; see the [inventory of blocking work](../../../spec/test/index.md#blocking-work-on-the-input-thread-t922)); there is no `$aadV2Token`, token caching, or full XPath (functions, axes, unions).

## Redirects and credential headers

`send_response_with` follows redirects as `ureq` does by default, and
`ureq` drops `Authorization` when a redirect leaves the origin. A request
that carries any other credential header -- `Cookie`, `X-API-Key`,
`Api-Key`, `X-Auth-Token` or `Proxy-Authorization` (any case) -- is sent
with redirects turned off (`max_redirects(0)`), so the header can never be
forwarded to a redirect target; the 3xx response itself is returned and shown.
An `< file` body is canonicalized (symbolic links resolved) and must still lie
inside the `.http` file's folder (`BodyFileError::Outside` otherwise).

## Cookies over plain HTTP (T930)

Rule (maintainer, 2026-12-02): the local-HTTP cookie is an explicit opt-in,
allowed only when the target is explicitly local. A `Cookie` header is
usually a session credential, and plain `http://` shows it to everything on
the path, so:

| Request | `[http] allow_local_cookie = false` (default) | `allow_local_cookie = true` |
| --- | --- | --- |
| `https://`, with or without `Cookie` | sent | sent |
| `http://`, no `Cookie` header | sent | sent |
| `http://` + `Cookie`, loopback host | **refused** | sent |
| `http://` + `Cookie`, any other host | **refused** | **refused** |

"Loopback" (`is_loopback_host`) is exactly `localhost` (any case), an IPv4
address in `127.0.0.0/8`, or `::1` (bracketed or not). Decision: nothing
else counts, not `*.localhost` or `.local` names, private (RFC 1918) or
link-local addresses, `0.0.0.0` or an IPv4-mapped `::ffff:127.0.0.1`: each
can reach another machine or depends on a resolver. The header name matches
`Cookie` in any case (not `Set-Cookie` or a header that merely contains the
word); the scheme matches `http://` in any case.

`plain_cookie_refusal(req, policy)` decides; `PlainCookiePolicy` is
`Refuse` (the default) or `AllowLoopback`; a refusal is
`PlainCookieRefusal::NotOptedIn` or `NotLoopback(host)`. Every send path
checks it before any connection: `send_response_with`, `send_response`,
`send` and `send_response_capped` (the FHIR client) use `Refuse`;
`send_response_with_policy(req, timeouts, policy)` takes the caller's
policy. A refused request is `HttpError::PlainHttpCookie`, and `not_sent()`
is `true`.

The opt-in is one setting, `[http] allow_local_cookie` (off by default;
`vix_settings::HttpSettings`); a per-request marker was not added, so the
choice is the user's, never a `.http` file's. `tools.http_send` checks the
masked preview (before the secret-variable question, so a refused request
reads no secret) and again the expanded request (a variable may fill in the
URL or the header), and shows `msg.http_cookie_not_opted_in` (how to opt in)
or `msg.http_cookie_not_local` (the host, and to use `https://`), all 15
locales, with `status.http_cookie_refused` on the status line. A settings
bundle cannot turn the opt-in on: `[http]` is held back like `[hl7]`
([settings bundle](../../vix-settings-bundle/spec/index.md)). **Copy as curl**
still copies, since it sends nothing.

Tests: `plain_cookie_tests` in `crates/vix-http-client/src/lib.rs` (hosts,
policies, cases), `crates/vix-http-client/tests/plain_cookie.rs` against a loopback socket (refused with no
connection made, sent with the opt-in, another host refused before
connecting), `tui/src/app/tests_r3_http.rs` (the App's messages, the order
before the secret question, a variable-filled URL), `vix-settings`
`http_settings_tests` and `vix-settings-bundle`'s held-back test.

## Timeouts (T848)

`ureq` sets no timeouts by default, so a server that accepted the
connection and never answered used to keep a send waiting forever. Every
request now has two bounds (`Timeouts`, `#[non_exhaustive]`, built with
`Timeouts::new` or `Timeouts::DEFAULT`):

| Timeout | Default | Covers |
| --- | --- | --- |
| `connect` | `DEFAULT_CONNECT_TIMEOUT` = 10 s | resolving the host and opening the connection, TLS included |
| `read` | `DEFAULT_READ_TIMEOUT` = 60 s | how long the server may stay silent: each transport read or write (request, response headers, every piece of the body) restarts it, so a download that keeps flowing is not cut off |

`send_response` (and `send`) use the defaults; `send_response_with(req,
timeouts)` takes explicit ones. A timeout that runs out is
`HttpError::Timeout(stage)`. A failure before any connection was made (host
not found, connection refused, a TLS or proxy requirement) is
`HttpError::NotConnected`; `Transport` is kept for failures after it, when
the server may have received the request. `HttpError::not_sent()` (T807)
says whether the request certainly never reached the server: refused up
front, `NotConnected`, or a resolve/connect timeout; anything it cannot
place counts as possibly sent, so a caller that writes never mistakes an
unknown outcome for a refusal. Per request, `rest::timeouts(block)` reads
`# @timeout N` (read) and `# @connection-timeout N` comment lines, the
JetBrains HTTP client's spelling: `N` is a positive whole number of seconds,
or of `ms`, `s` or `m` after it (`500 ms`, `2m`); `//` comments work,
and the last line of each kind wins. A malformed value is
`rest::BadTimeout` and stops the send with `msg.http_error`. The FHIR
client (`vix-fhir`) goes through `send_response_capped` (below) with the
default timeouts.

## Reading a body under a cap (T814)

`send_response` reads the body with `ureq`'s convenience reader, which stops
at 10 MiB and, like any body read failure, puts `<failed to read body: …>`
in the body text: right for showing a reply to a person, wrong for a caller
that parses the body. `send_response_capped(req, timeouts, max_body)` sends
the same request and returns `CappedResponse { response, state }` (both
`#[non_exhaustive]`), where `state: BodyState` is:

| State | Body text | When |
| ----- | --------- | ---- |
| `Complete` | the body | the whole body arrived and is UTF-8 |
| `TooLarge { limit }` | empty: nothing past the cap is kept | the body is longer than `max_body` (reading stops one byte past it) |
| `Interrupted { received }` | what arrived, lossy UTF-8 | the stream failed or ended before the body was complete (a dropped connection, a body shorter than its `Content-Length`) |
| `NotUtf8` | a lossy conversion (U+FFFD) | the whole body arrived but is not UTF-8 |

No reply at all is still an `HttpError`. Tests:
`crates/vix-http-client/tests/capped.rs` against a loopback socket.

## Secret variables wait for a masked preview (T848)

A `.http` file from a cloned repository chooses its own URL, so without a
check it could put `{{$processEnv NAME}}`, `{{$dotenv NAME}}` or
`{{$aadToken}}` values (directly, or through a file or environment
variable) into a request to a host of its choosing. Those three are
`rest::SECRET_VARIABLES`. `rest::expand_masked(text, ctx)` expands a block
without reading any of them: each becomes `rest::MASK` and is listed once,
in first-use order, as written (`$processEnv TOKEN`), in `Masked::secrets`;
no environment variable or `.env` file is read and `az` is not run.

`tools.http_send` (`App::http_send`) expands the block masked first. When
it uses no secret variable it is sent as before. Otherwise a confirmation
(`ConfirmKind::HttpSendSecrets`) shows the masked request line (method and
URL) and the secret variables it fills, with the values hidden:
`confirm.http_secrets_untrusted` in a workspace that is not trusted (no
T132 trust decision, or a remote workspace not trusted under T714),
`confirm.http_secrets` in a trusted one. `y` expands it for real and
sends it; `n`/Esc sends nothing (`status.http_send_cancelled`). Nothing
secret is read before the answer.

Decision (the task left it open; closest to the "ask before running
something a cloned project chose" model the workspace-trust prompt already
uses): in an **untrusted** workspace every send that uses a secret variable
asks; in a **trusted** workspace the answer is remembered for the session per
`.http` file (none for an unsaved buffer) and origin (`scheme://host:port`,
lower-cased), so the first send from a newly opened file, or to another
origin, asks, and later ones do not. Nothing is persisted. **Copy as curl**
(`tools.http_copy_curl`) still expands real values, since it sends nothing.

## Errors (T610)

`rest::BodyFileError`; `load_body_file` returns `Result<(), BodyFileError>`:

| Variant | Meaning |
| --- | --- |
| `Outside { path }` | the `< path` body file is empty, or has anything but plain names and `.` (absolute, `..`, and on Windows a root or drive such as `\x` or `C:x`, which are not absolute there but leave the folder) |
| `Read { path, source }` | the file inside the folder could not be read (`io::Error`) |

The type is `#[non_exhaustive]` with a hand-written `Display`/`Error` (no `thiserror`). `Display` is the same text the earlier `String` error carried, so the translated `msg.http_error` line is unchanged.

See `spec/index/index.md` for the project overview and `crates/vix-editor-core/spec/index.md` for the full action catalog.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Request-block splitting, `{{variable}}` expansion, JSON and XPath lookups and the date variables use `split_once`, `get`, `checked_*` and `div_euclid`. **Changed:** an XPath position of 0 (`[0]`, positions count from 1) selects nothing; it used to subtract below zero. An offset or instant that overflows (`{{$timestamp}}`, `{{$datetime}}`, `{{$randomInt}}`) is `BadArguments`. The date helpers return `None` rather than wrapping for a day count too large for the calendar. **Declared (HTTP-F1):** a stray `]` in an XPath step with nothing open leaves the depth at 0; a failed OS random source still degrades to a fixed value rather than aborting a send.

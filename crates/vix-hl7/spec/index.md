# HL7 v2 (vix-hl7)

HL7 v2 (ER7, pipe-and-hat) message parser, viewer model and MLLP framing, with an
optional blocking TCP sender, plaintext or inside TLS (with optional mutual TLS
and a certificate pin). Editor actions `tools.hl7_view` and `tools.hl7_send`.

## Why it is shaped this way

HL7 v2 messages are the lingua franca of hospital integration, and they carry
protected health information (PHI). Three rules follow and bind every part of
this crate and its App glue:

1. **No PHI at rest or in logs.** Nothing here logs, caches or writes a
   message, a reply or a field value. Errors carry error *kinds* only. The ACK
   tab is a read-only, never-saved tab. The only remembered state is the last
   `host:port`, held in memory for the session and never written to disk.
2. **Sending is an outward network action.** It is gated by the `http`
   capability (action id `tools.hl7_send`, see `spec/cargo-features`); it dials
   only a target the user types for that send (the port is required, there
   is no default and no saved target); and the prompt names both transports,
   plaintext `host:port` and TLS `mllps://host:port`. Nothing is ever sent
   automatically.
3. **Never panic on input.** Messages arrive from files, clipboards and sockets,
   so the parser is lenient and total.

## Pure core

- `Message::parse(&str) -> Message` never fails. Segments are separated by
  `\r`, `\n` or `\r\n`; blank lines are skipped; MLLP framing bytes pasted into
  the text are dropped. The delimiters come from `MSH` (`MSH-1` the field
  separator, `MSH-2` the encoding characters, any missing one defaulting to
  `|^~\&`); a message with no `MSH` parses with the defaults. `Message::has_msh`
  says whether the text looks like HL7 at all.
- The tree is `Message > Segment > Field > Repetition > Component >
  subcomponent`. Values stay *raw* (still escaped), so `Message::to_er7`
  re-encodes losslessly with `\r` separators; `unescape`/`escape` decode and
  encode `\F\ \S\ \T\ \R\ \E\ \.br\ \Xhh..\` (unknown or unterminated sequences
  are kept literally). `MSH` numbering counts the separator as `MSH-1`, as the
  standard does.
- `Path` is a 1-based address: `PID-5`, `PID-5.1`, `PID-5.1.2`, `PV1-3(2).1`
  (repetition in parentheses). `Message::get` / `get_raw` resolve one.
- `rows(&Message) -> Vec<Row>` is the segment-per-line view: each segment, then
  its non-empty fields numbered `PID-5`, with nested rows (`PID-5.1`,
  `PID-3(2).1`, `PID-3.4.2`) for a field with components, repetitions or
  subcomponents. Each row carries the source `line` and `col` for jumping.
  `pretty` renders the rows as text.
- `Ack::from_message` reads `MSA-1` (`AA/AE/AR/CA/CE/CR` -> `AckCode`, with
  `is_accept`/`is_nak`/`is_commit_stage`), `MSA-2`, `MSA-3` and the first `ERR` code.
- **Acknowledgement stages (T808).** `AckCode::commit_outcome` and
  `AckCode::application_outcome` give a `StageOutcome` (`Accepted`, `Error`,
  `Rejected`, `NotReported`, `Unrecognized`) for each stage separately:
  `CA/CE/CR` report only the commit stage (application `NotReported`),
  `AA/AE/AR` only the application stage (commit `NotReported`), any other
  code `Unrecognized` for both. `Ack::correlation(sent_id)` compares `MSA-2`
  with the sent `MSH-10`: `Matches`, `Missing` (empty or absent `MSA-2`),
  `Differs`, or `Unchecked` (the message sent had no `MSH-10`); only
  `Matches` agrees with `Ack::acknowledges`.
- `Panel` is the overlay's state: all rows, a case-insensitive filter over label
  and value, and a highlight/scroll over the filtered rows via `vix-list-state`.
  `Panel::open(msg, cursor_line)` starts on the segment at the cursor.

## Character sets (`charset`, pure)

The editor holds text and the socket carries bytes; `MSH-18` (HL7 table 0211)
says which character set the bytes are in. Nothing is guessed silently
(T809, [HL7 v2.5.1 ch. 2](https://hl7.eu/HL7v2x/v251/std251/ch02.html)).

- `Charset` is the set of character sets encoded and decoded *exactly*:
  `ASCII`, `UNICODE UTF-8` (also read as `UTF-8`), `8859/1` (Latin-1) and
  `8859/15` (Latin-9, which differs from Latin-1 in eight bytes). Names are
  matched case-insensitively. `SUPPORTED` lists them.
- `Declared::of(msg)` reads the first repetition of `MSH-18` (later
  repetitions name sets switched to by escape sequences, not the default):
  `Undeclared` when empty, `Supported(Charset)` or `Unsupported(name)`.
  `Declared::sniff(bytes)` reads it from raw bytes, whose header is ASCII in
  every supported set. `effective()` is the declared set, or UTF-8 when there
  is none or it is unsupported.
- `encode_message(text)` normalizes segments as `mllp::to_wire` does
  (`mllp::normalize` is the text form) and encodes them in the declared set; an
  undeclared message goes out as UTF-8. It refuses, and sends nothing, with
  `WireError::Unsupported(name)` for an unsupported declaration or
  `WireError::Unencodable` (0-based line and column in the editor text, never
  the character itself, which may be PHI) for a character the set cannot
  write.
- `decode_message(bytes) -> Reply` decodes by the reply's own `MSH-18`, or
  UTF-8 when it declares none or an unsupported set. `Decoded::replaced` counts
  bytes that became U+FFFD; `Reply::is_exact` is false for an unsupported
  declaration or any replaced byte.
- `hex_dump(bytes)` renders the original bytes (offset, 16 hex bytes, printable
  ASCII) for inspection.

## MLLP (`mllp`, pure)

`frame(payload)` wraps in `0x0B ... 0x1C 0x0D`; `to_wire(text)` normalizes
editor text to the `\r`-separated wire form (dropping blank lines and stray
framing bytes). `Deframer::push(bytes)` extracts whole payloads incrementally,
discarding noise between frames, restarting on a stray start byte and returning
`MllpError::TooLarge` past its limit.

## Sender (`net`, feature `net`)

Off by default so a build without the `http` capability has no socket code from
this crate (`vix-tui`'s `http` feature turns it on). `Endpoint::parse` accepts
`host:port` and `[v6]:port` and refuses a missing or zero port
(`EndpointError`). `send(&Endpoint, payload, &SendOptions)` resolves, connects
with a per-address timeout, writes one framed message and reads one framed reply
under read/write timeouts and an overall reply deadline, with a reply size cap.
Errors are the typed `SendError` (`Resolve`, `Connect`, `Timeout`, `Write`,
`Read`, `Closed`, `Framing`, `Tls`), which carry `io::ErrorKind` only and expose a
stable `code()` the App maps to a translated message.

## Transport security (`tls`, feature `net`, T810)

Plain MLLP is unencrypted TCP, so a pilot has to say *which route* a message
takes and *which peer* may receive it. Two routes are supported, and the user
guide's "Transport security for pilots" section tells a site how to choose
(`docs/hl7/index.md`):

1. **Native TLS.** `Target::parse` reads `mllps://host:port` (or
   `tls://host:port`) as TLS and `host:port`, `mllp://host:port` or
   `tcp://host:port` as plaintext; any other `scheme://` is refused
   (`EndpointError::UnknownScheme`), never guessed. `send_tls(&Endpoint,
   payload, &SendOptions, &TlsPolicy)` runs the same one-message exchange
   inside TLS 1.2 or 1.3 (`rustls` with `aws-lc-rs`, as `vix-im-irc` uses, offering the hybrid key
   exchange `X25519MLKEM768` first).
2. **A managed tunnel** (a site VPN, an interface engine's TLS front end,
   `stunnel`, an SSH port forward): Vix sends plaintext MLLP to the tunnel's
   local end on loopback and the tunnel carries it.

**Peer identity.** The server certificate is always verified, chain and host
name, for the host typed (an IP address must be in the certificate's
subject-alternative names). `TlsMaterial` says against what, and with what:

| Part | Meaning |
| --- | --- |
| `ca_pem` | PEM CA certificates trusted *instead of* the bundled web roots (`webpki-roots`), for a pilot's private CA. Absent: the web roots. |
| `client_cert_pem` + `client_key_pem` | A client certificate chain and its unencrypted PEM key (PKCS#8, PKCS#1 or SEC1), offered for mutual TLS. Both or neither. |
| `pin_sha256` | The approved server certificate's SHA-256 in hex (colons, spaces and case ignored). Any other certificate is refused even when its chain is valid. |

`TlsPolicy::new` builds the client configuration once and refuses unusable
material with `TlsSetupError` (`Ca`, `ClientCert`, `ClientKey`,
`ClientIncomplete`, `ClientMismatch`, `Pin`, each with a stable `code()`).

**Nothing before the checks.** `send_tls` completes the handshake (bounded by
the reply timeout as well as the socket timeouts), the certificate checks and
the pin *before* the first byte of the message is written; a peer that fails
any of them never receives it. A failure is `SendError::Tls(TlsFailure)`:
`ServerName` (the host is not a valid TLS name), `Certificate` (untrusted,
expired or not for this host), `Refused` (the server sent an alert, as one
requiring a client certificate does), `Handshake` (anything else, such as a
plaintext peer) or `PinMismatch`; their codes start with `tls_`. With TLS 1.3
a server checks a client certificate after the client's last handshake
message, so a refused client certificate is reported when the reply is read
(`Refused`); the server has then accepted nothing.

`TlsSession` is what the reply tab shows: the protocol (`TLS 1.3`), the key
exchange group (`X25519MLKEM768`, or the classical group a peer without the
hybrid fell back to), the
cipher suite, the server certificate's SHA-256 (colon-separated hex, the form
`openssl x509 -fingerprint -sha256` prints, so a site can compare it with the
partner's), and whether the CA bundle, a client certificate and a pin were
used. Revocation (CRL/OCSP) is not checked; a pilot that needs it pins the
certificate and re-pins on rotation.

## App glue (`tui/src/app/hl7.rs`, `tui/src/ui/hl7.rs`)

- **Tools -> HL7 View** (`tools.hl7_view`): parse the active buffer, refuse one
  with no `MSH`, otherwise open the overlay (`App::hl7_panel`). Type to filter,
  Up/Down/PageUp/PageDown move, Enter (or a click) jumps the cursor to the
  segment/field and closes, Esc closes.
- **Tools -> HL7 Send** (`tools.hl7_send`, capability `http`): refuse a buffer
  with no `MSH`; prompt for `host:port` or `mllps://host:port` (pre-filled
  with this session's last one, scheme included); on Enter validate the
  target, then send on a background thread. The
  outcome comes back over a channel polled each event-loop tick (`poll_hl7`, the
  same shape as `poll_http`). A reply opens in a **read-only** tab titled with
  the endpoint, holding an acknowledgement summary line, three outcome lines
  (T808: the `MSA-2` check, the commit stage and the application stage, each
  labelled on its own line from the matrix above, so a commit-only `CA` reads
  as "application stage: not reported"), a character-set line
  (the reply's `MSH-18`, or that none was declared, plus the count of
  undecodable bytes when there are any), the numbered view of the reply and its
  original bytes as a hex dump; the status line shows the ack code. After the
  character-set line come the transport lines (T810): "plaintext MLLP (not
  encrypted)", or the TLS protocol, cipher suite and server certificate
  SHA-256, then which trust anchors verified the peer (the `hl7.tls_ca_file`
  CA or the bundled web roots), whether the pin matched and whether a client
  certificate was sent. The status
  line is never success unless `MSA-2` matches: an empty `MSA-2` says the
  reply names no message, a different one names both ids. A failure (including
  no reply within the reply timeout) shows a translated error and opens no tab.
- **Character sets** (T809): the message is encoded in the set its `MSH-18`
  declares (`encode_message`). An unsupported declaration is refused before
  anything is sent, with a status line naming it and the supported sets; a
  character the declared set cannot write is refused the same way, naming its
  line, column and the set, and the cursor is put on it. A reply declaring an
  unsupported set is shown as UTF-8 with a line saying so, a warning in
  Messages, and its original bytes.

- **Transport settings** (T810): the `[hl7]` settings table
  (`crates/vix-settings`) holds `require_tls` (off by default: when on,
  plaintext may go only to a loopback host, the local end of a managed
  tunnel; any other plaintext target is refused before anything is sent),
  `tls_ca_file`, `tls_client_cert`, `tls_client_key` (paths: `~/` from the
  home directory, relative from the workspace root) and `tls_pin_sha256`.
  They are read for an `mllps://` send only, each file when the send starts;
  an unreadable file is named with its path, unusable material by its
  setting, and nothing is sent. A project's `.vix/settings.toml` can set them
  only in a trusted workspace (as every project setting), and an imported
  settings bundle cannot change them silently (`vix-settings-bundle`). A TLS
  failure shows a translated message naming its kind and opens no tab.

## Tests

Unit tests in each module; `crates/vix-hl7/tests/robustness.rs` (proptest: parse/escape/path
never panic, ER7 and MLLP round-trip); `crates/vix-hl7/tests/loopback.rs` (feature `net`: an
in-test server thread on `127.0.0.1` acknowledges, rejects, hangs up and stalls,
and runs the acknowledgement outcome matrix over the wire: matching, missing and
differing `MSA-2`, and every `AA/AE/AR/CA/CE/CR` stage pair);
`crates/vix-hl7/tests/wire_fixtures.rs` (hand-written wire fixtures in UTF-8,
8859/1, 8859/15 and ASCII, checked against `encode_message`/`decode_message`
and against a second, independent reference codec in the test file; every byte
of the one-byte sets; a proptest that the two codecs agree on any text);
`crates/vix-hl7/tests/tls_loopback.rs` (feature `net`, T810: an in-test
`rustls` server on `127.0.0.1` with throwaway certificates minted by `rcgen`:
a private-CA server accepted, the bundled roots and a certificate for another
host refused before the message leaves, the pin admitting only the approved
certificate, mutual TLS offered and required, a mismatched client key, a
plaintext peer and an invalid server name);
`tui/tests/integration/hl7.rs` (the overlay and the whole send flow through the
real `App`, including the outcome matrix as reply-tab lines and status, a
silent peer timing out with no tab, and an `mllps://` send to an in-test TLS
server trusted through `hl7.tls_ca_file`, pinned from the fingerprint the
reply tab shows, and refused with no tab under a wrong pin or the web roots);
`tui/src/app/tests_r3_hl7.rs` (`require_tls`, each unusable TLS setting and
each TLS failure message).

## Not done

Character sets beyond the four above (the multi-byte `ISO IR87`, `GB 18030-2000`,
`KS X 1001`, `BIG-5`, `UNICODE UTF-16`/`UTF-32`, the other 8859 parts) are
refused rather than guessed; `\Xhh\` escapes still decode their bytes as UTF-8
whatever `MSH-18` says; and a file opened in the editor is read as UTF-8, so a
legacy-encoded file should be converted before viewing or sending.

TLS does not check certificate revocation (CRL/OCSP), read an encrypted
private key, a key held in a hardware token or the operating system's
certificate store, or offer per-target TLS profiles (one `[hl7]` table serves
every `mllps://` target). A long-lived listener (receiving messages), batch
(`FHS/BHS`) files, per-version segment/field dictionaries (the view shows
numbers, not field names) and message editing from the view are out of scope.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Escape decoding, field splitting, MLLP framing, path parsing and the reply loop use `get`, iterators and `checked_*`. **Declared (HL7-F1):** an absent acknowledgement field reads as empty text; a reply timeout too long to be a deadline leaves no overall deadline (the per-read socket timeout still applies); the 1-based numbers of the view carry an `RCA-EXC-2` proof.

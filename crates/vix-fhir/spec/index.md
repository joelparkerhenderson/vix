# FHIR Client

HL7 FHIR client logic: server profiles, request building, and Bundle and OperationOutcome parsing. This is the pure core behind **Tools -> FHIR Request** and **Tools -> FHIR Bundle** (T684); it builds on the REST client's `vix-http-client` for the wire and does no I/O of its own except behind the optional `net` feature.

## Server profile (`Profile`)

Read from `.vix/fhir.json` in the workspace root:

```json
{
  "base_url": "https://fhir.example.com/r4",
  "auth": { "type": "bearer", "token_env": "FHIR_TOKEN" }
}
```

`auth` is one of `{"type":"none"}` (default), `{"type":"bearer","token_env":"…"}`, or `{"type":"oauth_client_secret","token_url":"…","client_id_env":"…","client_secret_env":"…","scope":"system/*.read"}` (shared-secret OAuth: the OAuth 2.0 client-credentials grant with HTTP Basic client authentication, `client_secret_basic`; see [Shared-secret OAuth](#shared-secret-oauth-t812)). The earlier name `smart_backend` is still read as the same scheme. Unknown fields are rejected, so a literal `"token": "…"` cannot be written by mistake.

Security rules enforced at parse time:

- Secrets are *named*, never stored: every `*_env` must match `FHIR_[A-Z0-9_]+`, so a project file cannot make Vix send an unrelated variable (`AWS_SECRET_ACCESS_KEY`) to its server.
- An authenticated profile (bearer or shared-secret OAuth) must use `https` (the base URL and the token URL), except for loopback hosts (`localhost`, `127.*`, `::1`).
- URLs with `user:pass@` authorities are refused.
- A Bundle `next` link is followed only when it is on the profile's own origin (`Profile::link_request` -> `FhirError::ForeignLink`), so a hostile server cannot redirect the credential elsewhere.
- `Secret` has a redacted `Debug` and no `Display`; `FhirError` messages never contain bodies, secrets or request URLs.

## Shared-secret OAuth (T812)

`oauth_client_secret` is what Vix implements: `POST token_url` with `grant_type=client_credentials` and the optional `scope` in the form body, the client id and secret in an HTTP Basic `Authorization` header, and the reply's `access_token` sent as `Authorization: Bearer` on the FHIR request. Any OAuth 2.0 authorization server that issues a client id and a shared secret accepts it.

It is **not** [SMART Backend Services 2.2](https://hl7.org/fhir/smart-app-launch/STU2.2/backend-services.html), which requires asymmetric client authentication: the client registers a public key (a JWK Set) and proves itself with a signed JWT (`client_assertion_type=urn:ietf:params:oauth:client-assertion-type:jwt-bearer`, `private_key_jwt`, RS384 or ES384), and finds the token endpoint through `.well-known/smart-configuration`. The profile was first called `smart_backend`, which claimed that conformance; it was renamed so the configuration says what is sent. For compatibility:

- `"type": "smart_backend"` is still accepted and means exactly `oauth_client_secret` (same fields, same requests), so existing `.vix/fhir.json` files keep working unchanged.
- The Rust variant keeps its name, `Auth::SmartBackend`, because renaming a public variant is a breaking API change; its documentation names the scheme it is, and it is due to be renamed with the next major version.

Not implemented, deliberately: SMART discovery and signed client assertions. They are to be added only when a partner server needs them, and then verified against an independent test server for the advertised authentication method (`token_endpoint_auth_methods_supported` includes `private_key_jwt`), least-privilege `system/` scopes, and the server's rejection of invalid assertions (a wrong key, an expired or replayed `jti`, a wrong `aud`). Until then, a server that accepts only `private_key_jwt` cannot be used with Vix's FHIR client.

## Requests (`Spec`, `BuiltRequest`)

`Spec::parse_command("<interaction> [Type[/id]] [name=value&…]")` accepts `read`, `search`, `create`, `update`, `delete`, `history`, `capabilities` (alias `metadata`). `Spec::build(&Profile)` yields method, URL and headers: `GET [base]/Type/id`, `GET [base]/Type?params`, `POST [base]/Type`, `PUT [base]/Type/id`, `DELETE [base]/Type/id`, `GET [base]/Type[/id]/_history`, `GET [base]/metadata`. Every request sends `Accept: application/fhir+json`; writes add the same `Content-Type`. Search parameters are written unencoded and percent-encoded on build (`,` and a `:modifier` are kept literal). Type and id are validated (`[A-Z][A-Za-z0-9]*`, `[A-Za-z0-9.-]{1,64}`); a Create/Update body must be a JSON object whose `resourceType` matches (and, on Update, that carries a string `id` equal to the URL id; a missing, non-string or differing id is rejected). `pretty` re-indents without re-serializing, so number tokens (`2.00`) are shown exactly as received; `Entry::resource_raw` keeps each Bundle resource's original text for the same reason. The App allows one outstanding FHIR exchange at a time.

## Responses

- `classify(text)` -> `Content::{Bundle, OperationOutcome, Resource(type)}`; `pretty(text)` pretty-prints JSON. `classify` reads only the top level (members stay unparsed text).
- `parse_bundle` -> `Bundle { bundle_type, total, entries, next, previous }`; each `Entry` has `reference()` (`Type/id`), a `summary` label (name, `code.text`, title, …), `status` (transaction responses), `search_mode` and the resource. `Entry::context()` (T815) gives what tells two records apart; see below.
- `parse_bundle_lazy` (T814) gives the same rows with each resource left as text: `Entry::resource` is `Value::Null`, `resource_raw` holds the text, and `resource_value()` / `resource_pretty()` read it when the entry is opened (`has_resource()` says whether there is one). Both parsers read the text once, splitting the Bundle and each entry into borrowed raw members and parsing only what a row needs. A parsed `Value` takes about 13 times its text's memory, so the App browses with the lazy form.
- JSON that stops before its end is `FhirError::Incomplete` (from `classify` and both parsers), distinct from `NotJson`, so a reply cut short is never mistaken for an unreadable or empty one.
- `BundlePanel` is the viewer's list state (`selected`/`scroll`, `vix_list_state` navigation, `selected_entry`, `next_link`).

## Large Bundles and incomplete replies (T814)

Measured in [the performance guide](../../../docs/performance/index.md) (§ Large FHIR Bundles): before T814 a reply over 10 MiB became an error message in a text tab that looked like a finished exchange, and a 6.5 MiB Bundle took about 250 MiB. The choice was lazy rows plus a size cap, with paging (the `next` link) as the way to more:

- `MAX_REPLY_BYTES` = 32 MiB is the largest reply the App reads (about 50,000 laboratory results; under half a second and about 300 MiB on the measured machine).
- `net::execute_capped(profile, request, env, max_body)` reads at most `max_body` bytes and returns `vix_http_client::CappedResponse { response, state }` (re-exported as `net::CappedResponse` / `net::BodyState`): `Complete`, `TooLarge { limit }` (nothing kept), `Interrupted { received }` (what arrived, lossy UTF-8) or `NotUtf8`. `net::execute` is unchanged.
- The App treats each non-result as its own state, on the status line and in Messages, and never feeds it to the Bundle viewer or the remembered last response: **too large** (nothing opens; narrow the search or page with `_count`), **incomplete** (the connection dropped, or the JSON stops early: what arrived opens as plain text), **unreadable** (not UTF-8 or not JSON: shown as plain text). A paging reply that is incomplete leaves the open page in place. A buffer whose Bundle stops early says so instead of falling back to an older response.
- The rows read when a Bundle reply arrives (for the count) are kept with that reply's tab (its position, edit revision and length) and used once when the viewer opens on it, so a Bundle is read once. The viewer moves with arrows, Page Up/Down and Home/End; each key redraws only the visible rows, so it costs the same at every size.
- `parse_operation_outcome` -> `OperationOutcome { issues }`, each `Issue` with `severity`, `code`, `detail` (diagnostics, else `details.text`, else a coding display) and `expression`s. The host formats them for display. The App keeps the outcome's JSON separable from its prose (T806): the pretty-printed JSON opens alone in one unsaved tab (`outcome.json`, nothing prepended, so the whole tab parses as JSON and Save As exports it unchanged), and the issue lines (`severity (code): detail`, then an indented `at <expression>` per location) open in a second, plain-text tab, made active; the status line names the HTTP status and the issue count. An outcome with no issues opens only the JSON. Decimal tokens and their units are tested through the response tab, the screen, the Bundle drill-down and Save As (`2`, `2.0`, `2.00`, a fraction longer than an `f64` holds).

## Names, identifiers and source context (T815)

A Bundle can hold records of different people with the same name, and the same `Type/id` from two servers. Names come from every part of the world, so no single name order is right. `Entry::context()` returns an `EntryContext` (read from the parsed resource, or from only the `name`, `identifier` and `meta` members of a lazy entry's text):

- `name: Option<PersonName>`. Supplied display text wins: a plain-string `name`, else the `text` of the first `HumanName` that has one (`PersonName::Text`, shown exactly as written, so a right-to-left or family-first name keeps its own order). Names whose `use` is `old` are skipped while a current one exists. With no text anywhere, the first name with parts gives `PersonName::Parts { family, given }`; nothing here implies an order, and a single part (a one-part name in `given`, or only `family`) is kept as that one part.
- `identifiers: Vec<Identifier>`, each with `value`, `system` and a `label` from its type (`type.text`, else a `type.coding` display, else its code). Identifiers without a value are dropped.
- `source`: `meta.source`, the system the record came from.

`Entry::summary` keeps the same preference for text; with only parts it stays `family, given` for hosts that show one plain string. The App's viewer does not show that form: it labels each part (`García (family), Lucía (given)`, translated), shows the first identifier with its label beside the name, and draws a detail area for the highlighted row with the whole name, every identifier with its label and system (or "no system"), and the reference, `fullUrl`, `meta.source` and status together. Columns narrow with the terminal (the status column drops first) and are cut by screen width, and fields are separated by two spaces so the right-to-left pass reorders a name on its own.

## Network (`net` feature)

`net::execute(profile, request, env)` fetches a token when the profile is `oauth_client_secret` (a fresh token per request, kept only for the call), adds `Authorization: Bearer`, and sends through `vix-http-client`. An HTTP error status is an `Ok` response. `FhirError::Transport` carries no detail because request URLs can contain PHI. Tests use a loopback `TcpListener`; no real server is contacted.

## Privacy

Nothing is logged, cached to disk or written to the session. Responses open in unsaved tabs; the last response (and, until the viewer opens, its rows) is held in memory only, for the Bundle viewer. A reply over the cap is not kept at all.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-8**: a FHIR Bundle entry opens in its own path-less tab, and the viewer reopens from it: `bundle_viewer_lists_entries_and_opens_one_in_a_tab`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). The authority slice in URL parsing uses `get`. The five `unwrap_or_default` calls are now explicit: an absent optional text field is the empty string, which this crate already treats as "not stated" (the reference builder tests `is_empty`).

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `FHIR-F1` | An optional text field is absent (a display, a full URL, a resource type, a bundle type, a summary) | the empty string | FHIR marks these fields optional, and the crate reads an empty string as "not stated". |

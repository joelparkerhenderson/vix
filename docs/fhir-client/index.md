# FHIR Client

Talk to an HL7 FHIR server from the editor: build a request from a one-line
command, read the result as pretty-printed JSON, and browse search results
one row per Bundle entry. Sending requests builds on the
[HTTP client](../http-client/index.md) and, like it, is part of the `http`
capability; reading a Bundle you already have is local and works in every build,
including the minimal one (see [Offline Bundles](#offline-bundles)).

Menu: **Tools → FHIR Request…**, **Tools → FHIR Bundle…** and **Tools → Clear
Last FHIR Bundle**.

## 1. Server profile — `.vix/fhir.json`

Create `.vix/fhir.json` in the workspace root:

```json
{
  "base_url": "https://fhir.example.com/r4",
  "auth": { "type": "bearer", "token_env": "FHIR_TOKEN" }
}
```

`auth` is optional (default: no authentication) and is one of:

| `type`                | Fields                                                     | Behavior |
| --------------------- | ---------------------------------------------------------- | -------- |
| `none`                | —                                                          | No `Authorization` header. |
| `bearer`              | `token_env`                                                | Sends the token in that environment variable. |
| `oauth_client_secret` | `token_url`, `client_id_env`, `client_secret_env`, `scope` | Shared-secret OAuth: fetches a token with the OAuth 2.0 client-credentials grant, sending the client id and secret with HTTP Basic (`client_secret_basic`), before each request. Earlier versions called this `smart_backend`; that name still works. |

**Secrets never live in the file.** The `*_env` fields name environment
variables, and each must look like `FHIR_[A-Z0-9_]+`. A literal `"token"` is
rejected as an unknown field, and a name outside the `FHIR_` prefix is
refused, so a repository you clone cannot make Vix send `AWS_SECRET_ACCESS_KEY`
(or any other variable) to its server. An authenticated profile must use
`https` (loopback hosts such as `http://localhost:8080` are allowed for
development). Start Vix from a shell that has the variables set:

```sh
FHIR_TOKEN=… vix .
```

**This is not SMART Backend Services.** [SMART Backend Services
2.2](https://hl7.org/fhir/smart-app-launch/STU2.2/backend-services.html)
requires asymmetric client authentication: a registered public key and a signed
JWT client assertion (`private_key_jwt`), with the token endpoint found
through `.well-known/smart-configuration`. Vix sends a shared secret instead,
which any OAuth 2.0 server that issued you a client id and secret accepts, but
a server that accepts only signed assertions cannot be used yet. A profile
written with `"type": "smart_backend"` keeps working and means exactly
`oauth_client_secret`; new profiles should use the new name. See the
[FHIR spec](../../crates/vix-fhir/spec/index.md#shared-secret-oauth-t812).

## 2. Tools → FHIR Request

Opens a prompt. Type one line:

```text
<interaction> [Type[/id]] [name=value&name=value…]
```

| Line                                          | Request                                       |
| --------------------------------------------- | --------------------------------------------- |
| `capabilities` (or `metadata`)                | `GET [base]/metadata`                         |
| `read Patient/123`                            | `GET [base]/Patient/123`                      |
| `search Patient name=smith&_count=20`         | `GET [base]/Patient?name=smith&_count=20`     |
| `create Patient`                              | `POST [base]/Patient`, body = the active buffer |
| `update Patient/123`                          | `PUT [base]/Patient/123`, body = the active buffer |
| `delete Patient/123`                          | `DELETE [base]/Patient/123`                   |
| `history Patient/123` / `history Patient`     | `GET [base]/Patient/123/_history` / `…/Patient/_history` |

Every request sends `Accept: application/fhir+json`; create and update also
send `Content-Type: application/fhir+json`. Write search parameters
unencoded; Vix percent-encodes them (a comma, which means "or" in FHIR, and a
`:modifier` such as `status:not` stay as typed). The resource type and id are
validated, and a create/update body must be a JSON object whose `resourceType`
matches the line (and, for update, whose `id` matches the URL) before anything
is sent.

**Writes ask first.** `create`, `update` and `delete` show the operation and
the server's base URL and wait for `y` (`n` or Esc sends nothing), for example
`Send update Patient/7 to https://fhir.example.com/r4, applied only if it is
still at version W/"3"? (y: send, n: cancel)`.

**Version-aware updates.** Vix keeps the `ETag` a server sends with a resource
(shown on the status line as `version W/"3"`) and sends it back as `If-Match`
on an update, so the server applies the update only if nobody changed the
resource in between. The version comes from the buffer's own
`meta.versionId` when it has one (the version your edits started from), else
from the last read of the same `Type/id` in this session. If the server says
the version is stale (`412`, or `409`), the status line and Messages say
there is a conflict: nothing was overwritten and your edited buffer is
untouched; read the resource again and compare. An update with no known
version says, before sending, that it replaces whatever the server holds.

**Not sent vs. unknown.** A request Vix refuses (a bad command, a body that
does not match it, a missing credential) or one that could not connect was
**not sent**. A request that was sent but got no reply (the connection
dropped, the server went silent) has an **unknown outcome**: the server may
have applied it, so read the resource before trying again. Only one FHIR
exchange runs at a time; while it does, the status line names it and its
server, and pressing Enter on another request (or the same write again) is
refused rather than sending a second copy.

The request is sent on a background thread. The response opens in a new
**untitled JSON tab**:

- a resource is pretty-printed;
- a Bundle is pretty-printed and the status line reports its entry count;
- an **OperationOutcome** (any status, usually 4xx/5xx) opens as **two tabs**:
  its JSON alone (so the whole tab can go to a JSON tool, or be saved as a
  `.json` file), and beside it, active, a plain-text tab with one readable
  line per issue — `error (not-found): Resource Patient/zz is not known` plus
  `at <expression>` lines; the status line gives the HTTP status and the
  number of issues;
- an empty body (for example `204` after a delete) only reports the status.

## 3. Tools → FHIR Bundle

Opens the Bundle viewer on the **active buffer** if it holds a Bundle, else on
the **last FHIR response**. One row per entry: the `Type/id` reference, the
search mode or transaction-response status, and a short label (a patient's name,
an observation's code, a title…), followed by the first identifier with its type
(`MRN A-100`).

Names are shown the way the record supplies them: a `HumanName.text` (or a plain
`name`) as written, in its own order and script. A name given only as parts
labels each part, for example `García (family), Lucía (given)` or
`Sukarno (given)`, rather than guessing an order. Below the list, the
highlighted entry shows its whole name, every identifier with its type and
system (or "no system"), and its reference, status, `fullUrl` and `meta.source`
together, so two records with the same name, or the same `Patient/id` from two
servers, can be told apart. In a narrow terminal the status column is dropped
first and the detail area wraps.

| Key             | Action                                                              |
| --------------- | ------------------------------------------------------------------- |
| `↑` `↓` `PgUp` `PgDn` | Move the highlight (a click selects; click again to open)     |
| `Enter`         | Open the entry's resource, pretty-printed, in a JSON tab            |
| `n`             | Follow the Bundle's `next` link and replace the list with that page (needs the `http` capability) |
| `Esc`           | Close                                                               |

### Offline Bundles

**Tools → FHIR Bundle…** (`tools.fhir_bundle`) and **Tools → Clear Last FHIR
Bundle** (`tools.fhir_clear`) need no network, so they are in every build: open
a Bundle saved as a file (or paste one into a tab) and run FHIR Bundle. A build
without `http` has no **FHIR Request…**, and `n` in the viewer says the
`http` capability is missing instead of fetching the next page. Keybindings
saved with the older ids `tools.http_fhir_bundle` and `tools.http_fhir_clear`
keep working, in every build.

A `next` link is followed only if it is on the **same origin as `base_url`**
(scheme, host and port); otherwise Vix refuses, so a hostile server cannot make
the editor send your credential elsewhere.

## Privacy

FHIR data is protected health information, so by default Vix:

- **never logs or caches it to disk** — responses live in unsaved tabs and in
  one in-memory slot (the last Bundle, for the viewer); sessions store file
  paths only;
- keeps **results in memory until you save them** — every tab a reply opens
  (a resource, a Bundle, an entry opened from the Bundle viewer, an
  OperationOutcome and its issue lines, an incomplete or unreadable reply) is
  never backed up by crash recovery, so after a crash or a quit no copy is
  left and none is offered back; your ordinary unsaved files are still backed
  up and recovered. Closing or quitting still asks about each unsaved tab;
- keeps **Vi and Helix registers inside Vix** in a result tab: a yank or
  delete there does not reach the system clipboard, and ghost-text completion
  never sends a result to an AI provider on its own. Cowork cannot share a
  result tab (it has no file);
- keeps **tokens in memory for one request** and never writes them anywhere;
  the `Secret` type prints as `Secret(***)`;
- puts **no request URL, body or token in a status or error message** — a
  network failure just says the server could not be reached (or that the
  outcome is unknown), because a search URL can contain a patient's name.
  Writes name only the profile's base URL and the `Type/id` you typed.

Anything you save from a tab (Save As) is, of course, then on disk: Save As
is the deliberate export, and it writes the tab exactly as shown —
numbers keep the tokens the server sent (`2`, `2.0`, `2.00` and long
fractions are never rounded or re-formatted). The saved tab is then an
ordinary file. **Edit → Copy** and **Cut** are the other deliberate export:
they put the selection on the system clipboard, where your system's clipboard
history may keep it.

**Tools → Clear Last FHIR Bundle** forgets the last response, its Bundle rows
and the versions seen; open result tabs stay until you close them. Vix does
the same on its own when you open another workspace, or send a request to a
different server than the last one (Messages says so).

## See also

- [HTTP Client](../http-client/index.md) — the `.http` request buffers this reuses.
- [`crates/vix-fhir/spec`](../../crates/vix-fhir/spec/index.md) — the crate's specification.

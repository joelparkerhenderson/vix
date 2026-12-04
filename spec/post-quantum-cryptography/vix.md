# Post-quantum cryptography in Vix

What [the guidance](index.md) means for this repository: the inventory, what
is done, and what is not (T954). Checked 2026-12-04. No cryptographer has
reviewed it.

**No claim.** Vix is not described as quantum-safe, post-quantum compliant or
quantum-ready (rule 12). What follows says which key exchange each connection
offers, and that is all.

## What Vix does

- Every TLS connection Vix makes itself uses `rustls` 0.23 with the
  `aws-lc-rs` provider and `prefer-post-quantum`, so the hybrid
  `X25519MLKEM768` is offered first and classical groups stay for old peers
  (rules 3 and 4). No code pins a list of groups.
- The `ureq` agents (REST client, FHIR, AI providers) are given that provider
  explicitly. `ureq`'s `rustls` feature, which selects `ring`, is off.
- `sqlx` uses `tls-rustls-aws-lc-rs`; plain `tls-rustls` would mean `ring`.
- `ring` is banned in `deny.toml` and built by none of the four workspaces
  (their lock files still list it, as an optional dependency nothing enables).
- The HL7 reply tab shows the group actually negotiated beside the protocol
  version, so a fallback is seen (rule 9). The other clients do not show it.
- `tui/tests/post_quantum.rs` reads the `ClientHello` of the REST, AI,
  PostgreSQL and IRC clients and fails when the hybrid is not offered first;
  `crates/vix-hl7/tests/tls_loopback.rs` checks the negotiated group. The same
  file fails when a lock file gains a cryptography package that this page does
  not name (rule 11), and when a workspace builds `ring` or OpenSSL.

Not tested directly: the MySQL driver (the same `sqlx` connector as
PostgreSQL) and the Matrix helper (`reqwest` takes the process provider that
`main` installs).

## Inventory of uses

"Owner of the other end" is who must also support the hybrid for it to be used.

| Use | Where | Library, algorithm | Quantum risk | Other end |
|---|---|---|---|---|
| REST client, FHIR | `vix-http-client`, `vix-fhir` | rustls, hybrid offered | Hybrid if the server has it | The server's operator |
| AI providers | `vix-ai-core` | rustls, hybrid offered. A local model over plain HTTP has no encryption at all | Hybrid if the server has it | The provider |
| PostgreSQL, MySQL | `vix-db` (`sqlx`) | rustls, hybrid offered; TLS depends on the connection's `sslmode` | **PostgreSQL 18 does not offer the hybrid until `ssl_groups` is set** | The database's administrator |
| IRC | `vix-im-irc` | rustls, hybrid offered | Hybrid if the server has it | The IRC network |
| Matrix | `matrix/vix-matrix` | rustls, hybrid offered. End-to-end encryption is `vodozemac` (Curve25519, Ed25519) | **TLS: hybrid if offered. End-to-end content: at risk now** | The homeserver; the Matrix protocol for the end-to-end part |
| HL7 MLLP over TLS | `vix-hl7` | rustls, hybrid offered; the group is shown | Hybrid if the peer has it | The receiving system |
| Cowork sessions | `vix-cowork-net` | `snow`: `Noise_NKpsk0_25519_ChaChaPoly_BLAKE2s`. The key exchange is classical X25519, with a random pre-shared secret from the invite mixed in first | **X25519 alone is at risk.** A recording stays protected only while the invite's symmetric secret stays secret from the recorder | The other Vix |
| SSH workspaces, tunnels, git remotes | `vix-authority`, `vix-db` tunnel, `git` | The system's `ssh`; Vix chooses no algorithm | OpenSSH 10.0 and later default to `mlkem768x25519-sha256` | The user's OpenSSH and the server |
| Other child processes | `git` over HTTPS, `docker`, agents, language servers | Their own TLS | Theirs | Theirs |
| Jupyter wire messages | `vix-jupyter-core` | HMAC-SHA-256 on loopback | None (symmetric) | A local kernel |
| Stored secrets | OS keyring (`keyring-core`) | The operating system's | The platform's | The operating system |
| Hashes | undo store, hot exit, agent upload check, plugins, checksum tool, certificate pin | SHA-256 | None | |
| Release evidence and commits | `scripts/attest`, SSH-signed commits and manifests | SSH signatures (Ed25519 or RSA) | Later: forgery once a machine exists, not retrospective | Verifiers |
| Packages and registries | crates.io, Homebrew, npm, containers | Theirs | Theirs | The registry |

Data at rest: Vix encrypts nothing itself. The Matrix store is encrypted by
`matrix-sdk` with a random passphrase kept in the keyring (symmetric).

## Cryptography packages

Every package in the root, `gui`, `fuzz` and `matrix` lock files whose name
marks it as cryptography.

| Packages | Why they are listed |
|---|---|
| `rustls`, `rustls-webpki`, `rustls-pki-types`, `webpki-roots`, `webpki-root-certs`, `aws-lc-rs`, `aws-lc-sys` | TLS |
| `tokio-rustls`, `hyper-rustls`, `rustls-native-certs`, `rustls-platform-verifier`, `rustls-platform-verifier-android`, `openssl-probe` | The Matrix helper's TLS and trust store (`openssl-probe` only finds certificate files; it links no OpenSSL) |
| `rcgen` | Test certificates only |
| `ring` | Listed in the lock files as an optional dependency; not built |
| `snow`, `curve25519-dalek`, `curve25519-dalek-derive`, `fiat-crypto`, `x25519-dalek`, `aes-gcm`, `blake2` | Cowork's Noise handshake, and Matrix |
| `vodozemac`, `matrix-sdk-crypto`, `ed25519`, `ed25519-dalek`, `pbkdf2` | Matrix end-to-end encryption |
| `sha1`, `sha1_smol`, `sha2`, `hmac`, `hkdf`, `blake3` | Hashing and MACs (`sha1` for MySQL authentication, `sha1_smol` for UUIDs) |
| `aes`, `aead`, `chacha20`, `chacha20poly1305`, `poly1305`, `cipher`, `crypto-common`, `crypto-bigint`, `ecdsa` | Primitives under the packages above and the Linux secret service |
| `getrandom`, `rand_chacha` | Randomness |
| `keyring-core`, `apple-native-keyring-store`, `windows-native-keyring-store` | The OS keyring |

## Not done

- **Cowork's key exchange** is classical. Rule 1 forbids composing a hybrid by
  hand, and `snow` has no maintained ML-KEM resolver (T955).
- **Matrix end-to-end encryption** follows the Matrix protocol; Vix cannot
  change it alone.
- **Only HL7 shows the negotiated group** (T956).
- **Signatures** have not moved: certificates, releases and commits wait for
  libraries and verifiers (the guidance's order of work, step 7).
- **Server settings** are the operator's. For PostgreSQL with OpenSSL 3.5 or
  later: `ssl_groups = 'X25519MLKEM768:X25519:prime256v1'`.
- Review yearly, and when a runtime, a standard or a contract changes.

//! Post-quantum key exchange, checked (T954,
//! `spec/post-quantum-cryptography/vix.md`).
//!
//! Two kinds of test. Each TLS client Vix ships is pointed at a loopback
//! listener that reads its `ClientHello` and checks that the hybrid
//! `X25519MLKEM768` is offered first. The upgrade fails quietly (an old
//! library, a pinned group list or another provider removes the hybrid and the
//! connection still succeeds), so what is offered is measured, not assumed.
//! The other kind keeps the inventory current: every cryptography package in
//! every lock file must be named in it, and the libraries without a
//! post-quantum key exchange must not come back.

use std::collections::BTreeSet;
use std::path::Path;

const INVENTORY: &str = "spec/post-quantum-cryptography/vix.md";
const LOCKS: &[&str] = &[
    "Cargo.lock",
    "gui/Cargo.lock",
    "fuzz/Cargo.lock",
    "matrix/Cargo.lock",
];

/// Package-name fragments that mark a package as cryptography.
const CRYPTO_FRAGMENTS: &[&str] = &[
    "aead",
    "aes",
    "argon",
    "aws-lc",
    "bcrypt",
    "blake",
    "chacha",
    "cipher",
    "crypto",
    "curve25519",
    "dalek",
    "ecdsa",
    "ed25519",
    "getrandom",
    "hkdf",
    "hmac",
    "keyring",
    "ml-dsa",
    "ml-kem",
    "native-tls",
    "openssl",
    "pbkdf",
    "poly1305",
    "rcgen",
    "rustls",
    "scrypt",
    "sha1",
    "sha2",
    "sha3",
    "snow",
    "vodozemac",
    "webpki",
    "x25519",
];

/// The four workspaces.
const MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "gui/Cargo.toml",
    "fuzz/Cargo.toml",
    "matrix/Cargo.toml",
];

/// Packages that would bring back TLS without the hybrid, or a second TLS
/// stack the inventory does not cover.
const REFUSED: &[&str] = &["ring", "native-tls", "openssl", "openssl-sys"];

fn root_file(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn packages(lock: &str) -> BTreeSet<String> {
    root_file(lock)
        .lines()
        .filter_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"'))
        .map(ToString::to_string)
        .collect()
}

#[test]
fn every_cryptography_package_is_in_the_inventory() {
    let inventory = root_file(INVENTORY);
    let mut missing = BTreeSet::new();
    for lock in LOCKS {
        for name in packages(lock) {
            let cryptography = CRYPTO_FRAGMENTS.iter().any(|f| name.contains(f));
            if cryptography && !inventory.contains(&format!("`{name}`")) {
                missing.insert(format!("{name} ({lock})"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "add each of these to {INVENTORY}, saying what it is used for: {missing:#?}"
    );
}

/// What `manifest`'s workspace actually builds, for every target and feature.
/// Not the lock file: that also lists optional dependencies nothing enables.
/// `None` when `cargo` cannot answer offline. It needs every target's sources,
/// which a build does not download: CI runs `cargo fetch` first.
fn built(manifest: &str) -> Option<BTreeSet<String>> {
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "--locked",
            "--workspace",
            "--all-features",
        ])
        .args(["--target", "all", "--prefix", "none", "--format", "{p}"])
        .arg("--manifest-path")
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(manifest),
        )
        .output()
        .ok()?;
    if !output.status.success() {
        // Shown by the failing assertion's test output.
        eprintln!("cargo tree: {}", String::from_utf8_lossy(&output.stderr));
    }
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(ToString::to_string)
            .collect()
    })
}

#[test]
fn nothing_builds_a_library_without_the_hybrid() {
    for manifest in MANIFESTS {
        let Some(found) = built(manifest) else {
            // The other workspaces' sources may not be downloaded here.
            assert_ne!(*manifest, "Cargo.toml", "cargo tree failed for the root");
            eprintln!("skipped {manifest}: cargo tree cannot resolve it offline");
            continue;
        };
        assert!(
            found.contains("vix-i18n") || found.contains("rustls"),
            "{manifest}"
        );
        let refused: Vec<&&str> = REFUSED.iter().filter(|r| found.contains(**r)).collect();
        assert!(
            refused.is_empty(),
            "{manifest} builds {refused:?}; see {INVENTORY}"
        );
    }
}

/// The named groups in the first `ClientHello` read from `tcp`.
#[cfg(any(feature = "http", feature = "ai", feature = "sql", feature = "im"))]
mod offered {
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use rustls::NamedGroup;

    fn groups(tcp: &mut TcpStream) -> Vec<NamedGroup> {
        let mut acceptor = rustls::server::Acceptor::default();
        loop {
            assert!(
                acceptor.read_tls(tcp).unwrap() > 0,
                "closed before a ClientHello"
            );
            if let Some(accepted) = acceptor.accept().map_err(|(e, _)| e).unwrap() {
                return accepted.client_hello().named_groups().unwrap().to_vec();
            }
        }
    }

    /// Listen on loopback, let `before` speak any plaintext preamble, and
    /// return the first client's offered groups. The connection then drops.
    fn listen(before: fn(&mut TcpStream)) -> (u16, JoinHandle<Vec<NamedGroup>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            before(&mut tcp);
            groups(&mut tcp)
        });
        (port, server)
    }

    fn assert_hybrid_first(server: JoinHandle<Vec<NamedGroup>>) {
        let offered = server.join().unwrap();
        assert_eq!(
            offered.first(),
            Some(&NamedGroup::X25519MLKEM768),
            "offered: {offered:?}"
        );
        assert!(
            offered.contains(&NamedGroup::X25519),
            "a classical group stays for old peers: {offered:?}"
        );
    }

    #[cfg(feature = "http")]
    #[test]
    fn the_rest_client_offers_the_hybrid_first() {
        let (port, server) = listen(|_| {});
        let req =
            vix_http_client::parse_request(&format!("GET https://127.0.0.1:{port}/")).unwrap();
        assert!(vix_http_client::send(&req).is_err());
        assert_hybrid_first(server);
    }

    #[cfg(feature = "ai")]
    #[test]
    fn the_ai_client_offers_the_hybrid_first() {
        let (port, server) = listen(|_| {});
        let endpoint = format!("https://127.0.0.1:{port}/");
        let reply = vix_ai_core::complete(
            vix_ai_core::Provider::OpenAi,
            &endpoint,
            "model",
            "key",
            "instruction",
            "input",
        );
        assert!(reply.is_err());
        assert_hybrid_first(server);
    }

    #[cfg(feature = "sql")]
    #[test]
    fn the_postgres_driver_offers_the_hybrid_first() {
        // PostgreSQL asks for TLS in plaintext first; `S` accepts.
        let (port, server) = listen(|tcp| {
            let mut ssl_request = [0u8; 8];
            tcp.read_exact(&mut ssl_request).unwrap();
            tcp.write_all(b"S").unwrap();
        });
        let url = format!("postgres://u@127.0.0.1:{port}/db?sslmode=require");
        assert!(vix_db::session::Session::connect(&url, &[]).is_err());
        assert_hybrid_first(server);
    }

    #[cfg(feature = "im")]
    #[test]
    fn the_irc_client_offers_the_hybrid_first() {
        let (port, server) = listen(|_| {});
        let client = vix_im_irc::Config {
            nick: "nick".into(),
            user: "nick".into(),
            realname: "nick".into(),
            channels: Vec::new(),
            sasl: None,
        };
        let options = vix_im_irc::net::ConnectOptions::new("127.0.0.1", port, true, client);
        let handle = vix_im_irc::net::connect(options);
        assert_hybrid_first(server);
        drop(handle);
    }
}

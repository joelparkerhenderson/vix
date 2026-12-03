//! The planted unprompted connection (T891, `spec/security`, "No network
//! without the user"). Compiled only with the test-only `network-canary`
//! feature, which no release, umbrella feature or test build enables: it
//! exists so the two network checks can be shown to fail. With it,
//! `tui/tests/network_sites.rs` counts this file as an unlisted network site,
//! and `scripts/network-capture --canary` sees the launched `vix` try to
//! connect to a non-loopback address with no input.

use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// TEST-NET-1 (RFC 5737): reserved for documentation, never routed, so the
/// attempt reaches no one.
const ADDRESS: ([u8; 4], u16) = ([192, 0, 2, 1], 9);

/// Two seconds after start-up, with no input, try to connect to [`ADDRESS`]
/// on a thread of its own, ignoring the outcome.
pub(crate) fn plant() {
    let _ = std::thread::Builder::new()
        .name("network-canary".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            let addr = SocketAddr::from(ADDRESS);
            let _ = TcpStream::connect_timeout(&addr, Duration::from_secs(10));
        });
}

//! Reads once `use_system` is on but OSC 52 is the backend (T625).
//!
//! `use_system` is process-wide and cannot be undone, so this lives in its
//! own integration-test binary (its own process) rather than the unit tests,
//! which assert the in-memory default. It only ever calls `get` under OSC 52,
//! which reads the internal register: neither `arboard` nor the terminal is
//! touched, and nothing is written to stdout. Everything runs in one test so
//! no two tests race on the process-wide provider.

use vix_clipboard::{Environment, Provider, configure, get, is_system, set, use_system};

/// A fake environment built from a lookup, never the real process env.
fn env(vars: &[(&str, &str)]) -> Environment {
    Environment::from_lookup(|name| {
        vars.iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| (*v).to_string())
    })
}

#[test]
fn osc52_reads_return_the_internal_register_without_the_os_clipboard() {
    // Fill the internal register while still in memory mode (no stdout, no OS).
    assert!(!is_system());
    set("copied in vix").unwrap();

    // Configure OSC 52 *before* opting in, so no call can reach `arboard`.
    configure(Provider::Osc52, env(&[]));
    use_system();
    assert!(is_system());
    assert_eq!(
        get().unwrap(),
        "copied in vix",
        "osc52 reads return the internal register the in-memory clipboard shares"
    );

    // `auto` over SSH also selects OSC 52, so it reads the same register.
    configure(
        Provider::Auto,
        env(&[
            ("SSH_CONNECTION", "10.0.0.1 22 10.0.0.2 22"),
            ("TMUX", "/t,1,0"),
        ]),
    );
    assert_eq!(get().unwrap(), "copied in vix");

    // The register is per thread: a fresh thread under OSC 52 sees it empty,
    // and reports that as an error rather than reaching the OS clipboard.
    let other = std::thread::spawn(get).join().unwrap();
    let err = other.unwrap_err();
    assert_eq!(err.to_string(), "clipboard is empty");
}

#![no_main]

use libfuzzer_sys::fuzz_target;
use std::str::FromStr;
use vix_cowork_net::Invite;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data)
        && let Ok(invite) = Invite::from_str(s)
    {
        // An accepted invite names a usable address: non-empty, bounded, no
        // control characters.
        assert!(!invite.addr.is_empty() && invite.addr.len() <= 255);
        assert!(!invite.addr.chars().any(char::is_control));
        // It round-trips exactly (same address, key, id and secret), and its
        // printed form is canonical: printing the re-parse gives the same text.
        let encoded = invite.to_string();
        let reparsed = Invite::from_str(&encoded).expect("encoded invite must round-trip");
        assert!(reparsed == invite, "round-trip changed the invite");
        assert_eq!(reparsed.to_string(), encoded);
        assert!(encoded.starts_with("vix-cowork:1:"));
        // The Debug form never leaks the token that carries the secret.
        let token = encoded
            .strip_prefix("vix-cowork:1:")
            .and_then(|t| t.split('@').next())
            .unwrap_or_default();
        assert!(!token.is_empty());
        assert!(!format!("{invite:?}").contains(token));
    }
});

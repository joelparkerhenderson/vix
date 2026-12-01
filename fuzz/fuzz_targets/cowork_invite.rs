#![no_main]

use libfuzzer_sys::fuzz_target;
use std::str::FromStr;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data)
        && let Ok(invite) = vix_cowork_net::Invite::from_str(s)
    {
        let encoded = invite.to_string();
        let reparsed = vix_cowork_net::Invite::from_str(&encoded);
        assert!(reparsed.is_ok(), "encoded invite must round-trip");
    }
});

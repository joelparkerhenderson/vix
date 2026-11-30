#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let snippets = vix_snippets::parse_json(s, &vix_snippets::Scope::Global);
        let serialized = vix_snippets::to_json(&snippets);
        let _ = vix_snippets::parse_json(&serialized, &vix_snippets::Scope::Global);
    }
});

#![no_main]

use libfuzzer_sys::fuzz_target;
use vix_snippets::{Scope, Snippet, parse_json, to_json};

/// The parts of a snippet that its JSON carries.
fn key(s: &Snippet) -> (String, Vec<String>, String, String) {
    (
        s.name.clone(),
        s.prefixes.clone(),
        s.body.clone(),
        s.description.clone(),
    )
}

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let snippets = parse_json(s, &Scope::Global);
        // Parsed snippets come sorted by name.
        assert!(snippets.windows(2).all(|w| w[0].name <= w[1].name));
        // Serializing and re-reading keeps every snippet exactly.
        let serialized = to_json(&snippets);
        let back = parse_json(&serialized, &Scope::Global);
        assert_eq!(
            back.iter().map(key).collect::<Vec<_>>(),
            snippets.iter().map(key).collect::<Vec<_>>()
        );
        assert_eq!(to_json(&back), serialized);
    }
});

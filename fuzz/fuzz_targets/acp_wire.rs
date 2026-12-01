#![no_main]
use libfuzzer_sys::fuzz_target;
use vix_acp::wire::{Incoming, LineDecoder, MAX_LINE, parse_incoming};

/// Every message a decoder yields for `data`, fed in `chunk`-byte pieces
/// with a drain after each piece (as the reader thread does).
fn decode(data: &[u8], chunk: usize) -> (Vec<serde_json::Value>, usize) {
    let mut dec = LineDecoder::new();
    let mut out = Vec::new();
    for piece in data.chunks(chunk.max(1)) {
        dec.push(piece);
        while let Some(msg) = dec.pop() {
            out.push(msg);
        }
    }
    (out, dec.malformed())
}

fuzz_target!(|data: &[u8]| {
    let (whole, malformed) = decode(data, data.len());
    // Splitting the stream into chunks never changes what is decoded: a line
    // cut across two reads is reassembled, not lost or doubled.
    if data.len() < MAX_LINE {
        let split = usize::from(data.first().copied().unwrap_or(1)) % 7 + 1;
        assert_eq!(decode(data, split), (whole.clone(), malformed));
    }
    // A decoded message is never more than the lines that held it.
    let newlines = data.iter().filter(|&&b| b == b'\n').count();
    assert!(whole.len() + malformed <= newlines + 1);
    for msg in &whole {
        match parse_incoming(msg) {
            Some(Incoming::Request { method, .. } | Incoming::Notification { method, .. }) => {
                assert_eq!(
                    msg.get("method").and_then(|m| m.as_str()),
                    Some(method.as_str())
                );
            }
            Some(Incoming::Response { id, .. }) => {
                assert_eq!(msg.get("id").and_then(serde_json::Value::as_u64), Some(id));
            }
            None => {}
        }
    }
    if let Ok(text) = std::str::from_utf8(data) {
        let clean = vix_acp::display::sanitize(text);
        // What reaches the screen holds no control character but newline, so
        // agent output can never drive Vix's own terminal ...
        assert!(
            clean.chars().all(|c| c == '\n' || !c.is_control()),
            "{clean:?}"
        );
        // ... and sanitizing is a fixed point: clean text passes unchanged.
        assert_eq!(vix_acp::display::sanitize(&clean), clean);
    }
});

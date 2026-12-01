#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut dec = vix_acp::wire::LineDecoder::new();
    dec.push(data);
    while let Some(msg) = dec.pop() {
        let _ = vix_acp::wire::parse_incoming(&msg);
    }
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = vix_acp::display::sanitize(text);
    }
});

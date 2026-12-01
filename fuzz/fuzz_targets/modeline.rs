#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let mid = text.floor_char_boundary(text.len() / 2);
        let (head, tail) = text.split_at(mid);
        let _ = vix_editorconfig::modeline::parse(head, tail, 5);
        let _ = vix_editorconfig::modeline::parse(text, "", 5);
    }
});

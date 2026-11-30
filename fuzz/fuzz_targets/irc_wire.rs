#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = vix_im_irc::codec::Line::parse(text);
        let _ = vix_im_irc::codec::Prefix::parse(text);
        let _ = vix_im_irc::ctcp::decode_action(text);
        for line in text.lines() {
            let _ = vix_im_irc::codec::Line::parse(line);
        }
    }
});

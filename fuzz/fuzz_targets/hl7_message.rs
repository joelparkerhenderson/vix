#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut deframer = vix_hl7::mllp::Deframer::new(1024 * 1024);
    let _ = deframer.push(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let msg = vix_hl7::Message::parse(text);
        let _ = vix_hl7::pretty(&msg);
        let _ = vix_hl7::Path::parse(text);
    }
});

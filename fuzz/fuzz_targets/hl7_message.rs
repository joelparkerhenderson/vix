#![no_main]
use libfuzzer_sys::fuzz_target;
use vix_hl7::mllp::{Deframer, frame};

const LIMIT: usize = 1024 * 1024;

fuzz_target!(|data: &[u8]| {
    // Every payload the deframer hands out is within the limit and free of
    // framing bytes.
    let mut deframer = Deframer::new(LIMIT);
    if let Ok(payloads) = deframer.push(data) {
        for p in &payloads {
            assert!(p.len() <= LIMIT);
            assert!(!p.contains(&0x0B) && !p.contains(&0x1C));
        }
    }
    // A payload without framing bytes survives framing and deframing intact.
    if !data.contains(&0x0B) && !data.contains(&0x1C) && data.len() <= LIMIT {
        let mut d = Deframer::new(LIMIT);
        assert_eq!(d.push(&frame(data)), Ok(vec![data.to_vec()]));
    }
    if let Ok(text) = std::str::from_utf8(data) {
        let msg = vix_hl7::Message::parse(text);
        let _ = vix_hl7::pretty(&msg);
        // Re-encoding is stable: the ER7 text of a parsed message parses back
        // to a message that encodes to the same text.
        let er7 = msg.to_er7();
        let again = vix_hl7::Message::parse(&er7);
        assert_eq!(again.to_er7(), er7);
        assert_eq!(again.segments.len(), msg.segments.len());
        // A path prints in a form that parses back to itself.
        if let Ok(path) = vix_hl7::Path::parse(text) {
            assert_eq!(vix_hl7::Path::parse(&path.to_string()), Ok(path));
        }
    }
});

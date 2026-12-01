#![no_main]
use libfuzzer_sys::fuzz_target;
use vix_im_irc::codec::{Line, Prefix};
use vix_im_irc::ctcp::{decode_action, encode_action};

/// A line that encodes must decode to the same line, and encode the same way
/// again: what Vix writes to a server is what the server reads.
fn check_line(text: &str) {
    let Ok(line) = Line::parse(text) else {
        return;
    };
    assert!(!line.command.is_empty());
    assert_eq!(line.command, line.command.to_ascii_uppercase());
    if let Ok(wire) = line.to_wire() {
        assert!(!wire.contains(['\r', '\n', '\0']), "{wire:?}");
        let back = Line::parse(&wire).expect("encoded line must parse");
        assert_eq!(back.to_wire().as_deref(), Ok(wire.as_str()));
        assert_eq!(back.command, line.command);
        assert_eq!(back.params, line.params);
        assert_eq!(back.prefix, line.prefix);
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        check_line(text);
        for line in text.lines() {
            check_line(line);
        }
        let prefix = Prefix::parse(text);
        assert_eq!(Prefix::parse(&prefix.to_string()), prefix);
        let _ = decode_action(text);
        if !text.contains('\u{1}') {
            assert_eq!(decode_action(&encode_action(text)), Some(text));
        }
    }
});

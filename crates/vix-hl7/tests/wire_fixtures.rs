//! Wire fixtures for character sets (T809), checked against two independent
//! implementations: the crate's `encode_message` / `decode_message`, and the
//! reference codec below, written separately from the crate's code (UTF-8 by
//! bit arithmetic, the one-byte sets by explicit code-point tables). Each
//! fixture's expected bytes were written out by hand from the standards
//! (RFC 3629, ISO 8859-1, ISO 8859-15), not produced by either codec.

#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    reason = "the reference codec spells UTF-8 out with masked casts, and a broken fixture should fail loudly"
)]

use proptest::prelude::*;
use vix_hl7::{Charset, Declared, WireError, decode_message, encode_message, mllp};

/// The reference codec's sets, named as `MSH-18` names them.
#[derive(Clone, Copy, Debug)]
enum RefSet {
    Ascii,
    Utf8,
    Latin1,
    Latin9,
}

impl RefSet {
    fn crate_set(self) -> Charset {
        match self {
            RefSet::Ascii => Charset::Ascii,
            RefSet::Utf8 => Charset::Utf8,
            RefSet::Latin1 => Charset::Latin1,
            RefSet::Latin9 => Charset::Latin9,
        }
    }
}

/// RFC 3629 UTF-8, by hand.
fn ref_utf8(c: char) -> Vec<u8> {
    let n = c as u32;
    if n < 0x80 {
        vec![n as u8]
    } else if n < 0x800 {
        vec![0xC0 | (n >> 6) as u8, 0x80 | (n & 0x3F) as u8]
    } else if n < 0x1_0000 {
        vec![
            0xE0 | (n >> 12) as u8,
            0x80 | ((n >> 6) & 0x3F) as u8,
            0x80 | (n & 0x3F) as u8,
        ]
    } else {
        vec![
            0xF0 | (n >> 18) as u8,
            0x80 | ((n >> 12) & 0x3F) as u8,
            0x80 | ((n >> 6) & 0x3F) as u8,
            0x80 | (n & 0x3F) as u8,
        ]
    }
}

/// ISO 8859-15 by code point: the eight replacements, the eight characters
/// they displaced (unwritable), and Latin-1 identity for the rest.
fn ref_latin9(c: char) -> Option<u8> {
    match c as u32 {
        0x20AC => Some(0xA4),
        0x0160 => Some(0xA6),
        0x0161 => Some(0xA8),
        0x017D => Some(0xB4),
        0x017E => Some(0xB8),
        0x0152 => Some(0xBC),
        0x0153 => Some(0xBD),
        0x0178 => Some(0xBE),
        0xA4 | 0xA6 | 0xA8 | 0xB4 | 0xB8 | 0xBC | 0xBD | 0xBE => None,
        n if n <= 0xFF => Some(n as u8),
        _ => None,
    }
}

fn ref_encode_char(set: RefSet, c: char) -> Option<Vec<u8>> {
    match set {
        RefSet::Utf8 => Some(ref_utf8(c)),
        RefSet::Ascii => ((c as u32) < 0x80).then(|| vec![c as u8]),
        RefSet::Latin1 => ((c as u32) <= 0xFF).then(|| vec![c as u8]),
        RefSet::Latin9 => ref_latin9(c).map(|b| vec![b]),
    }
}

fn ref_encode(set: RefSet, text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for c in text.chars() {
        out.extend(ref_encode_char(set, c)?);
    }
    Some(out)
}

/// Reference decode of a one-byte set: search every character for the one
/// that encodes to `b` (slow and obviously right).
fn ref_decode_byte(set: RefSet, b: u8) -> Option<char> {
    (0u32..=0x2FFF)
        .filter_map(char::from_u32)
        .find(|&c| ref_encode_char(set, c).as_deref() == Some(&[b][..]))
}

/// Reference segment normalization: lines (`\n`, `\r\n` or `\r`), blank
/// ones dropped, each ended by `\r`.
fn ref_normalize(text: &str) -> String {
    let mut out = String::new();
    for line in text.split('\n').flat_map(|l| l.split('\r')) {
        if !line.trim().is_empty() {
            out.push_str(line);
            out.push('\r');
        }
    }
    out
}

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|h| u8::from_str_radix(h, 16).unwrap())
        .collect()
}

const HEADER: &str = "MSH|^~\\&|S|F|R|F|2026||ADT^A01|C1|P|2.5||||||";

struct Fixture {
    set: RefSet,
    /// `MSH-18` as written in the message ("" for none).
    declared: &'static str,
    /// The PID segment's text.
    pid: &'static str,
    /// The PID segment's bytes on the wire, hex, without the trailing `\r`.
    pid_hex: &'static str,
}

const FIXTURES: &[Fixture] = &[
    Fixture {
        set: RefSet::Utf8,
        declared: "UNICODE UTF-8",
        pid: "PID|1||9||MÜLLER^JOSÉ^Ωμέγα",
        pid_hex: "50 49 44 7c 31 7c 7c 39 7c 7c 4d c3 9c 4c 4c 45 52 5e 4a 4f 53 c3 89 5e \
                  ce a9 ce bc ce ad ce b3 ce b1",
    },
    Fixture {
        set: RefSet::Latin1,
        declared: "8859/1",
        pid: "PID|1||9||MÜLLER^JOSÉ",
        pid_hex: "50 49 44 7c 31 7c 7c 39 7c 7c 4d dc 4c 4c 45 52 5e 4a 4f 53 c9",
    },
    Fixture {
        set: RefSet::Latin9,
        declared: "8859/15",
        pid: "PID|1||9||ŠŽÉ^Œuvre€",
        pid_hex: "50 49 44 7c 31 7c 7c 39 7c 7c a6 b4 c9 5e bc 75 76 72 65 a4",
    },
    Fixture {
        set: RefSet::Ascii,
        declared: "ASCII",
        pid: "PID|1||9||DOE^JANE",
        pid_hex: "50 49 44 7c 31 7c 7c 39 7c 7c 44 4f 45 5e 4a 41 4e 45",
    },
];

fn message(f: &Fixture) -> String {
    format!("{HEADER}{}\n{}\n", f.declared, f.pid)
}

#[test]
fn both_implementations_produce_the_fixture_bytes() {
    for f in FIXTURES {
        let text = message(f);
        let mut expected = format!("{HEADER}{}\r", f.declared).into_bytes();
        expected.extend(hex(f.pid_hex));
        expected.push(b'\r');

        let ours = encode_message(&text).unwrap();
        let reference = ref_encode(f.set, &ref_normalize(&text)).unwrap();
        assert_eq!(ours, expected, "crate codec, {}", f.declared);
        assert_eq!(reference, expected, "reference codec, {}", f.declared);

        // Framed for MLLP: VT, the bytes, FS CR.
        let framed = mllp::frame(&ours);
        assert_eq!(framed.first(), Some(&0x0B));
        assert_eq!(&framed[1..framed.len() - 2], &expected[..]);
        assert!(framed.ends_with(&[0x1C, 0x0D]));
    }
}

#[test]
fn both_implementations_decode_the_fixture_bytes_back() {
    for f in FIXTURES {
        let mut wire = format!("{HEADER}{}\r", f.declared).into_bytes();
        wire.extend(hex(f.pid_hex));
        let reply = decode_message(&wire);
        assert_eq!(reply.declared, Declared::Supported(f.set.crate_set()));
        assert!(reply.is_exact(), "{}", f.declared);
        assert!(reply.decoded.text.ends_with(f.pid), "{}", f.declared);

        let reference: String = match f.set {
            RefSet::Utf8 => String::from_utf8(wire.clone()).unwrap(),
            set => wire
                .iter()
                .map(|&b| ref_decode_byte(set, b).unwrap())
                .collect(),
        };
        assert_eq!(reply.decoded.text, reference, "{}", f.declared);
    }
}

#[test]
fn every_byte_of_the_one_byte_sets_agrees_with_the_reference() {
    for set in [RefSet::Ascii, RefSet::Latin1, RefSet::Latin9] {
        for b in 0u8..=255 {
            let ours = set.crate_set().decode(&[b]);
            match ref_decode_byte(set, b) {
                Some(c) => {
                    assert_eq!(ours.text, c.to_string(), "{set:?} {b:#04x}");
                    assert_eq!(ours.replaced, 0);
                }
                None => assert_eq!(ours.replaced, 1, "{set:?} {b:#04x}"),
            }
        }
    }
}

#[test]
fn an_unsupported_declaration_is_refused_by_both_sides() {
    let text = format!("{HEADER}ISO IR87\nPID|1||9||DOE");
    assert_eq!(
        encode_message(&text),
        Err(WireError::Unsupported("ISO IR87".into()))
    );
    let reply = decode_message(text.as_bytes());
    assert_eq!(reply.declared, Declared::Unsupported("ISO IR87".into()));
    assert!(!reply.is_exact());
}

fn sample_char() -> impl Strategy<Value = char> {
    prop_oneof![
        prop::char::range(' ', '~'),
        prop::char::range('\u{A0}', '\u{FF}'),
        prop::sample::select(vec![
            '€', 'Š', 'š', 'Ž', 'ž', 'Œ', 'œ', 'Ÿ', 'Ω', '中', '😀'
        ]),
    ]
}

proptest! {
    #[test]
    fn the_two_codecs_agree_on_any_text(
        chars in prop::collection::vec(sample_char(), 0..40),
        set in prop::sample::select(vec![RefSet::Ascii, RefSet::Utf8, RefSet::Latin1, RefSet::Latin9]),
    ) {
        let text: String = chars.into_iter().collect();
        let ours = set.crate_set().encode(&text).ok();
        let reference = ref_encode(set, &text);
        prop_assert_eq!(&ours, &reference);
        if let Some(bytes) = ours {
            let back = set.crate_set().decode(&bytes);
            prop_assert_eq!(back.text, text);
            prop_assert_eq!(back.replaced, 0);
        }
    }
}

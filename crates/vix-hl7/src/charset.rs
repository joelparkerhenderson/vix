//! Character sets (`MSH-18`) and the byte form of a message on the wire.
//!
//! The editor holds text; a socket carries bytes. A message says which
//! character set its bytes are in with `MSH-18` (HL7 table 0211), so sending
//! encodes the text in that set and a reply is decoded by the set *it*
//! declares. A set this crate cannot encode or decode exactly is never guessed
//! at silently: sending refuses with [`WireError::Unsupported`], and a reply is
//! shown as UTF-8 with [`Reply::declared`] saying so, while the caller keeps
//! the original bytes for inspection ([`hex_dump`]).

use std::fmt;

use crate::message::Message;
use crate::mllp;
use crate::path::Path;

/// A character set this crate encodes and decodes exactly, by its HL7 table
/// 0211 name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Charset {
    /// `ASCII`: 7-bit US-ASCII.
    Ascii,
    /// `UNICODE UTF-8`.
    Utf8,
    /// `8859/1`: ISO 8859-1 (Latin-1).
    Latin1,
    /// `8859/15`: ISO 8859-15 (Latin-9).
    Latin9,
}

/// Every supported set, in the order the documentation lists them.
pub const SUPPORTED: [Charset; 4] = [
    Charset::Ascii,
    Charset::Utf8,
    Charset::Latin1,
    Charset::Latin9,
];

/// The eight bytes where ISO 8859-15 differs from ISO 8859-1, with the
/// character 8859-15 puts there.
const LATIN9_DIFF: [(u8, char); 8] = [
    (0xA4, '\u{20AC}'),
    (0xA6, '\u{0160}'),
    (0xA8, '\u{0161}'),
    (0xB4, '\u{017D}'),
    (0xB8, '\u{017E}'),
    (0xBC, '\u{0152}'),
    (0xBD, '\u{0153}'),
    (0xBE, '\u{0178}'),
];

impl Charset {
    /// The set an `MSH-18` value names, or `None` when this crate does not
    /// support it. Case and surrounding spaces are ignored; `UTF-8` is
    /// accepted beside the table's `UNICODE UTF-8` because feeds send it.
    #[must_use]
    pub fn from_hl7(name: &str) -> Option<Charset> {
        match name.trim().to_ascii_uppercase().as_str() {
            "ASCII" => Some(Charset::Ascii),
            "UNICODE UTF-8" | "UTF-8" => Some(Charset::Utf8),
            "8859/1" => Some(Charset::Latin1),
            "8859/15" => Some(Charset::Latin9),
            _ => None,
        }
    }

    /// The HL7 table 0211 name (`ASCII`, `UNICODE UTF-8`, `8859/1`, `8859/15`).
    #[must_use]
    pub fn hl7_name(self) -> &'static str {
        match self {
            Charset::Ascii => "ASCII",
            Charset::Utf8 => "UNICODE UTF-8",
            Charset::Latin1 => "8859/1",
            Charset::Latin9 => "8859/15",
        }
    }

    /// The single byte `c` encodes to in a one-byte set (`None` for UTF-8 or
    /// when the set has no such character).
    fn byte_of(self, c: char) -> Option<u8> {
        let code = u8::try_from(u32::from(c)).ok();
        match self {
            Charset::Utf8 => None,
            Charset::Ascii => code.filter(u8::is_ascii),
            Charset::Latin1 => code,
            Charset::Latin9 => LATIN9_DIFF
                .iter()
                .find(|&&(_, d)| d == c)
                .map(|&(b, _)| b)
                .or_else(|| code.filter(|b| !LATIN9_DIFF.iter().any(|&(x, _)| x == *b))),
        }
    }

    /// The character byte `b` stands for in a one-byte set (`None` when it
    /// stands for none, as a byte over `0x7F` in ASCII).
    fn char_of(self, b: u8) -> Option<char> {
        match self {
            Charset::Utf8 | Charset::Ascii => b.is_ascii().then(|| char::from(b)),
            Charset::Latin1 => Some(char::from(b)),
            Charset::Latin9 => Some(
                LATIN9_DIFF
                    .iter()
                    .find(|&&(x, _)| x == b)
                    .map_or(char::from(b), |&(_, c)| c),
            ),
        }
    }

    /// Whether `c` can be written in this set.
    #[must_use]
    pub fn can_encode(self, c: char) -> bool {
        self == Charset::Utf8 || self.byte_of(c).is_some()
    }

    /// Encode `text` in this set.
    ///
    /// # Errors
    /// [`Unencodable`] naming the first character (by 0-based line and
    /// column, counted in characters) the set cannot write.
    pub fn encode(self, text: &str) -> Result<Vec<u8>, Unencodable> {
        if let Some((line, column)) = self.first_unencodable(text) {
            return Err(Unencodable {
                charset: self,
                line,
                column,
            });
        }
        if self == Charset::Utf8 {
            return Ok(text.as_bytes().to_vec());
        }
        Ok(text.chars().filter_map(|c| self.byte_of(c)).collect())
    }

    /// The 0-based line and column of the first character of `text` this set
    /// cannot write. Lines end at `\n` or a lone `\r`.
    fn first_unencodable(self, text: &str) -> Option<(usize, usize)> {
        if self == Charset::Utf8 {
            return None;
        }
        let (mut line, mut column) = (0usize, 0usize);
        let mut after_cr = false;
        for c in text.chars() {
            if c == '\n' && after_cr {
                after_cr = false;
                continue;
            }
            after_cr = c == '\r';
            if c == '\n' || c == '\r' {
                line = line.saturating_add(1);
                column = 0;
                continue;
            }
            if !self.can_encode(c) {
                return Some((line, column));
            }
            column = column.saturating_add(1);
        }
        None
    }

    /// Decode `bytes` in this set. Never fails: a byte sequence the set does
    /// not define becomes U+FFFD and is counted in [`Decoded::replaced`].
    #[must_use]
    pub fn decode(self, bytes: &[u8]) -> Decoded {
        if self == Charset::Utf8 {
            let mut text = String::new();
            let mut replaced = 0usize;
            for chunk in bytes.utf8_chunks() {
                text.push_str(chunk.valid());
                if !chunk.invalid().is_empty() {
                    text.push(char::REPLACEMENT_CHARACTER);
                    replaced = replaced.saturating_add(chunk.invalid().len());
                }
            }
            return Decoded { text, replaced };
        }
        let mut replaced = 0usize;
        let text = bytes
            .iter()
            .map(|&b| {
                self.char_of(b).unwrap_or_else(|| {
                    replaced = replaced.saturating_add(1);
                    char::REPLACEMENT_CHARACTER
                })
            })
            .collect();
        Decoded { text, replaced }
    }
}

impl fmt::Display for Charset {
    /// Renders the HL7 table 0211 name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.hl7_name())
    }
}

/// Text decoded from bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The text, with U+FFFD where bytes could not be decoded.
    pub text: String,
    /// How many bytes could not be decoded (0 means the decode was exact).
    pub replaced: usize,
}

/// A character the declared set cannot write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unencodable {
    /// The set that was asked to write it.
    pub charset: Charset,
    /// 0-based line of the character in the text given.
    pub line: usize,
    /// 0-based column (in characters) of the character on its line.
    pub column: usize,
}

impl fmt::Display for Unencodable {
    /// Names the position and the set, never the character (it may be PHI).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the character at line {}, column {} cannot be written in {}",
            self.line.saturating_add(1),
            self.column.saturating_add(1),
            self.charset
        )
    }
}

impl std::error::Error for Unencodable {}

/// What a message's `MSH-18` says about its character set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Declared {
    /// `MSH-18` is empty or absent.
    Undeclared,
    /// A set this crate supports.
    Supported(Charset),
    /// A set this crate does not support, by the name the message gives.
    Unsupported(String),
}

impl Declared {
    /// Read the first repetition of `MSH-18` (later repetitions name sets
    /// switched to by escape sequences, which do not change the default).
    #[must_use]
    pub fn of(msg: &Message) -> Declared {
        let name = msg
            .get(&Path {
                segment: "MSH".into(),
                field: 18,
                repetition: Some(1),
                component: None,
                subcomponent: None,
            })
            .unwrap_or_default();
        let name = name.trim();
        if name.is_empty() {
            return Declared::Undeclared;
        }
        match Charset::from_hl7(name) {
            Some(cs) => Declared::Supported(cs),
            None => Declared::Unsupported(name.to_string()),
        }
    }

    /// Read `MSH-18` from raw bytes before knowing how to decode them. The
    /// header is ASCII in every supported set (and in most others), so a lossy
    /// UTF-8 read of it is exact for this purpose.
    #[must_use]
    pub fn sniff(bytes: &[u8]) -> Declared {
        Declared::of(&Message::parse(&String::from_utf8_lossy(bytes)))
    }

    /// The set used to read or write bytes under this declaration: the
    /// declared one, or UTF-8 when there is none or it is unsupported.
    #[must_use]
    pub fn effective(&self) -> Charset {
        match self {
            Declared::Supported(cs) => *cs,
            Declared::Undeclared | Declared::Unsupported(_) => Charset::Utf8,
        }
    }
}

/// Why a message could not be put into bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// `MSH-18` names a set this crate cannot encode (the name as given).
    Unsupported(String),
    /// A character cannot be written in the declared set.
    Unencodable(Unencodable),
}

impl fmt::Display for WireError {
    /// A short reason; never includes message text beyond the set name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::Unsupported(name) => {
                write!(f, "unsupported character set {name:?} in MSH-18")
            }
            WireError::Unencodable(u) => u.fmt(f),
        }
    }
}

impl std::error::Error for WireError {}

/// The wire bytes (without MLLP framing) of editor `text`: segments
/// normalized to `\r` as [`mllp::to_wire`] does, encoded in the set `MSH-18`
/// declares. A message that declares none is sent as UTF-8.
///
/// # Errors
/// [`WireError::Unsupported`] when `MSH-18` names a set this crate does not
/// support; [`WireError::Unencodable`] (with the position in `text`) when a
/// character cannot be written in the declared set. Nothing is guessed.
pub fn encode_message(text: &str) -> Result<Vec<u8>, WireError> {
    let declared = Declared::of(&Message::parse(text));
    let cs = match declared {
        Declared::Unsupported(name) => return Err(WireError::Unsupported(name)),
        d => d.effective(),
    };
    // Check the editor text first so the position is the one the user sees.
    if let Some((line, column)) = cs.first_unencodable(text) {
        return Err(WireError::Unencodable(Unencodable {
            charset: cs,
            line,
            column,
        }));
    }
    cs.encode(&mllp::normalize(text))
        .map_err(WireError::Unencodable)
}

/// A received message decoded by the set it declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// What the reply's own `MSH-18` declares.
    pub declared: Declared,
    /// The set actually used to decode it ([`Declared::effective`]).
    pub charset: Charset,
    /// The decoded text and how many bytes could not be decoded.
    pub decoded: Decoded,
}

impl Reply {
    /// Whether the text is exactly what the bytes say: a supported or absent
    /// declaration and no undecodable byte.
    #[must_use]
    pub fn is_exact(&self) -> bool {
        !matches!(self.declared, Declared::Unsupported(_)) && self.decoded.replaced == 0
    }
}

/// Decode a received payload by its own `MSH-18`: the declared set when
/// supported, UTF-8 otherwise (a superset of the ASCII the standard assumes
/// when nothing is declared). Never fails; see [`Reply::is_exact`].
#[must_use]
pub fn decode_message(bytes: &[u8]) -> Reply {
    let declared = Declared::sniff(bytes);
    let charset = declared.effective();
    let decoded = charset.decode(bytes);
    Reply {
        declared,
        charset,
        decoded,
    }
}

/// A classic hex dump of `bytes` for inspection: an 8-digit hex offset, 16
/// bytes in hex, and the printable ASCII of each (`.` for anything else),
/// one line per 16 bytes, each ending in `\n`.
#[must_use]
pub fn hex_dump(bytes: &[u8]) -> String {
    use fmt::Write as _;
    let mut out = String::new();
    let mut offset = 0usize;
    for chunk in bytes.chunks(16) {
        let _ = write!(out, "{offset:08x} ");
        for b in chunk {
            let _ = write!(out, " {b:02x}");
        }
        for _ in chunk.len()..16 {
            out.push_str("   ");
        }
        out.push_str("  |");
        for &b in chunk {
            out.push(if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '.'
            });
        }
        out.push_str("|\n");
        offset = offset.saturating_add(chunk.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATIN1_MSG: &str =
        "MSH|^~\\&|A|B|C|D|2026||ADT^A01|1|P|2.5||||||8859/1\nPID|1||9||MÜLLER^JOSÉ";

    #[test]
    fn names_round_trip_and_unknown_names_are_unsupported() {
        for cs in SUPPORTED {
            assert_eq!(Charset::from_hl7(cs.hl7_name()), Some(cs));
            assert_eq!(cs.to_string(), cs.hl7_name());
        }
        assert_eq!(Charset::from_hl7(" unicode utf-8 "), Some(Charset::Utf8));
        assert_eq!(Charset::from_hl7("UTF-8"), Some(Charset::Utf8));
        assert_eq!(Charset::from_hl7("ISO IR87"), None);
        assert_eq!(Charset::from_hl7("UNICODE UTF-16"), None);
    }

    #[test]
    fn reads_the_first_repetition_of_msh_18() {
        let m = Message::parse("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5||||||8859/15~ISO IR87");
        assert_eq!(Declared::of(&m), Declared::Supported(Charset::Latin9));
        let m = Message::parse("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5");
        assert_eq!(Declared::of(&m), Declared::Undeclared);
        let m = Message::parse("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5||||||GB 18030-2000");
        assert_eq!(
            Declared::of(&m),
            Declared::Unsupported("GB 18030-2000".into())
        );
        assert_eq!(Declared::Unsupported("x".into()).effective(), Charset::Utf8);
    }

    #[test]
    fn latin1_encodes_an_accented_name_in_one_byte_each() {
        let wire = encode_message(LATIN1_MSG).unwrap();
        assert!(wire.ends_with(b"PID|1||9||M\xdcLLER^JOS\xc9\r"));
        let reply = decode_message(&wire);
        assert_eq!(reply.declared, Declared::Supported(Charset::Latin1));
        assert!(reply.is_exact());
        assert!(reply.decoded.text.contains("MÜLLER^JOSÉ"));
    }

    #[test]
    fn latin9_differs_from_latin1_in_eight_places() {
        assert_eq!(
            Charset::Latin9.encode("€Šœ").unwrap(),
            vec![0xA4, 0xA6, 0xBD]
        );
        assert_eq!(Charset::Latin9.decode(&[0xA4, 0xE9]).text, "€é");
        assert!(Charset::Latin9.encode("¤").is_err());
        assert!(Charset::Latin1.encode("€").is_err());
        assert_eq!(Charset::Latin1.decode(&[0xA4]).text, "¤");
    }

    #[test]
    fn utf8_is_unchanged_and_ascii_refuses_non_ascii() {
        let text = "MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5||||||UNICODE UTF-8\nPID|1||9||Ωμέγα";
        let wire = encode_message(text).unwrap();
        assert_eq!(wire, mllp::to_wire(text));
        let err =
            encode_message("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5||||||ASCII\r\nPID|1||9||JOSÉ")
                .unwrap_err();
        assert_eq!(
            err,
            WireError::Unencodable(Unencodable {
                charset: Charset::Ascii,
                line: 1,
                column: 13
            })
        );
        assert!(err.to_string().contains("line 2, column 14"));
        assert!(!err.to_string().contains('É'));
    }

    #[test]
    fn an_unsupported_declaration_is_refused_by_name() {
        let err =
            encode_message("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5||||||ISO IR87\nPID|1").unwrap_err();
        assert_eq!(err, WireError::Unsupported("ISO IR87".into()));
        assert!(err.to_string().contains("ISO IR87"));
    }

    #[test]
    fn undeclared_sends_utf8_and_decodes_leniently() {
        let text = "MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5\nPID|1||9||JOSÉ";
        assert_eq!(encode_message(text).unwrap(), mllp::to_wire(text));
        let reply = decode_message(b"MSH|^~\\&|A\rMSA|AA|1|caf\xe9");
        assert_eq!(reply.declared, Declared::Undeclared);
        assert_eq!(reply.decoded.replaced, 1);
        assert!(!reply.is_exact());
        assert!(reply.decoded.text.ends_with("caf\u{FFFD}"));
    }

    #[test]
    fn an_unsupported_reply_is_flagged_not_exact() {
        let reply = decode_message(b"MSH|^~\\&|A|B|C|D|2026||ACK|1|P|2.5||||||BIG-5\rMSA|AA|1");
        assert_eq!(reply.declared, Declared::Unsupported("BIG-5".into()));
        assert_eq!(reply.charset, Charset::Utf8);
        assert!(!reply.is_exact());
    }

    #[test]
    fn ascii_decode_replaces_high_bytes() {
        let d = Charset::Ascii.decode(b"a\xffb");
        assert_eq!(d.text, "a\u{FFFD}b");
        assert_eq!(d.replaced, 1);
    }

    #[test]
    fn hex_dump_shows_offsets_hex_and_ascii() {
        let dump = hex_dump(b"MSH|\x0b\xe9 0123456789abcdef");
        let mut lines = dump.lines();
        assert_eq!(
            lines.next(),
            Some("00000000  4d 53 48 7c 0b e9 20 30 31 32 33 34 35 36 37 38  |MSH|.. 012345678|")
        );
        assert_eq!(
            lines.next(),
            Some("00000010  39 61 62 63 64 65 66                             |9abcdef|")
        );
        assert_eq!(hex_dump(b""), "");
    }

    #[test]
    fn lone_cr_and_crlf_both_count_as_one_line_break() {
        assert_eq!(Charset::Ascii.first_unencodable("a\r\nb\rcé"), Some((2, 1)));
    }
}

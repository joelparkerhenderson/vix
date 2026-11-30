//! Persisted keyboard macros: named recordings of editor key events.
//!
//! The host records a macro as a `Vec<KeyEvent>`; this module serializes those
//! events to compact text tokens so they can be saved to `macros.toml` and
//! replayed in a later session. Each token is the key plus modifier prefixes
//! (`C-` ctrl, `A-` alt, `S-` shift), e.g. `C-c`, `S-Tab`, `Enter`, `a`.
//!
//! ```toml
//! [[macro]]
//! name = "wrap-parens"
//! keys = ["(", "Right", "Right"]
//! ```
//!
//! The text form is the on-disk contract: tokens must stay stable across
//! versions so an old `macros.toml` still replays. Decoding is lenient (unknown
//! tokens are dropped) so a hand-edited or newer file never aborts a replay.
//! Writes go through `vix_fileops::write_atomic_private` because a macro can
//! contain typed secrets.
//!
//! Owning spec: `crates/vix-macros/spec/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::path::Path;

use serde::{Deserialize, Serialize};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// One saved macro: a display name and its tokenized key sequence.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Macro {
    /// Display name shown in the chooser.
    pub name: String,
    /// Tokenized key events (see module docs), replayed in order.
    pub keys: Vec<String>,
}

/// The `macros.toml` schema: a list of `[[macro]]` tables.
#[derive(Debug, Default, Deserialize, Serialize)]
struct MacrosFile {
    /// The `[[macro]]` array of tables; `default` lets an empty file parse.
    #[serde(default, rename = "macro")]
    macros: Vec<Macro>,
}

/// Encode a key event to a token (`C-`/`A-`/`S-` prefixes + key name).
///
/// Prefix order is always `C-`, `A-`, `S-`. A key code with no token (e.g. a
/// media key) encodes with an empty name; [`encode`] filters those out.
///
/// # Examples
///
/// ```
/// use vix_input::{KeyCode, KeyEvent, KeyModifiers};
/// use vix_macros::{decode_key, encode_key};
/// let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
/// assert_eq!(encode_key(key), "C-c");
/// assert_eq!(decode_key("C-c"), Some(key));
/// ```
#[must_use]
pub fn encode_key(key: KeyEvent) -> String {
    let mut s = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        s.push_str("C-");
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        s.push_str("A-");
    }
    // Shift is implicit in an uppercase char; only record it for named keys.
    let is_char = matches!(key.code, KeyCode::Char(_));
    if key.modifiers.contains(KeyModifiers::SHIFT) && !is_char {
        s.push_str("S-");
    }
    s.push_str(&encode_code(key.code));
    s
}

/// Name for a key code (single chars verbatim; `Space` for `' '`).
fn encode_code(code: KeyCode) -> String {
    match code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Enter => "Enter".to_string(),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::BackTab => "BackTab".to_string(),
        KeyCode::Backspace => "Backspace".to_string(),
        KeyCode::Delete => "Delete".to_string(),
        KeyCode::Esc => "Esc".to_string(),
        KeyCode::Up => "Up".to_string(),
        KeyCode::Down => "Down".to_string(),
        KeyCode::Left => "Left".to_string(),
        KeyCode::Right => "Right".to_string(),
        KeyCode::Home => "Home".to_string(),
        KeyCode::End => "End".to_string(),
        KeyCode::PageUp => "PageUp".to_string(),
        KeyCode::PageDown => "PageDown".to_string(),
        KeyCode::Insert => "Insert".to_string(),
        KeyCode::F(n) => format!("F{n}"),
        // Unmapped codes encode to "" so callers can drop them; a modifier
        // prefix may still precede the empty name (e.g. "C-"), which
        // `decode_key` then rejects.
        _ => String::new(),
    }
}

/// Decode a token back to a key event, or `None` if unrecognized/empty.
#[must_use]
pub fn decode_key(token: &str) -> Option<KeyEvent> {
    let mut rest = token;
    let mut mods = KeyModifiers::NONE;
    // Peel modifier prefixes in any order. A literal `C`, `A` or `S` key is
    // safe: it has no trailing `-`, so it is never mistaken for a prefix.
    loop {
        if let Some(r) = rest.strip_prefix("C-") {
            mods |= KeyModifiers::CONTROL;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("A-") {
            mods |= KeyModifiers::ALT;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("S-") {
            mods |= KeyModifiers::SHIFT;
            rest = r;
        } else {
            break;
        }
    }
    let code = decode_code(rest)?;
    Some(KeyEvent::new(code, mods))
}

/// Parse a key-code name (the inverse of [`encode_code`]).
fn decode_code(name: &str) -> Option<KeyCode> {
    let code = match name {
        "" => return None,
        "Space" => KeyCode::Char(' '),
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "BackTab" => KeyCode::BackTab,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Esc" => KeyCode::Esc,
        "Up" => KeyCode::Up,
        "Down" => KeyCode::Down,
        "Left" => KeyCode::Left,
        "Right" => KeyCode::Right,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "Insert" => KeyCode::Insert,
        // `F` followed by digits is a function key; a lone `F` falls through to
        // the single-character case below.
        f if f.starts_with('F') && f.len() > 1 => {
            let n: u8 = f.strip_prefix('F')?.parse().ok()?;
            KeyCode::F(n)
        }
        other => {
            let mut chars = other.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None; // multi-char, not a known name
            }
            KeyCode::Char(c)
        }
    };
    Some(code)
}

/// Tokenize a recorded key sequence (dropping any unencodable events).
///
/// Round-trips with [`decode`] for every event [`encode_key`] can name.
#[must_use]
pub fn encode(keys: &[KeyEvent]) -> Vec<String> {
    keys.iter()
        .map(|k| encode_key(*k))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Decode tokens back to key events (dropping any unrecognized tokens).
#[must_use]
pub fn decode(tokens: &[String]) -> Vec<KeyEvent> {
    tokens.iter().filter_map(|t| decode_key(t)).collect()
}

/// Load all saved macros from `path` (empty when missing or unparseable).
///
/// Errors are swallowed deliberately: a corrupt `macros.toml` just shows no
/// macros. Note that a later [`upsert`] then rewrites the file from that empty
/// list, discarding the unparseable content.
#[must_use]
pub fn load(path: &Path) -> Vec<Macro> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<MacrosFile>(&text).ok())
        .map_or_default(|f| f.macros)
}

/// Insert or replace `mac` (by name) in `path`, creating the file if needed.
///
/// # Errors
/// Returns an error if the file cannot be written or serialized.
pub fn upsert(path: &Path, mac: Macro) -> std::io::Result<()> {
    // Read-modify-write: replace by name so re-recording a macro under the
    // same name updates it in place (keeping its position in the list).
    let mut macros = load(path);
    if let Some(existing) = macros.iter_mut().find(|m| m.name == mac.name) {
        *existing = mac;
    } else {
        macros.push(mac);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let body = toml::to_string(&MacrosFile { macros })
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    // `_private`: a recorded macro can carry literally-typed text (T133) --
    // a brand-new macros.toml is created owner-only rather than at the
    // process's default mode. Also atomic (write-temp-then-rename), fixing
    // a latent tear risk the plain `fs::write` this replaces never guarded
    // against.
    vix_fileops::write_atomic_private(path, body.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn round_trips_chars_named_and_modifiers() {
        let keys = vec![
            k(KeyCode::Char('a'), KeyModifiers::NONE),
            k(KeyCode::Char('c'), KeyModifiers::CONTROL),
            k(KeyCode::Char(' '), KeyModifiers::NONE),
            k(KeyCode::Tab, KeyModifiers::SHIFT),
            k(KeyCode::Enter, KeyModifiers::NONE),
            k(KeyCode::Left, KeyModifiers::ALT),
            k(KeyCode::F(5), KeyModifiers::NONE),
        ];
        let tokens = encode(&keys);
        assert_eq!(
            tokens,
            vec!["a", "C-c", "Space", "S-Tab", "Enter", "A-Left", "F5"]
        );
        assert_eq!(decode(&tokens), keys);
    }

    #[test]
    fn upsert_writes_and_replaces_by_name() {
        let path = std::env::temp_dir().join(format!("vix-macros-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        upsert(
            &path,
            Macro {
                name: "m".into(),
                keys: vec!["a".into()],
            },
        )
        .unwrap();
        upsert(
            &path,
            Macro {
                name: "n".into(),
                keys: vec!["b".into()],
            },
        )
        .unwrap();
        // Re-saving "m" replaces rather than duplicates.
        upsert(
            &path,
            Macro {
                name: "m".into(),
                keys: vec!["x".into(), "y".into()],
            },
        )
        .unwrap();
        let macros = load(&path);
        assert_eq!(macros.len(), 2);
        let m = macros.iter().find(|m| m.name == "m").unwrap();
        assert_eq!(m.keys, vec!["x".to_string(), "y".to_string()]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    #[cfg(unix)]
    fn upsert_creates_a_new_file_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        // A recorded macro can carry literally-typed text (T133): a
        // brand-new macros.toml must not be left at the process's default
        // (umask) mode.
        let path =
            std::env::temp_dir().join(format!("vix-macros-mode-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        upsert(
            &path,
            Macro {
                name: "m".into(),
                keys: vec!["a".into()],
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn decode_skips_unknown_tokens() {
        assert!(decode_key("").is_none());
        assert!(decode_key("Nonsense").is_none());
        assert_eq!(
            decode(&["x".to_string(), "??".to_string()]),
            vec![k(KeyCode::Char('x'), KeyModifiers::NONE)]
        );
        // Round-trip every special named key code.
        let specials = [
            KeyCode::Char(' '),
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Esc,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
            KeyCode::F(12),
            KeyCode::Char('F'),
        ];
        for code in specials {
            let ev = k(code, KeyModifiers::NONE);
            let tok = encode_key(ev);
            assert_eq!(decode_key(&tok), Some(ev), "round-trip {code:?} ({tok})");
        }
        assert!(decode_key("Fnotnum").is_none());
    }
}

#![no_main]
use libfuzzer_sys::fuzz_target;
use vix_editorconfig::modeline::{Modeline, parse};

/// `MAX_WIDTH` and `MAX_COLUMN` in `vix-editorconfig/src/modeline.rs`.
const MAX_WIDTH: usize = 16;
const MAX_COLUMN: usize = 1000;

/// Whatever a file says, the widths a modeline yields are usable.
fn check(m: &Modeline) {
    for w in [m.tab_width, m.indent_size].into_iter().flatten() {
        assert!((1..=MAX_WIDTH).contains(&w), "{m:?}");
    }
    if let Some(c) = m.wrap_column {
        assert!((1..=MAX_COLUMN).contains(&c), "{m:?}");
    }
    if let Some(s) = m.indent_string() {
        assert!(
            s == "\t" || (!s.is_empty() && s.len() <= MAX_WIDTH && s.bytes().all(|b| b == b' ')),
            "{s:?}"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let mid = text.floor_char_boundary(text.len() / 2);
        let (head, tail) = text.split_at(mid);
        check(&parse(head, tail, 5));
        let whole = parse(text, "", 5);
        check(&whole);
        // `lines == 0` turns modelines off whatever the text holds.
        assert!(parse(text, text, 0).is_empty());
        // Parsing is deterministic.
        assert_eq!(parse(text, "", 5), whole);
    }
});

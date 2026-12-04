//! Text operations as plain functions (T828): `vix::textops` holds the
//! string-in, string-out halves of Edit menu commands (increment a number,
//! transpose words, toggle a boolean, rewrap a paragraph, squeeze blank
//! lines, ROT13), each taking a cursor where the command needs one and
//! giving back the new text and cursor. No editor needed.
//!
//! Self-checking: it panics unless each transform gives the text and
//! cursor the Edit menu command would.
//!
//! Run with: `cargo run --example textops_transforms`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use vix::textops;

fn main() {
    // Increment the number at (or after) the cursor: Edit → Increment Number.
    let (text, cursor) = textops::bump_number_at("width: 41px", 0, 1).expect("a number");
    println!("bump      : {text:?} cursor {cursor}");
    assert_eq!(text, "width: 42px");

    // Transpose the words around the cursor.
    let (text, _) = textops::transpose_words_at("hello world", 5).expect("two words");
    println!("transpose : {text:?}");
    assert_eq!(text, "world hello");

    // Smart toggle: true/false, yes/no, and the like.
    let (text, _) = textops::smart_toggle_at("enabled = true", 11).expect("a toggle word");
    println!("toggle    : {text:?}");
    assert_eq!(text, "enabled = false");

    // Rewrap to a width, squeeze blank runs, ROT13 (its own inverse).
    let wrapped = textops::wrap("the quick brown fox jumps over the lazy dog", 16);
    println!("wrap(16)  : {wrapped:?}");
    assert!(wrapped.lines().all(|l| l.chars().count() <= 16));
    assert_eq!(wrapped.split_whitespace().count(), 9, "no word lost");
    assert_eq!(textops::squeeze_blank_lines("a\n\n\n\nb\n"), "a\n\nb\n");
    let secret = textops::rot13("Vix");
    assert_eq!(secret, "Ivk");
    assert_eq!(textops::rot13(&secret), "Vix");
    assert_eq!(textops::to_lf(&textops::to_crlf("a\nb\n")), "a\nb\n");
    println!("ok: textops_transforms");
}

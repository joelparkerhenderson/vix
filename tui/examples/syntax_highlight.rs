//! Syntax-highlight a string with the editor's own Tree-sitter highlighter
//! (`vix_editor_core::code::Code`, T828): no file, no editor widget, no
//! terminal. `highlight_interval` maps each capture to a value of your
//! choosing; here, the capture's own name.
//!
//! Self-checking: it panics if `fn` is not a keyword, `42` not a number,
//! or the comment not a comment. A build without the Rust grammar
//! (`--no-default-features`) says so and checks nothing.
//!
//! Run with: `cargo run --example syntax_highlight`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::collections::HashMap;

use vix::editor_core::code::Code;

const SOURCE: &str =
    "fn main() {\n    let answer = 42; // the answer\n    println!(\"{answer}\");\n}\n";

fn main() {
    let code = Code::new(SOURCE, "rust", None).expect("set up the Rust highlighter");
    if !code.is_highlight() {
        println!("this build has no Rust grammar (lang features off); nothing to check");
        return;
    }
    // The theme map: capture name (as the grammar's `highlights.scm` names
    // it) -> any Copy value. The editor maps names to colors; this maps each
    // to a short class name so the spans can be printed and checked. A
    // capture the map does not name is not returned.
    let theme: HashMap<String, &str> = [
        ("keyword", "keyword"),
        ("function", "function"),
        ("function.macro", "macro"),
        ("constant.numeric.integer", "number"),
        ("comment", "comment"),
        ("string", "string"),
        ("variable", "variable"),
    ]
    .into_iter()
    .map(|(capture, class)| (capture.to_string(), class))
    .collect();
    let spans = code.highlight_interval(0, SOURCE.len(), &theme);

    // Spans come longest first; the painter lets shorter ones win, so the
    // innermost capture of a byte range is the last span covering it.
    let class_of = |needle: &str| -> Option<&str> {
        let start = SOURCE.find(needle)?;
        let end = start + needle.len();
        spans
            .iter()
            .rev()
            .find(|(s, e, _)| *s <= start && end <= *e)
            .map(|(_, _, name)| *name)
    };
    for (s, e, name) in &spans {
        println!("{s:>3}..{e:<3} {name:<9} {:?}", &SOURCE[*s..*e]);
    }
    assert_eq!(class_of("fn"), Some("keyword"));
    assert_eq!(class_of("42"), Some("number"));
    assert_eq!(class_of("// the answer"), Some("comment"));
    println!("ok: syntax_highlight");
}

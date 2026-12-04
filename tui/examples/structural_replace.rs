//! Structural search and replace (T828, T201): a pattern with holes
//! (`$X` one balanced unit, `$$X` a run of tokens) matched token by token,
//! so spacing does not matter and brackets stay balanced. This turns every
//! `assert!(a == b)` into `assert_eq!(a, b)`, keeping each operand's own
//! text.
//!
//! Self-checking: it panics unless all three asserts are found, including
//! the one spread over two lines and the one with a call in its operand.
//!
//! Run with: `cargo run --example structural_replace`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use vix_structural_replace::{Pattern, render_replacement};

const SOURCE: &str = "assert!(total == 3);\nassert!( f(a, b)==g(c) );\nassert!(name ==\n    \"vix\");\nassert!(ready);\n";

fn main() {
    let pattern = Pattern::compile("assert!($$A == $$B)").expect("compile the pattern");
    let matches = pattern.find_all(SOURCE);
    assert_eq!(matches.len(), 3, "the plain assert!(ready) is not a match");

    // Replace from the last match back, so earlier offsets stay valid.
    let mut out = SOURCE.to_string();
    for m in matches.iter().rev() {
        let replacement = render_replacement("assert_eq!($A, $B)", SOURCE, m);
        println!("{:?} -> {replacement:?}", &SOURCE[m.start..m.end]);
        out.replace_range(m.start..m.end, &replacement);
    }
    print!("{out}");
    assert_eq!(
        out,
        "assert_eq!(total, 3);\nassert_eq!(f(a, b), g(c));\nassert_eq!(name, \"vix\");\nassert!(ready);\n"
    );
    println!("ok: structural_replace");
}

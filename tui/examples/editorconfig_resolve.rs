//! `EditorConfig` and modelines (T828): `vix_editorconfig::resolve` walks up
//! from a file to the nearest `root = true`, nearer files and later
//! sections winning, and `modeline::parse` reads the settings a file
//! states in its own first and last lines. Both feed the indent Tab inserts.
//!
//! Self-checking: it panics unless each file resolves to the indent its
//! sections give it. The files live in a scratch folder of its own.
//!
//! Run with: `cargo run --example editorconfig_resolve`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::fs;

use vix::editorconfig::{modeline, resolve};

fn main() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-example-editorconfig-{}", std::process::id()));
    fs::create_dir_all(dir.join("docs")).expect("create scratch dir");
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n\n[*]\nindent_style = space\nindent_size = 4\ninsert_final_newline = true\n\n[Makefile]\nindent_style = tab\n\n[*.{js,json}]\nindent_size = 2\n",
    )
    .expect("write root .editorconfig");
    fs::write(
        dir.join("docs/.editorconfig"),
        "[*.md]\nindent_size = 3\ntrim_trailing_whitespace = false\n",
    )
    .expect("write nested .editorconfig");

    let cases = [
        ("main.py", Some("    ")),
        ("Makefile", Some("\t")),
        ("package.json", Some("  ")),
        ("docs/guide.md", Some("   ")),
    ];
    for (file, want) in cases {
        let r = resolve(&dir.join(file));
        println!(
            "{file:<14} indent {:?}  final newline {:?}  trim {:?}",
            r.indent_string(),
            r.insert_final_newline,
            r.trim_trailing_whitespace
        );
        assert_eq!(r.indent_string().as_deref(), want, "{file}");
        assert_eq!(r.insert_final_newline, Some(true), "{file} inherits [*]");
    }
    assert_eq!(
        resolve(&dir.join("docs/guide.md")).trim_trailing_whitespace,
        Some(false)
    );

    // A file's own modeline: Vim's on the last line here.
    let text = "print('hi')\n# vim: set expandtab shiftwidth=2 tabstop=8:\n";
    let lines = text.lines().count();
    let m = modeline::parse(text, text, lines);
    println!("modeline       indent {:?}", m.indent_string());
    assert_eq!(m.indent_string().as_deref(), Some("  "));

    fs::remove_dir_all(&dir).ok();
    println!("ok: editorconfig_resolve");
}

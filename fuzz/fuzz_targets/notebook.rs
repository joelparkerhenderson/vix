//! Fuzz the notebook reader and writer (`vix-jupyter-core::notebook`, T804).
//!
//! An `.ipynb` is a file somebody else wrote. Reading must be total; a
//! notebook that reads must save back to exactly its own text while nothing
//! is edited; and after every kind of edit the saved text must read again
//! with the same cells.

#![no_main]

use libfuzzer_sys::fuzz_target;
use vix_jupyter_core::notebook::{self, CellKind, Notebook};
use vix_jupyter_core::{Output, StreamName};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(mut nb) = Notebook::parse(text) else {
        return;
    };
    assert_eq!(nb.to_text(), text);
    let _ = notebook::plain_text(&nb);
    for cell in nb.cells() {
        for output in cell.outputs() {
            let _ = notebook::shown(output);
        }
    }
    let n = nb.len();
    for i in 0..n {
        let source = nb.cell(i).map(|c| c.source()).unwrap_or_default();
        nb.set_source(i, &format!("{source}x"));
        nb.split(i, 1);
    }
    nb.insert(0, &CellKind::Markdown);
    nb.merge_next(0);
    nb.push_output(
        0,
        &Output::Stream {
            name: StreamName::Stdout,
            text: "out\n".into(),
        },
    );
    nb.clear_all_outputs();
    let saved = nb.to_text();
    let again = Notebook::parse(&saved).expect("a saved notebook reads back");
    assert_eq!(again.len(), nb.len());
    for (a, b) in again.cells().iter().zip(nb.cells()) {
        assert_eq!(a.value(), b.value());
    }
});

//! Criterion benchmarks for `vix-editor-core`'s hot paths that the
//! `vix-tui` benches do not reach on their own: the undo tree's `push`
//! (every edit batch goes through it, and it prunes to a cap), multi-cursor
//! "select all occurrences" plus typing at every caret, and drawing a soft-wrapped
//! viewport. Inputs are generated in code, deterministically; nothing is read
//! from disk or the network. Run with `cargo bench -p vix-editor-core`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::widgets::Widget;
use std::fmt::Write as _;
use std::hint::black_box;
use vix_editor_core::code::{Edit, EditBatch, EditKind};
use vix_editor_core::editor::Editor;
use vix_editor_core::history::History;

/// A one-character insert, the batch a keystroke records.
fn keystroke(offset: usize) -> EditBatch {
    let mut batch = EditBatch::new();
    batch.edits.push(Edit {
        kind: EditKind::Insert {
            offset,
            text: "x".to_string(),
        },
    });
    batch
}

/// A code-shaped buffer of `lines` lines with the word `needle` on every
/// tenth line, so "select all occurrences" finds `lines / 10` matches.
fn code(lines: usize) -> String {
    let mut out = String::with_capacity(lines * 36);
    for i in 0..lines {
        if i % 10 == 0 {
            writeln!(out, "    let needle = item_{i}(value);").unwrap();
        } else {
            writeln!(out, "    let other_{i} = value + {i};").unwrap();
        }
    }
    out
}

/// Prose with long lines (about 330 columns each), so a 200-column viewport
/// wraps every line into two rows.
fn long_lines(lines: usize) -> String {
    let sentence =
        "The quick brown fox jumps over the lazy dog while the five boxing wizards jump quickly. ";
    let mut out = String::with_capacity(lines * 340);
    for i in 0..lines {
        write!(out, "{i:>6} ").unwrap();
        for _ in 0..3 {
            out.push_str(sentence);
        }
        out.push('\n');
    }
    out
}

/// `History::push` in steady state, at the editor's own cap of 1,000 live
/// states. `linear` is plain typing (the O(1) stem-pruning path). `branchy`
/// undoes once before every push, so each push adds a branch and pruning has
/// to find a leaf to drop; it is measured after 1,000 and after 20,000 earlier
/// pushes, since pruned slots are tombstoned, not reused.
fn bench_history(c: &mut Criterion) {
    let mut group = c.benchmark_group("core/history_push");
    group.bench_function("linear", |b| {
        let mut history = History::new(1000);
        for i in 0..2000 {
            history.push(keystroke(i));
        }
        let mut i = 0;
        b.iter(|| {
            i += 1;
            history.push(black_box(keystroke(i)));
        });
    });
    for prior in [1_000_usize, 20_000] {
        group.bench_function(BenchmarkId::new("branchy", prior), |b| {
            let mut history = History::new(1000);
            for i in 0..prior {
                if i % 2 == 1 {
                    history.undo();
                }
                history.push(keystroke(i));
            }
            let mut i = 0;
            b.iter(|| {
                i += 1;
                history.undo();
                history.push(black_box(keystroke(i)));
            });
        });
    }
    group.finish();
}

/// An editor over `text` with the cursor on the first `needle`. Plain text,
/// so no Tree-sitter parse runs in the setup.
fn editor_on_needle(text: &str) -> Editor {
    let mut ed = Editor::new("text", text, Vec::new()).unwrap();
    ed.set_cursor(text.find("needle").unwrap() + 1);
    ed
}

/// Select every occurrence of the word under the cursor (`lines / 10`
/// carets), then type one character at all of them.
fn bench_multicursor(c: &mut Criterion) {
    let mut group = c.benchmark_group("core/multicursor");
    group.sample_size(10);
    for lines in [10_000_usize, 100_000] {
        let text = code(lines);
        group.bench_function(BenchmarkId::new("add_all_occurrences", lines), |b| {
            b.iter_batched(
                || editor_on_needle(&text),
                |mut ed| {
                    ed.add_all_occurrences();
                    ed
                },
                BatchSize::PerIteration,
            );
        });
        group.bench_function(BenchmarkId::new("multi_insert", lines), |b| {
            b.iter_batched(
                || {
                    let mut ed = editor_on_needle(&text);
                    ed.add_all_occurrences();
                    assert_eq!(ed.caret_count(), lines / 10);
                    ed
                },
                |mut ed| {
                    ed.multi_insert("x");
                    ed
                },
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

/// One 200x50 frame of the editor widget with soft wrap on, at the top,
/// middle and end of the buffer; `nowrap` is the same frame without it.
/// The cost should stay flat as the buffer grows.
fn bench_render(c: &mut Criterion) {
    let mut group = c.benchmark_group("core/render");
    let area = Rect::new(0, 0, 200, 50);
    for lines in [10_000_usize, 100_000] {
        let text = long_lines(lines);
        let mut ed = Editor::new("text", &text, Vec::new()).unwrap();
        for (place, line) in [("top", 0), ("middle", lines / 2), ("end", lines - 30)] {
            for wrap in [true, false] {
                ed.set_soft_wrap(wrap);
                let name = format!("{}_{place}", if wrap { "wrap" } else { "nowrap" });
                group.bench_function(BenchmarkId::new(name, lines), |b| {
                    ed.set_cursor_line(line);
                    ed.set_offset_y(line);
                    let mut buf = Buffer::empty(area);
                    b.iter(|| {
                        buf.reset();
                        (&ed).render(area, &mut buf);
                        black_box(&buf);
                    });
                });
            }
        }
    }
    group.finish();
}

criterion_group!(benches, bench_history, bench_multicursor, bench_render);
criterion_main!(benches);

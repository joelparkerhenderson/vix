//! Criterion benchmarks for `vix-textops` at buffer sizes the `vix-tui`
//! `text_ops` bench (100 and 2,000 lines) does not reach: the unit builders
//! the Vi and Helix motions call on every keystroke (`line_ranges`,
//! `word_units`, `paragraph_units`, `sentence_starts`), the whole-word
//! search behind highlight-word, the symbol scan behind the breadcrumb, and
//! the whole-buffer cleanup, at 10,000 and 100,000 lines. Inputs are generated
//! in code. Run with `cargo bench -p vix-textops`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::fmt::Write as _;
use std::hint::black_box;

/// Mixed prose and code, `lines` lines: sentences, blank-line paragraph
/// breaks, a function declaration every 20 lines (for `symbols`) and some
/// trailing white space (for `cleanup`).
fn mixed(lines: usize) -> String {
    let mut out = String::with_capacity(lines * 60);
    for i in 0..lines {
        match i % 20 {
            0 => writeln!(out, "pub fn item_{i}(value: usize) -> usize {{").unwrap(),
            9 | 19 => out.push('\n'),
            7 => writeln!(out, "    let word = value + {i};   ").unwrap(),
            _ => out.push_str("The quick brown fox jumps over the word. Pack my box with jugs.\n"),
        }
    }
    out
}

fn bench_units(c: &mut Criterion) {
    let mut group = c.benchmark_group("textops/units");
    group.sample_size(20);
    for lines in [10_000_usize, 100_000] {
        let text = mixed(lines);
        let chars: Vec<char> = text.chars().collect();
        group.bench_function(BenchmarkId::new("line_ranges", lines), |b| {
            b.iter(|| black_box(vix_textops::line_ranges(black_box(&chars))));
        });
        group.bench_function(BenchmarkId::new("word_units", lines), |b| {
            b.iter(|| black_box(vix_textops::word_units(black_box(&chars))));
        });
        group.bench_function(BenchmarkId::new("paragraph_units", lines), |b| {
            b.iter(|| black_box(vix_textops::paragraph_units(black_box(&chars))));
        });
        group.bench_function(BenchmarkId::new("sentence_starts", lines), |b| {
            b.iter(|| black_box(vix_textops::sentence_starts(black_box(&text))));
        });
        group.bench_function(BenchmarkId::new("whole_word_matches", lines), |b| {
            b.iter(|| {
                black_box(vix_textops::whole_word_matches(
                    [black_box(text.as_str())],
                    "word",
                    10_000,
                ))
            });
        });
        group.bench_function(BenchmarkId::new("symbols", lines), |b| {
            b.iter(|| black_box(vix_textops::symbols(black_box(&text))));
        });
        group.bench_function(BenchmarkId::new("cleanup", lines), |b| {
            b.iter(|| black_box(vix_textops::cleanup::cleanup(black_box(&text))));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_units);
criterion_main!(benches);

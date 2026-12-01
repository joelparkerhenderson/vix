//! Criterion benchmarks for `wrap_line`, which the welcome and AI panels run
//! on every paragraph of a message on every frame: a 1,000-character and a
//! 100,000-character paragraph at 80 columns, and a 100,000-character word
//! that has to be hard-broken. Inputs are generated in code. Run with
//! `cargo bench -p vix-greedy-wrap`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use vix_greedy_wrap::wrap_line;

/// A paragraph of about `chars` characters of ordinary words.
fn paragraph(chars: usize) -> String {
    let words = [
        "lorem",
        "ipsum",
        "dolor",
        "sit",
        "amet,",
        "consectetur",
        "adipiscing",
        "elit",
    ];
    let mut out = String::with_capacity(chars + 16);
    let mut i = 0;
    while out.len() < chars {
        out.push_str(words[i % words.len()]);
        out.push(' ');
        i += 1;
    }
    out
}

fn bench_wrap(c: &mut Criterion) {
    let mut group = c.benchmark_group("greedy_wrap");
    for chars in [1_000_usize, 100_000] {
        let text = paragraph(chars);
        group.bench_function(BenchmarkId::new("words", chars), |b| {
            b.iter(|| black_box(wrap_line(black_box(&text), 80)));
        });
    }
    let long_word = "x".repeat(100_000);
    group.bench_function(BenchmarkId::new("one_long_word", 100_000), |b| {
        b.iter(|| black_box(wrap_line(black_box(&long_word), 80)));
    });
    group.finish();
}

criterion_group!(benches, bench_wrap);
criterion_main!(benches);

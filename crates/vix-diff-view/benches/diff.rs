//! Criterion benchmarks for the diff views, which recompute from both whole
//! buffers whenever either side changes: the side-by-side model's hunks
//! (`compare::hunks`) and the unified overlay with word-level emphasis
//! (`build`), for a lightly edited file (one changed line in 100) at 10,000
//! and 100,000 lines, and for a 2,000-line file rewritten on every line (the
//! word diff's worst case). Inputs are generated in code. Run with
//! `cargo bench -p vix-diff-view`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::fmt::Write as _;
use std::hint::black_box;

/// `lines` source-shaped lines; line `i` is changed when `edit(i)`.
fn text(lines: usize, edit: impl Fn(usize) -> bool) -> String {
    let mut out = String::with_capacity(lines * 40);
    for i in 0..lines {
        if edit(i) {
            writeln!(out, "    let renamed_{i} = other(value) * {i};").unwrap();
        } else {
            writeln!(out, "    let item_{i} = compute(value) + {i};").unwrap();
        }
    }
    out
}

fn bench_diff(c: &mut Criterion) {
    let mut group = c.benchmark_group("diff_view");
    group.sample_size(10);
    for lines in [10_000_usize, 100_000] {
        let old = text(lines, |_| false);
        let new = text(lines, |i| i % 100 == 50);
        group.bench_function(BenchmarkId::new("hunks_light", lines), |b| {
            b.iter(|| {
                black_box(vix_diff_view::compare::hunks(
                    black_box(&old),
                    black_box(&new),
                ))
            });
        });
        group.bench_function(BenchmarkId::new("build_light", lines), |b| {
            b.iter(|| black_box(vix_diff_view::build(black_box(&old), black_box(&new))));
        });
    }
    let old = text(2_000, |_| false);
    let new = text(2_000, |_| true);
    group.bench_function(BenchmarkId::new("hunks_rewrite", 2_000), |b| {
        b.iter(|| {
            black_box(vix_diff_view::compare::hunks(
                black_box(&old),
                black_box(&new),
            ))
        });
    });
    group.bench_function(BenchmarkId::new("build_rewrite", 2_000), |b| {
        b.iter(|| black_box(vix_diff_view::build(black_box(&old), black_box(&new))));
    });
    group.finish();
}

criterion_group!(benches, bench_diff);
criterion_main!(benches);

//! Criterion benchmarks for Review: parsing a large `git diff` (redone when
//! the range is refreshed) and laying it out for the two-pane view and the
//! inline view (redone on each refresh and resize), for 20- and 200-file diffs
//! of about 10,000 and 100,000 lines. Inputs are generated in code. Run with
//! `cargo bench -p vix-review`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::fmt::Write as _;
use std::hint::black_box;
use vix_review::Review;

/// A unified diff of `files` files, each with `hunks` hunks of 20 context,
/// 30 removed and 50 added lines.
fn diff(files: usize, hunks: usize) -> String {
    let mut out = String::new();
    for f in 0..files {
        writeln!(out, "diff --git a/src/file_{f}.rs b/src/file_{f}.rs").unwrap();
        writeln!(
            out,
            "index 1111111..2222222 100644\n--- a/src/file_{f}.rs\n+++ b/src/file_{f}.rs"
        )
        .unwrap();
        for h in 0..hunks {
            let start = h * 200 + 1;
            writeln!(out, "@@ -{start},50 +{start},70 @@ fn item_{h}()").unwrap();
            for i in 0..10 {
                writeln!(out, "     let context_{i} = {i};").unwrap();
            }
            for i in 0..30 {
                writeln!(out, "-    let old_{i} = compute({i});").unwrap();
            }
            for i in 0..50 {
                writeln!(out, "+    let new_{i} = compute({i}) + 1;").unwrap();
            }
            for i in 0..10 {
                writeln!(out, "     let tail_{i} = {i};").unwrap();
            }
        }
    }
    out
}

fn bench_review(c: &mut Criterion) {
    let mut group = c.benchmark_group("review");
    group.sample_size(10);
    // 20 or 200 files x 5 hunks x 100 lines: about 10,000 or 100,000 diff lines.
    for files in [20_usize, 200] {
        let lines = files * 500;
        let text = diff(files, 5);
        group.bench_function(BenchmarkId::new("parse", lines), |b| {
            b.iter(|| black_box(Review::new("main..feature", black_box(&text))));
        });
        let review = Review::new("main..feature", &text);
        group.bench_function(BenchmarkId::new("side_by_side", lines), |b| {
            b.iter(|| black_box(review.side_by_side()));
        });
        group.bench_function(BenchmarkId::new("render", lines), |b| {
            b.iter(|| black_box(review.render()));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_review);
criterion_main!(benches);

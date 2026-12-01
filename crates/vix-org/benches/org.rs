//! Criterion benchmarks for the Org functions that rescan the whole buffer:
//! the fold ranges recomputed after an edit, the headline list behind
//! refile and goto, the checkbox and cookie statistics update, a TODO cycle
//! (which rebuilds the text) and the HTML export, at 10,000 and 100,000
//! lines. Inputs are generated in code. Run with `cargo bench -p vix-org`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::fmt::Write as _;
use std::hint::black_box;

/// An Org outline of about `lines` lines: three levels of headlines with
/// TODO keywords, statistics cookies, property drawers, checkboxes and prose.
fn outline(lines: usize) -> String {
    let mut out = String::with_capacity(lines * 30);
    let mut have = 0;
    let mut i = 0;
    while have < lines {
        writeln!(out, "* TODO Project {i} [/]").unwrap();
        out.push_str(":PROPERTIES:\n:ID: p-");
        writeln!(out, "{i}\n:END:").unwrap();
        writeln!(out, "** Task {i}.1 [%]").unwrap();
        out.push_str("- [X] first step\n- [ ] second step\n- [ ] third step\n");
        writeln!(out, "*** DONE Note {i} :work:").unwrap();
        out.push_str("Some /emphasis/ and *bold* prose with a [[https://example.com][link]].\n\n");
        have += 11;
        i += 1;
    }
    out
}

fn bench_org(c: &mut Criterion) {
    let mut group = c.benchmark_group("org");
    group.sample_size(10);
    for lines in [10_000_usize, 100_000] {
        let text = outline(lines);
        let split: Vec<&str> = text.lines().collect();
        let middle = split.len() / 2 / 11 * 11;
        group.bench_function(BenchmarkId::new("fold_ranges", lines), |b| {
            b.iter(|| black_box(vix_org::fold_ranges(black_box(&split))));
        });
        group.bench_function(BenchmarkId::new("headlines", lines), |b| {
            b.iter(|| black_box(vix_org::headlines(black_box(&text))));
        });
        group.bench_function(BenchmarkId::new("update_statistics", lines), |b| {
            b.iter(|| black_box(vix_org::update_statistics(black_box(&text))));
        });
        group.bench_function(BenchmarkId::new("cycle_todo", lines), |b| {
            b.iter(|| black_box(vix_org::cycle_todo(black_box(&text), middle).unwrap()));
        });
        group.bench_function(BenchmarkId::new("to_html", lines), |b| {
            b.iter(|| black_box(vix_org::to_html(black_box(&text))));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_org);
criterion_main!(benches);

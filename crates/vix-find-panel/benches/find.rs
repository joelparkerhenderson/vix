//! Criterion benchmarks for find and replace over large buffers: every match
//! of a plain and a regex pattern (the find bar recomputes them on each
//! keystroke of the query), the next match from near the end of the buffer
//! (F3), replace-all, and the Ex `:%s` planner and applier, at 100,000 and
//! 1,000,000 lines. Inputs are generated in code. Run with
//! `cargo bench -p vix-find-panel`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use regex::Regex;
use std::fmt::Write as _;
use std::hint::black_box;
use vix_find_panel::substitute;

/// `lines` lines with `needle` on every tenth one and some non-ASCII text, so
/// the byte-to-char conversion has real work.
fn haystack(lines: usize) -> String {
    let mut out = String::with_capacity(lines * 34);
    for i in 0..lines {
        if i % 10 == 0 {
            writeln!(out, "let needle_{i} = compute(value, {i});").unwrap();
        } else {
            writeln!(out, "    let café_{i} = value + {i};").unwrap();
        }
    }
    out
}

fn bench_find(c: &mut Criterion) {
    let mut group = c.benchmark_group("find_panel");
    group.sample_size(10);
    let plain = Regex::new(&regex::escape("needle")).unwrap();
    let complex = Regex::new(r"let\s+\w+_\d+\s*=").unwrap();
    let sub = substitute::parse("%s/needle/pin/g").unwrap().unwrap();
    for lines in [100_000_usize, 1_000_000] {
        let text = haystack(lines);
        let near_end = text.chars().count() - 400;
        group.bench_function(BenchmarkId::new("matches_plain", lines), |b| {
            b.iter(|| black_box(vix_find_panel::matches(black_box(&text), &plain)));
        });
        group.bench_function(BenchmarkId::new("matches_regex", lines), |b| {
            b.iter(|| black_box(vix_find_panel::matches(black_box(&text), &complex)));
        });
        group.bench_function(BenchmarkId::new("next_match_near_end", lines), |b| {
            b.iter(|| {
                black_box(vix_find_panel::next_match(
                    black_box(&text),
                    &plain,
                    near_end,
                ))
            });
        });
        group.bench_function(BenchmarkId::new("replace_all", lines), |b| {
            b.iter(|| {
                black_box(vix_find_panel::replace_all(
                    black_box(&text),
                    &plain,
                    false,
                    "pin",
                ))
            });
        });
        group.bench_function(BenchmarkId::new("substitute_plan_apply", lines), |b| {
            b.iter(|| {
                let ranges = substitute::plan(black_box(&text), &sub, 0);
                black_box(substitute::apply(&text, &ranges, &sub.replacement))
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_find);
criterion_main!(benches);

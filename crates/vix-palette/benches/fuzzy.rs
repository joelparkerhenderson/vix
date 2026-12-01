//! Criterion benchmarks for the palette's fuzzy matcher at Quick Open's real
//! scale: `fuzzy_score` runs once per indexed path on every keystroke, and
//! the index holds up to 150,000 files. Ranks 10,000 and 100,000 generated
//! paths for a one-letter, a short and a multi-term query (the ASCII fast
//! path), and 10,000 non-ASCII paths (the general path). Inputs are
//! generated in code. Run with `cargo bench -p vix-palette`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use vix_palette::fuzzy_score;

/// A file index shaped like a large workspace: nested crate paths with mixed
/// extensions. `accent` puts a non-ASCII directory in every path.
fn paths(n: usize, accent: bool) -> Vec<String> {
    let crates = [
        "editor-core",
        "menu",
        "palette",
        "db",
        "org",
        "find-panel",
        "diff-view",
    ];
    let dirs = ["src", "tests", "benches", "spec", "src/app"];
    let stems = ["lib", "mod", "state", "render", "parse", "widget", "index"];
    let exts = ["rs", "md", "toml", "json"];
    (0..n)
        .map(|i| {
            format!(
                "crates/vix-{}/{}{}/{}_{i}.{}",
                crates[i % crates.len()],
                dirs[i / 7 % dirs.len()],
                if accent { "/données" } else { "" },
                stems[i / 3 % stems.len()],
                exts[i % exts.len()],
            )
        })
        .collect()
}

/// Score every path and keep the matches sorted best first, as Quick Open does.
fn rank<'a>(paths: &'a [String], query: &str) -> Vec<(i32, &'a str)> {
    let mut hits: Vec<(i32, &str)> = paths
        .iter()
        .filter_map(|p| fuzzy_score(p, query).map(|s| (s, p.as_str())))
        .collect();
    hits.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    hits
}

fn bench_rank(c: &mut Criterion) {
    let mut group = c.benchmark_group("palette/rank");
    group.sample_size(20);
    for n in [10_000_usize, 100_000] {
        let index = paths(n, false);
        for (label, query) in [
            ("one_letter", "e"),
            ("short", "pars"),
            ("terms", "org src lib"),
        ] {
            group.bench_function(BenchmarkId::new(label, n), |b| {
                b.iter(|| black_box(rank(black_box(&index), query)));
            });
        }
    }
    let index = paths(10_000, true);
    group.bench_function(BenchmarkId::new("non_ascii", 10_000), |b| {
        b.iter(|| black_box(rank(black_box(&index), "donpars")));
    });
    group.finish();
}

criterion_group!(benches, bench_rank);
criterion_main!(benches);

//! Measure the language servers' recursive watcher scan (T623, T830):
//! what one `vix_lsp_core::file_ops::scan_watched` pass over a tree costs,
//! with the `**/*.rs` watcher rust-analyzer registers, and what comparing
//! it with the last pass (`diff_snapshots`) costs. Vix runs that pass every
//! 3 seconds while a server has file watchers.
//!
//! Run with:
//! `cargo run --profile bench --example watch_scan_cost -p vix-tui -- [root] [samples]`
//!
//! With no root, a generated tree of 10,000 small `.rs` files (100 to a
//! directory, the scan's entry budget) under the temporary directory is
//! scanned and removed afterwards. Prints the median, minimum and maximum of
//! each step in milliseconds (`docs/performance`, "The language servers'
//! watcher scan").
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use vix::lsp_core::file_ops::{SCAN_MAX_ENTRIES, diff_snapshots, parse_watchers, scan_watched};

/// `n` small `.rs` files, 100 to a directory, under a fresh temp directory.
fn tree(n: usize) -> PathBuf {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-watch-scan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for i in 0..n {
        let sub = dir.join("src").join(format!("mod{}", i / 100));
        if i % 100 == 0 {
            fs::create_dir_all(&sub).unwrap();
        }
        fs::write(sub.join(format!("item{i}.rs")), format!("fn f{i}() {{}}\n")).unwrap();
    }
    dir
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn summary(mut v: Vec<Duration>) -> String {
    v.sort();
    let mid = v[v.len() / 2];
    format!(
        "median {:.2} ms (min {:.2}, max {:.2})",
        ms(mid),
        ms(v[0]),
        ms(v[v.len() - 1])
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let given = args.next().filter(|a| !a.is_empty()).map(PathBuf::from);
    let samples: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(15);
    let generated = given.is_none();
    let root = given.unwrap_or_else(|| tree(10_000));
    let roots = vec![root.clone()];
    let watchers = parse_watchers(&serde_json::json!({"watchers": [{"globPattern": "**/*.rs"}]}));
    let covers = |p: &std::path::Path| watchers.iter().any(|w| w.covers(p, &roots));
    let mut walks = Vec::new();
    for _ in 0..samples {
        let t = Instant::now();
        let _ = scan_watched(&roots, &|_| false, SCAN_MAX_ENTRIES);
        walks.push(t.elapsed());
    }
    let mut scans = Vec::new();
    let mut diffs = Vec::new();
    let mut last = scan_watched(&roots, &covers, SCAN_MAX_ENTRIES);
    for _ in 0..samples {
        let t = Instant::now();
        let next = scan_watched(&roots, &covers, SCAN_MAX_ENTRIES);
        scans.push(t.elapsed());
        let t = Instant::now();
        let changed = diff_snapshots(&last, &next);
        diffs.push(t.elapsed());
        assert!(
            changed.is_empty() || !generated,
            "nothing changed between two scans"
        );
        last = next;
    }
    println!(
        "root {} : {} covered files, walk {}",
        root.display(),
        last.len(),
        if last.is_complete() {
            "complete"
        } else {
            "cut short at the entry budget"
        }
    );
    // Since T830 the event loop starts the scan on a worker thread and picks
    // its answer up on a later poll: what the calling thread still pays.
    let watchers2 = watchers.clone();
    let roots2 = roots.clone();
    let mut starts = Vec::new();
    let mut lands = Vec::new();
    for _ in 0..samples {
        let (w, r, old) = (watchers2.clone(), roots2.clone(), last.clone());
        let t = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let covers = |p: &std::path::Path| w.iter().any(|x| x.covers(p, &r));
            let new = scan_watched(&r, &covers, SCAN_MAX_ENTRIES);
            let _ = tx.send((diff_snapshots(&old, &new), new));
        });
        starts.push(t.elapsed());
        while matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        // The answer is in hand; timing only the poll that takes it.
        let t = Instant::now();
        let _ = rx.try_recv();
        lands.push(t.elapsed());
    }
    println!("walk only      {}", summary(walks));
    println!("scan_watched   {}", summary(scans));
    println!("diff_snapshots {}", summary(diffs));
    println!(
        "on the caller since T830: start {}, take the answer {}",
        summary(starts),
        summary(lands)
    );
    if generated {
        let _ = fs::remove_dir_all(&root);
    }
}

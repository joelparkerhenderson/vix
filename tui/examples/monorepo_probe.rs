//! Measure what a large repository costs through the real code paths
//! (T800, `spec/git-monorepos`): open an App on an existing directory and
//! time the git refresh a save runs on the UI thread, the file index the
//! finder and workspace search build, and one workspace search that has to
//! read every file. Given a FILE inside a subproject, it also checks that
//! **Project → Subproject** finds that subproject straight after the file
//! opens, before the background file index has finished.
//!
//! Run with:
//! `cargo run --profile bench --example monorepo_probe -p vix-tui -- DIR [samples] [FILE]`
//!
//! `DIR` is any checkout (the T800 numbers come from a generated
//! 100,000-file, 40-subproject repository; `spec/git-monorepos` says how to
//! make one). Nothing in `DIR` is written. The figures are percentiles in
//! milliseconds; run it once first so the operating system's file cache is
//! warm, as it is for a project being worked on.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vix::app::App;
use vix::settings::Settings;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// p50, p90 and max of `v`, in milliseconds.
fn line(label: &str, mut v: Vec<Duration>) {
    v.sort_unstable();
    let at = |q: usize| v[(v.len() - 1) * q / 100];
    println!(
        "{label:<34} p50 {:>9.1}  p90 {:>9.1}  max {:>9.1} ms  (n={})",
        ms(at(50)),
        ms(at(90)),
        ms(*v.last().unwrap()),
        v.len()
    );
}

/// Wait for the background file index, ticking the App as the event loop does.
fn wait_index(app: &mut App) {
    while app.file_index_busy() {
        std::thread::sleep(Duration::from_millis(1));
        app.tick();
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next()
            .expect("usage: monorepo_probe DIR [samples] [FILE]"),
    );
    let samples: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(10);
    let file = args.next().map(PathBuf::from);
    println!("monorepo probe: {}", root.display());

    let mut refresh = Vec::new();
    let mut index = Vec::new();
    let mut search = Vec::new();
    for _ in 0..samples {
        let mut app = App::new(root.clone(), Settings::default());
        // What every save, rename and finished command pays before the next key.
        let start = Instant::now();
        app.refresh_git();
        refresh.push(start.elapsed());
        // The file index behind Quick Open and Search in Workspace.
        let start = Instant::now();
        app.run_action("search.workspace");
        wait_index(&mut app);
        index.push(start.elapsed());
        // A query no file holds: every indexed file is read.
        for c in "qzxv".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.wait_for_workspace_search();
        if let Some(t) = app.workspace_search_timing() {
            search.push(t.complete);
        }
    }
    if let Some(file) = file {
        let mut app = App::new(root, Settings::default());
        app.open_initial(&file);
        app.run_action("project.subproject.find_file");
        let early = app.status.clone();
        wait_index(&mut app);
        app.status.clear();
        app.run_action("project.subproject.find_file");
        println!("subproject of {}:", file.display());
        println!("  right after opening: {early:?}");
        println!("  once the index is complete: {:?}", app.status);
    }
    line("refresh_git (UI thread)", refresh);
    line("file index complete", index);
    if !search.is_empty() {
        line("workspace search, no hits", search);
    }
}

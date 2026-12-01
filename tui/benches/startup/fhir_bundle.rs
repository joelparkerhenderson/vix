//! The large-Bundle exercise (T814): how a FHIR Bundle reply of increasing
//! size behaves in the App, from the request to a usable Bundle viewer.
//!
//! Each run serves one synthetic searchset Bundle (`Observation` entries of
//! about 700 bytes, deterministic) from a loopback `TcpListener` and drives a
//! fresh `App` the way a user does: type `search Observation` at the FHIR
//! Request prompt, wait for the reply, open **Tools -> FHIR Bundle**, then move
//! through the list. No real server is contacted and no data is real.
//!
//! - **Reply shown**: from Enter at the prompt until the reply has been
//!   handled (`poll_http` reports nothing running) and a frame drawn.
//! - **First usable row**: from the same Enter until the frame that shows the
//!   Bundle viewer with its first row has been drawn (reply shown, plus
//!   `tools.http_fhir_bundle` and its frame).
//! - **Key response**: one `Down` in the open viewer plus the frame after
//!   it, over [`KEYS`] presses (median and p90).
//! - **Peak / retained memory**: the process's resident set size, sampled with
//!   `ps` about every 10 ms from just before Enter until the viewer frame
//!   (peak), and once after the key presses (retained), each minus the sample
//!   taken just before Enter. Indicative: an allocator keeps freed pages, so
//!   runs go from small to large.
//!
//! Knobs: `VIX_BENCH_BUNDLE_SIZES` (comma-separated entry counts, default
//! `1000,10000,25000,45000,60000`) and `VIX_BENCH_BUNDLE_RUNS` (default 3).
//! Run it with `cargo bench --bench startup -- fhir/`.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use vix::app::App;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::{draw, env_usize, fixture_dir, no_lsp_settings, print_environment};

/// Down presses timed per run.
const KEYS: usize = 50;

/// How long one reply may take before the run is given up.
const REPLY_TIMEOUT: Duration = Duration::from_secs(120);

/// A searchset Bundle of `entries` synthetic laboratory results.
pub(super) fn synthetic_bundle(entries: usize) -> String {
    let mut out = String::with_capacity(entries.saturating_mul(720).saturating_add(256));
    let _ = write!(
        out,
        r#"{{"resourceType":"Bundle","type":"searchset","total":{entries},"link":[{{"relation":"self","url":"http://127.0.0.1/fhir/Observation"}}],"entry":["#
    );
    for i in 0..entries {
        if i > 0 {
            out.push(',');
        }
        let day = i.checked_rem(28).unwrap_or(0).saturating_add(1);
        let minute = i.checked_rem(60).unwrap_or(0);
        let whole = i.checked_rem(90).unwrap_or(0).saturating_add(60);
        let tenth = i.checked_rem(10).unwrap_or(0);
        let patient = i.checked_rem(500).unwrap_or(0);
        let _ = write!(
            out,
            r#"{{"fullUrl":"http://127.0.0.1/fhir/Observation/o{i}","resource":{{"resourceType":"Observation","id":"o{i}","status":"final","category":[{{"coding":[{{"system":"http://terminology.hl7.org/CodeSystem/observation-category","code":"laboratory"}}]}}],"code":{{"coding":[{{"system":"http://loinc.org","code":"2345-7","display":"Glucose [Mass/volume] in Serum or Plasma"}}],"text":"Glucose"}},"subject":{{"reference":"Patient/p{patient}"}},"effectiveDateTime":"2026-11-{day:02}T08:{minute:02}:00Z","valueQuantity":{{"value":{whole}.{tenth}0,"unit":"mg/dL","system":"http://unitsofmeasure.org","code":"mg/dL"}},"referenceRange":[{{"low":{{"value":70,"unit":"mg/dL"}},"high":{{"value":99,"unit":"mg/dL"}}}}]}},"search":{{"mode":"match"}}}}"#
        );
    }
    out.push_str("]}");
    out
}

/// Serve `body` once on a loopback port; returns the base URL.
fn serve_once(body: Arc<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        // No Nagle delay: the timing is the App's, not TCP's (a ~200 ms
        // delayed-ACK stall showed up on some runs without this).
        let _ = stream.set_nodelay(true);
        let mut buf = [0_u8; 8192];
        let _ = stream.read(&mut buf);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/fhir+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(body.as_bytes());
    });
    base
}

/// This process's resident set size in KiB, from `ps`.
fn rss_kib() -> u64 {
    Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Samples [`rss_kib`] on a thread until stopped; keeps the largest.
struct Sampler {
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU64>,
    handle: std::thread::JoinHandle<()>,
}

impl Sampler {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU64::new(rss_kib()));
        let (s, p) = (Arc::clone(&stop), Arc::clone(&peak));
        let handle = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                p.fetch_max(rss_kib(), Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        Self { stop, peak, handle }
    }

    fn finish(self) -> u64 {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.handle.join();
        self.peak.load(Ordering::Relaxed).max(rss_kib())
    }
}

/// One run's results.
struct BundleRun {
    reply_shown: Duration,
    first_row: Option<Duration>,
    keys: Vec<Duration>,
    peak_kib: u64,
    retained_kib: u64,
    rows: usize,
    status: String,
}

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// One request/reply/viewer run against a fresh `App`.
fn bundle_once(body: &Arc<String>) -> BundleRun {
    let base = serve_once(Arc::clone(body));
    let root = fixture_dir("fhir");
    std::fs::create_dir_all(root.join(".vix")).expect("create .vix");
    std::fs::write(
        root.join(".vix/fhir.json"),
        format!(r#"{{"base_url":"{base}/fhir"}}"#),
    )
    .expect("write the FHIR profile");
    let mut app = App::new(root.clone(), no_lsp_settings());
    draw(&mut app);
    app.run_action("tools.http_fhir_request");
    for ch in "search Observation".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    let before = rss_kib();
    let sampler = Sampler::start();
    let start = Instant::now();
    press(&mut app, KeyCode::Enter);
    while app.http_running() && start.elapsed() < REPLY_TIMEOUT {
        app.poll_http();
        std::thread::sleep(Duration::from_millis(1));
    }
    draw(&mut app);
    let reply_shown = start.elapsed();
    let status = app.status.clone();
    app.run_action("tools.http_fhir_bundle");
    draw(&mut app);
    let first_row = app.fhir_bundle.is_some().then(|| start.elapsed());
    let peak = sampler.finish();
    let rows = app
        .fhir_bundle
        .as_ref()
        .map_or(0, vix::fhir::BundlePanel::len);
    let mut keys = Vec::new();
    if app.fhir_bundle.is_some() {
        for _ in 0..KEYS {
            let t = Instant::now();
            press(&mut app, KeyCode::Down);
            draw(&mut app);
            keys.push(t.elapsed());
        }
    }
    let retained = rss_kib();
    drop(app);
    let _ = std::fs::remove_dir_all(&root);
    BundleRun {
        reply_shown,
        first_row,
        keys,
        peak_kib: peak.saturating_sub(before),
        retained_kib: retained.saturating_sub(before),
        rows,
        status,
    }
}

/// Run the exercise for every size and print one table.
pub(super) fn bundle_report() {
    let sizes: Vec<usize> = std::env::var("VIX_BENCH_BUNDLE_SIZES")
        .ok()
        .map(|v| v.split(',').filter_map(|s| s.trim().parse().ok()).collect())
        .filter(|v: &Vec<usize>| !v.is_empty())
        .unwrap_or_else(|| vec![1_000, 10_000, 25_000, 45_000, 60_000]);
    let runs = env_usize("VIX_BENCH_BUNDLE_RUNS", 3).max(1);
    println!();
    println!("== fhir/large_bundle (T814): {runs} runs per size ==");
    print_environment(None);
    println!();
    println!(
        "| Entries | MiB | Reply shown ms | First usable row ms | Key median ms | Key p90 ms | Peak RSS +MiB | Retained RSS +MiB | Rows | Status |"
    );
    println!(
        "| ------- | --- | -------------- | ------------------- | ------------- | ---------- | ------------- | ----------------- | ---- | ------ |"
    );
    for entries in sizes {
        let body = Arc::new(synthetic_bundle(entries));
        let mib = |kib: u64| {
            format!(
                "{:.1}",
                f64::from(u32::try_from(kib).unwrap_or(u32::MAX)) / 1024.0
            )
        };
        let size_mib = format!(
            "{:.1}",
            f64::from(u32::try_from(body.len()).unwrap_or(u32::MAX)) / (1024.0 * 1024.0)
        );
        for _ in 0..runs {
            let r = bundle_once(&body);
            let mut keys = r.keys.clone();
            keys.sort();
            let pick = |pct: usize| {
                keys.get(
                    pct.saturating_mul(keys.len())
                        .div_ceil(100)
                        .saturating_sub(1),
                )
                .map_or_else(
                    || "-".to_owned(),
                    |d| format!("{:.2}", d.as_secs_f64() * 1000.0),
                )
            };
            println!(
                "| {entries} | {size_mib} | {:.1} | {} | {} | {} | {} | {} | {} | {} |",
                r.reply_shown.as_secs_f64() * 1000.0,
                r.first_row.map_or_else(
                    || "none".to_owned(),
                    |d| format!("{:.1}", d.as_secs_f64() * 1000.0)
                ),
                pick(50),
                pick(90),
                mib(r.peak_kib),
                mib(r.retained_kib),
                r.rows,
                r.status.replace('|', "/"),
            );
        }
    }
}

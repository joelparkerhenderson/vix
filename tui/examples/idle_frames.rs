//! The frame gate (T828, T893): `vix::frame_gate` decides, wake by wake,
//! whether the event loop draws. This runs a real `App` through a minute of
//! idle wakes 500 ms apart in simulated time (no sleep, no clock), drawing
//! into a `TestBackend`, then shows that input and a new status line each
//! draw a frame.
//!
//! Self-checking, and it counts frames, never time: it panics if the idle
//! minute draws more than the first frame and its settle window, or if
//! input or a status change draws nothing.
//!
//! Run with: `cargo run --example idle_frames`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::time::{Duration, Instant};

use ratatui::{Terminal, backend::TestBackend};
use vix::app::App;
use vix::frame_gate::{FrameGate, SETTLE, draw_if_due};
use vix::settings::Settings;

/// The event loop's wait between wakes with nothing in flight.
const IDLE: Duration = Duration::from_millis(500);

fn main() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-example-idle-frames-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    let mut app = App::new(dir.clone(), Settings::default());
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
    let mut gate = FrameGate::new();
    let t0 = Instant::now();

    // One pass of the event loop: tick, then draw only if a frame is due.
    let mut pass = |app: &mut App, gate: &mut FrameGate, at: Instant, input: bool| -> bool {
        app.tick();
        draw_if_due(app, gate, at, input, |a| {
            terminal.draw(|f| vix::ui::draw(a, f)).expect("draw");
            Ok(())
        })
        .expect("draw")
    };

    // A minute of idle wakes: the first frame and its settle window draw.
    let mut at = t0;
    for _ in 0..120 {
        pass(&mut app, &mut gate, at, false);
        at += IDLE;
    }
    let idle = gate.frames();
    println!("idle minute (120 wakes, settle {SETTLE:?}): {idle} frame(s)");
    assert!(app.busy() || idle <= 2, "an idle minute drew {idle} frames");

    // Input draws at once.
    assert!(pass(&mut app, &mut gate, at, true), "a key press draws");
    at += SETTLE * 4;
    assert!(
        !pass(&mut app, &mut gate, at, false),
        "nothing changed since"
    );

    // So does anything the frame shows, such as the status line.
    app.status = "background answer arrived".to_string();
    at += IDLE;
    assert!(
        pass(&mut app, &mut gate, at, false),
        "a new status line draws"
    );
    println!(
        "after input and a status change: {} frame(s) in all",
        gate.frames()
    );

    std::fs::remove_dir_all(&dir).ok();
    println!("ok: idle_frames");
}

//! When the terminal event loop draws a frame (T893): only when something it
//! shows may have changed. App spec (`tui/spec/index.md`), "Drawing only
//! when something changed".
//!
//! The loop still wakes every [`App::poll_interval`] to run [`App::tick`]
//! (file changes on disk, auto-save, backups), but an idle wake whose tick
//! changed nothing draws nothing. A frame is due when:
//!
//! - it is the first frame, or a redraw was forced (after a suspend);
//! - input was handled since the last frame (a key, click, paste, focus
//!   change or resize);
//! - something is in flight ([`App::busy`], before or after the tick):
//!   its output may land on any tick;
//! - less than [`SETTLE`] has passed since one of the above, so debounced
//!   work (word highlight, ghost text, code lenses, inline blame) shows
//!   when it lands;
//! - [`App::frame_stamp`] changed: the status line, a message, a buffer's
//!   text or state, an overlay opening or closing, the clock box's time,
//!   or a background answer that called [`App::request_frame`].
//!
//! The decision is a pure function of those inputs and the time passed in,
//! so tests drive it over simulated time with no sleep.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::io;
use std::time::{Duration, Instant};

use crate::app::App;

/// How long after input, busy work or the first frame every wake still
/// draws: longer than the debounces of the work that lands after a pause
/// (inline blame 150 ms, ghost text 350 ms, code lenses 500 ms).
pub const SETTLE: Duration = Duration::from_secs(1);

/// What one loop pass knows when it decides whether to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wake {
    /// Input was handled since the last frame.
    pub input: bool,
    /// Something was or is in flight ([`App::busy`]).
    pub busy: bool,
    /// [`App::frame_stamp`] after this pass's tick.
    pub stamp: u64,
}

/// Decides, pass by pass, whether the event loop draws a frame.
#[derive(Debug, Default)]
pub struct FrameGate {
    /// The stamp the last frame showed; `None` before the first frame.
    shown: Option<u64>,
    /// Until when every pass draws (see [`SETTLE`]).
    settle_until: Option<Instant>,
    /// Draw on the next pass whatever else holds.
    forced: bool,
    /// Frames this gate let through, for tests and the profiler.
    frames: u64,
}

impl FrameGate {
    /// A gate that has drawn nothing yet: its first pass draws.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw on the next pass (the terminal was cleared, for example after a
    /// suspend and resume).
    pub fn force(&mut self) {
        self.forced = true;
    }

    /// Frames let through so far.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Whether the pass at `now` with `wake` draws a frame.
    #[must_use]
    pub fn due(&mut self, now: Instant, wake: Wake) -> bool {
        let first = self.shown.is_none();
        if first || wake.input || wake.busy {
            self.settle_until = now.checked_add(SETTLE);
        }
        let settling = self.settle_until.is_some_and(|until| now < until);
        let forced = std::mem::take(&mut self.forced);
        first || forced || wake.input || wake.busy || settling || self.shown != Some(wake.stamp)
    }

    /// Record that a frame was drawn and what it showed: `stamp` is taken
    /// after the draw, since drawing can move the viewport.
    pub fn drawn(&mut self, stamp: u64) {
        self.shown = Some(stamp);
        self.frames = self.frames.wrapping_add(1);
    }
}

/// The part of one event-loop pass after [`App::tick`]: ask `gate` whether
/// a frame is due and, when it is, `draw` it and record it. Returns whether
/// a frame was drawn. The terminal loop and the idle-frame tests both run
/// through here.
///
/// # Errors
///
/// Whatever `draw` returns.
pub fn draw_if_due(
    app: &mut App,
    gate: &mut FrameGate,
    now: Instant,
    input: bool,
    draw: impl FnOnce(&mut App) -> io::Result<()>,
) -> io::Result<bool> {
    let wake = Wake {
        input,
        busy: app.busy(),
        stamp: app.frame_stamp(),
    };
    if !gate.due(now, wake) {
        return Ok(false);
    }
    draw(app)?;
    gate.drawn(app.frame_stamp());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::test_scratch::ScratchApp;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// The event loop's idle wait with nothing in flight.
    const IDLE: Duration = Duration::from_millis(500);

    fn quiet(stamp: u64) -> Wake {
        Wake {
            input: false,
            busy: false,
            stamp,
        }
    }

    #[test]
    fn the_first_pass_draws_then_settles_then_an_unchanged_stamp_draws_nothing() {
        let t0 = Instant::now();
        let mut gate = FrameGate::new();
        assert!(gate.due(t0, quiet(7)));
        gate.drawn(7);
        // Within SETTLE of the first frame every pass draws.
        assert!(gate.due(t0 + IDLE, quiet(7)));
        gate.drawn(7);
        // After it, an unchanged stamp draws nothing, for as long as it holds.
        for i in 3..200_u32 {
            assert!(!gate.due(t0 + IDLE * i, quiet(7)), "pass {i}");
        }
        assert_eq!(gate.frames(), 2);
    }

    #[test]
    fn input_busy_a_new_stamp_and_force_each_draw() {
        let t0 = Instant::now();
        let mut gate = FrameGate::new();
        assert!(gate.due(t0, quiet(1)));
        gate.drawn(1);
        let late = t0 + SETTLE * 10;
        assert!(!gate.due(late, quiet(1)));
        assert!(gate.due(late, quiet(2)), "a changed stamp draws");
        gate.drawn(2);
        assert!(gate.due(
            late,
            Wake {
                input: true,
                ..quiet(2)
            }
        ));
        gate.drawn(2);
        let later = late + SETTLE * 10;
        assert!(gate.due(
            later,
            Wake {
                busy: true,
                ..quiet(2)
            }
        ));
        gate.drawn(2);
        // Input or busy work opens a settle window of SETTLE.
        assert!(gate.due(later + SETTLE / 2, quiet(2)));
        assert!(!gate.due(later + SETTLE, quiet(2)));
        gate.force();
        assert!(gate.due(later + SETTLE * 2, quiet(2)), "forced");
        assert!(!gate.due(later + SETTLE * 2, quiet(2)), "force is one pass");
    }

    /// Run `passes` idle loop passes of a real app, IDLE apart in simulated
    /// time (no sleep), drawing into a test backend; returns frames drawn.
    fn idle_frames(app: &mut App, passes: u32) -> u64 {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
        let mut gate = FrameGate::new();
        let t0 = Instant::now();
        for i in 0..passes {
            app.tick();
            draw_if_due(app, &mut gate, t0 + IDLE * i, false, |a| {
                terminal.draw(|f| crate::ui::draw(a, f)).expect("draw");
                Ok(())
            })
            .expect("draw");
        }
        gate.frames()
    }

    /// T893: a minute with no input and nothing in flight draws only the
    /// first frame and the settle window after it (2 at a 500 ms wait). An
    /// unconditional redraw would draw 120.
    #[test]
    fn an_idle_minute_draws_only_the_first_frames() {
        let mut app = ScratchApp::new(Settings::default());
        assert!(!app.busy(), "nothing is in flight in a fresh app");
        assert_eq!(app.poll_interval(), IDLE);
        let frames = idle_frames(&mut app, 120);
        assert!(frames <= 2, "an idle minute drew {frames} frames");
    }

    /// The same idle minute with a file open and a status message shown.
    #[test]
    fn an_idle_minute_with_a_file_open_draws_only_the_first_frames() {
        let mut app = ScratchApp::new(Settings::default());
        let path = app.workspace().join("idle.rs");
        std::fs::write(&path, "fn main() {\n    let idle = 1;\n}\n").expect("write");
        app.open_initial(&path);
        app.status = "opened".to_string();
        let frames = idle_frames(&mut app, 120);
        assert!(frames <= 2, "an idle minute drew {frames} frames");
    }

    /// The cells a frame changed on a test terminal: what ratatui sends the
    /// real terminal for that frame, since it writes only the cells that
    /// differ from the last frame (`Buffer::diff`).
    fn cells_changed(terminal: &mut Terminal<TestBackend>, app: &mut App) -> usize {
        let before = terminal.backend().buffer().clone();
        terminal.draw(|f| crate::ui::draw(app, f)).expect("draw");
        before.diff(terminal.backend().buffer()).len()
    }

    /// Incremental rendering (T830): a frame sends the terminal only the
    /// cells that changed. With a 200-line file open on a 100 × 30 screen
    /// (3,000 cells), the first frame draws the screen, an unchanged frame
    /// sends nothing, and a typed character or a cursor move sends a small
    /// part of it: the edited line, the gutter and the status line. The
    /// counts do not depend on time: pauses of up to 4 s before each tick and
    /// frame left them unchanged (T940).
    #[test]
    fn a_keystroke_redraws_only_the_cells_it_changed() {
        use vix_input::{KeyCode, KeyEvent, KeyModifiers};
        // The cells compared include their colors, which come from the one
        // process-wide live theme: another test previewing a theme between
        // two of these frames changed every cell (T940), so hold the lock
        // the theme-switching tests hold.
        let _theme = crate::test_scratch::live_theme_lock();
        let mut app = ScratchApp::new(Settings::default());
        let path = app.workspace().join("cells.txt");
        let text: String = (0..200).fold(String::new(), |mut s, i| {
            use std::fmt::Write as _;
            let _ = writeln!(s, "line {i} of the file");
            s
        });
        std::fs::write(&path, text).expect("write");
        app.open_initial(&path);
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
        let screen = 100 * 30;
        let first = cells_changed(&mut terminal, &mut app);
        assert!(
            first > screen / 4,
            "the first frame draws the screen: {first} cells"
        );
        // Let anything deferred after opening land, then the screen is steady.
        for _ in 0..3 {
            app.tick();
            cells_changed(&mut terminal, &mut app);
        }
        assert_eq!(
            cells_changed(&mut terminal, &mut app),
            0,
            "an unchanged frame"
        );
        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        app.tick();
        let typed = cells_changed(&mut terminal, &mut app);
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.tick();
        let moved = cells_changed(&mut terminal, &mut app);
        assert!(typed > 0 && moved > 0, "typed {typed}, moved {moved}");
        assert!(
            typed < screen / 10,
            "a typed character redrew {typed} of {screen} cells"
        );
        assert!(
            moved < screen / 10,
            "a cursor move redrew {moved} of {screen} cells"
        );
    }

    #[test]
    fn what_idle_work_changes_is_drawn() {
        let mut app = ScratchApp::new(Settings::default());
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
        let mut gate = FrameGate::new();
        let t0 = Instant::now();
        let mut pass = |app: &mut App, i: u32| {
            app.tick();
            draw_if_due(app, &mut gate, t0 + IDLE * i, false, |a| {
                terminal.draw(|f| crate::ui::draw(a, f)).expect("draw");
                Ok(())
            })
            .expect("draw")
        };
        for i in 0..10 {
            pass(&mut app, i);
        }
        assert!(!pass(&mut app, 10), "settled");
        app.status = "saved".to_string();
        assert!(pass(&mut app, 11), "a new status line is drawn");
        assert!(!pass(&mut app, 30));
        app.messages.info("note".to_string());
        assert!(pass(&mut app, 31), "a new message is drawn");
        app.request_frame();
        assert!(pass(&mut app, 32), "a requested frame is drawn");
        assert!(!pass(&mut app, 33));
    }
}

//! A test-only signal that a frame was drawn (T928, `spec/test` "End to end").
//!
//! When `VIX_TEST_FRAME_FILE` names a file, `vix` opens it once for
//! appending before its first frame and writes one line after every frame it
//! draws: `frame <frames drawn> keys <key presses read>`. The end-to-end tests
//! (`tui/tests/e2e_tmux.rs`) point it at a named pipe and wait on those lines
//! instead of sleeping: a line whose key count has reached the keys a test has
//! sent was written after a frame drawn with all of them handled, and the end
//! of the pipe is the signal that `vix` exited.
//!
//! Nothing is opened, counted or written when the variable is unset or empty.
//! Opening a named pipe waits until something reads it, as for any pipe, so
//! the variable is for a harness that reads the pipe, not for everyday use.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;

use crossterm::event::{Event, KeyEventKind};

/// The environment variable naming the file the frame lines go to.
pub const ENV: &str = "VIX_TEST_FRAME_FILE";

/// The open frame file and the counts written to it.
pub struct FrameSignal {
    /// Where each frame's line goes.
    out: File,
    /// Frames drawn so far.
    frames: u64,
    /// Key presses read so far (not releases, resizes, mouse or focus events).
    keys: u64,
}

impl FrameSignal {
    /// The signal [`ENV`] asks for, or `None` when it is unset, empty or
    /// names a file that cannot be opened for appending.
    #[must_use]
    pub fn from_env() -> Option<FrameSignal> {
        Self::from_env_value(std::env::var_os(ENV))
    }

    /// The signal for an optional [`ENV`] value.
    fn from_env_value(value: Option<OsString>) -> Option<FrameSignal> {
        let path = PathBuf::from(value.filter(|v| !v.is_empty())?);
        let out = File::options().append(true).create(true).open(path).ok()?;
        Some(FrameSignal {
            out,
            frames: 0,
            keys: 0,
        })
    }

    /// Count `event` when it is a key press (or a key repeat).
    pub fn event_read(&mut self, event: &Event) {
        if let Event::Key(key) = event
            && key.kind != KeyEventKind::Release
        {
            self.keys = self.keys.saturating_add(1);
        }
    }

    /// Count one drawn frame and write its line.
    ///
    /// # Errors
    ///
    /// The write's error, such as a pipe whose reader has gone; the caller
    /// then stops signalling.
    pub fn frame_drawn(&mut self) -> io::Result<()> {
        self.frames = self.frames.saturating_add(1);
        // One write per line, so a reader of a pipe never sees half of one.
        let line = format!("frame {} keys {}\n", self.frames, self.keys);
        self.out.write_all(line.as_bytes())
    }
}

/// Write a frame line when signalling, and stop signalling once a write fails.
pub fn frame_drawn(signal: &mut Option<FrameSignal>) {
    if let Some(s) = signal.as_mut()
        && s.frame_drawn().is_err()
    {
        *signal = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventState, KeyModifiers};

    fn key(kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        })
    }

    #[test]
    fn nothing_is_signalled_without_a_file() {
        assert!(FrameSignal::from_env_value(None).is_none());
        assert!(FrameSignal::from_env_value(Some(OsString::new())).is_none());
        let scratch = crate::test_scratch::Scratch::new("frame-signal-missing");
        let unopenable = scratch.path().join("no-such-dir").join("frames");
        assert!(FrameSignal::from_env_value(Some(unopenable.into_os_string())).is_none());
    }

    #[test]
    fn each_frame_appends_its_count_and_the_key_presses_read_before_it() {
        let scratch = crate::test_scratch::Scratch::new("frame-signal");
        let path = scratch.path().join("frames");
        let mut signal = FrameSignal::from_env_value(Some(path.clone().into_os_string()));
        frame_drawn(&mut signal);
        if let Some(s) = signal.as_mut() {
            s.event_read(&key(KeyEventKind::Press));
            s.event_read(&key(KeyEventKind::Release));
            s.event_read(&key(KeyEventKind::Repeat));
            s.event_read(&Event::Resize(80, 24));
            s.event_read(&Event::FocusGained);
            s.event_read(&Event::Paste("text".into()));
        }
        frame_drawn(&mut signal);
        assert!(signal.is_some());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "frame 1 keys 0\nframe 2 keys 2\n"
        );
        // Signalling stops quietly once a write fails; `None` stays `None`.
        let mut none = None;
        frame_drawn(&mut none);
        assert!(none.is_none());
    }
}

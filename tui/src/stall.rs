//! The always-on stall record (T921): an input that takes longer than the
//! `stall_threshold_ms` setting (default 500 ms) to reach the screen appends
//! one line (UTC time, the slowest phase, the action id or key, the duration)
//! to `stalls.log` in Vix's state directory (`$XDG_STATE_HOME/vix`, else
//! `~/.local/state/vix`). The file is owner-only and capped at
//! [`MAX_LOG_BYTES`] (the older half moves to `stalls.log.1`), and it is never
//! sent anywhere. The first stall of a session also adds one Messages entry
//! naming the log (`App::record_stall`).
//!
//! Unlike the opt-in frame profiler (`VIX_PROFILE`, [`crate::profile`]) this
//! runs in every terminal session, so its per-frame cost is a few additions
//! and comparisons (measured in `tui/benches/render_ops.rs`, `stall/quiet_frame`).
//! See `docs/performance/index.md` § The stall record.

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

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The log's file name in Vix's state directory.
pub const FILE_NAME: &str = "stalls.log";

/// The size the log may reach before it is moved to `stalls.log.1`
/// (replacing an older one) and started afresh, so the two files together
/// never hold much more than twice this.
pub const MAX_LOG_BYTES: u64 = 256 * 1024;

/// The stall log's path: [`FILE_NAME`] in Vix's state directory, or `None`
/// when no home directory is known.
#[must_use]
pub fn log_path() -> Option<PathBuf> {
    vix_fileops::state_dir().map(|d| d.join(FILE_NAME))
}

/// The part of an input's way to the screen that took longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallPhase {
    /// Handling the input (keys, clicks, pastes read in one burst).
    Input,
    /// `App::tick`: background work polled before the frame.
    Tick,
    /// Drawing the frame.
    Draw,
}

impl StallPhase {
    /// The phase's name in the log.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            StallPhase::Input => "input",
            StallPhase::Tick => "tick",
            StallPhase::Draw => "draw",
        }
    }
}

/// One recorded stall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stall {
    /// From reading the input to the end of the frame that showed it.
    pub took: Duration,
    /// The phase that took longest.
    pub phase: StallPhase,
    /// The action id the input ran, else the key (or the kind of input).
    pub what: String,
}

impl Stall {
    /// The log line: UTC time, phase, action id or key, and milliseconds,
    /// separated by tabs and ended by a newline.
    #[must_use]
    pub fn line(&self, at: jiff::Timestamp) -> String {
        let what: String = self
            .what
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(80)
            .collect();
        format!(
            "{}\t{}\t{}\t{} ms\n",
            at.strftime("%Y-%m-%dT%H:%M:%SZ"),
            self.phase.label(),
            what,
            self.took.as_millis()
        )
    }
}

/// Time already spent on the input waiting for its frame.
#[derive(Debug, Clone, Copy)]
struct Pending {
    read: Instant,
    input: Duration,
    tick: Duration,
    draw: Duration,
}

/// What the first input of a burst was, kept without allocating and named
/// only when it turns out to be a stall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// A key with its modifiers.
    Key(ratatui::crossterm::event::KeyEvent),
    /// A mouse event.
    Mouse,
    /// A paste.
    Paste,
    /// Focus gained or lost.
    Focus,
    /// A resize.
    Resize,
}

impl Seen {
    /// What `event` was.
    #[must_use]
    pub fn of(event: &ratatui::crossterm::event::Event) -> Seen {
        use ratatui::crossterm::event::Event;
        match event {
            Event::Key(key) => Seen::Key(*key),
            Event::Mouse(_) => Seen::Mouse,
            Event::Paste(_) => Seen::Paste,
            Event::FocusGained | Event::FocusLost => Seen::Focus,
            Event::Resize(..) => Seen::Resize,
        }
    }
}

/// The event loop's stall watch. It costs a few additions per frame while an
/// input waits for its frame, and one comparison otherwise.
#[derive(Debug, Default)]
pub struct StallWatch {
    pending: Option<Pending>,
    /// What the first input of the burst was, for the log when no action ran.
    seen: Option<Seen>,
}

impl StallWatch {
    /// A watch with nothing pending.
    #[must_use]
    pub fn new() -> StallWatch {
        StallWatch::default()
    }

    /// An input was read at `at`. Only the first input before a frame starts
    /// the clock (as the profiler does), so a burst counts from its first key,
    /// and `seen` is kept for that first input.
    pub fn input_read(&mut self, at: Instant, seen: Seen) {
        if self.pending.is_none() {
            self.pending = Some(Pending {
                read: at,
                input: Duration::ZERO,
                tick: Duration::ZERO,
                draw: Duration::ZERO,
            });
            self.seen = Some(seen);
        }
    }

    /// Whether an input is waiting for its frame.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Handling the burst of input took `took`.
    pub fn handled(&mut self, took: Duration) {
        if let Some(p) = &mut self.pending {
            p.input = p.input.saturating_add(took);
        }
    }

    /// `App::tick` took `took`.
    pub fn ticked(&mut self, took: Duration) {
        if let Some(p) = &mut self.pending {
            p.tick = p.tick.saturating_add(took);
        }
    }

    /// Drawing the frame took `took`.
    pub fn drawn(&mut self, took: Duration) {
        if let Some(p) = &mut self.pending {
            p.draw = p.draw.saturating_add(took);
        }
    }

    /// The frame finished at `at`: close the pending input, and return it as
    /// a stall when it took longer than `threshold` (`Duration::ZERO` turns
    /// the record off). `action` is the action id the input ran, if any.
    pub fn frame_drawn(
        &mut self,
        at: Instant,
        threshold: Duration,
        action: Option<&str>,
    ) -> Option<Stall> {
        let p = self.pending.take()?;
        let seen = self.seen.take();
        let took = at.saturating_duration_since(p.read);
        if threshold.is_zero() || took <= threshold {
            return None;
        }
        let phase = if p.input >= p.tick && p.input >= p.draw {
            StallPhase::Input
        } else if p.draw >= p.tick {
            StallPhase::Draw
        } else {
            StallPhase::Tick
        };
        let what = match action.filter(|a| !a.is_empty()) {
            Some(a) => a.to_owned(),
            None => seen.map_or_default(describe),
        };
        Some(Stall { took, phase, what })
    }
}

/// Append `line` to the log at `path`, creating its folder, owner-only. When
/// the log would pass [`MAX_LOG_BYTES`] it is first moved to `<path>.1`.
///
/// # Errors
///
/// The I/O error when the folder or the file cannot be written.
pub fn append(path: &Path, line: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let len = std::fs::metadata(path).map_or(0, |m| m.len());
    let add = u64::try_from(line.len()).unwrap_or(u64::MAX);
    if len > 0 && len.saturating_add(add) > MAX_LOG_BYTES {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        std::fs::rename(path, PathBuf::from(old))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    // A log left by an older build, or made by hand, becomes owner-only too.
    vix_fileops::restrict_to_owner(path);
    file.write_all(line.as_bytes())
}

/// Name an input for the log: the key with its modifiers (`Ctrl+Shift+K`),
/// or the kind of input.
#[must_use]
pub fn describe(seen: Seen) -> String {
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    match seen {
        Seen::Key(key) => {
            let mut out = String::new();
            for (flag, name) in [
                (KeyModifiers::CONTROL, "Ctrl+"),
                (KeyModifiers::ALT, "Alt+"),
                (KeyModifiers::SUPER, "Super+"),
                (KeyModifiers::SHIFT, "Shift+"),
            ] {
                if key.modifiers.contains(flag) {
                    out.push_str(name);
                }
            }
            match key.code {
                KeyCode::Char(' ') => out.push_str("Space"),
                KeyCode::Char(c) => out.extend(c.to_uppercase()),
                KeyCode::F(n) => {
                    let _ = write!(out, "F{n}");
                }
                other => {
                    let _ = write!(out, "{other:?}");
                }
            }
            out
        }
        Seen::Mouse => "mouse".to_owned(),
        Seen::Paste => "paste".to_owned(),
        Seen::Focus => "focus".to_owned(),
        Seen::Resize => "resize".to_owned(),
    }
}

/// The App's side of the record: the last action id run (reset at the start
/// of each input), where the log goes, and whether this session has said so.
#[derive(Debug)]
pub struct StallState {
    /// The action id the current input ran (empty when none did). The buffer
    /// is reused, so recording an action allocates nothing once warm.
    last_action: String,
    /// The log file; `None` writes nothing (no home directory is known).
    pub log: Option<PathBuf>,
    /// Whether this session's first stall was already announced in Messages.
    pub announced: bool,
}

impl Default for StallState {
    fn default() -> Self {
        StallState {
            last_action: String::new(),
            log: log_path(),
            announced: false,
        }
    }
}

impl StallState {
    /// A new input starts: forget the previous input's action.
    pub fn begin_input(&mut self) {
        self.last_action.clear();
    }

    /// `action` ran for the current input (the latest one wins).
    pub fn note_action(&mut self, action: &str) {
        self.last_action.clear();
        self.last_action.push_str(action);
    }

    /// The action id the current input ran, if any.
    #[must_use]
    pub fn last_action(&self) -> Option<&str> {
        (!self.last_action.is_empty()).then_some(self.last_action.as_str())
    }
}

impl crate::app::App {
    /// Record `stall` (T921): append its line to the stall log and, the first
    /// time in a session, say in Messages where the log is. Nothing is said
    /// when the log cannot be written (no home directory, a full disk): the
    /// record is a diagnostic and must not add noise of its own.
    pub fn record_stall(&mut self, stall: &Stall) {
        let Some(path) = self.stall.log.clone() else {
            return;
        };
        if append(&path, &stall.line(jiff::Timestamp::now())).is_err() || self.stall.announced {
            return;
        }
        self.stall.announced = true;
        self.messages.info(
            t!(
                "msg.stall_recorded",
                ms = stall.took.as_millis().to_string(),
                what = stall.what.clone(),
                path = path.display().to_string()
            )
            .to_string(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::settings::Settings;

    fn scratch(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-stall-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn app_in(dir: &Path) -> App {
        let mut app = App::new(dir.to_path_buf(), Settings::default())
            .with_session_path(dir.join("session.toml"));
        app.stall.log = Some(dir.join("state").join(FILE_NAME));
        app
    }

    fn ctrl_s() -> Seen {
        use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        Seen::of(&Event::Key(KeyEvent::new(
            KeyCode::Char('s'),
            KeyModifiers::CONTROL,
        )))
    }

    #[test]
    fn a_quick_input_is_not_a_stall() {
        let mut w = StallWatch::new();
        let t0 = Instant::now();
        assert_eq!(
            w.frame_drawn(t0, Duration::from_millis(500), None),
            None,
            "nothing pending"
        );
        w.input_read(t0, Seen::Paste);
        w.handled(Duration::from_millis(3));
        assert_eq!(
            w.frame_drawn(
                t0 + Duration::from_millis(500),
                Duration::from_millis(500),
                None
            ),
            None,
            "exactly the threshold is not over it"
        );
        assert!(!w.is_pending());
    }

    #[test]
    fn a_slow_input_names_its_slowest_phase_and_its_action_or_key() {
        let t0 = Instant::now();
        let threshold = Duration::from_millis(500);
        for (input, tick, draw, phase) in [
            (600, 1, 2, StallPhase::Input),
            (1, 600, 2, StallPhase::Tick),
            (1, 2, 600, StallPhase::Draw),
        ] {
            let mut w = StallWatch::new();
            w.input_read(t0, ctrl_s());
            w.input_read(t0 + Duration::from_millis(1), Seen::Mouse); // same burst
            w.handled(Duration::from_millis(input));
            w.ticked(Duration::from_millis(tick));
            w.drawn(Duration::from_millis(draw));
            let s = w
                .frame_drawn(t0 + Duration::from_millis(700), threshold, None)
                .unwrap();
            assert_eq!(
                s,
                Stall {
                    took: Duration::from_millis(700),
                    phase,
                    what: "Ctrl+S".into()
                }
            );
        }
        let mut w = StallWatch::new();
        w.input_read(t0, ctrl_s());
        let s = w
            .frame_drawn(t0 + Duration::from_secs(1), threshold, Some("file.save"))
            .unwrap();
        assert_eq!(s.what, "file.save");
        // A zero threshold turns the record off.
        w.input_read(t0, Seen::Focus);
        assert_eq!(
            w.frame_drawn(t0 + Duration::from_secs(9), Duration::ZERO, None),
            None
        );
    }

    #[test]
    fn the_line_has_time_phase_what_and_milliseconds() {
        let s = Stall {
            took: Duration::from_micros(812_400),
            phase: StallPhase::Draw,
            what: "bad\tname\n".into(),
        };
        let at: jiff::Timestamp = "2026-12-02T10:11:12Z".parse().unwrap();
        assert_eq!(
            s.line(at),
            "2026-12-02T10:11:12Z\tdraw\tbad name \t812 ms\n"
        );
        assert_eq!(StallPhase::Input.label(), "input");
        assert_eq!(StallPhase::Tick.label(), "tick");
    }

    #[test]
    fn keys_and_other_inputs_are_named() {
        use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let k = |code, m| describe(Seen::of(&Event::Key(KeyEvent::new(code, m))));
        assert_eq!(k(KeyCode::Char('s'), KeyModifiers::CONTROL), "Ctrl+S");
        assert_eq!(
            k(KeyCode::Char(' '), KeyModifiers::ALT | KeyModifiers::SHIFT),
            "Alt+Shift+Space"
        );
        assert_eq!(k(KeyCode::F(5), KeyModifiers::SUPER), "Super+F5");
        assert_eq!(k(KeyCode::Enter, KeyModifiers::NONE), "Enter");
        assert_eq!(describe(Seen::of(&Event::Paste("x".into()))), "paste");
        assert_eq!(describe(Seen::of(&Event::FocusLost)), "focus");
        assert_eq!(describe(Seen::of(&Event::Resize(1, 1))), "resize");
        assert_eq!(describe(Seen::Mouse), "mouse");
    }

    #[test]
    fn the_log_is_owner_only_and_capped() {
        let dir = scratch("cap");
        let path = dir.join("nested").join(FILE_NAME);
        append(&path, "one\n").unwrap();
        append(&path, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let big = "x".repeat(usize::try_from(MAX_LOG_BYTES).unwrap());
        append(&path, &big).unwrap();
        let old = dir.join("nested").join(format!("{FILE_NAME}.1"));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "one\ntwo\n");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), MAX_LOG_BYTES);
        append(&path, "three\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "three\n");
        assert_eq!(std::fs::metadata(&old).unwrap().len(), MAX_LOG_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A deliberately slow action (a real action id, then a sleep longer than
    /// the threshold) is written to the log with its id, and the session's
    /// first stall names the log in Messages; a second stall adds no second
    /// message. The sleep only ever makes the input slower, so this cannot
    /// pass or fail by machine speed.
    #[test]
    fn a_slow_action_is_recorded_and_announced_once() {
        let dir = scratch("slow");
        let mut app = app_in(&dir);
        let log = app.stall.log.clone().unwrap();
        let threshold = Duration::from_millis(5);
        let before = app.messages.items.len();
        for round in 0..2 {
            let mut w = StallWatch::new();
            w.input_read(Instant::now(), ctrl_s());
            app.stall.begin_input();
            app.run_action("view.toggle_menu");
            std::thread::sleep(Duration::from_millis(20));
            w.handled(Duration::from_millis(20));
            let stall = w
                .frame_drawn(Instant::now(), threshold, app.stall.last_action())
                .expect("slower than the threshold");
            assert_eq!(stall.what, "view.toggle_menu");
            assert_eq!(stall.phase, StallPhase::Input);
            app.record_stall(&stall);
            let text = std::fs::read_to_string(&log).unwrap();
            assert_eq!(text.lines().count(), round + 1, "{text}");
            assert!(text.contains("\tinput\tview.toggle_menu\t"), "{text}");
        }
        let added: Vec<String> = app.messages.items[before..]
            .iter()
            .map(|m| m.text.clone())
            .collect();
        let notes: Vec<&String> = added
            .iter()
            .filter(|m| m.contains(&log.display().to_string()))
            .collect();
        assert_eq!(notes.len(), 1, "one note names the log: {added:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without a slow input nothing is written and nothing is said: a real
    /// key through the App, under the default threshold.
    #[test]
    fn a_quick_input_writes_nothing() {
        let dir = scratch("quick");
        let mut app = app_in(&dir);
        let log = app.stall.log.clone().unwrap();
        let before = app.messages.items.len();
        let mut w = StallWatch::new();
        let t0 = Instant::now();
        w.input_read(t0, ctrl_s());
        app.stall.begin_input();
        app.on_key(vix_input::KeyEvent::new(
            vix_input::KeyCode::Char('x'),
            vix_input::KeyModifiers::NONE,
        ));
        // The frame is stamped 1 ms after the read, whatever the machine.
        let stall = w.frame_drawn(
            t0 + Duration::from_millis(1),
            Duration::from_millis(Settings::default().editor_behavior.stall_threshold_ms),
            app.stall.last_action(),
        );
        assert_eq!(stall, None);
        assert!(!log.exists());
        assert_eq!(app.messages.items.len(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_state_notes_the_latest_action_per_input() {
        let mut s = StallState {
            last_action: String::new(),
            log: None,
            announced: false,
        };
        assert_eq!(s.last_action(), None);
        s.note_action("a.one");
        s.note_action("a.two");
        assert_eq!(s.last_action(), Some("a.two"));
        s.begin_input();
        assert_eq!(s.last_action(), None);
        assert!(log_path().unwrap().ends_with(FILE_NAME));
    }
}

//! End-to-end tests of the real `vix` binary in a real terminal (tmux).
//!
//! Every other test drives `App` in-process on a `TestBackend`, so the
//! binary's own terminal setup, event loop, input decoding and teardown
//! (`tui/src/main.rs`) never run under test, and neither do bugs that only
//! show up in a real terminal. These start `vix` in a detached tmux session
//! on a private server socket (`tmux -L`, so a person's own tmux sessions are
//! never touched) with a throwaway `HOME` and config, send keys with
//! `send-keys`, and read the screen with `capture-pane`.
//!
//! Skipped (with a message) when `tmux` is not installed. Unix only: tmux
//! does not run on Windows.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::cell::Cell;
use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long any one wait lasts before the test fails: a bound, never a pause.
/// Generous, since the machine can be very busy while the suite runs.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long `vix` goes without drawing a frame before
/// `Session::press_past_probe` takes it to be waiting on input that a stray
/// reader took. An idle `vix` draws twice a second, so this is ten frames
/// missed: a watchdog for a stopped loop, never a pause a passing test waits.
const STALLED: Duration = Duration::from_secs(5);

/// One line of `vix`'s frame signal (`VIX_TEST_FRAME_FILE`, T928).
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    /// Key presses `vix` had read when it drew this frame.
    keys: u64,
}

/// What a wait on the frame signal ended with.
enum Waited {
    /// A frame line arrived.
    Frame(Frame),
    /// The signal ended: `vix` exited.
    Exited,
}

/// One tmux server and session running `vix`, torn down on drop.
///
/// Every wait is on `vix`'s frame signal: `vix` writes a line to a named
/// pipe after each frame it draws, with the number of key presses it has
/// read, and closes the pipe when it exits. So a test sends a key and waits
/// for the frame that has it, rather than sleeping and hoping, and the next
/// key is never sent before `vix` has read the last one (an `Escape` read
/// together with the key after it decodes as one Alt-modified key).
struct Session {
    socket: String,
    home: PathBuf,
    /// The frame lines, read from the pipe on a thread of their own.
    frames: Receiver<Frame>,
    /// The key presses sent so far.
    sent: Cell<u64>,
}

impl Session {
    /// Start `vix args…` in a 120×40 session, in `dir`, or `None` when tmux
    /// is not installed.
    fn start(name: &str, dir: &Path, args: &[&str]) -> Option<Session> {
        Self::start_sized(name, dir, args, (120, 40))
    }

    /// [`Session::start`] in a terminal of `(columns, rows)`.
    fn start_sized(name: &str, dir: &Path, args: &[&str], size: (u16, u16)) -> Option<Session> {
        if Command::new("tmux").arg("-V").output().is_err() {
            eprintln!("tmux not installed; skipping");
            return None;
        }
        let socket = format!("vix-e2e-{name}-{}", std::process::id());
        let home = vix_fileops::user_dirs::temp_dir().join(format!("{socket}-home"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("config")).unwrap();
        let pipe = home.join("frames");
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success(),
            "mkfifo failed"
        );
        let frames = read_frames(pipe.clone());
        let mut cmd = vec![env!("CARGO_BIN_EXE_vix").to_string()];
        cmd.extend(args.iter().map(|a| (*a).to_string()));
        let session = Session {
            socket,
            home,
            frames,
            sent: Cell::new(0),
        };
        let env = |k: &str, v: &Path| format!("{k}={}", v.display());
        let status = Command::new("tmux")
            .args([
                "-L",
                &session.socket,
                "-f",
                "/dev/null",
                "new-session",
                "-d",
            ])
            .args(["-x", &size.0.to_string(), "-y", &size.1.to_string()])
            .args(["-s", "e2e", "-c"])
            .arg(dir)
            .args(["-e", &env("HOME", &session.home)])
            .args(["-e", &env("XDG_CONFIG_HOME", &session.home.join("config"))])
            .args(["-e", &env("XDG_DATA_HOME", &session.home.join("data"))])
            .args(["-e", &env("VIX_TEST_FRAME_FILE", &pipe)])
            .args(["-e", "TERM=xterm-256color"])
            .args(cmd)
            .status()
            .unwrap();
        assert!(status.success(), "tmux new-session failed");
        Some(session)
    }

    fn tmux(&self, args: &[&str]) -> Output {
        Command::new("tmux")
            .args(["-L", &self.socket])
            .args(args)
            .output()
            .unwrap()
    }

    /// The visible screen, one line per row.
    fn screen(&self) -> String {
        String::from_utf8_lossy(&self.tmux(&["capture-pane", "-p", "-t", "e2e"]).stdout)
            .into_owned()
    }

    /// The next frame line, or the end of the signal; fails once `deadline`
    /// passes with neither.
    fn next_frame(&self, deadline: Instant, what: &str) -> Waited {
        let left = deadline.saturating_duration_since(Instant::now());
        match self.frames.recv_timeout(left) {
            Ok(frame) => Waited::Frame(frame),
            Err(RecvTimeoutError::Disconnected) => Waited::Exited,
            Err(RecvTimeoutError::Timeout) => {
                panic!("timed out waiting for {what}; screen:\n{}", self.screen())
            }
        }
    }

    /// Wait for a frame drawn after `vix` read every key sent so far.
    fn settle(&self, what: &str) -> Frame {
        let deadline = Instant::now() + DEADLINE;
        loop {
            match self.next_frame(deadline, what) {
                Waited::Frame(f) if f.keys >= self.sent.get() => return f,
                Waited::Frame(_) => {}
                Waited::Exited => panic!("vix exited while waiting for {what}"),
            }
        }
    }

    /// Send tmux key names (`"C-s"`, `"Escape"`), one key press each, and
    /// wait until `vix` has read them and drawn the frame after.
    fn keys(&self, keys: &[&str]) {
        self.send(keys);
        self.settle(&format!("{keys:?} to be read"));
    }

    /// Send tmux key names without waiting.
    fn send(&self, keys: &[&str]) {
        let mut args = vec!["send-keys", "-t", "e2e"];
        args.extend_from_slice(keys);
        assert!(self.tmux(&args).status.success());
        self.sent
            .set(self.sent.get() + u64::try_from(keys.len()).unwrap());
    }

    /// Type `text` (one key press per character) and wait as [`Session::keys`] does.
    fn type_text(&self, text: &str) {
        assert!(
            self.tmux(&["send-keys", "-t", "e2e", "-l", text])
                .status
                .success()
        );
        self.sent
            .set(self.sent.get() + u64::try_from(text.chars().count()).unwrap());
        self.settle(&format!("{text:?} to be read"));
    }

    /// Wait until the screen satisfies `ok`, looking again after each frame
    /// `vix` draws (tmux may show a frame a moment after `vix` signals it, and
    /// `vix` redraws at least twice a second), or fail showing the screen.
    fn wait_until(&self, what: &str, ok: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let screen = self.screen();
            if ok(&screen) {
                return screen;
            }
            if let Waited::Exited = self.next_frame(deadline, what) {
                panic!(
                    "vix exited while waiting for {what}; screen:\n{}",
                    self.screen()
                );
            }
        }
    }

    /// Wait until the screen contains `text`, or fail showing the screen.
    fn wait_for(&self, text: &str) -> String {
        self.wait_until(&format!("{text:?}"), |screen| screen.contains(text))
    }

    /// Wait for `vix` to exit (its frame signal ends), or fail showing the screen.
    fn wait_exit(&self, what: &str) {
        let deadline = Instant::now() + DEADLINE;
        while let Waited::Frame(_) = self.next_frame(deadline, what) {}
    }

    /// Send `key` until `vix` reads it, for a key a stray graphics-query
    /// reader may take first (`an_image_on_the_command_line_leaves_the_keyboard_working`).
    ///
    /// The reader takes one read of the terminal, then ends. If it takes the
    /// key, either `vix` never saw it and keeps drawing (it polls for input
    /// after every frame, so a key it can read is read before the second frame
    /// whose loop began after the key was sent; three frames without it mean
    /// it was taken), or `vix` had been woken for it and now waits to read
    /// input that is gone, drawing nothing until the next key (an idle `vix`
    /// draws twice a second, so [`STALLED`] without a frame means that). In
    /// both cases the key is sent again; sent again, it reaches `vix`.
    fn press_past_probe(&self, key: &str) {
        let deadline = Instant::now() + DEADLINE;
        let before = self.sent.get();
        while Instant::now() < deadline {
            // Lines already waiting were written before this send.
            while self.frames.try_recv().is_ok() {}
            self.tmux_send(key);
            let mut seen = 0;
            while seen < 3 {
                match self.frames.recv_timeout(STALLED) {
                    Ok(f) if f.keys > before => {
                        // Read now; count it once however often it was sent.
                        self.sent.set(f.keys);
                        return;
                    }
                    Ok(_) => seen += 1,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        panic!("vix exited while waiting for {key:?}")
                    }
                }
            }
        }
        panic!("vix never read {key:?}; screen:\n{}", self.screen());
    }

    /// Send one tmux key name without counting it.
    fn tmux_send(&self, key: &str) {
        assert!(self.tmux(&["send-keys", "-t", "e2e", key]).status.success());
    }

    /// Quit with one Ctrl+Q and wait for `vix` to exit. Every earlier key was
    /// read on its own (see [`Session::keys`]), so one is enough.
    fn quit(&self) {
        self.send(&["C-q"]);
        self.wait_exit("vix to exit after Ctrl+Q");
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tmux(&["kill-server"]);
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// Read `vix`'s frame lines from the named pipe `pipe` on a thread of its
/// own. The channel ends when `vix` closes the pipe, that is when it exits.
fn read_frames(pipe: PathBuf) -> Receiver<Frame> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Opening the read end waits for `vix` to open the write end.
        let Ok(file) = std::fs::File::open(&pipe) else {
            return;
        };
        for line in std::io::BufReader::new(file).lines() {
            let Ok(line) = line else { return };
            let mut words = line.split_whitespace();
            let frame = match (words.next(), words.next(), words.next(), words.next()) {
                (Some("frame"), Some(_), Some("keys"), Some(keys)) => Frame {
                    keys: keys.parse().unwrap(),
                },
                _ => panic!("not a frame line: {line:?}"),
            };
            if tx.send(frame).is_err() {
                return;
            }
        }
    });
    rx
}

fn workspace(name: &str) -> PathBuf {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-e2e-ws-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Open a file, see it on screen, type, save with Ctrl+S, quit with Ctrl+Q:
/// the text is on disk and the terminal is given back.
#[test]
fn edit_save_and_quit_in_a_real_terminal() {
    let dir = workspace("edit");
    std::fs::write(dir.join("notes.txt"), "first line\n").unwrap();
    let Some(s) = Session::start("edit", &dir, &["notes.txt"]) else {
        return;
    };
    let screen = s.wait_for("first line");
    assert!(screen.contains("File"), "the menu bar is drawn:\n{screen}");
    // The first-run welcome may be on top; Esc dismisses it.
    s.keys(&["Escape"]);
    s.keys(&["C-End"]);
    s.type_text("typed in tmux");
    s.wait_for("typed in tmux");
    // Saving is done by the time the frame after Ctrl+S is drawn.
    s.keys(&["C-s"]);
    assert!(
        std::fs::read_to_string(dir.join("notes.txt"))
            .unwrap()
            .contains("typed in tmux"),
        "not saved; screen:\n{}",
        s.screen()
    );
    s.quit();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A first launch (a fresh scratch config) shows the Welcome dialog, and
/// Ctrl+Q quits from it as from the editor (T932: `scripts/bench-compare`'s
/// warm-up once saw "did not quit within 10 s" there).
#[test]
fn ctrl_q_quits_from_the_first_launch_welcome() {
    let dir = workspace("welcome-quit");
    std::fs::write(dir.join("w.txt"), "x\n").unwrap();
    let Some(s) = Session::start("welcome-quit", &dir, &["w.txt"]) else {
        return;
    };
    s.wait_for("press Esc to close it");
    // One Ctrl+Q, never resent: before T932 the first one only closed the
    // dialog (its `q` close key ignored the Control modifier) and the app
    // stayed up.
    s.send(&["C-q"]);
    s.wait_exit("one Ctrl+Q to quit from the Welcome dialog");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `vix some-folder` opens that folder as the workspace: its files are in the
/// explorer and nothing reports a failed open; Ctrl+Q then quits.
#[test]
fn a_folder_argument_opens_that_folder_as_the_workspace() {
    let dir = workspace("folder");
    std::fs::create_dir(dir.join("project")).unwrap();
    std::fs::write(dir.join("project").join("proj_file.txt"), "x\n").unwrap();
    let Some(s) = Session::start("folder", &dir, &["project"]) else {
        return;
    };
    let screen = s.wait_for("proj_file.txt");
    assert!(!screen.contains("Open failed"), "{screen}");
    s.keys(&["Escape"]);
    s.quit();
    let _ = std::fs::remove_dir_all(&dir);
}

/// In an 80×24 terminal every top-level menu stays on the menu bar (Help used
/// to be cut off past column 80) and the command palette's key hint keeps its
/// end ("Esc close" used to fall off the right edge).
#[test]
fn an_80_column_terminal_keeps_every_menu_and_the_palette_hint() {
    let dir = workspace("narrow");
    std::fs::write(dir.join("narrow.txt"), "x\n").unwrap();
    let Some(s) = Session::start_sized("narrow", &dir, &["narrow.txt"], (80, 24)) else {
        return;
    };
    s.wait_for("narrow.txt");
    s.keys(&["Escape"]);
    // Feature sets with fewer menus keep the roomy padding; either way Help
    // is on the menu bar.
    s.wait_until("the whole menu bar", |screen| {
        screen.lines().next().unwrap_or_default().contains(" Help")
    });
    s.keys(&["C-p"]);
    s.wait_for("Esc close");
    s.keys(&["Escape"]);
    s.quit();
    let _ = std::fs::remove_dir_all(&dir);
}

/// View → Accessibility's Screen Reader Mode, run from the command palette
/// in the real binary, is confirmed on the status line (`spec/accessibility` §7;
/// that it is saved on exit is checked in-process, in
/// `integration::accessibility`, since a test build keeps its config in a
/// per-process directory).
#[test]
fn screen_reader_mode_from_the_palette_is_confirmed() {
    let dir = workspace("a11y");
    std::fs::write(dir.join("a11y.txt"), "x\n").unwrap();
    let Some(s) = Session::start("a11y", &dir, &["a11y.txt"]) else {
        return;
    };
    s.wait_for("a11y.txt");
    s.keys(&["Escape"]);
    s.keys(&["C-p"]);
    s.wait_for("Esc close");
    s.type_text(">screen reader mode");
    s.wait_for("Accessibility");
    s.keys(&["Enter"]);
    s.wait_for("Screen-reader mode on");
    s.quit();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A 4 × 4 red PNG.
const DOT_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26, 0x93, 0x09,
    0x29, 0x00, 0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x47, 0x0c, 0xc4, 0x71, 0x00, 0xae, 0x93, 0x0f, 0xf1, 0xd0, 0x5f, 0x23, 0x9e, 0x00, 0x00, 0x00,
    0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// An image named on the command line is shown only once the terminal is in
/// raw mode, so the graphics query it needs cannot leave the terminal in
/// cooked mode: here tmux has no outer terminal to answer the query, which
/// used to turn echo back on and freeze every key (Ctrl+P typed `^P`).
#[test]
fn an_image_on_the_command_line_leaves_the_keyboard_working() {
    let dir = workspace("image-arg");
    std::fs::write(dir.join("dot.png"), DOT_PNG).unwrap();
    let Some(s) = Session::start("image-arg", &dir, &["dot.png"]) else {
        return;
    };
    s.wait_for("dot.png");
    // The graphics query gave up waiting for an answer, but its reader thread
    // is still blocked reading the terminal and takes whatever arrives next:
    // one key may be taken by it instead of reaching Vix. `press_past_probe`
    // sees that from the frame signal and sends the key again; after that
    // every key reaches Vix.
    s.press_past_probe("Escape");
    s.press_past_probe("C-p");
    s.wait_for("Command Palette");
    s.press_past_probe("Escape");
    s.wait_until("the palette to close", |screen| {
        !screen.contains("Command Palette")
    });
    s.press_past_probe("C-q");
    s.wait_exit("vix to exit after Ctrl+Q");
    let _ = std::fs::remove_dir_all(&dir);
}

//! Integrated terminal: a real PTY hosting a shell, parsed by `vt100`.
//!
//! [`Terminal::open`] spawns the user's shell on a pseudo-terminal
//! ([`portable_pty`], so it works on Unix and Windows `ConPTY`). A reader thread
//! feeds the shell's output into a shared `vt100::Parser`, which maintains the
//! screen grid the UI renders. Key events are encoded to terminal byte sequences
//! by [`encode_key`] and written back to the PTY.
//!
//! The parser keeps a bounded scrollback (at most [`MAX_SCROLLBACK`] lines),
//! which [`Terminal::scroll_by`] pages through; a [`Selection`] copies text
//! out of the visible view; [`encode_mouse`] forwards the mouse when the child
//! asked for it; and [`Tabs`] holds several terminals at once (T631).
//!
//! The pure parts (key and mouse encoding, scrolling a bare parser, selection
//! text, the tab set) are unit-tested here without a PTY.
//!
//! # Threading model
//!
//! Each [`Terminal`] has one detached reader thread (started in `spawn_pty`)
//! that blocks on the PTY master, scans the bytes for OSC 7 working-directory
//! announcements and then feeds them to the shared parser under its mutex.
//! The UI thread only ever *locks* the parser to read the screen
//! ([`Terminal::lock`]); writes to the shell go straight to the PTY writer from
//! the UI thread. The thread exits on EOF/error and clears
//! [`Terminal::alive`]; dropping the `Terminal` kills and reaps the child,
//! which is what produces that EOF.
//!
//! A second detached thread, the exit watcher, holds Vix's own copy of the
//! PTY slave until the child has exited (it checks every [`EXIT_POLL`]), and
//! only then closes it (T884). While Vix holds the slave, the child's exit is
//! not the last close of the terminal, so what the child wrote just before it
//! exited stays readable: on macOS, a child that closed the last slave while
//! its output was still unread (`printenv`, a failing `ssh`, a short `exec`)
//! lost that output, about 3 children in 100 under load.
//!
//! Opening the PTY itself is tried up to [`OPENPTY_TRIES`] times (T885): on
//! a loaded Mac, `openpty` now and then fails for no lasting reason while
//! other PTYs are being opened. The child itself is shared
//! with the watcher behind a mutex, so it is reaped exactly once and never
//! signalled after it has been reaped. A poisoned mutex is recovered rather than
//! propagated -- a panic in one consumer must not freeze the terminal.
//!
//! # Coordinates
//!
//! Selections, mouse events and [`Terminal::row_text`] use *view* coordinates:
//! (row, col) cells of what is currently displayed, which moves when the view
//! is scrolled back. That is why scrolling and resizing clear the selection.
//!
//! Spec: `crates/vix-terminal/spec/index.md`.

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

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use vix_input::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

mod tabs;
pub use tabs::Tabs;

/// Default scrollback, in lines, of a new terminal (the `terminal_scrollback`
/// setting's default).
pub const DEFAULT_SCROLLBACK: usize = 2000;

/// The most scrollback lines a terminal keeps, whatever the setting says. A
/// `vt100` cell is about 36 bytes, so a full 200-column scrollback at this cap
/// is roughly 360 MB; the default is a twenty-fifth of that.
pub const MAX_SCROLLBACK: usize = 50_000;

/// How often the exit watcher checks whether a terminal's child has exited
/// (and so whether Vix's copy of the PTY slave can be closed).
pub const EXIT_POLL: Duration = Duration::from_millis(50);

/// How many times opening a terminal tries to open a PTY before it reports
/// the failure (T885).
pub const OPENPTY_TRIES: u32 = 5;

/// The pause before the first retry of a failed PTY open; each later pause is
/// twice the one before (25, 50, 100 and 200 ms, so under 0.4 s in all).
pub const OPENPTY_PAUSE: Duration = Duration::from_millis(25);

/// The child process of a terminal, shared by the [`Terminal`] (which kills
/// and reaps it) and its exit watcher (which waits for it to exit).
type SharedChild = Arc<Mutex<Box<dyn portable_pty::Child + Send + Sync>>>;

/// No arguments to a spawned program.
const NO_ARGS: &[&str] = &[];

/// `a + b` for cell columns; a column past the top of the type is the top.
fn add_u16(a: u16, b: u16) -> u16 {
    add_u16_or(a, b, u16::MAX)
}

/// `a + b`, or the declared `fallback` when the sum does not fit.
fn add_u16_or(a: u16, b: u16, fallback: u16) -> u16 {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// `n` as the non-zero size `vt100` takes (0 becomes 1).
fn nonzero(n: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(n).unwrap_or(std::num::NonZeroU16::MIN)
}

/// The scrollback a terminal keeps for a configured `lines`: at most
/// [`MAX_SCROLLBACK`] (0 turns scrollback off).
#[must_use]
pub fn clamp_scrollback(lines: usize) -> usize {
    lines.min(MAX_SCROLLBACK)
}

/// A running integrated terminal: the PTY master, the child shell, and the shared
/// `vt100` parser holding the screen state.
///
/// Dropping it kills and reaps the child (see the `Drop` impl).
pub struct Terminal {
    /// Screen state, shared with the reader thread (which writes) and the UI
    /// (which reads via [`Terminal::lock`]).
    parser: Arc<Mutex<vt100::Parser>>,
    /// Input side of the PTY: bytes written here reach the shell's stdin.
    writer: Box<dyn Write + Send>,
    /// The PTY master, kept for resizing (and so the slave stays valid).
    master: Box<dyn portable_pty::MasterPty + Send>,
    /// The shell process, killed and reaped on drop/restart; shared with the
    /// exit watcher.
    child: SharedChild,
    /// Cleared by the reader thread on EOF; see [`Terminal::alive`].
    alive: Arc<AtomicBool>,
    /// Current grid height; always at least 1.
    rows: u16,
    /// Current grid width; always at least 1.
    cols: u16,
    /// Mouse selection in view coordinates; cleared whenever the view moves.
    selection: Option<Selection>,
    /// What was spawned, so [`Terminal::restart`] can run it again (T666).
    spawn: SpawnSpec,
    /// The shell's working directory as last announced by OSC 7 (T666).
    osc_cwd: Arc<Mutex<Option<std::path::PathBuf>>>,
    /// Whether editor chords go to the shell (`true`, the default) or stay
    /// with the editor (T666).
    capture: bool,
    /// Whether the shell's exit has been reported (see
    /// [`Terminal::take_exit_notice`]).
    exit_noted: bool,
}

/// The command a [`Terminal`] runs, kept for [`Terminal::restart`].
#[derive(Debug, Clone)]
struct SpawnSpec {
    /// Executable to run (a shell, or e.g. `ssh`).
    program: std::ffi::OsString,
    /// Arguments passed to `program`.
    args: Vec<std::ffi::OsString>,
    /// Directory the process starts in; also the fallback for [`Terminal::cwd`].
    cwd: std::path::PathBuf,
}

/// The live half of a terminal: the PTY and its child. Split out so
/// [`Terminal::restart`] can build a complete replacement before touching the
/// old one (a failed spawn then leaves the terminal as it was).
struct Pty {
    /// See `Terminal::writer`.
    writer: Box<dyn Write + Send>,
    /// See `Terminal::master`.
    master: Box<dyn portable_pty::MasterPty + Send>,
    /// See `Terminal::child`.
    child: SharedChild,
    /// See `Terminal::alive`.
    alive: Arc<AtomicBool>,
}

/// Open a PTY of `rows`x`cols` running `spec`, with a reader thread feeding
/// `parser` and tracking OSC 7 into `osc_cwd`.
fn spawn_pty(
    spec: &SpawnSpec,
    rows: u16,
    cols: u16,
    parser: &Arc<Mutex<vt100::Parser>>,
    osc_cwd: &Arc<Mutex<Option<std::path::PathBuf>>>,
) -> std::io::Result<Pty> {
    let pty = portable_pty::native_pty_system();
    let size = portable_pty::PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    };
    let pair = open_retrying(OPENPTY_TRIES, OPENPTY_PAUSE, std::thread::sleep, || {
        pty.openpty(size)
    })?;
    let mut cmd = portable_pty::CommandBuilder::new(&spec.program);
    cmd.args(&spec.args);
    cmd.cwd(&spec.cwd);
    // The workspace's activated environment (venv/direnv/mise; T667).
    vix_project_env::apply_to(|key, value| match value {
        Some(value) => cmd.env(key, value),
        None => cmd.env_remove(key),
    });
    // Set after the project env so a venv/direnv `TERM` cannot downgrade what
    // `vt100` and `encode_key` are written against.
    cmd.env("TERM", "xterm-256color");
    let child: SharedChild = Arc::new(Mutex::new(
        pair.slave.spawn_command(cmd).map_err(|e| to_io(&e))?,
    ));
    // Keep our copy of the slave until the child has exited, then close it so
    // the reader sees EOF (T884; see the module docs for why).
    let watched = Arc::clone(&child);
    let slave = pair.slave;
    std::thread::spawn(move || {
        while !exited(&watched) {
            std::thread::sleep(EXIT_POLL);
        }
        drop(slave);
    });
    let mut reader = pair.master.try_clone_reader().map_err(|e| to_io(&e))?;
    let writer = pair.master.take_writer().map_err(|e| to_io(&e))?;
    let alive = Arc::new(AtomicBool::new(true));
    let reader_parser = Arc::clone(parser);
    let reader_alive = Arc::clone(&alive);
    let reader_cwd = Arc::clone(osc_cwd);
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut osc = Osc7Scanner::default();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    // Scan before parsing; `vt100` ignores OSC 7 itself, so this is
                    // the only place the announced directory is seen.
                    #[expect(
                        clippy::indexing_slicing,
                        reason = "RCA-EXC-2: read returns at most the buffer length, so n is at most buf.len()"
                    )]
                    let received = &buf[..n];
                    if let Some(dir) = osc.feed(received) {
                        *reader_cwd
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(dir);
                    }
                    // `Ok` only: on a poisoned lock the output is dropped rather
                    // than panicking the reader and silently killing the terminal.
                    if let Ok(mut p) = reader_parser.lock() {
                        p.process(received);
                    }
                }
            }
        }
        reader_alive.store(false, Ordering::SeqCst);
    });
    Ok(Pty {
        writer,
        master: pair.master,
        child,
        alive,
    })
}

/// Call `open` until it succeeds, at most `tries` times (at least once),
/// calling `sleep` with `pause`, then twice that, and so on, between tries
/// (T885). On macOS, opening a PTY while other processes open theirs now and
/// then fails for no lasting reason: `openpty` returns the kernel's internal
/// "redrive open" code (-6) that should never reach a program, and the next
/// try succeeds. A PTY table that is really full (`kern.tty.ptmx_max`) may
/// free a slot as other terminals close. After the last try the error says
/// so, with the last cause.
fn open_retrying<T>(
    tries: u32,
    pause: Duration,
    mut sleep: impl FnMut(Duration),
    mut open: impl FnMut() -> anyhow::Result<T>,
) -> std::io::Result<T> {
    let mut pause = pause;
    let mut attempts: u32 = 0;
    loop {
        attempts = attempts.saturating_add(1);
        match open() {
            Ok(opened) => return Ok(opened),
            Err(e) if attempts >= tries => {
                return Err(std::io::Error::other(format!(
                    "could not open a pseudo-terminal (tried {attempts} times): {e}"
                )));
            }
            Err(_) => {
                sleep(pause);
                pause = pause.saturating_mul(2);
            }
        }
    }
}

/// Whether `child` has exited (reaping it if so); an error counts as exited,
/// since nothing more can be learned about it.
fn exited(child: &SharedChild) -> bool {
    let mut child = child
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    !matches!(child.try_wait(), Ok(None))
}

/// Kill `child` if it is still running, then reap it. The check and the kill
/// happen under the lock the exit watcher reaps under, so a child that has
/// already been reaped (whose pid may belong to another process by now) is
/// never signalled.
fn stop_child(child: &SharedChild) {
    let mut child = child
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // `portable_pty::Child` does not kill the shell on drop, and the reader
        // thread holds a cloned master fd, so without this the shell process and
        // its reader thread would leak on every terminal close/reopen. Once the
        // child is reaped the exit watcher closes Vix's copy of the PTY slave,
        // so the reader sees EOF and exits.
        stop_child(&self.child);
    }
}

impl Terminal {
    /// Spawn `shell` on a new PTY of `rows`×`cols`, rooted at `cwd`, keeping
    /// up to `scrollback` lines (clamped by [`clamp_scrollback`]).
    ///
    /// # Errors
    /// Returns an error if the PTY cannot be created or the shell cannot spawn.
    pub fn open(
        shell: &str,
        cwd: &std::path::Path,
        rows: u16,
        cols: u16,
        scrollback: usize,
    ) -> std::io::Result<Terminal> {
        Terminal::open_command(shell, NO_ARGS, cwd, rows, cols, scrollback)
    }

    /// Spawn `program` with `args` on a new PTY of `rows`×`cols`, rooted at
    /// `cwd` (the OC menu's `exec -it <container> sh` tab, and a remote
    /// workspace's `ssh -t` session, T716), keeping up to `scrollback` lines
    /// (clamped by [`clamp_scrollback`]).
    ///
    /// # Errors
    /// Returns an error if the PTY cannot be created or the program cannot spawn.
    pub fn open_command<S: AsRef<std::ffi::OsStr>>(
        program: impl AsRef<std::ffi::OsStr>,
        args: &[S],
        cwd: &std::path::Path,
        rows: u16,
        cols: u16,
        scrollback: usize,
    ) -> std::io::Result<Terminal> {
        let rows = rows.max(1);
        let cols = cols.max(1);
        let spec = SpawnSpec {
            program: program.as_ref().to_os_string(),
            args: args.iter().map(|a| a.as_ref().to_os_string()).collect(),
            cwd: cwd.to_path_buf(),
        };
        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            nonzero(rows),
            nonzero(cols),
            clamp_scrollback(scrollback),
        )));
        let osc_cwd = Arc::new(Mutex::new(None));
        let pty = spawn_pty(&spec, rows, cols, &parser, &osc_cwd)?;
        Ok(Terminal {
            parser,
            writer: pty.writer,
            master: pty.master,
            child: pty.child,
            alive: pty.alive,
            rows,
            cols,
            selection: None,
            spawn: spec,
            osc_cwd,
            capture: true,
            exit_noted: false,
        })
    }

    /// Run the same command again on a fresh PTY, keeping this terminal's
    /// screen and scrollback (T666). The old child is killed first; `marker`
    /// is written into the transcript as a separator line, after the screen
    /// is returned to its normal, mouse-free state (so a shell that died in
    /// `vim` does not leave the new one on the alternate screen).
    ///
    /// # Errors
    /// Returns an error if the new PTY cannot be created, in which case the
    /// terminal is left as it was.
    pub fn restart(&mut self, marker: &str) -> std::io::Result<()> {
        // Spawn the replacement first so an error leaves the old shell running.
        // The old reader thread keeps feeding the same parser until the kill
        // below makes it hit EOF; its `alive` flag is a separate Arc, so it
        // cannot mark the new shell dead.
        let pty = spawn_pty(
            &self.spawn,
            self.rows,
            self.cols,
            &self.parser,
            &self.osc_cwd,
        )?;
        stop_child(&self.child);
        self.selection = None;
        {
            let mut parser = self.lock();
            parser.screen_mut().set_scrollback(0);
            // Leave the alternate screen only if the old shell was on it:
            // doing so from the normal screen would discard the transcript.
            let leave_alt = if parser.screen().alternate_screen() {
                "\x1b[?1049l"
            } else {
                ""
            };
            // Mouse-tracking modes off (1000/1002/1003) and SGR encoding off (1006),
            // plus an attribute reset, so the old child's leftovers do not leak.
            let reset = "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[0m";
            // Strip control characters so `marker` cannot inject escape sequences.
            let line = marker.replace(['\r', '\n', '\x1b'], " ");
            parser.process(format!("{leave_alt}{reset}\r\n{line}\r\n").as_bytes());
        }
        self.writer = pty.writer;
        self.master = pty.master;
        self.child = pty.child;
        self.alive = pty.alive;
        self.exit_noted = false;
        *self
            .osc_cwd
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        Ok(())
    }

    /// The shell's working directory: the last one it announced with OSC 7
    /// (`ESC ] 7 ; file://host/path`), else the directory it was started in.
    #[must_use]
    pub fn cwd(&self) -> std::path::PathBuf {
        self.osc_cwd
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| self.spawn.cwd.clone())
    }

    /// `true` once for a shell that has exited: the host reports it, and the
    /// tab stays (so it can be restarted) instead of being dropped.
    pub fn take_exit_notice(&mut self) -> bool {
        // `exit_noted` is reset by `restart`, so a revived shell can be reported again.
        if self.alive() || self.exit_noted {
            return false;
        }
        self.exit_noted = true;
        true
    }

    /// Whether editor chords go to the shell (the default) rather than the
    /// editor.
    #[must_use]
    pub fn capture(&self) -> bool {
        self.capture
    }

    /// Choose whether editor chords go to the shell.
    pub fn set_capture(&mut self, capture: bool) {
        self.capture = capture;
    }

    /// Send `text` to the shell as if pasted, then Enter: wrapped in
    /// bracketed-paste markers when the shell asked for them, else with
    /// newlines as carriage returns (T666).
    pub fn send_text(&mut self, text: &str) {
        let bracketed = self.lock().screen().bracketed_paste();
        self.scroll_to_bottom();
        let bytes = paste_bytes(text, bracketed);
        self.send_bytes(&bytes);
    }

    /// The text of view row `row` (0 is the top of what is shown), trailing
    /// blanks trimmed.
    #[must_use]
    pub fn row_text(&self, row: u16) -> String {
        let parser = self.lock();
        let screen = parser.screen();
        let (_, cols) = screen.size();
        screen
            .contents_between(row, 0, row, cols.get())
            .trim_end()
            .to_string()
    }

    /// The whitespace-delimited word under cell (`row`, `col`) of the view,
    /// with surrounding quotes and brackets trimmed.
    #[must_use]
    pub fn word_at(&self, row: u16, col: u16) -> Option<String> {
        word_in(&self.row_text(row), usize::from(col))
    }

    /// Whether the shell is still running (the reader thread sets this false on EOF).
    #[must_use]
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Current grid size (rows, cols).
    #[must_use]
    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    /// Lock the parser to read its screen for rendering. Hold the guard briefly:
    /// the reader thread blocks on the same mutex while it is held. A poisoned
    /// lock is recovered, not propagated.
    pub fn lock(&self) -> MutexGuard<'_, vt100::Parser> {
        self.parser
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Forward a key event to the shell (an event that [`encode_key`] has no
    /// sequence for does nothing). Write errors are ignored: a dead shell shows
    /// up through [`Terminal::alive`] instead.
    pub fn send_key(&mut self, key: KeyEvent) {
        let bytes = encode_key(key);
        if !bytes.is_empty() {
            let _ = self.writer.write_all(&bytes);
            let _ = self.writer.flush();
        }
    }

    /// Write already-encoded terminal input to the shell (a Cowork guest's
    /// keystrokes on a shared terminal, T697, which the host has checked).
    pub fn send_bytes(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            let _ = self.writer.write_all(bytes);
            let _ = self.writer.flush();
        }
    }

    /// How many lines the view is scrolled back from the live screen (0 when
    /// following the shell).
    #[must_use]
    pub fn scroll_offset(&self) -> usize {
        self.lock().screen().scrollback()
    }

    /// Scroll the view `delta` lines back into the scrollback (negative:
    /// toward the live screen), clamped to what is kept. Clears the selection,
    /// which is in view coordinates. Returns the new offset.
    pub fn scroll_by(&mut self, delta: isize) -> usize {
        self.selection = None;
        scroll_parser(&mut self.lock(), delta)
    }

    /// Back to the live screen (typing does this first).
    pub fn scroll_to_bottom(&mut self) {
        if self.scroll_offset() > 0 {
            self.selection = None;
            self.lock().screen_mut().set_scrollback(0);
        }
    }

    /// The live screen, whatever the view is scrolled to: what a Cowork share
    /// sends (T697), so scrolling back on the host never reaches guests.
    #[must_use]
    pub fn live_screen(&self) -> vt100::Screen {
        let mut screen = self.lock().screen().clone();
        screen.set_scrollback(0);
        screen
    }

    /// The current mouse selection, in view coordinates.
    #[must_use]
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    /// Start, extend or clear the mouse selection.
    pub fn set_selection(&mut self, selection: Option<Selection>) {
        self.selection = selection;
    }

    /// The selected text, or the whole visible view without a selection.
    #[must_use]
    pub fn copy_text(&self) -> String {
        let parser = self.lock();
        match self.selection {
            Some(sel) if !sel.is_empty() => sel.text(parser.screen()),
            _ => parser.screen().contents(),
        }
    }

    /// Whether the child asked for mouse reports (so clicks, drags and the
    /// wheel go to it rather than selecting or scrolling here).
    #[must_use]
    pub fn wants_mouse(&self) -> bool {
        self.lock().screen().mouse_protocol_mode() != vt100::MouseProtocolMode::None
    }

    /// Forward a mouse event at cell (`col`, `row`) of the screen, encoded the
    /// way the child asked; returns `false` when it asked for nothing (or not
    /// for this kind of event).
    pub fn send_mouse(
        &mut self,
        kind: MouseEventKind,
        col: u16,
        row: u16,
        modifiers: KeyModifiers,
    ) -> bool {
        let bytes = {
            let parser = self.lock();
            let screen = parser.screen();
            encode_mouse(
                screen.mouse_protocol_mode(),
                screen.mouse_protocol_encoding(),
                kind,
                col,
                row,
                modifiers,
            )
        };
        self.send_bytes(&bytes);
        !bytes.is_empty()
    }

    /// Resize the PTY and parser to `rows`×`cols` if it changed (both clamped to
    /// at least 1). The selection is cleared because its cells no longer map to
    /// the same text.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(1);
        let cols = cols.max(1);
        if (rows, cols) == (self.rows, self.cols) {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        self.selection = None;
        let size = portable_pty::PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        // Resizing the master delivers SIGWINCH to the shell; the parser grid is
        // resized separately because `vt100` knows nothing about the PTY.
        let _ = self.master.resize(size);
        if let Ok(mut p) = self.parser.lock() {
            p.screen_mut().set_size(nonzero(rows), nonzero(cols));
        }
    }
}

/// What [`paste_bytes`] ends a pasted line with: Enter.
const ENTER: u8 = b'\r';

/// The bytes that send `text` to a shell as a pasted command and press
/// Enter: inside bracketed-paste markers when `bracketed`, else with every
/// newline sent as a carriage return (what Enter types).
///
/// Trailing newlines of `text` are dropped first so exactly one Enter ends the
/// paste.
///
/// # Examples
///
/// ```
/// use vix_terminal::paste_bytes;
///
/// assert_eq!(paste_bytes("ls\n", false), b"ls\r");
/// assert_eq!(paste_bytes("a\nb", false), b"a\rb\r");
/// assert_eq!(paste_bytes("ls", true), b"\x1b[200~ls\x1b[201~\r");
/// ```
#[must_use]
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.trim_end_matches(['\r', '\n']);
    let mut out = Vec::new();
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
    } else {
        out.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
    }
    out.push(ENTER);
    out
}

/// The whitespace-delimited word of `line` that covers character column
/// `col`, with surrounding quotes and brackets (and `,` / `;`) trimmed from both
/// ends and trailing `.` trimmed from the end; `None` on blank space. The pure
/// half of [`Terminal::word_at`]. Used to turn a click on `path/to/file.rs:12,`
/// into something openable.
///
/// # Examples
///
/// ```
/// use vix_terminal::word_in;
///
/// assert_eq!(word_in("see (src/lib.rs), ok", 6).as_deref(), Some("src/lib.rs"));
/// assert_eq!(word_in("a  b", 2), None); // blank cell
/// ```
#[must_use]
pub fn word_in(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.get(col).is_none_or(|c| c.is_whitespace()) {
        return None;
    }
    let mut start = col;
    while let Some(before) = start.checked_sub(1)
        && chars.get(before).is_some_and(|c| !c.is_whitespace())
    {
        start = before;
    }
    let mut end = col;
    while let Some(after) = end.checked_add(1)
        && chars.get(after).is_some_and(|c| !c.is_whitespace())
    {
        end = after;
    }
    let word: String = chars.get(start..=end).unwrap_or(&[]).iter().collect();
    let word = word.trim_matches(|c| {
        matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';'
        )
    });
    let word = word.trim_end_matches('.');
    (!word.is_empty()).then(|| word.to_string())
}

/// Finds OSC 7 (`ESC ] 7 ; file://host/path` ended by BEL or `ESC \`) in the
/// bytes a shell prints, across chunk boundaries: the way a shell tells its
/// terminal where it is (T666). Everything else passes through untouched; the
/// scanner only watches.
#[derive(Debug, Default)]
pub struct Osc7Scanner {
    /// Unconsumed tail of the stream: a partial marker or an unterminated body,
    /// kept so a sequence split across two reads is still recognised. Bounded
    /// by [`OSC7_MAX`].
    carry: Vec<u8>,
}

/// The start of an OSC 7 sequence.
const OSC7: &[u8] = b"\x1b]7;";

/// The longest OSC 7 body kept while waiting for its terminator.
const OSC7_MAX: usize = 4096;

impl Osc7Scanner {
    /// Feed the next chunk of output; returns the last directory announced in
    /// it (or completed by it), if any.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut scan = vix_terminal::Osc7Scanner::default();
    /// // The sequence arrives split across two reads.
    /// assert_eq!(scan.feed(b"out\x1b]7;file://host/tm"), None);
    /// let dir = scan.feed(b"p/x\x07more").unwrap();
    /// assert_eq!(dir, std::path::PathBuf::from("/tmp/x"));
    /// ```
    pub fn feed(&mut self, bytes: &[u8]) -> Option<std::path::PathBuf> {
        self.carry.extend_from_slice(bytes);
        let mut found = None;
        let mut pos = 0;
        loop {
            let rest = self.carry.get(pos..).unwrap_or(&[]);
            let Some(at) = find_sub(rest, OSC7) else {
                // Keep a possible start of the marker split across chunks (the
                // longest proper prefix of `OSC7` that ends the data), discard the rest.
                let keep = (1..OSC7.len())
                    .rev()
                    .find(|&k| OSC7.get(..k).is_some_and(|prefix| rest.ends_with(prefix)))
                    .unwrap_or(0);
                pos = sub_or(self.carry.len(), keep, 0);
                break;
            };
            let body_at = add_or(add_or(pos, at, usize::MAX), OSC7.len(), usize::MAX);
            let body = self.carry.get(body_at..).unwrap_or(&[]);
            if let Some((len, term)) = osc_end(body) {
                if let Some(dir) = body.get(..len).and_then(parse_file_uri) {
                    found = Some(dir);
                }
                pos = add_or(add_or(body_at, len, usize::MAX), term, usize::MAX);
            } else {
                // Unterminated: wait for more, unless it is hopeless. Past
                // `OSC7_MAX` the sequence is junk; drop it all so `carry` stays bounded.
                pos = if body.len() > OSC7_MAX {
                    self.carry.len()
                } else {
                    add_or(pos, at, usize::MAX)
                };
                break;
            }
        }
        self.carry.drain(..pos);
        found
    }
}

/// Index of the first occurrence of `needle` in `hay`.
fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    // An empty needle has no windows to find.
    if needle.is_empty() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Where an OSC body ends: (body length, terminator length), for BEL or `ESC \`.
fn osc_end(body: &[u8]) -> Option<(usize, usize)> {
    body.iter().enumerate().find_map(|(i, &b)| match b {
        0x07 => Some((i, 1)),
        0x1b if body.get(add_or(i, 1, usize::MAX)) == Some(&b'\\') => Some((i, 2)),
        _ => None,
    })
}

/// The directory a `file://host/path` URI names (host ignored, `%XX`
/// decoded), or `None` for another scheme or a relative path.
fn parse_file_uri(uri: &[u8]) -> Option<std::path::PathBuf> {
    let uri = std::str::from_utf8(uri).ok()?;
    let rest = uri.strip_prefix("file://")?;
    // Everything before the first `/` after the scheme is the host; ignored,
    // since the terminal is always local to this process.
    let path = rest.get(rest.find('/')?..)?;
    // Percent-decode into raw bytes first and validate UTF-8 once at the end, so
    // multi-byte characters encoded as `%XX%XX` decode correctly.
    let mut bytes = Vec::new();
    let raw = path.as_bytes();
    let mut i = 0;
    while let Some(&byte) = raw.get(i) {
        if byte == b'%'
            && let Some(hex) = path.get(add_or(i, 1, usize::MAX)..add_or(i, 3, usize::MAX))
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            bytes.push(v);
            i = add_or(i, 3, usize::MAX);
        } else {
            bytes.push(byte);
            i = add_or(i, 1, usize::MAX);
        }
    }
    let mut text = String::from_utf8(bytes).ok()?;
    // `file:///C:/x` is the Windows path `C:/x`.
    let mut b = text.bytes();
    if matches!((b.next(), b.next(), b.next()), (Some(b'/'), Some(letter), Some(b':')) if letter.is_ascii_alphabetic())
    {
        text.remove(0);
    }
    Some(std::path::PathBuf::from(text))
}

/// Scroll `parser`'s view `delta` lines back (negative: forward), clamped to
/// its scrollback; returns the new offset. The pure half of
/// [`Terminal::scroll_by`]. `vt100` clamps `set_scrollback` to the lines it
/// actually holds, so the returned value is read back rather than computed.
pub fn scroll_parser(parser: &mut vt100::Parser, delta: isize) -> usize {
    let now = parser.screen().scrollback();
    // A step past either end of the range goes to that end; `vt100` then
    // limits it to the lines it holds.
    let target = now.saturating_add_signed(delta);
    parser.screen_mut().set_scrollback(target);
    parser.screen().scrollback()
}

/// A mouse selection over a terminal's visible view: where the drag started
/// and where it is now, as (row, col) cells. Either may come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// Where the drag started (row, col).
    pub anchor: (u16, u16),
    /// Where the pointer is now (row, col).
    pub head: (u16, u16),
}

impl Selection {
    /// A selection that starts and ends at `cell` (row, col).
    #[must_use]
    pub fn at(cell: (u16, u16)) -> Selection {
        Selection {
            anchor: cell,
            head: cell,
        }
    }

    /// The two ends in reading order: (start, end), end inclusive. Tuples compare
    /// row-major, so (row, col) ordering is reading order.
    #[must_use]
    pub fn ordered(&self) -> ((u16, u16), (u16, u16)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// Whether nothing was dragged over (a plain click).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Whether cell (`row`, `col`) is selected (in reading order, like a
    /// terminal: whole rows between the two ends).
    #[must_use]
    pub fn contains(&self, row: u16, col: u16) -> bool {
        let (start, end) = self.ordered();
        (row, col) >= start && (row, col) <= end
    }

    /// The selected text of `screen`'s visible view, end cell included.
    #[must_use]
    pub fn text(&self, screen: &vt100::Screen) -> String {
        let ((r0, c0), (r1, c1)) = self.ordered();
        screen.contents_between(r0, c0, r1, add_u16(c1, 1))
    }
}

/// Encode a mouse event at screen cell (`col`, `row`) for a child that set
/// `mode` and `encoding` (xterm's protocol: the legacy bytes, UTF-8, or SGR).
/// Empty when the mode does not report this kind of event.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "RCA-EXC-2: the button code is at most 67 plus the 28 of the modifier bits, and x and y are a u16 plus 1 in a u32, so no sum below leaves u32"
)]
#[must_use]
pub fn encode_mouse(
    mode: vt100::MouseProtocolMode,
    encoding: vt100::MouseProtocolEncoding,
    kind: MouseEventKind,
    col: u16,
    row: u16,
    modifiers: KeyModifiers,
) -> Vec<u8> {
    use vt100::MouseProtocolMode as Mode;
    let button = |b: MouseButton| match b {
        MouseButton::Left => 0u32,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    // (button code, whether it is a release)
    // Arm order matters: presses and the wheel are reported in every mode but
    // `None`; the `Mode::Press` guard then rejects releases and motion; the rest
    // depend on the finer modes.
    let (mut code, release) = match (mode, kind) {
        (Mode::None, _) => return Vec::new(),
        (_, MouseEventKind::Down(b)) => (button(b), false),
        (_, MouseEventKind::ScrollUp) => (64, false),
        (_, MouseEventKind::ScrollDown) => (65, false),
        (Mode::Press, _) => return Vec::new(),
        (_, MouseEventKind::Up(b)) => (button(b), true),
        (Mode::ButtonMotion | Mode::AnyMotion, MouseEventKind::Drag(b)) => (button(b) + 32, false),
        (Mode::AnyMotion, MouseEventKind::Moved) => (3 + 32, false),
        _ => return Vec::new(),
    };
    // xterm modifier bits: Shift 4, Meta/Alt 8, Control 16.
    if modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    // Protocol coordinates are 1-based; ours are 0-based cells.
    let (x, y) = (u32::from(col) + 1, u32::from(row) + 1);
    if encoding == vt100::MouseProtocolEncoding::Sgr {
        let end = if release { 'm' } else { 'M' };
        return format!("\x1b[<{code};{x};{y}{end}").into_bytes();
    }
    // The legacy encodings report any release as button 3.
    if release {
        code |= 3;
    }
    let mut out = b"\x1b[M".to_vec();
    // Legacy encodings add 32 to every field so it is a printable byte. The
    // default encoding saturates at 255 (cells past column 222 are
    // unrepresentable); UTF-8 extends to 2047.
    for v in [code, x, y] {
        let v = v + 32;
        if encoding == vt100::MouseProtocolEncoding::Utf8 {
            let c = char::from_u32(v.min(2047)).unwrap_or(' ');
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(u8::try_from(v).unwrap_or(u8::MAX));
        }
    }
    out
}

/// Map a `portable_pty` error into an [`std::io::Error`].
fn to_io(e: &anyhow::Error) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

/// Encode a key event into the byte sequence a terminal expects.
///
/// Covers printable characters (UTF-8), Ctrl+letter control bytes, Alt as an
/// `ESC` prefix, the cursor/editing keys and F1-F12 in xterm's normal (not
/// application-cursor) form. Unmapped keys encode to an empty `Vec`. Shift and
/// other modifiers on non-character keys are not encoded.
///
/// # Examples
///
/// ```
/// use vix_input::{KeyCode, KeyEvent, KeyModifiers};
/// use vix_terminal::encode_key;
///
/// let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
/// assert_eq!(encode_key(ctrl_c), [0x03]);
/// let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
/// assert_eq!(encode_key(up), b"\x1b[A");
/// ```
#[must_use]
pub fn encode_key(key: KeyEvent) -> Vec<u8> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let mut out: Vec<u8> = match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                // Control combos collapse to the low control byte (Ctrl-A = 0x01).
                // The `as u8` truncation is only meaningful for ASCII letters and
                // `@[\]^_`; other characters produce an arbitrary control byte.
                // Only `@` through `_` (and so the letters) have a control byte; any
                // other character is sent as itself, not as an arbitrary byte.
                if let Some(b) = u8::try_from(c.to_ascii_uppercase())
                    .ok()
                    .and_then(|upper| upper.checked_sub(b'@'))
                    .filter(|b| *b < 0x20)
                {
                    vec![b]
                } else {
                    let mut s = [0u8; 4];
                    c.encode_utf8(&mut s).as_bytes().to_vec()
                }
            } else {
                let mut s = [0u8; 4];
                c.encode_utf8(&mut s).as_bytes().to_vec()
            }
        }
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::F(n) => function_key(n),
        _ => Vec::new(),
    };
    // Alt prefixes the sequence with ESC, the usual "meta" convention. Bare
    // Esc is exempt: `ESC ESC` would read as a different key to most programs.
    if alt && !out.is_empty() && !matches!(key.code, KeyCode::Esc) {
        let mut prefixed = vec![0x1b];
        prefixed.append(&mut out);
        return prefixed;
    }
    out
}

/// Byte sequence for function key `n` (F1–F12); empty beyond F12.
fn function_key(n: u8) -> Vec<u8> {
    match n {
        1 => b"\x1bOP".to_vec(),
        2 => b"\x1bOQ".to_vec(),
        3 => b"\x1bOR".to_vec(),
        4 => b"\x1bOS".to_vec(),
        5 => b"\x1b[15~".to_vec(),
        6 => b"\x1b[17~".to_vec(),
        7 => b"\x1b[18~".to_vec(),
        8 => b"\x1b[19~".to_vec(),
        9 => b"\x1b[20~".to_vec(),
        10 => b"\x1b[21~".to_vec(),
        11 => b"\x1b[23~".to_vec(),
        12 => b"\x1b[24~".to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt100::{MouseProtocolEncoding as Enc, MouseProtocolMode as Mode};

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn plain_char_is_utf8() {
        assert_eq!(encode_key(k(KeyCode::Char('a'), KeyModifiers::NONE)), b"a");
        assert_eq!(
            encode_key(k(KeyCode::Char('é'), KeyModifiers::NONE)),
            "é".as_bytes()
        );
    }

    #[test]
    fn ctrl_char_is_control_byte() {
        assert_eq!(
            encode_key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            vec![0x03]
        );
        assert_eq!(
            encode_key(k(KeyCode::Char('a'), KeyModifiers::CONTROL)),
            vec![0x01]
        );
    }

    #[test]
    fn alt_char_is_esc_prefixed() {
        assert_eq!(
            encode_key(k(KeyCode::Char('x'), KeyModifiers::ALT)),
            vec![0x1b, b'x']
        );
    }

    #[test]
    fn special_keys() {
        assert_eq!(encode_key(k(KeyCode::Enter, KeyModifiers::NONE)), b"\r");
        assert_eq!(encode_key(k(KeyCode::Up, KeyModifiers::NONE)), b"\x1b[A");
        assert_eq!(
            encode_key(k(KeyCode::Backspace, KeyModifiers::NONE)),
            vec![0x7f]
        );
    }

    /// A 5-row parser keeping `cap` scrollback lines, fed `lines` numbered
    /// lines.
    fn fed(cap: usize, lines: usize) -> vt100::Parser {
        let mut p = vt100::Parser::new(nonzero(5), nonzero(20), cap);
        for i in 1..=lines {
            p.process(format!("line {i}\r\n").as_bytes());
        }
        p
    }

    #[test]
    fn scrolling_pages_through_the_captured_scrollback() {
        let mut p = fed(100, 30);
        // The live screen shows the last lines.
        assert!(p.screen().contents().contains("line 30"));
        assert_eq!(p.screen().scrollback(), 0);
        assert_eq!(scroll_parser(&mut p, 4), 4);
        assert!(p.screen().contents().contains("line 26"));
        assert!(!p.screen().contents().contains("line 30"));
        assert_eq!(scroll_parser(&mut p, -1), 3);
        // Forward past the live screen stops at 0.
        assert_eq!(scroll_parser(&mut p, -100), 0);
        assert!(p.screen().contents().contains("line 30"));
    }

    #[test]
    fn scrollback_is_capped_at_the_configured_lines() {
        // 30 lines through a 5-row screen push 26 rows off the top (the
        // trailing newline leaves the last row empty); only 10 are kept.
        let mut p = fed(10, 30);
        assert_eq!(scroll_parser(&mut p, isize::MAX), 10);
        let top = p.screen().contents();
        assert!(top.contains("line 17"), "{top}");
        assert!(!top.contains("line 16"), "{top}");
        // No scrollback at all: the view never moves.
        let mut none = fed(0, 30);
        assert_eq!(scroll_parser(&mut none, 5), 0);
    }

    #[test]
    fn the_setting_is_clamped() {
        assert_eq!(clamp_scrollback(0), 0);
        assert_eq!(clamp_scrollback(1234), 1234);
        assert_eq!(clamp_scrollback(usize::MAX), MAX_SCROLLBACK);
        const { assert!(DEFAULT_SCROLLBACK <= MAX_SCROLLBACK) };
    }

    #[test]
    fn a_selection_copies_in_reading_order() {
        let mut p = vt100::Parser::new(nonzero(3), nonzero(10), 0);
        p.process(b"hello\r\nworld");
        let sel = Selection {
            anchor: (1, 2),
            head: (0, 1),
        };
        assert_eq!(sel.ordered(), ((0, 1), (1, 2)));
        assert_eq!(sel.text(p.screen()), "ello\nwor");
        assert!(sel.contains(0, 9));
        assert!(sel.contains(1, 0));
        assert!(!sel.contains(1, 3));
        assert!(Selection::at((2, 2)).is_empty());
        let one_row = Selection {
            anchor: (0, 0),
            head: (0, 3),
        };
        assert_eq!(one_row.text(p.screen()), "hell");
    }

    #[test]
    fn the_mouse_is_forwarded_only_when_asked() {
        const NOTHING: Vec<u8> = Vec::new();
        let down = MouseEventKind::Down(MouseButton::Left);
        let none = KeyModifiers::NONE;
        assert_eq!(
            encode_mouse(Mode::None, Enc::Default, down, 0, 0, none),
            NOTHING
        );
        // Legacy bytes: ESC [ M, then 32 + button, 32 + x + 1, 32 + y + 1.
        assert_eq!(
            encode_mouse(Mode::PressRelease, Enc::Default, down, 4, 2, none),
            vec![0x1b, b'[', b'M', 32, 37, 35]
        );
        // A release is button 3 in the legacy encoding.
        let up = MouseEventKind::Up(MouseButton::Left);
        assert_eq!(
            encode_mouse(Mode::PressRelease, Enc::Default, up, 0, 0, none),
            vec![0x1b, b'[', b'M', 35, 33, 33]
        );
        // X10 mode reports presses only.
        assert_eq!(
            encode_mouse(Mode::Press, Enc::Default, up, 0, 0, none),
            NOTHING
        );
        // SGR: the button, 1-based coordinates, M for press and m for release.
        assert_eq!(
            encode_mouse(Mode::PressRelease, Enc::Sgr, up, 9, 19, none),
            b"\x1b[<0;10;20m"
        );
        assert_eq!(
            encode_mouse(
                Mode::PressRelease,
                Enc::Sgr,
                MouseEventKind::ScrollUp,
                0,
                0,
                KeyModifiers::CONTROL
            ),
            b"\x1b[<80;1;1M"
        );
        // Motion only in the motion modes.
        let drag = MouseEventKind::Drag(MouseButton::Left);
        assert_eq!(
            encode_mouse(Mode::PressRelease, Enc::Sgr, drag, 0, 0, none),
            NOTHING
        );
        assert_eq!(
            encode_mouse(Mode::ButtonMotion, Enc::Sgr, drag, 0, 0, none),
            b"\x1b[<32;1;1M"
        );
        assert_eq!(
            encode_mouse(
                Mode::ButtonMotion,
                Enc::Sgr,
                MouseEventKind::Moved,
                0,
                0,
                none
            ),
            NOTHING
        );
        // UTF-8 encodes a far column as a multi-byte character.
        let far = encode_mouse(Mode::PressRelease, Enc::Utf8, down, 300, 0, none);
        assert_eq!(&far[..4], &[0x1b, b'[', b'M', 32]);
        assert_eq!(std::str::from_utf8(&far[4..]).unwrap(), "\u{14d}!");
    }

    #[test]
    #[cfg(unix)]
    fn dropping_the_terminal_kills_the_shell_and_reader() {
        use std::time::{Duration, Instant};
        let term =
            Terminal::open("/bin/sh", std::path::Path::new("/"), 24, 80, 0).expect("spawn a shell");
        // Observe the reader thread's liveness flag past the drop.
        let alive = Arc::clone(&term.alive);
        assert!(alive.load(Ordering::SeqCst), "reader should start alive");
        drop(term); // Drop kills+reaps the child → PTY EOF → reader exits.
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            !alive.load(Ordering::SeqCst),
            "reader thread never saw EOF — the shell leaked"
        );
    }

    #[test]
    fn osc7_reads_a_directory_with_either_terminator() {
        let mut s = Osc7Scanner::default();
        assert_eq!(
            s.feed(b"ls\x1b]7;file://host/home/me/proj\x07$ "),
            Some(std::path::PathBuf::from("/home/me/proj"))
        );
        assert_eq!(
            s.feed(b"\x1b]7;file:///tmp/a%20b\x1b\\"),
            Some(std::path::PathBuf::from("/tmp/a b"))
        );
        assert_eq!(s.feed(b"plain output"), None);
    }

    #[test]
    fn osc7_survives_chunk_boundaries_and_keeps_the_last() {
        let mut s = Osc7Scanner::default();
        assert_eq!(s.feed(b"x\x1b]"), None);
        assert_eq!(s.feed(b"7;file:///usr/"), None);
        assert_eq!(
            s.feed(b"local\x07 \x1b]7;file:///etc\x07"),
            Some(std::path::PathBuf::from("/etc"))
        );
        // A non-file URI and a runaway body are ignored, not fatal.
        assert_eq!(s.feed(b"\x1b]7;https://x/y\x07"), None);
        let mut big = b"\x1b]7;file:///".to_vec();
        big.extend(std::iter::repeat_n(b'a', OSC7_MAX + 10));
        assert_eq!(s.feed(&big), None);
        assert_eq!(
            s.feed(b"\x1b]7;file:///ok\x07"),
            Some(std::path::PathBuf::from("/ok"))
        );
    }

    #[test]
    fn osc7_windows_drive_path() {
        let mut s = Osc7Scanner::default();
        assert_eq!(
            s.feed(b"\x1b]7;file:///C:/work\x07"),
            Some(std::path::PathBuf::from("C:/work"))
        );
    }

    #[test]
    fn word_in_picks_the_word_under_the_column() {
        let line = "error at (src/main.rs:12:5), see";
        assert_eq!(word_in(line, 12).as_deref(), Some("src/main.rs:12:5"));
        assert_eq!(word_in(line, 6), Some("at".to_string()));
        assert_eq!(word_in(line, 5), None);
        assert_eq!(word_in(line, 500), None);
    }

    #[test]
    fn paste_bytes_brackets_or_converts_newlines() {
        assert_eq!(paste_bytes("ls\n", false), b"ls\r");
        assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc\r");
        assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\nb\x1b[201~\r");
    }

    #[test]
    fn control_keys_outside_the_control_range_send_the_character() {
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        // Letters and `[` map to their control bytes.
        assert_eq!(encode_key(ctrl('a')), vec![1]);
        assert_eq!(encode_key(ctrl('[')), vec![0x1b]);
        // A digit or a non-ASCII character has no control byte: it is sent as itself.
        assert_eq!(encode_key(ctrl('1')), b"1".to_vec());
        assert_eq!(encode_key(ctrl('é')), "é".as_bytes().to_vec());
    }
}

#[cfg(all(test, unix))]
mod pty_tests {
    use super::*;
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// A `cat` on a PTY: it never exits by itself and echoes what it is sent.
    #[expect(clippy::expect_used, reason = "test helper")]
    fn cat(rows: u16, cols: u16, scrollback: usize) -> Terminal {
        Terminal::open("/bin/cat", Path::new("/"), rows, cols, scrollback).expect("spawn cat")
    }

    /// Poll (bounded) until the screen satisfies `pred`.
    fn wait_until(term: &Terminal, pred: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let text = term.lock().screen().contents();
            if pred(&text) {
                return;
            }
            assert!(Instant::now() < deadline, "screen never matched: {text:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn size_capture_and_resize_are_clamped_and_clear_the_selection() {
        let mut t = cat(5, 20, 0);
        assert_eq!(t.size(), (5, 20));
        assert!(t.capture());
        t.set_capture(false);
        assert!(!t.capture());
        t.set_selection(Some(Selection::at((1, 1))));
        assert_eq!(t.selection(), Some(Selection::at((1, 1))));
        // Same size: nothing changes, the selection survives.
        t.resize(5, 20);
        assert_eq!(t.selection(), Some(Selection::at((1, 1))));
        t.resize(8, 30);
        assert_eq!(t.size(), (8, 30));
        assert_eq!(t.selection(), None);
        assert_eq!(t.lock().screen().size(), (nonzero(8), nonzero(30)));
        t.resize(0, 0);
        assert_eq!(t.size(), (1, 1));
        assert_eq!(t.lock().screen().size(), (nonzero(1), nonzero(1)));
    }

    #[test]
    fn typed_text_reaches_the_shell_and_echoes() {
        let mut t = cat(5, 40, 0);
        t.send_text("pasted line");
        // The line comes back twice: the PTY's echo at once, then `cat`'s
        // copy whenever `cat` gets to it. Wait for both before typing more:
        // on a loaded machine the copy landed between the echoed `z` and `q`
        // (2 runs in 480 at a load of 75), as it once did between `zq` and
        // `!!`. After it, `cat` writes nothing until another Enter.
        wait_until(&t, |s| s.matches("pasted line").count() >= 2);
        t.send_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        t.send_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        wait_until(&t, |s| s.contains("zq"));
        // Keys without a sequence and empty byte strings send nothing.
        t.send_key(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE));
        t.send_bytes(b"");
        t.send_bytes(b"!!");
        wait_until(&t, |s| s.contains("zq!!"));
    }

    #[test]
    fn text_queries_read_the_view() {
        let mut t = cat(5, 40, 0);
        t.lock()
            .process(b"first row\r\nerror at (src/main.rs:12:5), see\r\n");
        assert_eq!(t.row_text(0), "first row");
        assert_eq!(t.row_text(1), "error at (src/main.rs:12:5), see");
        assert_eq!(t.word_at(1, 12).as_deref(), Some("src/main.rs:12:5"));
        assert_eq!(t.word_at(1, 5), None);
        // Without a selection (or an empty one) the whole view is copied.
        assert!(t.copy_text().contains("first row"));
        t.set_selection(Some(Selection::at((0, 2))));
        assert!(t.copy_text().contains("error at"));
        t.set_selection(Some(Selection {
            anchor: (0, 0),
            head: (0, 4),
        }));
        assert_eq!(t.copy_text(), "first");
    }

    #[test]
    fn scrolling_back_clears_selection_and_live_screen_ignores_it() {
        let mut t = cat(5, 20, 100);
        for i in 1..=30 {
            t.lock().process(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!(t.scroll_offset(), 0);
        t.set_selection(Some(Selection::at((0, 0))));
        assert_eq!(t.scroll_by(3), 3);
        assert_eq!(t.scroll_offset(), 3);
        assert_eq!(t.selection(), None);
        assert_ne!(t.row_text(0), t.live_screen().contents_between(0, 0, 0, 20));
        assert_eq!(t.live_screen().scrollback(), 0);
        t.set_selection(Some(Selection::at((0, 0))));
        t.scroll_to_bottom();
        assert_eq!(t.scroll_offset(), 0);
        assert_eq!(t.selection(), None);
        // Already at the bottom: the selection is left alone.
        t.set_selection(Some(Selection::at((0, 0))));
        t.scroll_to_bottom();
        assert!(t.selection().is_some());
        assert_eq!(t.scroll_by(-5), 0);
    }

    #[test]
    fn mouse_reports_follow_what_the_child_asked_for() {
        let mut t = cat(5, 20, 0);
        let down = MouseEventKind::Down(MouseButton::Left);
        assert!(!t.wants_mouse());
        assert!(!t.send_mouse(down, 1, 1, KeyModifiers::NONE));
        t.lock().process(b"\x1b[?1000h\x1b[?1006h");
        assert!(t.wants_mouse());
        assert!(t.send_mouse(down, 1, 1, KeyModifiers::NONE));
        let up = MouseEventKind::Up(MouseButton::Left);
        assert!(t.send_mouse(up, 1, 1, KeyModifiers::NONE));
        // Press-only mode (9) ignores releases.
        t.lock().process(b"\x1b[?1000l\x1b[?9h");
        assert!(t.wants_mouse());
        assert!(t.send_mouse(down, 1, 1, KeyModifiers::NONE));
        assert!(!t.send_mouse(up, 1, 1, KeyModifiers::NONE));
    }

    #[test]
    fn cwd_follows_osc7_and_exit_is_reported_once() {
        let mut t = cat(5, 20, 0);
        assert_eq!(t.cwd(), Path::new("/"));
        *t.osc_cwd.lock().unwrap() = Some("/tmp".into());
        assert_eq!(t.cwd(), Path::new("/tmp"));
        assert!(t.alive());
        assert!(!t.take_exit_notice());
        t.alive.store(false, Ordering::SeqCst);
        assert!(t.take_exit_notice());
        assert!(!t.take_exit_notice());
    }

    #[test]
    fn restart_keeps_the_transcript_and_resets_modes() {
        let mut t = cat(5, 40, 50);
        t.lock().process(b"before\r\n\x1b[?1049h\x1b[?1000h");
        assert!(t.wants_mouse());
        t.alive.store(false, Ordering::SeqCst);
        assert!(t.take_exit_notice());
        t.set_selection(Some(Selection::at((0, 0))));
        *t.osc_cwd.lock().unwrap() = Some("/tmp".into());
        t.restart("--- restarted ---\x1b[31m\n").expect("restart");
        assert!(!t.wants_mouse());
        assert!(!t.lock().screen().alternate_screen());
        let text = t.lock().screen().contents();
        assert!(text.contains("before"), "{text:?}");
        assert!(text.contains("--- restarted ---"), "{text:?}");
        assert!(!text.contains('\x1b'));
        assert_eq!(t.selection(), None);
        assert_eq!(t.cwd(), Path::new("/"));
        assert!(t.alive());
        // A revived shell can be reported dead again.
        t.alive.store(false, Ordering::SeqCst);
        assert!(t.take_exit_notice());
    }

    /// T884: a child that prints and exits at once (`/bin/echo`, run
    /// directly). On macOS its line used to be lost when the child's exit
    /// closed the last copy of the PTY slave before the reader thread had read
    /// it. Under `scripts/flaky-hunt -l cpus` this test lost 25 lines in 10
    /// runs (9 of them failed); none in 30 runs since. Vix now holds the slave until the child has exited, so
    /// nothing it wrote is lost, and `alive` turns false only after the reader
    /// has read to the end.
    #[test]
    fn a_child_that_prints_and_exits_at_once_loses_nothing() {
        const THREADS: usize = 8;
        const EACH: usize = 40;
        let workers: Vec<_> = (0..THREADS)
            .map(|w| {
                std::thread::spawn(move || {
                    let mut lost = Vec::new();
                    for i in 0..EACH {
                        let line = format!("line-{w}-{i}-end");
                        let t = Terminal::open_command(
                            "/bin/echo",
                            &[line.as_str()],
                            Path::new("/"),
                            5,
                            40,
                            0,
                        )
                        .expect("spawn echo");
                        let deadline = Instant::now() + Duration::from_secs(30);
                        while t.alive() {
                            assert!(Instant::now() < deadline, "{line}: never exited");
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        // No waiting for the line: the reader has already read
                        // everything once `alive` is false.
                        if !t.lock().screen().contents().contains(&line) {
                            lost.push(line);
                        }
                    }
                    lost
                })
            })
            .collect();
        let lost: Vec<String> = workers
            .into_iter()
            .flat_map(|w| w.join().expect("worker"))
            .collect();
        assert!(
            lost.is_empty(),
            "lost the output of {} of {} children: {lost:?}",
            lost.len(),
            THREADS * EACH
        );
    }

    /// T885: `openpty` on a loaded Mac sometimes failed with "Unknown
    /// error: -6" (the kernel's internal `EREDRIVEOPEN`) while other PTYs
    /// were being opened; under `scripts/flaky-hunt` 6 runs of this binary
    /// in 120 failed that way. A failed open is tried again after a pause.
    #[test]
    fn a_failed_pty_open_is_tried_again_after_a_growing_pause() {
        let mut pauses = Vec::new();
        let mut calls = 0;
        let opened = open_retrying(
            5,
            Duration::from_millis(25),
            |d| pauses.push(d),
            || {
                calls += 1;
                if calls < 3 {
                    anyhow::bail!("failed to openpty: Unknown error: -6")
                }
                Ok(calls)
            },
        );
        assert_eq!(opened.expect("opened on the third try"), 3);
        assert_eq!(
            pauses,
            [Duration::from_millis(25), Duration::from_millis(50)]
        );
    }

    #[test]
    fn a_pty_that_never_opens_is_reported_after_the_last_try() {
        let mut pauses = Vec::new();
        let mut calls = 0;
        let err = open_retrying(
            5,
            Duration::from_millis(25),
            |d| pauses.push(d),
            || -> anyhow::Result<()> {
                calls += 1;
                anyhow::bail!("failed to openpty: try {calls}")
            },
        )
        .expect_err("never opens");
        assert_eq!(calls, 5);
        assert_eq!(pauses.len(), 4);
        assert_eq!(pauses.last(), Some(&Duration::from_millis(200)));
        let text = err.to_string();
        assert!(
            text.contains("could not open a pseudo-terminal (tried 5 times)"),
            "{text}"
        );
        assert!(text.contains("failed to openpty: try 5"), "{text}");
        // Zero tries still tries once.
        let mut once = 0;
        let err = open_retrying(
            0,
            Duration::ZERO,
            |_| {},
            || -> anyhow::Result<()> {
                once += 1;
                anyhow::bail!("no")
            },
        );
        assert!(err.is_err());
        assert_eq!(once, 1);
    }

    #[test]
    fn a_failed_restart_leaves_the_terminal_as_it_was() {
        let mut t = cat(5, 40, 0);
        t.lock().process(b"keep me");
        t.spawn.program = "/definitely/not/a/program".into();
        assert!(t.restart("x").is_err());
        assert!(t.alive());
        assert!(t.lock().screen().contents().contains("keep me"));
    }
}

#[cfg(test)]
mod encode_cov_tests {
    use super::*;
    use vt100::{MouseProtocolEncoding as Enc, MouseProtocolMode as Mode};

    fn key(code: KeyCode) -> Vec<u8> {
        encode_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn every_special_key_has_its_xterm_sequence() {
        let cases: [(KeyCode, &[u8]); 15] = [
            (KeyCode::Tab, b"\t"),
            (KeyCode::BackTab, b"\x1b[Z"),
            (KeyCode::Esc, b"\x1b"),
            (KeyCode::Down, b"\x1b[B"),
            (KeyCode::Right, b"\x1b[C"),
            (KeyCode::Left, b"\x1b[D"),
            (KeyCode::Home, b"\x1b[H"),
            (KeyCode::End, b"\x1b[F"),
            (KeyCode::PageUp, b"\x1b[5~"),
            (KeyCode::PageDown, b"\x1b[6~"),
            (KeyCode::Delete, b"\x1b[3~"),
            (KeyCode::Insert, b"\x1b[2~"),
            (KeyCode::F(1), b"\x1bOP"),
            (KeyCode::F(5), b"\x1b[15~"),
            (KeyCode::F(12), b"\x1b[24~"),
        ];
        for (code, bytes) in cases {
            assert_eq!(key(code), bytes, "{code:?}");
        }
        for (n, bytes) in [
            (2u8, &b"\x1bOQ"[..]),
            (3, b"\x1bOR"),
            (4, b"\x1bOS"),
            (6, b"\x1b[17~"),
            (7, b"\x1b[18~"),
            (8, b"\x1b[19~"),
            (9, b"\x1b[20~"),
            (10, b"\x1b[21~"),
            (11, b"\x1b[23~"),
        ] {
            assert_eq!(key(KeyCode::F(n)), bytes, "F{n}");
        }
        assert_eq!(key(KeyCode::F(13)), Vec::<u8>::new());
        assert_eq!(key(KeyCode::Null), Vec::<u8>::new());
    }

    #[test]
    fn mouse_buttons_wheel_motion_and_modifiers_encode_per_xterm() {
        let mods = KeyModifiers::NONE;
        let sgr = |mode, kind, m| encode_mouse(mode, Enc::Sgr, kind, 0, 0, m);
        assert_eq!(
            sgr(
                Mode::PressRelease,
                MouseEventKind::Down(MouseButton::Middle),
                mods
            ),
            b"\x1b[<1;1;1M"
        );
        assert_eq!(
            sgr(
                Mode::PressRelease,
                MouseEventKind::Down(MouseButton::Right),
                mods
            ),
            b"\x1b[<2;1;1M"
        );
        assert_eq!(
            sgr(Mode::Press, MouseEventKind::ScrollUp, mods),
            b"\x1b[<64;1;1M"
        );
        assert_eq!(
            sgr(Mode::Press, MouseEventKind::ScrollDown, mods),
            b"\x1b[<65;1;1M"
        );
        assert_eq!(
            sgr(
                Mode::PressRelease,
                MouseEventKind::Up(MouseButton::Left),
                mods
            ),
            b"\x1b[<0;1;1m"
        );
        assert_eq!(
            sgr(
                Mode::ButtonMotion,
                MouseEventKind::Drag(MouseButton::Left),
                mods
            ),
            b"\x1b[<32;1;1M"
        );
        assert_eq!(
            sgr(Mode::AnyMotion, MouseEventKind::Moved, mods),
            b"\x1b[<35;1;1M"
        );
        // Motion without a motion mode is not reported.
        assert_eq!(
            sgr(Mode::PressRelease, MouseEventKind::Moved, mods),
            Vec::<u8>::new()
        );
        assert_eq!(
            sgr(
                Mode::PressRelease,
                MouseEventKind::Drag(MouseButton::Left),
                mods
            ),
            Vec::<u8>::new()
        );
        // Shift 4, Alt 8, Control 16 add up.
        let all = KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL;
        assert_eq!(
            sgr(
                Mode::PressRelease,
                MouseEventKind::Down(MouseButton::Left),
                all
            ),
            b"\x1b[<28;1;1M"
        );
        // Legacy encoding reports every release as button 3.
        let legacy = encode_mouse(
            Mode::PressRelease,
            Enc::Default,
            MouseEventKind::Up(MouseButton::Right),
            0,
            0,
            mods,
        );
        assert_eq!(legacy, vec![0x1b, b'[', b'M', 32 + 3, 33, 33]);
    }

    #[test]
    fn find_sub_handles_empty_and_missing_needles() {
        assert_eq!(find_sub(b"abc", b""), None);
        assert_eq!(find_sub(b"abc", b"bc"), Some(1));
        assert_eq!(find_sub(b"abc", b"x"), None);
    }

    #[test]
    fn pty_errors_become_io_errors_with_their_message() {
        let e = to_io(&anyhow::anyhow!("no pty"));
        assert_eq!(e.to_string(), "no pty");
    }

    #[cfg(unix)]
    #[test]
    fn open_applies_active_project_env_set_and_unset() {
        use std::time::{Duration, Instant};
        let mut vars = std::collections::BTreeMap::new();
        vars.insert(
            "VIX_TERM_COV_SET".to_string(),
            Some("ok-from-project".to_string()),
        );
        vars.insert("HOME".to_string(), None);
        vix_project_env::set_active(Some(vix_project_env::ProjectEnv::new(
            vix_project_env::Source::Custom,
            vars,
        )));
        // One child reports both variables, then stays alive (`exec cat`).
        // A child that printed and exited at once (`printenv`) raced on a
        // loaded macOS: when it closed the PTY before the reader thread read
        // its line, the line was gone and the screen stayed empty. And the
        // unset check was `printenv HOME` printing nothing, which could not
        // tell a removed variable from lost output.
        let term = Terminal::open_command(
            "/bin/sh",
            &[
                "-c",
                "echo \"set=${VIX_TERM_COV_SET-none} home=${HOME-none} end\"; exec cat",
            ],
            std::path::Path::new("/"),
            5,
            60,
            0,
        );
        vix_project_env::set_active(None);
        let term = term.unwrap();
        let screen = || term.parser.lock().unwrap().screen().contents();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !screen().contains(" end") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = screen();
        // The child sees the project's variable, and not the one it unsets.
        assert!(text.contains("set=ok-from-project "), "{text:?}");
        assert!(text.contains("home=none end"), "HOME leaked: {text:?}");
    }
}

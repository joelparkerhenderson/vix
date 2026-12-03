//! The terminal graphics probe (T935): ask the terminal which image protocol
//! it speaks and its cell size, without leaving anything reading the terminal
//! after the probe gives up.
//!
//! `ratatui_image::picker::Picker::from_query_stdio` reads the answer on a
//! thread of its own and, when the terminal never answers (tmux with no outer
//! terminal, some terminals and pipes), stops waiting but leaves that thread
//! blocked in a read of the terminal. The next key the person presses goes to
//! that thread, not to Vix, and Vix waits for input that is gone. Here the
//! answer is read on the calling thread, one byte at a time, from the same
//! terminal input the event loop reads, each read preceded by a `poll` with a
//! timeout: when the terminal goes quiet the probe returns and nothing is
//! left reading. Owning spec: `crates/vix-editor/spec/index.md` ("Image tabs:
//! the graphics probe").

use std::io::{self, IsTerminal as _, Write as _};
use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use ratatui_image::picker::cap_parser::{Parser, QueryStdioOptions, Response};
use ratatui_image::picker::{Picker, ProtocolType};

/// How long the probe waits for the terminal's next byte before it takes the
/// terminal to have nothing (more) to say.
pub(crate) const QUIET: Duration = Duration::from_millis(250);

/// The most the whole answer may take, so a terminal that trickles bytes
/// cannot hold Vix up.
pub(crate) const LIMIT: Duration = Duration::from_secs(2);

/// What the terminal said, once it said all of it (its answer to the
/// closing Device Status Report arrived).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// It answered the kitty graphics query.
    pub(crate) kitty: bool,
    /// Its primary device attributes list Sixel.
    pub(crate) sixel: bool,
    /// Its cell size in pixels (width, height), when it said.
    pub(crate) cell: Option<(u16, u16)>,
}

impl Answer {
    /// The image protocol the answer names: kitty over Sixel, or none.
    pub(crate) fn protocol(self) -> Option<ProtocolType> {
        if self.kitty {
            Some(ProtocolType::Kitty)
        } else if self.sixel {
            Some(ProtocolType::Sixel)
        } else {
            None
        }
    }
}

/// Probe the terminal Vix runs in, for [`crate::app::App::image_probe`]:
/// half blocks (or what the environment and the terminal's pixel size say)
/// when the terminal does not answer; `None` only when the query cannot be
/// written or the terminal cannot be read at all.
pub(crate) fn probe() -> Option<Picker> {
    // Also turns on tmux's passthrough, which the query needs to reach the
    // outer terminal, as the library's own probe does.
    let is_tmux = Picker::halfblocks().tmux_detected();
    let input = terminal_input().ok()?;
    let was_raw = crossterm::terminal::is_raw_mode_enabled().unwrap_or(false);
    if !was_raw {
        crossterm::terminal::enable_raw_mode().ok()?;
    }
    let mut out = io::stdout();
    let answer = out
        .write_all(Parser::query(is_tmux, query_options()).as_bytes())
        .and_then(|()| out.flush())
        .map(|()| read_answer(&input, QUIET, LIMIT));
    if !was_raw {
        let _ = crossterm::terminal::disable_raw_mode();
    }
    let answer = answer.ok()?;
    Some(picker_from(answer.ok().flatten(), cell_size_from_window()))
}

/// The query's options: the library's defaults, without kitty and Sixel on
/// `WezTerm` and Konsole, whose support for them the library does not trust
/// either (it uses iTerm2 there, from the environment).
fn query_options() -> QueryStdioOptions {
    let set = |name: &str| std::env::var(name).is_ok_and(|v| !v.is_empty());
    let mut options = QueryStdioOptions::default();
    if set("WEZTERM_EXECUTABLE") || set("KONSOLE_VERSION") {
        options.blacklist_protocols = vec![ProtocolType::Kitty, ProtocolType::Sixel];
    }
    options
}

/// The terminal input the event loop reads, as crossterm finds it: standard
/// input when it is a terminal, otherwise `/dev/tty` (standard input may be
/// a pipe Vix reads a buffer from).
fn terminal_input() -> io::Result<OwnedFd> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        stdin.as_fd().try_clone_to_owned()
    } else {
        Ok(std::fs::File::open("/dev/tty")?.into())
    }
}

/// The cell size from the terminal's size in pixels, for a terminal that
/// did not say it: `None` when the terminal reports no pixel size.
fn cell_size_from_window() -> Option<(u16, u16)> {
    let size = crossterm::terminal::window_size().ok()?;
    // A cell narrower than a pixel is no size: whole pixels per cell, as the
    // library computes it.
    let width = size.width.checked_div(size.columns)?;
    let height = size.height.checked_div(size.rows)?;
    (width > 0 && height > 0).then_some((width, height))
}

/// Read the terminal's answer to the query from `input`, one byte at a time,
/// until its answer to the closing status report. `Ok(None)` when it goes
/// quiet for `quiet` first, or the whole answer takes longer than `limit`,
/// or the input ends. Nothing past the status report's answer is read, and
/// nothing is left reading when this returns, so a key pressed after the
/// answer (or after the probe gave up) is the event loop's to read.
///
/// # Errors
///
/// A failed `poll` or `read` of `input`.
pub(crate) fn read_answer(
    input: &impl AsFd,
    quiet: Duration,
    limit: Duration,
) -> io::Result<Option<Answer>> {
    let start = Instant::now();
    let mut parser = Parser::new();
    let mut answer = Answer::default();
    loop {
        let left = limit.saturating_sub(start.elapsed());
        let wait = PollTimeout::try_from(quiet.min(left)).unwrap_or(PollTimeout::MAX);
        let mut fds = [PollFd::new(input.as_fd(), PollFlags::POLLIN)];
        if poll(&mut fds, wait)? == 0 {
            return Ok(None);
        }
        let mut byte = [0_u8; 1];
        if nix::unistd::read(input, &mut byte)? == 0 {
            return Ok(None);
        }
        for response in parser.push(char::from(byte[0])) {
            match response {
                Response::Status => return Ok(Some(answer)),
                Response::Kitty => answer.kitty = true,
                Response::Sixel => answer.sixel = true,
                Response::CellSize(Some(cell)) => answer.cell = Some(cell),
                _ => {}
            }
        }
        if left.is_zero() {
            return Ok(None);
        }
    }
}

/// The picker for `answer` (`None`: the terminal did not answer), as the
/// library builds it: a protocol other than half blocks needs a cell size,
/// from the answer or else `window_cell`; without one it is half blocks.
/// The protocol is the answer's, else the environment's guess (iTerm2 under
/// some terminals), else half blocks.
pub(crate) fn picker_from(answer: Option<Answer>, window_cell: Option<(u16, u16)>) -> Picker {
    let cell = answer.and_then(|a| a.cell).or(window_cell);
    let Some((width, height)) = cell else {
        return Picker::halfblocks();
    };
    #[expect(
        deprecated,
        reason = "the only way to build a Picker with a known cell size without the library's own stdin query (T935)"
    )]
    let mut picker = Picker::from_fontsize(ratatui_image::FontSize::new(width, height));
    if let Some(protocol) = answer.and_then(Answer::protocol) {
        picker.set_protocol_type(protocol);
    }
    picker
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    /// A short wait for the no-answer cases: these check what is read, not
    /// how long it takes.
    const SHORT: Duration = Duration::from_millis(20);

    #[test]
    fn a_full_answer_is_read_up_to_the_status_report_and_no_further() {
        let (reader, mut writer) = io::pipe().unwrap();
        // Kitty OK, DA1 with Sixel (4), cell size 10x20, status OK, then a key.
        writer
            .write_all(b"\x1b_Gi=31;OK\x1b\\\x1b[?62;4;22c\x1b[6;20;10t\x1b[0nq")
            .unwrap();
        let answer = read_answer(&reader, Duration::from_secs(5), Duration::from_secs(5))
            .unwrap()
            .expect("a complete answer");
        assert!(answer.kitty && answer.sixel);
        assert_eq!(answer.cell, Some((10, 20)));
        assert_eq!(answer.protocol(), Some(ProtocolType::Kitty));
        // The key typed after the answer is still there for the event loop.
        drop(writer);
        let mut rest = Vec::new();
        (&reader).read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"q");
    }

    #[test]
    fn no_answer_gives_up_and_leaves_nothing_reading_the_input() {
        let (reader, mut writer) = io::pipe().unwrap();
        assert_eq!(
            read_answer(&reader, SHORT, Duration::from_secs(5)).unwrap(),
            None
        );
        // A key pressed after the probe gave up reaches the next reader: the
        // probe left no thread behind to take it.
        writer.write_all(b"x").unwrap();
        let mut key = [0_u8; 1];
        (&reader).read_exact(&mut key).unwrap();
        assert_eq!(&key, b"x");
    }

    #[test]
    fn an_answer_without_its_status_report_is_no_answer() {
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"\x1b[?62;4c").unwrap();
        assert_eq!(
            read_answer(&reader, SHORT, Duration::from_secs(5)).unwrap(),
            None
        );
        // The input ending is no answer either.
        drop(writer);
        assert_eq!(
            read_answer(&reader, SHORT, Duration::from_secs(5)).unwrap(),
            None
        );
    }

    #[test]
    fn a_trickling_answer_stops_at_the_limit() {
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"\x1b[?62").unwrap();
        assert_eq!(
            read_answer(&reader, Duration::from_secs(5), Duration::ZERO).unwrap(),
            None
        );
    }

    #[test]
    fn pickers_follow_the_answer_and_fall_back_to_half_blocks() {
        assert_eq!(
            picker_from(None, None).protocol_type(),
            ProtocolType::Halfblocks
        );
        let sixel = Answer {
            sixel: true,
            cell: Some((9, 18)),
            ..Answer::default()
        };
        let p = picker_from(Some(sixel), None);
        assert_eq!(p.protocol_type(), ProtocolType::Sixel);
        assert_eq!((p.font_size().width, p.font_size().height), (9, 18));
        // No cell size anywhere: half blocks, whatever the answer named.
        let kitty = Answer {
            kitty: true,
            ..Answer::default()
        };
        assert_eq!(
            picker_from(Some(kitty), None).protocol_type(),
            ProtocolType::Halfblocks
        );
        // The window's pixel size stands in for a cell size the answer lacks.
        let p = picker_from(Some(kitty), Some((8, 16)));
        assert_eq!(p.protocol_type(), ProtocolType::Kitty);
        assert_eq!((p.font_size().width, p.font_size().height), (8, 16));
        assert_eq!(Answer::default().protocol(), None);
    }

    #[test]
    fn the_query_only_ever_leaves_out_kitty_and_sixel() {
        // WezTerm and Konsole leave both out; every other terminal is asked
        // about both. The environment decides which, so check the shape.
        let left_out = query_options().blacklist_protocols;
        assert!(left_out.is_empty() || left_out == [ProtocolType::Kitty, ProtocolType::Sixel]);
    }
}

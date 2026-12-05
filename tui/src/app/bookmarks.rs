//! Bookmarks: lines toggled on and off, stepped through in order, listed, and
//! (T936, as in `IntelliJ`) given a mnemonic, a digit `0`–`9` or a letter
//! `A`–`Z`, to jump straight back to. They are saved per workspace in
//! `session.toml` (`vix_session::BOOKMARKS_KEY`) when the session is saved
//! and read back at startup and when the workspace changes. See
//! `spec/navigation/index.md` ("Bookmarks").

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

use std::path::{Path, PathBuf};

use super::{App, Focus, Location, LocationChooser, Prompt, PromptKind};
use crate::app::chooser::ChooserSlot;

/// One bookmark: a line in a file, and its mnemonic when it has one.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Bookmark {
    /// Where the bookmark is (its column is where the cursor was).
    pub(crate) location: Location,
    /// The bookmark's mnemonic (`0`–`9` or `A`–`Z`), if it has one.
    pub(crate) mnemonic: Option<char>,
}

/// `c` as a bookmark mnemonic: a digit, or a letter in upper case; `None`
/// for any other character.
#[must_use]
pub(crate) fn mnemonic_of(c: char) -> Option<char> {
    (c.is_ascii_digit() || c.is_ascii_alphabetic()).then(|| c.to_ascii_uppercase())
}

/// The action prefix of **Go to Bookmark `c`** (`bookmark.goto:1`), which
/// the `IntelliJ` keymaps bind to `Ctrl+<digit>`.
pub(crate) const GOTO_PREFIX: &str = "bookmark.goto:";

/// The action prefix of **Toggle Bookmark `c`** (`bookmark.toggle:1`), which
/// the `IntelliJ` keymaps bind to `Ctrl+Shift+<digit>`.
pub(crate) const TOGGLE_PREFIX: &str = "bookmark.toggle:";

impl App {
    /// The index of the bookmark on `path`'s 1-based `line`, if any.
    fn bookmark_at(&self, path: &Path, line: usize) -> Option<usize> {
        self.bookmarks
            .iter()
            .position(|b| b.location.path == path && b.location.line == line)
    }

    /// The mnemonic of the bookmark on `path`'s 1-based `line`, if it has
    /// one: the location chooser shows it beside the row.
    pub(crate) fn bookmark_mnemonic_at(&self, path: &Path, line: usize) -> Option<char> {
        self.bookmark_at(path, line)
            .and_then(|i| self.bookmarks.get(i))
            .and_then(|b| b.mnemonic)
    }

    /// The bookmarks' locations sorted by path then line, the order Next,
    /// Previous and the list use.
    fn sorted_bookmark_locations(&self) -> Vec<Location> {
        let mut marks: Vec<Location> = self.bookmarks.iter().map(|b| b.location.clone()).collect();
        marks.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
        marks
    }

    /// Toggle a bookmark on the current file's current line.
    pub(super) fn toggle_bookmark(&mut self) {
        let Some(loc) = self.current_location() else {
            return;
        };
        if let Some(i) = self.bookmark_at(&loc.path, loc.line) {
            self.bookmarks.remove(i);
            self.status = t!("status.bookmark_removed").to_string();
        } else {
            self.bookmarks.push(Bookmark {
                location: loc,
                mnemonic: None,
            });
            self.status = t!("status.bookmark_added").to_string();
        }
    }

    /// Jump to the next (or previous) bookmark across all files, wrapping. Sorted
    /// by path then line so navigation order is stable.
    pub(super) fn bookmark_goto(&mut self, forward: bool) {
        if self.bookmarks.is_empty() {
            self.status = t!("status.no_bookmarks").to_string();
            return;
        }
        let marks = self.sorted_bookmark_locations();
        let here = self.current_location();
        let key = |l: &Location| (l.path.clone(), l.line);
        let target = if forward {
            here.as_ref()
                .and_then(|h| marks.iter().find(|m| key(m) > key(h)))
                .or_else(|| marks.first())
        } else {
            here.as_ref()
                .and_then(|h| marks.iter().rev().find(|m| key(m) < key(h)))
                .or_else(|| marks.last())
        };
        if let Some(loc) = target.cloned() {
            self.jump_to_bookmark(&loc);
        }
    }

    /// Move to `loc`, recording the jump in the position history.
    fn jump_to_bookmark(&mut self, loc: &Location) {
        let area = self.editor_view();
        self.with_jump(|s| {
            if s.open_target(&loc.path) {
                s.editor.goto(loc.line, Some(loc.col), area);
            }
            s.focus = Focus::Editor;
        });
    }

    /// Open the bookmark list in the location chooser (Enter jumps; a
    /// bookmark's mnemonic is shown on its row and typing it jumps there).
    pub(super) fn list_bookmarks(&mut self) {
        if self.bookmarks.is_empty() {
            self.status = t!("status.no_bookmarks").to_string();
            return;
        }
        let entries = self.sorted_bookmark_locations();
        self.chooser.open_location(LocationChooser {
            entries,
            selected: 0,
        });
    }

    /// In the location chooser, the row whose line carries the bookmark
    /// with mnemonic `c`, if any.
    pub(super) fn location_row_for_mnemonic(&self, c: char) -> Option<usize> {
        let m = mnemonic_of(c)?;
        let lc = self.chooser.location()?;
        lc.entries
            .iter()
            .position(|l| self.bookmark_mnemonic_at(&l.path, l.line) == Some(m))
    }

    /// The mnemonics in use, sorted (digits first), each with its file
    /// name and line: the prompts' preview.
    fn mnemonic_summary(&self) -> String {
        let mut used: Vec<(char, &Location)> = self
            .bookmarks
            .iter()
            .filter_map(|b| Some((b.mnemonic?, &b.location)))
            .collect();
        used.sort_by_key(|(c, _)| *c);
        if used.is_empty() {
            return t!("ui.bookmark_mnemonics_none").to_string();
        }
        let list = used
            .iter()
            .map(|(c, l)| {
                let name = l
                    .path
                    .file_name()
                    .map_or_default(|n| n.to_string_lossy().into_owned());
                format!("{c} {name}:{}", l.line)
            })
            .collect::<Vec<_>>()
            .join(", ");
        t!("ui.bookmark_mnemonics", list = list).to_string()
    }

    /// **Toggle Bookmark with Mnemonic…** (`bookmark.toggle_mnemonic`):
    /// ask for the mnemonic with a one-key prompt. Nothing happens in a
    /// buffer without a file, as with Toggle Bookmark.
    pub(super) fn open_bookmark_mnemonic_prompt(&mut self) {
        let Some(loc) = self.current_location() else {
            return;
        };
        let mut preview = self.mnemonic_summary();
        if let Some(c) = self.bookmark_mnemonic_at(&loc.path, loc.line) {
            preview.push('\n');
            preview.push_str(&t!("ui.bookmark_mnemonic_here", mnemonic = c));
        }
        self.prompt = Some(
            Prompt::new(
                PromptKind::BookmarkMnemonic,
                t!("prompt.bookmark_mnemonic").to_string(),
            )
            .with_preview(preview),
        );
    }

    /// **Go to Bookmark…** (`bookmark.goto_mnemonic`): ask for a mnemonic
    /// with a one-key prompt, or say that no bookmark has one.
    pub(super) fn open_bookmark_goto_prompt(&mut self) {
        if !self.bookmarks.iter().any(|b| b.mnemonic.is_some()) {
            self.status = t!("status.no_bookmark_mnemonics").to_string();
            return;
        }
        self.prompt = Some(
            Prompt::new(
                PromptKind::BookmarkGoto,
                t!("prompt.bookmark_goto").to_string(),
            )
            .with_preview(self.mnemonic_summary()),
        );
    }

    /// The answer to a bookmark prompt: its first character, read as a
    /// mnemonic.
    pub(super) fn accept_bookmark_prompt(&mut self, kind: PromptKind, input: &str) {
        let Some(typed) = input.trim().chars().next() else {
            return;
        };
        let Some(c) = mnemonic_of(typed) else {
            self.status = t!("status.bookmark_not_mnemonic", key = typed).to_string();
            return;
        };
        if kind == PromptKind::BookmarkGoto {
            self.goto_bookmark_mnemonic(c);
        } else {
            self.toggle_bookmark_mnemonic(c);
        }
    }

    /// `bookmark.goto:<c>` and `bookmark.toggle:<c>`: the mnemonic after
    /// the prefix.
    pub(super) fn run_bookmark_mnemonic_action(&mut self, action: &str) {
        let (goto, rest) = match action.strip_prefix(GOTO_PREFIX) {
            Some(rest) => (true, rest),
            None => (
                false,
                action.strip_prefix(TOGGLE_PREFIX).unwrap_or_default(),
            ),
        };
        let Some(c) = rest.chars().next().and_then(mnemonic_of) else {
            return;
        };
        if goto {
            self.goto_bookmark_mnemonic(c);
        } else {
            self.toggle_bookmark_mnemonic(c);
        }
    }

    /// Give the current line's bookmark the mnemonic `c` (T936), adding
    /// the bookmark when the line has none. A line whose bookmark already
    /// has `c` loses the bookmark (the toggle). Another bookmark holding
    /// `c` keeps its line but gives the mnemonic up, since a mnemonic
    /// names one bookmark.
    pub(crate) fn toggle_bookmark_mnemonic(&mut self, c: char) {
        let Some(loc) = self.current_location() else {
            return;
        };
        let here = self.bookmark_at(&loc.path, loc.line);
        if let Some(i) = here
            && self.bookmarks.get(i).and_then(|b| b.mnemonic) == Some(c)
        {
            self.bookmarks.remove(i);
            self.status = t!("status.bookmark_mnemonic_removed", mnemonic = c).to_string();
            return;
        }
        let mut moved_from: Option<String> = None;
        for (i, b) in self.bookmarks.iter_mut().enumerate() {
            if Some(i) != here && b.mnemonic == Some(c) {
                b.mnemonic = None;
                moved_from = Some(format!(
                    "{}:{}",
                    b.location
                        .path
                        .file_name()
                        .map_or_default(|n| n.to_string_lossy().into_owned()),
                    b.location.line
                ));
            }
        }
        match here.and_then(|i| self.bookmarks.get_mut(i)) {
            Some(b) => b.mnemonic = Some(c),
            None => self.bookmarks.push(Bookmark {
                location: loc,
                mnemonic: Some(c),
            }),
        }
        self.status = match moved_from {
            Some(from) => {
                t!("status.bookmark_mnemonic_moved", mnemonic = c, from = from).to_string()
            }
            None => t!("status.bookmark_mnemonic_set", mnemonic = c).to_string(),
        };
    }

    /// Jump to the bookmark with mnemonic `c` (T936), or say there is none.
    pub(crate) fn goto_bookmark_mnemonic(&mut self, c: char) {
        let Some(loc) = self
            .bookmarks
            .iter()
            .find(|b| b.mnemonic == Some(c))
            .map(|b| b.location.clone())
        else {
            self.status = t!("status.bookmark_mnemonic_missing", mnemonic = c).to_string();
            return;
        };
        self.jump_to_bookmark(&loc);
    }

    /// The bookmarks as session records, in the order they were made.
    pub(super) fn bookmark_records(&self) -> Vec<crate::session::BookmarkRecord> {
        self.bookmarks
            .iter()
            .map(|b| {
                crate::session::BookmarkRecord::new(
                    b.location.path.to_string_lossy(),
                    b.location.line,
                    b.location.col,
                    b.mnemonic,
                )
            })
            .collect()
    }

    /// Replace the bookmarks with the ones saved for this workspace (T936),
    /// at startup and when the workspace changes. A mnemonic that is not a
    /// digit or letter (a hand-edited file) is dropped, and so is a second
    /// bookmark with the same mnemonic.
    pub(crate) fn restore_bookmarks(&mut self) {
        let key = self.session_key();
        let records = match &self.session_path {
            Some(path) => crate::session::Session::bookmarks_from(path, &key),
            None => crate::session::Session::bookmarks(&key),
        };
        self.bookmarks.clear();
        for r in records {
            let mnemonic = r
                .mnemonic
                .and_then(mnemonic_of)
                .filter(|m| !self.bookmarks.iter().any(|b| b.mnemonic == Some(*m)));
            let location = Location {
                path: PathBuf::from(r.path),
                line: r.line.max(1),
                col: r.col.max(1),
            };
            if self.bookmark_at(&location.path, location.line).is_none() {
                self.bookmarks.push(Bookmark { location, mnemonic });
            }
        }
        self.bookmarks_loaded_for = Some(key);
    }

    /// Save this workspace's bookmarks beside its session (T936). A run
    /// that never read them back (and made none) leaves the saved ones
    /// alone, so it cannot wipe them.
    pub(super) fn store_bookmarks(&self) -> Result<(), confy::ConfyError> {
        let key = self.session_key();
        if self.bookmarks.is_empty() && self.bookmarks_loaded_for.as_deref() != Some(key.as_str()) {
            return Ok(());
        }
        let records = self.bookmark_records();
        match &self.session_path {
            Some(path) => crate::session::Session::record_bookmarks_to(path, &key, &records),
            None => crate::session::Session::record_bookmarks(&key, &records),
        }
    }
}

#[cfg(test)]
mod tests;

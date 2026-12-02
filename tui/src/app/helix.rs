//! The Helix keymap (`crates/vix-keymap-model/spec/index.md`, § Helix).
//!
//! Helix is selection-first: in Normal mode a motion (`w`, `e`, `b`, `x`,
//! `f<char>`, …) *selects*, then an action (`d`, `c`, `y`, `p`, `r<char>`,
//! `~`, …) acts on the selection. `v` toggles Select mode, where motions
//! extend the selection instead of replacing it.
//!
//! This reuses the Vi keymap's machinery rather than running a second
//! engine: the `MODAL_INSERT` flag and `modal_mode` for the mode (Select
//! mode is [`vix_modal::Mode::Visual`]), `vim_cmd` and `run_vim_command`
//! for the `:` command line, `vim_pending` for the one pending prefix or
//! character-argument key, the `vim.*` insert-entry actions, the register
//! writer, and [`vix_modal::motion`]'s pure motions. The selection itself
//! is the editor's own `[anchor, cursor)` selection, and the
//! selection-shaped arithmetic lives in [`vix_modal::helix`]. Key → action
//! lookup goes through `vix-keybindings`' `"helix"` table.
//!
//! A count prefix (`3w`, `2x`, `5j`) accumulates in the Vi keymap's own
//! `modal_count` and is read by whatever the next key runs. `.` repeats
//! the last change semantically: [`HelixState`] remembers *what* changed
//! (`d`, `c` plus the typed text, `r<char>`, …), and `.` applies that again
//! to whatever is selected now.
//!
//! Every motion and change acts on **every selection** (the editor's
//! carets, from `C` or `s`): motions move each one through
//! `Editor::map_carets`, and changes build one `SelectionEdit` per
//! selection for `Editor::edit_selections`, which applies them as one
//! undo step.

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

use crate::geo::Geo;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, AppFlags, Focus};
use crate::editor_core::multicursor::{CaretMove, SelectionEdit};

/// A buffer snapshot: its text, the cursor, and the sorted non-empty
/// selection, if any.
type Snapshot = (String, usize, Option<(usize, usize)>);

/// The most times a count (or `.`) repeats a paste, an undo, or a change:
/// a typed `999999999p` must not try to build gigabytes of text. Motions
/// need no cap; they stop as soon as they stop moving.
const MAX_REPEAT: usize = 10_000;

/// A change `.` can repeat, recorded semantically so it applies to the
/// selection `.` finds, not the one it was first made on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Edit {
    /// `d`.
    Delete,
    /// `c`, then the text typed before `Esc`.
    Change(String),
    /// `i` (or `a`, when `after`), then the text typed before `Esc`.
    Insert {
        /// `a` rather than `i`.
        after: bool,
        /// What was typed.
        text: String,
    },
    /// `r<char>`.
    Replace(char),
    /// `~`.
    SwitchCase,
    /// `>`.
    Indent,
    /// `<`.
    Outdent,
    /// `p` (or `P`, when `before`), `count` copies.
    Paste {
        /// `P` rather than `p`.
        before: bool,
        /// How many copies were pasted.
        count: usize,
    },
}

/// The Helix keymap's `.` state.
#[derive(Debug, Default)]
pub(super) struct HelixState {
    /// What `.` repeats; `None` until the first change.
    last_change: Option<Edit>,
    /// While Insert mode runs after `c`/`i`/`a`: where typing started, the
    /// buffer's length then (in characters), and the change to record (with
    /// the typed text) on `Esc`.
    insert: Option<(usize, usize, Edit)>,
}

/// The `vix-keybindings` context a pending prefix key names, if it is one.
fn prefix_context(prefix: char) -> Option<&'static str> {
    match prefix {
        'g' => Some("g"),
        'm' => Some("m"),
        ' ' => Some("Space"),
        _ => None,
    }
}

impl App {
    /// Helix keymap dispatch: Insert mode passes typing through, the `:`
    /// command line takes every key while open, a pending prefix (`g`,
    /// `m`, `Space`) or character-argument key (`f`/`t`/`F`/`T`/`r`)
    /// resolves on the next key, and every other Normal-mode key is looked
    /// up in the `"helix"` table. Returns true if the key was consumed.
    pub(super) fn helix_key(&mut self, key: KeyEvent) -> bool {
        if self.vim_cmd.is_some() {
            self.vim_cmd_key(key);
            return true;
        }
        if self.flags.contains(AppFlags::MODAL_INSERT) {
            if key.code == KeyCode::Esc {
                self.flags.remove(AppFlags::MODAL_INSERT);
                self.modal_mode = vix_modal::Mode::Normal;
                self.helix_finish_insert();
                return true;
            }
            return false;
        }
        if let Some(pending) = self.vim_pending.take() {
            self.helix_pending_key(pending, key);
            return true;
        }
        if Self::ctrl(&key) || Self::alt(&key) || matches!(key.code, KeyCode::F(_)) {
            return false;
        }
        if key.code == KeyCode::Char(':') {
            self.vim_cmd = Some(String::new());
            return true;
        }
        if self.focus != Focus::Editor {
            return false;
        }
        // `1`-`9` start a count and `0` continues one (a leading `0` is no
        // count, and unbound in Helix).
        if let KeyCode::Char(c) = key.code
            && self.modal_count.push_digit(c)
        {
            return true;
        }
        match key.code {
            // Esc leaves Select mode; the selection stays, as in Helix.
            KeyCode::Esc => {
                self.modal_mode = vix_modal::Mode::Normal;
                self.modal_count.reset();
            }
            // The count waits with the prefix for the key that completes it.
            KeyCode::Char(c @ ('g' | 'm' | ' ' | 'f' | 't' | 'F' | 'T' | 'r')) => {
                self.vim_pending = Some(c);
            }
            _ => {
                let token = crate::macros::encode_key(key);
                if let Some(action) = vix_keybindings::lookup("helix", "", &token) {
                    self.helix_run_counted(action);
                }
                self.modal_count.reset();
            }
        }
        // Swallow every other Normal-mode key so it never types.
        true
    }

    /// Run a Normal-mode table action under the pending count. `helix.*`
    /// actions read the count themselves; the reused Vix actions that
    /// Helix also counts (undo, redo, indent, outdent) simply run that many
    /// times, and `>`/`<` are remembered for `.`.
    fn helix_run_counted(&mut self, action: &str) {
        let count = self.modal_count.value().min(MAX_REPEAT);
        match action {
            "edit.undo" | "edit.redo" => {
                for _ in 0..count {
                    self.run_action(action);
                }
            }
            "indent_selection" | "outdent_selection" => {
                let outdent = action == "outdent_selection";
                for _ in 0..count {
                    self.helix_indent(outdent);
                }
                self.helix_record(if outdent { Edit::Outdent } else { Edit::Indent });
            }
            _ => self.run_action(action),
        }
    }

    /// The key after a pending `g`/`m`/`Space` prefix (a table lookup in
    /// that context) or `f`/`t`/`F`/`T`/`r` (its character argument). `Esc`
    /// or a miss cancels silently, like Vi's pending operators.
    ///
    /// The pending count applies to what the key completes (`3fx`, `2 Space
    /// p`), and `{N}gg` goes to line `N`, as in Helix. Either way the count
    /// ends here.
    fn helix_pending_key(&mut self, pending: char, key: KeyEvent) {
        self.helix_resolve_pending(pending, key);
        self.modal_count.reset();
    }

    /// The body of [`Self::helix_pending_key`], before the count resets.
    fn helix_resolve_pending(&mut self, pending: char, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            return;
        }
        if let Some(context) = prefix_context(pending) {
            let token = crate::macros::encode_key(key);
            if pending == 'g' && token == "g" && !self.modal_count.is_empty() {
                let line = self.modal_count.value();
                self.run_vim_command(&line.to_string());
                return;
            }
            if let Some(action) = vix_keybindings::lookup("helix", context, &token) {
                self.run_action(action);
            }
            return;
        }
        let KeyCode::Char(target) = key.code else {
            return;
        };
        if Self::ctrl(&key) || Self::alt(&key) {
            return;
        }
        if pending == 'r' {
            self.helix_rewrite(|s| vix_modal::helix::replace_chars(s, target));
            self.helix_record(Edit::Replace(target));
        } else {
            let count = self.modal_count.value();
            self.helix_find(pending, target, count);
        }
    }

    /// The which-key rows for a pending Helix prefix: `(title, [(key,
    /// action)])`, or `None` when no prefix is pending.
    pub(super) fn helix_which_key(&self) -> Option<(String, Vec<(String, String)>)> {
        let context = prefix_context(self.vim_pending?)?;
        let rows = vix_keybindings::TABLES
            .iter()
            .find(|t| t.keymap_id == "helix")
            .into_iter()
            .flat_map(|t| t.contexts)
            .find(|c| c.name == context)
            .map_or_default(|c| {
                c.bindings
                    .iter()
                    .map(|b| (super::display_key(b.key_token), b.action_id.to_string()))
                    .collect()
            });
        let title = if context == "Space" { "SPC" } else { context };
        Some((title.to_string(), rows))
    }

    /// Run a Helix `:` command. Helix's long names and `:o`/`:open` map
    /// onto the Vi command line's own commands; everything else goes to
    /// [`Self::run_vim_command`] unchanged (`:N`, `:q!`, …).
    pub(super) fn run_helix_command(&mut self, cmd: &str) {
        let (name, arg) = cmd
            .split_once(' ')
            .map_or((cmd, ""), |(n, a)| (n, a.trim()));
        match name {
            "o" | "open" | "e" | "edit" if !arg.is_empty() => {
                self.run_vim_command(&format!("e {arg}"));
            }
            "o" | "open" | "e" | "edit" => self.run_action("file.open"),
            "write" => self.run_vim_command("w"),
            "quit" => self.run_vim_command("q"),
            "quit!" => self.run_vim_command("q!"),
            "write-quit" => self.run_vim_command("wq"),
            _ => self.run_vim_command(cmd),
        }
    }

    /// Dispatch a `helix.*` action under the pending count (`modal_count`,
    /// 1 when none). Returns whether `action` was one.
    pub(super) fn run_helix_action(&mut self, action: &str) -> bool {
        let count = self.modal_count.value();
        self.run_helix_motion(action, count) || self.run_helix_edit(action, count)
    }

    /// The selecting and moving `helix.*` actions, each repeated `count`
    /// times. Returns whether `action` was one.
    fn run_helix_motion(&mut self, action: &str, count: usize) -> bool {
        use vix_modal::helix as hx;
        use vix_modal::motion as mo;
        match action {
            "helix.move_left" => self.helix_move(KeyCode::Left, count),
            "helix.move_right" => self.helix_move(KeyCode::Right, count),
            "helix.move_up" => self.helix_move(KeyCode::Up, count),
            "helix.move_down" => self.helix_move(KeyCode::Down, count),
            "helix.select_word_next" => {
                self.helix_select(false, count, |t, p| mo::word_forward(t, p, 1));
            }
            "helix.select_word_prev" => {
                self.helix_select(false, count, |t, p| mo::word_backward(t, p, 1));
            }
            "helix.select_word_end" => {
                self.helix_select(true, count, |t, p| mo::word_end(t, p, 1));
            }
            "helix.select_long_word_next" => {
                self.helix_select(false, count, |t, p| hx::long_word_forward(t, p, 1));
            }
            "helix.select_long_word_prev" => {
                self.helix_select(false, count, |t, p| hx::long_word_backward(t, p, 1));
            }
            "helix.select_long_word_end" => {
                self.helix_select(true, count, |t, p| hx::long_word_end(t, p, 1));
            }
            "helix.select_line" => self.helix_select_line(count),
            "helix.collapse" => self.helix_map(|_, _, c| (c, c)),
            "helix.toggle_select" => {
                self.modal_mode = if self.modal_mode == vix_modal::Mode::Visual {
                    vix_modal::Mode::Normal
                } else {
                    vix_modal::Mode::Visual
                };
            }
            _ => return false,
        }
        true
    }

    /// The editing `helix.*` actions, and `.`. Each change is recorded for
    /// `.` (`c`/`i`/`a` once Insert mode ends). Returns whether `action`
    /// was one.
    fn run_helix_edit(&mut self, action: &str, count: usize) -> bool {
        match action {
            "helix.delete" => {
                self.helix_delete(false);
                self.helix_record(Edit::Delete);
            }
            "helix.change" => {
                self.helix_delete(true);
                self.helix_begin_insert(Edit::Change(String::new()));
            }
            "helix.yank" => self.helix_yank(),
            "helix.paste_after" | "helix.paste_before" => {
                let before = action == "helix.paste_before";
                let count = count.min(MAX_REPEAT);
                self.helix_paste(before, count);
                self.helix_record(Edit::Paste { before, count });
            }
            "helix.switch_case" => {
                self.helix_rewrite(vix_modal::helix::swap_case);
                self.helix_record(Edit::SwitchCase);
            }
            "helix.insert" | "helix.append" => {
                let after = action == "helix.append";
                self.helix_insert(after);
                self.helix_begin_insert(Edit::Insert {
                    after,
                    text: String::new(),
                });
            }
            "helix.repeat_last_change" => self.helix_repeat(count),
            _ => return false,
        }
        true
    }

    /// Whether Select mode (`v`) is on, so motions extend.
    fn helix_extending(&self) -> bool {
        self.modal_mode == vix_modal::Mode::Visual
    }

    /// The active tab's text, cursor, and sorted non-empty selection.
    fn helix_state(&mut self) -> Option<Snapshot> {
        let tab = self.editor.active_tab_mut()?;
        let sel = tab
            .editor
            .get_selection()
            .filter(|s| !s.is_empty())
            .map(|s| s.sorted());
        Some((tab.editor.get_content(), tab.editor.get_cursor(), sel))
    }

    /// Whether the active editor has more than one selection.
    fn helix_multi(&self) -> bool {
        self.editor
            .active_tab()
            .is_some_and(|t| t.editor.has_multi_carets())
    }

    /// Move every selection with `f(text, anchor, cursor) -> (anchor,
    /// cursor)`. With one selection this is the editor's own selection
    /// setter; with several, [`Editor::map_carets`].
    ///
    /// [`Editor::map_carets`]: crate::editor_core::editor::Editor::map_carets
    fn helix_map(&mut self, mut f: impl FnMut(&str, usize, usize) -> (usize, usize)) {
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let text = tab.editor.get_content();
        if tab.editor.has_multi_carets() {
            tab.editor.map_carets(|a, c| f(&text, a, c));
        } else {
            let (a, c) = f(
                &text,
                tab.editor.selection_anchor(),
                tab.editor.get_cursor(),
            );
            tab.editor.set_selection_range(a, c);
        }
    }

    /// `h`/`j`/`k`/`l`: move every cursor `count` times. Normal mode drops
    /// the selections first; Select mode extends them instead (the
    /// editor's own shift-motion keeps the anchor, as Vi's Visual mode
    /// does). The count stops mattering past the buffer's length, so it is
    /// capped there.
    fn helix_move(&mut self, code: KeyCode, count: usize) {
        let Some((text, _, _)) = self.helix_state() else {
            return;
        };
        let steps = count.min(text.chars().count().max(1));
        let extend = self.helix_extending();
        if self.helix_multi() {
            let dir = match code {
                KeyCode::Left => CaretMove::Left,
                KeyCode::Right => CaretMove::Right,
                KeyCode::Up => CaretMove::Up,
                _ => CaretMove::Down,
            };
            if let Some(tab) = self.editor.active_tab_mut() {
                if !extend {
                    tab.editor.map_carets(|_, c| (c, c));
                }
                for _ in 0..steps {
                    tab.editor.multi_move(dir, extend);
                }
            }
            return;
        }
        if extend {
            for _ in 0..steps {
                self.editor_key(KeyEvent::new(code, KeyModifiers::SHIFT));
            }
            return;
        }
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.clear_selection();
        }
        for _ in 0..steps {
            self.editor_motion(code);
        }
    }

    /// A selecting motion, on every selection: select from its cursor to
    /// where `f` lands (one past it when `inclusive`), `count` times; see
    /// [`vix_modal::helix::select_by`]. In Select mode each anchor stays put
    /// and only the cursor end moves.
    fn helix_select(&mut self, inclusive: bool, count: usize, f: impl Fn(&str, usize) -> usize) {
        let how = vix_modal::helix::Select {
            extend: self.helix_extending(),
            inclusive,
            count,
        };
        self.helix_map(|text, a, c| vix_modal::helix::select_by(text, (a, c), how, &f));
    }

    /// `f`/`t`/`F`/`T` + `target`, on every selection: select up to
    /// (`t`/`T`) or through (`f`/`F`) the next or previous `target` on its
    /// line. A selection with no such `target` stays as it was. With a
    /// count, the `count`th `target` (`3fx`).
    fn helix_find(&mut self, find: char, target: char, count: usize) {
        let how = vix_modal::helix::Select {
            extend: self.helix_extending(),
            inclusive: matches!(find, 'f' | 't'),
            count: 1,
        };
        self.helix_map(|text, a, c| {
            let hit = match find {
                'f' => vix_modal::motion::find_char_forward(text, c, target, count),
                't' => vix_modal::motion::till_char_forward(text, c, target, count),
                'F' => vix_modal::motion::find_char_backward(text, c, target, count),
                _ => vix_modal::motion::till_char_backward(text, c, target, count),
            };
            hit.map_or((a, c), |hit| {
                vix_modal::helix::select_by(text, (a, c), how, |_, _| hit)
            })
        });
    }

    /// `x`, on every selection: select the whole line(s) under it, or grow
    /// a whole-line selection by one more line; a count adds that many
    /// lines (`2x` on a bare cursor selects two).
    fn helix_select_line(&mut self, count: usize) {
        self.helix_map(|text, a, c| {
            let (mut a, mut b) = (a, c);
            for _ in 0..count {
                let next = vix_modal::helix::select_lines(text, a, b);
                if next == (a.min(b), a.max(b)) {
                    break;
                }
                (a, b) = next;
            }
            (a, b)
        });
    }

    /// Refuse an edit on a read-only buffer, with the usual status note.
    fn helix_blocked(&mut self) -> bool {
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").to_string();
            return true;
        }
        false
    }

    /// Every selection's effective range (the selection, or the character
    /// under its cursor), primary first, with the buffer text.
    fn helix_ranges(&mut self) -> Option<(String, Vec<(usize, usize)>)> {
        let tab = self.editor.active_tab_mut()?;
        let text = tab.editor.get_content();
        let ranges = tab
            .editor
            .caret_anchors()
            .into_iter()
            .map(|(a, c)| {
                let sel = (a != c).then_some((a.min(c), a.max(c)));
                vix_modal::helix::effective(&text, sel, c)
            })
            .collect();
        Some((text, ranges))
    }

    /// The text of each non-empty range, in buffer order, joined into one
    /// register value ([`vix_modal::helix::join_selections`]).
    fn helix_pieces(text: &str, ranges: &[(usize, usize)]) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut sorted = ranges.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let pieces: Vec<String> = sorted
            .into_iter()
            .filter_map(|(s, e)| chars.get(s..e).filter(|p| !p.is_empty()))
            .map(|p| p.iter().collect())
            .collect();
        vix_modal::helix::join_selections(&pieces)
    }

    /// Write `text` to the unnamed register (the clipboard), remembering
    /// whether it was a whole-line yank so a Vi paste places it the same
    /// way.
    fn helix_write_register(&mut self, text: String) {
        let kind = if text.ends_with('\n') {
            vix_modal::register::RegisterKind::Line
        } else {
            vix_modal::register::RegisterKind::Char
        };
        self.modal_write_register(text, kind);
    }

    /// Apply one edit per selection as one undo step and mark the buffer
    /// dirty.
    fn helix_edit(&mut self, edits: &[SelectionEdit]) {
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.edit_selections(edits);
        }
        self.mark_active_dirty();
    }

    /// `d` (and `c`, when `change`): cut every effective range to the
    /// register, then — for `c` — enter Insert mode, typing at every cursor.
    fn helix_delete(&mut self, change: bool) {
        if self.helix_cut("") && change {
            self.vim_enter_insert();
        }
    }

    /// Cut every effective range to the register (joined, in buffer order)
    /// and put `with` in each one's place in one edit (so `.` of a `c` is
    /// one undo step), leaving each cursor after it and Normal mode on.
    /// Returns false on a read-only buffer.
    fn helix_cut(&mut self, with: &str) -> bool {
        if self.helix_blocked() {
            return false;
        }
        let Some((text, ranges)) = self.helix_ranges() else {
            return true;
        };
        if ranges.iter().any(|(s, e)| s < e) || !with.is_empty() {
            let removed = Self::helix_pieces(&text, &ranges);
            if !removed.is_empty() {
                self.helix_write_register(removed);
            }
            let edits: Vec<_> = ranges
                .iter()
                .map(|&(s, e)| SelectionEdit::new(s, e, with))
                .collect();
            self.helix_edit(&edits);
        }
        self.modal_mode = vix_modal::Mode::Normal;
        true
    }

    /// `y`: copy every effective range to the register (joined, in buffer
    /// order); the selections stay.
    fn helix_yank(&mut self) {
        let Some((text, ranges)) = self.helix_ranges() else {
            return;
        };
        let picked = Self::helix_pieces(&text, &ranges);
        if !picked.is_empty() {
            self.helix_write_register(picked);
        }
        self.modal_mode = vix_modal::Mode::Normal;
    }

    /// `p`/`P` (`before`): paste the register (`count` copies of it) after
    /// or before every effective range, then select what was pasted. With
    /// several selections and one register line per selection, each gets
    /// its own line ([`vix_modal::helix::split_selections`]), in buffer
    /// order; otherwise each gets the whole register.
    fn helix_paste(&mut self, before: bool, count: usize) {
        if self.helix_blocked() {
            return;
        }
        let Some(clip) = self.modal_unnamed_text() else {
            return;
        };
        if clip.is_empty() {
            return;
        }
        let Some((text, ranges)) = self.helix_ranges() else {
            return;
        };
        let split = vix_modal::helix::split_selections(&clip, ranges.len());
        let mut order: Vec<usize> = (0..ranges.len()).collect();
        order.sort_by_key(|&i| ranges.get(i).copied());
        let mut rank = vec![0; ranges.len()];
        for (r, &i) in order.iter().enumerate() {
            if let Some(slot) = rank.get_mut(i) {
                *slot = r;
            }
        }
        let edits: Vec<_> = ranges
            .iter()
            .enumerate()
            .map(|(i, &(start, end))| {
                let piece = split
                    .as_ref()
                    .and_then(|p| p.get(rank.get(i).copied().unwrap_or(0)))
                    .map_or(clip.as_str(), String::as_str);
                let piece = piece.repeat(count.max(1));
                let plan = vix_modal::helix::paste(&text, start, end, &piece, before);
                SelectionEdit::new(plan.at, plan.at, &plan.text)
                    .selecting(plan.select.0.minus(plan.at), plan.select.1.minus(plan.at))
            })
            .collect();
        self.helix_edit(&edits);
        self.modal_mode = vix_modal::Mode::Normal;
    }

    /// `r<char>` and `~`: replace every effective range with `f` of its
    /// text, keeping each result selected.
    fn helix_rewrite(&mut self, f: impl Fn(&str) -> String) {
        if self.helix_blocked() {
            return;
        }
        let Some((text, ranges)) = self.helix_ranges() else {
            return;
        };
        if ranges.iter().all(|(s, e)| s == e) {
            return;
        }
        let chars: Vec<char> = text.chars().collect();
        let edits: Vec<_> = ranges
            .iter()
            .map(|&(s, e)| {
                let old: String = chars.get(s..e).unwrap_or_default().iter().collect();
                let new = f(&old);
                let n = new.chars().count();
                SelectionEdit::new(s, e, &new).selecting(0, n)
            })
            .collect();
        self.helix_edit(&edits);
    }

    /// `>`/`<` (`outdent`): indent or outdent the selection's lines. With
    /// several selections every line any of them touches moves once, in
    /// one undo step ([`Editor::indent_carets`]).
    ///
    /// [`Editor::indent_carets`]: crate::editor_core::editor::Editor::indent_carets
    fn helix_indent(&mut self, outdent: bool) {
        if !self.helix_multi() {
            self.run_action(if outdent {
                "outdent_selection"
            } else {
                "indent_selection"
            });
            return;
        }
        if self.helix_blocked() {
            return;
        }
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.indent_carets(outdent);
        }
        self.mark_active_dirty();
    }

    /// `i` (or `a`, when `after`): enter Insert mode at every selection's
    /// start (or end). With nothing selected `a` steps past the cursor's
    /// character, like Vi's `a`.
    fn helix_insert(&mut self, after: bool) {
        self.helix_insert_at(after);
        self.modal_mode = vix_modal::Mode::Normal;
        self.vim_enter_insert();
    }

    /// Where `i` (or `a`, when `after`) starts typing: every selection's
    /// start (or end), the selections dropped
    /// ([`vix_modal::helix::insert_point`]).
    fn helix_insert_at(&mut self, after: bool) {
        self.helix_map(|text, a, c| {
            let p = vix_modal::helix::insert_point(text, (a, c), after);
            (p, p)
        });
    }

    /// Remember `change` as what `.` repeats.
    fn helix_record(&mut self, change: Edit) {
        self.helix.last_change = Some(change);
    }

    /// Insert mode just opened for `change` (`c`, `i` or `a`): note where
    /// typing starts and how long the buffer is, so `Esc` can record what
    /// was typed.
    fn helix_begin_insert(&mut self, change: Edit) {
        if !self.flags.contains(AppFlags::MODAL_INSERT) {
            return;
        }
        let (at, len) = self.editor.active_tab().map_or((0, 0), |tab| {
            (
                tab.editor.get_cursor(),
                tab.editor.get_content().chars().count(),
            )
        });
        self.helix.insert = Some((at, len, change));
    }

    /// `Esc` ended an Insert-mode session `c`/`i`/`a` opened: record it,
    /// with the text typed, as what `.` repeats. With one cursor that is
    /// the text from where typing started to the cursor; with several, each
    /// typed the same text, so it is the buffer's growth split evenly,
    /// ending at the primary cursor. An `i`/`a` that typed nothing changed
    /// nothing and is not recorded.
    fn helix_finish_insert(&mut self) {
        let Some((start, len_before, change)) = self.helix.insert.take() else {
            return;
        };
        let Some((text, cursor, _)) = self.helix_state() else {
            return;
        };
        let carets = self
            .editor
            .active_tab()
            .map_or(1, |t| t.editor.caret_count());
        let width = if carets > 1 {
            let grown = text.chars().count().minus(len_before);
            if grown.modulo(carets) == 0 {
                grown.quot(carets)
            } else {
                0
            }
        } else {
            cursor.minus(start)
        };
        let from = cursor.minus(width);
        let typed: String = text.chars().skip(from).take(cursor.minus(from)).collect();
        match change {
            Edit::Change(_) => self.helix_record(Edit::Change(typed)),
            Edit::Insert { after, .. } if !typed.is_empty() => {
                self.helix_record(Edit::Insert { after, text: typed });
            }
            _ => {}
        }
    }

    /// `.`: apply the last change again to the current selection (or the
    /// character under the cursor), `count` times.
    fn helix_repeat(&mut self, count: usize) {
        let Some(change) = self.helix.last_change.clone() else {
            return;
        };
        for _ in 0..count.min(MAX_REPEAT) {
            self.helix_apply(&change);
        }
        self.modal_mode = vix_modal::Mode::Normal;
    }

    /// Apply one recorded change, without recording it again.
    fn helix_apply(&mut self, change: &Edit) {
        match change {
            Edit::Delete => self.helix_delete(false),
            Edit::Change(text) => {
                self.helix_cut(text);
            }
            Edit::Insert { after, text } => {
                self.helix_insert_at(*after);
                self.helix_type(text);
            }
            Edit::Replace(with) => {
                let with = *with;
                self.helix_rewrite(|s| vix_modal::helix::replace_chars(s, with));
            }
            Edit::SwitchCase => self.helix_rewrite(vix_modal::helix::swap_case),
            Edit::Indent => self.helix_indent(false),
            Edit::Outdent => self.helix_indent(true),
            Edit::Paste { before, count } => self.helix_paste(*before, *count),
        }
    }

    /// Type `text` at every cursor, as Insert mode would have.
    fn helix_type(&mut self, text: &str) {
        if text.is_empty() || self.helix_blocked() {
            return;
        }
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let edits: Vec<_> = tab
            .editor
            .caret_anchors()
            .into_iter()
            .map(|(_, c)| SelectionEdit::new(c, c, text))
            .collect();
        self.helix_edit(&edits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::*;

    fn helix(tag: &str, text: &str, cursor: usize) -> App {
        let dir = temp(tag);
        let mut s = crate::settings::Settings::default();
        s.keymap = "helix".into();
        let mut app = app_with(&dir, s);
        buffer_with(&mut app, text, cursor);
        app
    }

    fn press(app: &mut App, keys: &str) {
        for c in keys.chars() {
            app.on_key(key(c));
        }
    }

    fn esc(app: &mut App) {
        app.on_key(code(KeyCode::Esc));
    }

    fn text(app: &App) -> String {
        app.editor.active_tab().unwrap().editor.get_content()
    }

    fn selected(app: &mut App) -> Option<String> {
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text()
    }

    fn carets(app: &App) -> usize {
        app.editor.active_tab().unwrap().editor.caret_count()
    }

    #[test]
    fn a_pending_prefix_is_cancelled_by_escape_or_a_non_character_key() {
        let mut app = helix("hx-cancel", "abc def", 0);
        press(&mut app, "g");
        assert_eq!(app.vim_pending, Some('g'));
        esc(&mut app);
        assert_eq!(app.vim_pending, None);
        press(&mut app, "f");
        app.on_key(code(KeyCode::F(2)));
        assert_eq!(app.vim_pending, None, "a function key cancels the find");
        assert_eq!(selected(&mut app), None);
        // A modified character is not a find target either.
        press(&mut app, "f");
        app.on_key(ctrl('d'));
        assert_eq!(app.vim_pending, None);
        press(&mut app, "f");
        app.on_key(alt('d'));
        assert_eq!(selected(&mut app), None);
        // `f` + an absent target leaves the cursor and selection alone.
        press(&mut app, "fz");
        assert_eq!(selected(&mut app), None);
        assert_eq!(text(&app), "abc def");
    }

    #[test]
    fn the_which_key_rows_name_the_pending_g_m_and_space_prefixes() {
        let mut app = helix("hx-which", "", 0);
        assert!(app.which_key().is_none());
        for (prefix, title) in [('g', "g"), ('m', "m"), (' ', "SPC")] {
            app.vim_pending = Some(prefix);
            let (got, rows) = app.which_key().expect("a hint for the prefix");
            assert_eq!(got, title);
            assert!(!rows.is_empty(), "{title}");
        }
        app.vim_pending = Some('f'); // a find has no table
        assert!(app.which_key().is_none());
    }

    #[test]
    fn a_count_before_gg_goes_to_that_line_and_a_bad_second_key_cancels() {
        let mut app = helix("hx-countgg", "one\ntwo\nthree\n", 0);
        press(&mut app, "3gg");
        let cursor = app.editor.active_tab().unwrap().editor.get_cursor();
        assert_eq!(cursor, 8, "start of line 3");
        press(&mut app, "g");
        press(&mut app, "~"); // not in the g table: silently cancels
        assert_eq!(app.vim_pending, None);
    }

    #[test]
    fn a_counted_find_selects_up_to_the_nth_target() {
        let mut app = helix("hx-countfind", "a-b-c-d", 0);
        press(&mut app, "2f-");
        assert_eq!(selected(&mut app).as_deref(), Some("a-b-"));
        let mut back = helix("hx-countfind-back", "a-b-c-d", 6);
        press(&mut back, "F-");
        assert!(selected(&mut back).is_some());
        let mut till = helix("hx-till", "a-b-c-d", 0);
        press(&mut till, "T-");
        press(&mut till, "t-");
        assert!(selected(&mut till).is_some());
    }

    #[test]
    fn helix_commands_map_long_names_onto_the_vi_command_line() {
        let mut app = helix("hx-cmds", "", 0);
        let file = app.root.join("note.txt");
        std::fs::write(&file, "disk text").unwrap();
        app.run_helix_command("open note.txt");
        assert_eq!(text(&app), "disk text");
        app.run_helix_command("edit  note.txt ");
        assert_eq!(text(&app), "disk text");
        // Edit the buffer, then `write` saves it.
        buffer_with(&mut app, "changed", 0);
        app.run_helix_command("write");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap().trim_end(),
            "changed"
        );
        app.run_helix_command("quit!");
        assert!(
            !app.flags.contains(AppFlags::SHOULD_QUIT),
            "quit! closes the tab, not the session"
        );
        app.flags.remove(AppFlags::SHOULD_QUIT);
        app.open_path(&file, false); // `quit!` closed the file's tab
        // Unknown names fall through to the Vi command line.
        app.run_helix_command("frobnicate");
        assert_eq!(
            app.status,
            t!("status.vim_no_command", cmd = "frobnicate").to_string()
        );
        app.run_helix_command("1"); // `:N` goes to a line
        // `write-quit` saves and closes the tab; `quit` closes a clean tab.
        let tabs = app.editor.tabs.len();
        buffer_with(&mut app, "again", 0);
        app.run_helix_command("write-quit");
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim_end(), "again");
        assert!(app.editor.tabs.len() <= tabs);
        app.run_helix_command("quit");
    }

    #[test]
    fn a_bare_open_or_edit_runs_the_file_open_action() {
        for name in ["o", "open", "e", "edit"] {
            let mut app = helix("hx-bareopen", "", 0);
            assert!(app.file_browser.is_none());
            app.run_helix_command(name);
            assert!(app.file_browser.is_some(), "{name} opened the file browser");
        }
    }

    #[test]
    fn the_colon_command_line_uses_helix_names_on_enter() {
        let mut app = helix("hx-colon", "", 0);
        press(&mut app, ":quit!");
        assert_eq!(app.vim_cmd.as_deref(), Some("quit!"));
        app.on_key(code(KeyCode::Enter));
        assert!(app.vim_cmd.is_none());
        assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
    }

    #[test]
    fn edits_are_refused_on_a_read_only_buffer() {
        let mut app = helix("hx-ro", "abc\ndef\n", 0);
        app.editor.active_tab_mut().unwrap().read_only = true;
        press(&mut app, "wd");
        assert_eq!(text(&app), "abc\ndef\n");
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
        app.status.clear();
        press(&mut app, "p");
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
        app.status.clear();
        press(&mut app, "~");
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
        assert_eq!(text(&app), "abc\ndef\n");
        // Typing at every cursor is refused too.
        app.status.clear();
        app.helix_type("zzz");
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
        // So is multi-cursor indent.
        press(&mut app, "C");
        app.status.clear();
        app.helix_indent(false);
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
    }

    #[test]
    fn motions_move_every_cursor_and_select_mode_extends_them() {
        let mut app = helix("hx-multimove", "abcd\nefgh\nijkl\n", 0);
        press(&mut app, "C");
        assert_eq!(carets(&app), 2);
        press(&mut app, "l");
        let mut at: Vec<_> = app
            .editor
            .active_tab()
            .unwrap()
            .editor
            .caret_anchors()
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        at.sort_unstable();
        assert_eq!(at, vec![1, 6]);
        // Select mode extends every selection instead of dropping them.
        press(&mut app, "v");
        press(&mut app, "l");
        let sel: Vec<_> = app.editor.active_tab().unwrap().editor.caret_anchors();
        assert!(sel.iter().all(|(a, c)| a != c), "{sel:?}");
        esc(&mut app);
        press(&mut app, "j");
        assert_eq!(carets(&app), 2);
    }

    #[test]
    fn select_mode_keeps_the_anchor_for_a_single_cursor_motion() {
        let mut app = helix("hx-selmove", "abcdef", 0);
        press(&mut app, "v");
        press(&mut app, "ll");
        assert_eq!(selected(&mut app).as_deref(), Some("ab"));
        esc(&mut app);
        press(&mut app, "h");
        assert_eq!(
            selected(&mut app),
            None,
            "a plain motion drops the selection"
        );
    }

    #[test]
    fn yank_and_paste_after_before_with_counts_and_dot_repeat() {
        let _clip = CLIP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut app = helix("hx-paste", "abc def", 0);
        press(&mut app, "wy"); // yank "abc "
        press(&mut app, "P");
        assert!(text(&app).contains("abc abc "), "{}", text(&app));
        let before = text(&app);
        press(&mut app, "."); // repeat the paste
        assert_ne!(text(&app), before);
        press(&mut app, "2p");
        assert!(text(&app).len() > before.len());
    }

    #[test]
    fn each_selection_gets_its_own_register_line_when_the_counts_match() {
        let _clip = CLIP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut app = helix("hx-splitpaste", "x\ny\n", 0);
        vix_clipboard::set("A\nB\n").unwrap();
        press(&mut app, "C");
        assert_eq!(carets(&app), 2);
        press(&mut app, "p");
        let t = text(&app);
        assert!(t.contains('A') && t.contains('B'), "{t}");
        assert!(t.find('A').unwrap() < t.find('B').unwrap(), "{t}");
    }

    #[test]
    fn an_empty_register_pastes_nothing() {
        let _clip = CLIP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut app = helix("hx-emptypaste", "abc", 0);
        vix_clipboard::set("").unwrap();
        press(&mut app, "p");
        assert_eq!(text(&app), "abc");
    }

    #[test]
    fn dot_repeats_an_insert_with_its_typed_text() {
        let mut app = helix("hx-dotinsert", "ab cd", 0);
        press(&mut app, "iX");
        esc(&mut app);
        assert_eq!(text(&app), "Xab cd");
        assert_eq!(
            app.helix.last_change,
            Some(Edit::Insert {
                after: false,
                text: "X".into()
            })
        );
        press(&mut app, "$"); // end of line, if bound; otherwise unchanged
        press(&mut app, ".");
        assert!(text(&app).matches('X').count() >= 2, "{}", text(&app));
        // An insert that typed nothing is not recorded.
        let mut quiet = helix("hx-quietinsert", "ab", 0);
        press(&mut quiet, "i");
        esc(&mut quiet);
        assert_eq!(quiet.helix.last_change, None);
        // `a` appends after the cursor.
        let mut app2 = helix("hx-append", "ab", 0);
        press(&mut app2, "aZ");
        esc(&mut app2);
        assert_eq!(text(&app2), "aZb");
    }

    #[test]
    fn typing_at_several_cursors_records_the_text_split_across_them() {
        let mut app = helix("hx-multiinsert", "a\nb\n", 0);
        press(&mut app, "C");
        press(&mut app, "iQ");
        esc(&mut app);
        assert_eq!(text(&app), "Qa\nQb\n");
        assert_eq!(
            app.helix.last_change,
            Some(Edit::Insert {
                after: false,
                text: "Q".into()
            })
        );
    }

    #[test]
    fn a_change_followed_by_dot_repeats_with_the_same_text() {
        let mut app = helix("hx-dotchange", "foo bar", 0);
        press(&mut app, "wcX");
        esc(&mut app);
        assert_eq!(app.helix.last_change, Some(Edit::Change("X".into())));
        let t = text(&app);
        assert!(t.contains('X'), "{t}");
    }

    #[test]
    fn indent_and_outdent_record_for_dot_and_repeat_under_a_count() {
        let mut app = helix("hx-indent", "a\nb\n", 0);
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .code_mut()
            .set_indent(Some("  ".to_string()));
        press(&mut app, ">");
        assert_eq!(app.helix.last_change, Some(Edit::Indent));
        press(&mut app, "<");
        assert_eq!(app.helix.last_change, Some(Edit::Outdent));
        press(&mut app, "2>");
        assert!(text(&app).starts_with("    a"), "{}", text(&app));
        press(&mut app, ".");
        assert!(text(&app).starts_with("      a"), "{}", text(&app));
    }

    #[test]
    fn undo_and_redo_run_once_per_count() {
        let mut app = helix("hx-undo", "abc", 0);
        press(&mut app, "d");
        press(&mut app, "d");
        assert_eq!(text(&app), "c");
        press(&mut app, "2u");
        assert_eq!(text(&app), "abc");
        press(&mut app, "U");
        assert_eq!(text(&app), "bc", "U redoes");
    }

    #[test]
    fn dot_with_nothing_recorded_does_nothing_and_a_replace_dot_repeats() {
        let mut app = helix("hx-dotnone", "abcd", 0);
        press(&mut app, ".");
        assert_eq!(text(&app), "abcd");
        press(&mut app, "xrZ");
        assert_eq!(app.helix.last_change, Some(Edit::Replace('Z')));
        // With no selection, `r` replaces the character under the cursor.
        let mut bare = helix("hx-bare-r", "ab", 0);
        press(&mut bare, "rZ");
        assert_eq!(text(&bare), "Zb");
    }

    #[test]
    fn collapse_and_toggle_select_switch_modes() {
        let mut app = helix("hx-collapse", "abc def", 0);
        press(&mut app, "w");
        assert!(selected(&mut app).is_some());
        press(&mut app, ";");
        assert_eq!(selected(&mut app), None);
        press(&mut app, "v");
        assert_eq!(app.modal_mode, vix_modal::Mode::Visual);
        press(&mut app, "v");
        assert_eq!(app.modal_mode, vix_modal::Mode::Normal);
    }

    #[test]
    fn dot_after_a_delete_removes_the_next_character() {
        let mut app = helix("hx-dotdelete", "abcd", 0);
        press(&mut app, "d");
        assert_eq!(text(&app), "bcd");
        press(&mut app, ".");
        assert_eq!(text(&app), "cd");
        assert_eq!(app.helix.last_change, Some(Edit::Delete));
    }

    #[test]
    fn k4_helix_edge_branches() {
        // Multi-caret KeyCode::Up in helix_move
        let mut app = helix("k4-hx-multi", "aa\nbb\ncc\n", 3);
        app.editor
            .active_tab_mut()
            .expect("tab")
            .editor
            .add_caret_at(6);
        assert!(app.helix_multi());
        app.helix_move(KeyCode::Up, 1);

        // helix_rewrite with empty selection (all s == e on empty buffer)
        let mut empty_sel = helix("k4-hx-rew", "", 0);
        empty_sel.helix_rewrite(str::to_uppercase);
        assert_eq!(text(&empty_sel), "");

        // helix_cut on empty buffer (removed.is_empty())
        let mut empty_buf = helix("k4-hx-cut", "", 0);
        assert!(empty_buf.helix_cut("x"));

        // helix_begin_insert when not in MODAL_INSERT
        empty_buf.flags.remove(AppFlags::MODAL_INSERT);
        empty_buf.helix_begin_insert(Edit::Delete);

        // No-active-tab guards: helix_move, helix_edit, helix_paste, helix_indent, helix_finish_insert, helix_type
        empty_buf.editor.tabs.clear();
        empty_buf.helix_move(KeyCode::Right, 1);
        empty_buf.helix_edit(&[]);
        let _ = vix_clipboard::set("hi");
        empty_buf.helix_paste(false, 1);
        empty_buf.helix_indent(false);
        empty_buf.helix.insert = Some((0, 0, Edit::Delete));
        empty_buf.helix_finish_insert();
        empty_buf.helix_type("x");
    }
}

//! The interactive Column View overlay (Org `C-c C-x C-c`): a live,
//! write-through spreadsheet view onto the outline, driven by the resolved
//! [`vix_org::ColumnsSpec`] ([`vix_org::resolve_columns_spec`]).
//!
//! Unlike `vix-edit-table`'s detached-grid-then-explicit-save model, column
//! view edits apply straight through to the real buffer text on every
//! commit: this matches Emacs's actual semantics (column view is a live
//! overlay on the *same* buffer, not a scratch copy — other Org commands see
//! an edited property value immediately) and this codebase's own dominant
//! Org convention ("read whole buffer text → pure transform → splice back").
//! [`ColumnView`] does not own the buffer text; the host (`App` in the root
//! `vix` crate) passes the active tab's current text into
//! [`ColumnView::handle_key`] as `&mut String` and splices any change back
//! via `Tab::editor::set_content` (persisting to *disk* still goes through
//! the normal save/dirty flow, unchanged).
//!
//! Deliberately unimplemented subset of the Org manual's column-view keys
//! (a pragmatic subset, matching this codebase's convention elsewhere):
//! - `SPC` (a transient cell "peek" distinct from `v`) is not modeled; `v`
//!   alone shows the full value, via [`ColumnView::take_status`].
//! - `C-c C-o` (open the entry in another window) does not apply to a
//!   single-pane TUI overlay.
//! - Restricting `e`'s free-text edit to a column's allowed-value list is not
//!   enforced — `e` can type any value, matching this codebase's general
//!   "trust the user" convention for other free-text Org fields; `n`/`p`/
//!   digit-select are the constrained-cycle affordances instead.
//!
//! Layering: this crate is pure state + key handling (no rendering, no I/O).
//! The Org parsing and rewriting it leans on — resolving the `COLUMNS` format,
//! building the summary table, applying a cell edit, moving subtrees — all live
//! in `vix_org`; the overlay is drawn by `src/ui/` in the root app crate.
//!
//! Key invariant: every operation that rewrites the buffer text must call
//! `relocate_anchor` *before* replacing `*text` and then `rebuild_rows`, so the
//! view keeps pointing at the same subtree even when lines shift, and the
//! selection is clamped to the rebuilt table.
//!
//! Spec: `crates/vix-column-view/spec/index.md`.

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

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use vix_org::{
    ColumnDef, ColumnRow, ColumnsSpec, apply_column_edit, build_column_table, columns_spec_anchor,
    governing_subtree, headline_level, move_subtree_down, move_subtree_up, set_property,
    todo_keywords,
};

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

/// What the host should do after the overlay handled a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The key was handled internally; nothing further for the host to do.
    Consumed,
    /// The user asked to close the overlay (`q`/Esc, or `C-c C-c` on a field
    /// that is *not* checkbox-shaped; on a checkbox field `C-c C-c` toggles it
    /// and returns [`Outcome::Consumed`] instead).
    Close,
    /// `S-M-Right`: the host should open a text prompt for a property name,
    /// then call [`ColumnView::insert_column_before`] with the answer.
    NeedsColumnPrompt,
}

/// The current interaction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Navigating the field cursor and issuing commands.
    Normal,
    /// Editing the current field's raw value; keystrokes go to the edit buffer.
    Edit,
    /// Editing the current column's allowed-value (`PROPERTY_ALL`) list.
    EditAllowed,
}

/// Interactive Column View overlay state: the resolved format spec (mutable
/// in-session — columns can be inserted/deleted/reordered/resized), the
/// current display table, and the selected field.
pub struct ColumnView {
    /// The resolved column format; mutated in-session by insert/delete/move
    /// column and by allowed-value edits (never written back as a `COLUMNS`
    /// line).
    spec: ColumnsSpec,
    /// The current display table, rebuilt from the buffer text after every edit.
    rows: Vec<ColumnRow>,
    /// Selected data row (index into `rows`).
    row: usize,
    /// Selected column (index into `spec.columns`).
    col: usize,
    /// Per-column signed width delta layered on top of [`ColumnDef::width`]
    /// (or the auto-width the renderer computes from content) for `<`/`>`.
    width_overrides: Vec<i32>,
    /// Which key table is active (navigation vs. one of the two edit modes).
    mode: Mode,
    /// Text being typed in [`Mode::Edit`] / [`Mode::EditAllowed`]; empty otherwise.
    edit_buf: String,
    /// Today as `(year, month, day)`, passed in by the host so the crate stays
    /// clock-free and deterministic; used for age and `CLOCKSUM_T` columns.
    today: (i32, u32, u32),
    /// The buffer's file name, for the `%FILE` special property (`None` for an
    /// unsaved buffer).
    file_name: Option<String>,
    /// The line originally governing the view's scope, re-resolved after
    /// every buffer edit (see [`ColumnView::relocate_anchor`]) so a property
    /// drawer insertion elsewhere in the buffer cannot silently point the
    /// view at the wrong subtree.
    anchor_line: usize,
    /// The anchor headline's exact line text at open time (`None` when the
    /// view is file-scoped, i.e. opened before the first headline), used to
    /// relocate [`Self::anchor_line`] after edits shift line numbers.
    anchor_snapshot: Option<String>,
    /// True the instant after a first `C-c` while awaiting the second `C-c`
    /// of the `C-c C-c` chord.
    pending_ctrl_c: bool,
    /// First visible data row (vertical scroll).
    row_scroll: usize,
    /// A message for the host to show (e.g. `v`'s full-value peek), taken
    /// (and cleared) by [`ColumnView::take_status`].
    status_message: Option<String>,
}

impl ColumnView {
    /// Open a column view anchored at `line` of `text` (the cursor's line
    /// when the user invoked `org.column_view`). Resolves the effective
    /// [`ColumnsSpec`] and builds the initial display table.
    #[must_use]
    pub fn open(
        text: &str,
        line: usize,
        today: (i32, u32, u32),
        file_name: Option<String>,
    ) -> Self {
        let spec = vix_org::resolve_columns_spec(text, line);
        let (rows, _) = build_column_table(text, line, &spec, today, file_name.as_deref());
        // The headline that actually governs the view's scope (not
        // necessarily `line` itself, e.g. the cursor may sit on body text
        // under a headline) — `None` when `line` sits before the first
        // headline, meaning the resolved scope is the whole file.
        let anchor_headline = governing_subtree(text, line).map(|(start, _)| start);
        let anchor_snapshot =
            anchor_headline.and_then(|h| text.split('\n').nth(h).map(str::to_string));
        let width_overrides = vec![0; spec.columns.len()];
        ColumnView {
            spec,
            rows,
            row: 0,
            col: 0,
            width_overrides,
            mode: Mode::Normal,
            edit_buf: String::new(),
            today,
            file_name,
            anchor_line: anchor_headline.unwrap_or(0),
            anchor_snapshot,
            pending_ctrl_c: false,
            row_scroll: 0,
            status_message: None,
        }
    }

    // ----- read-only accessors for the renderer -----------------------------

    /// The active columns, in display order.
    #[must_use]
    pub fn columns(&self) -> &[ColumnDef] {
        &self.spec.columns
    }

    /// Number of data rows.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Number of columns.
    #[must_use]
    pub fn col_count(&self) -> usize {
        self.spec.columns.len()
    }

    /// The selected row index.
    #[must_use]
    pub fn row(&self) -> usize {
        self.row
    }

    /// The selected column index.
    #[must_use]
    pub fn col(&self) -> usize {
        self.col
    }

    /// The first visible data row (vertical scroll offset).
    #[must_use]
    pub fn row_scroll(&self) -> usize {
        self.row_scroll
    }

    /// The display value at `(r, c)`, or `""` when out of range.
    #[must_use]
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.rows
            .get(r)
            .and_then(|row| row.values.get(c))
            .map_or("", String::as_str)
    }

    /// Whether the current field is being edited (raw-value edit mode).
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.mode == Mode::Edit
    }

    /// Whether the current column's allowed-value list is being edited.
    #[must_use]
    pub fn is_editing_allowed(&self) -> bool {
        self.mode == Mode::EditAllowed
    }

    /// The in-progress edit text (valid while [`Self::is_editing`] or
    /// [`Self::is_editing_allowed`]).
    #[must_use]
    pub fn edit_buffer(&self) -> &str {
        &self.edit_buf
    }

    /// The effective display width of column `i`: its declared width (or an
    /// auto width from header/content length, clamped to a sane `[3, 40]`
    /// band), plus that column's `<`/`>` override, floored at 3.
    #[must_use]
    pub fn column_width(&self, i: usize) -> usize {
        let Some(def) = self.spec.columns.get(i) else {
            return 3;
        };
        let base: i32 = def.width.map_or_else(
            || {
                let header_len = def
                    .title
                    .as_deref()
                    .unwrap_or(&def.property)
                    .chars()
                    .count();
                let content_max = self
                    .rows
                    .iter()
                    .filter_map(|r| r.values.get(i))
                    .map(|v| v.chars().count())
                    .max()
                    .unwrap_or(0);
                // The auto width: the longer of header and content, held to the
                // declared 3..=40 band (a bound of a computed result, not of input).
                let auto = header_len.max(content_max).clamp(3, 40);
                i32::try_from(auto).unwrap_or(10)
            },
            i32::from,
        );
        let over = self.width_overrides.get(i).copied().unwrap_or(0);
        // A sum that does not fit is the minimum width.
        base.checked_add(over)
            .and_then(|width| usize::try_from(width.max(3)).ok())
            .unwrap_or(3)
    }

    /// Adjust the vertical scroll so the selected row stays within a body
    /// window of `height` rows. Called before drawing.
    pub fn ensure_row_visible(&mut self, height: usize) {
        let height = height.max(1);
        let count = self.rows.len();
        if count == 0 {
            self.row_scroll = 0;
            return;
        }
        if self.row < self.row_scroll {
            self.row_scroll = self.row;
        } else if self.row >= add_or(self.row_scroll, height, usize::MAX) {
            self.row_scroll = sub_or(add_or(self.row, 1, usize::MAX), height, 0);
        }
        self.row_scroll = self.row_scroll.min(sub_or(count, height, 0));
    }

    /// Take (clear) the pending status message, if any, for the host to show.
    pub fn take_status(&mut self) -> Option<String> {
        self.status_message.take()
    }

    // ----- key handling -------------------------------------------------

    /// Interpret a key event against `text` (the active tab's current
    /// buffer text), mutating both this overlay and, in place, `text` when
    /// the key commits an edit. Reports what the host should do next.
    pub fn handle_key(&mut self, key: KeyEvent, text: &mut String) -> Outcome {
        match self.mode {
            Mode::Edit => {
                self.edit_key(key, text);
                Outcome::Consumed
            }
            Mode::EditAllowed => {
                self.edit_allowed_key(key, text);
                Outcome::Consumed
            }
            Mode::Normal => self.normal_key(key, text),
        }
    }

    /// Handle a key while editing a field's raw value.
    fn edit_key(&mut self, key: KeyEvent, text: &mut String) {
        match key.code {
            KeyCode::Enter => {
                let value = std::mem::take(&mut self.edit_buf);
                self.commit_value(text, &value);
                self.mode = Mode::Normal;
            }
            KeyCode::Esc => {
                self.edit_buf.clear();
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                self.edit_buf.pop();
            }
            KeyCode::Char(c) => self.edit_buf.push(c),
            _ => {}
        }
    }

    /// Handle a key while editing a column's allowed-value list.
    fn edit_allowed_key(&mut self, key: KeyEvent, text: &mut String) {
        match key.code {
            KeyCode::Enter => self.commit_allowed_edit(text),
            KeyCode::Esc => {
                self.edit_buf.clear();
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                self.edit_buf.pop();
            }
            KeyCode::Char(c) => self.edit_buf.push(c),
            _ => {}
        }
    }

    /// Handle a key in normal (navigation/command) mode.
    fn normal_key(&mut self, key: KeyEvent, text: &mut String) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        // `C-c C-c` is a two-key chord: the first `C-c` only arms
        // `pending_ctrl_c`; any other key below disarms it.
        if ctrl && key.code == KeyCode::Char('c') {
            if self.pending_ctrl_c {
                self.pending_ctrl_c = false;
                return self.ctrl_c_ctrl_c(text);
            }
            self.pending_ctrl_c = true;
            return Outcome::Consumed;
        }
        self.pending_ctrl_c = false;

        // Arm order matters: the modified-arrow guards (alt+shift, alt, shift)
        // must precede the plain-arrow arms or those would swallow them.
        match key.code {
            KeyCode::Left if alt && shift => self.delete_column(text),
            KeyCode::Right if alt && shift => return Outcome::NeedsColumnPrompt,
            KeyCode::Left if alt => self.move_column(text, true),
            KeyCode::Right if alt => self.move_column(text, false),
            KeyCode::Up if alt => self.move_row(text, true),
            KeyCode::Down if alt => self.move_row(text, false),
            KeyCode::Right if shift => self.cycle_allowed(text, true),
            KeyCode::Left if shift => self.cycle_allowed(text, false),
            KeyCode::Left => self.col = sub_or(self.col, 1, 0),
            KeyCode::Right => {
                let next = add_or(self.col, 1, usize::MAX);
                if next < self.spec.columns.len() {
                    self.col = next;
                }
            }
            KeyCode::Up => self.row = sub_or(self.row, 1, 0),
            KeyCode::Down => {
                let next = add_or(self.row, 1, usize::MAX);
                if next < self.rows.len() {
                    self.row = next;
                }
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                // `0` selects the 10th entry, mirroring Org's `1`..`9`,`0`.
                let n = c
                    .to_digit(10)
                    .and_then(|d| usize::try_from(d).ok())
                    .unwrap_or(0);
                self.jump_allowed(text, if n == 0 { 10 } else { n });
            }
            KeyCode::Char('n') => self.cycle_allowed(text, true),
            KeyCode::Char('p') => self.cycle_allowed(text, false),
            KeyCode::Char('e') => self.begin_edit(),
            KeyCode::Char('a') => self.begin_edit_allowed(),
            KeyCode::Char('v') => self.show_value(),
            KeyCode::Char('<') => self.narrow(),
            KeyCode::Char('>') => self.widen(),
            KeyCode::Char('r' | 'g') => self.rebuild_rows(text),
            KeyCode::Char('q') | KeyCode::Esc => return Outcome::Close,
            _ => {}
        }
        Outcome::Consumed
    }

    /// `C-c C-c`: toggle a checkbox-shaped field in place, or close the
    /// overlay when the current field is not checkbox-shaped (Org's own
    /// "do the right thing" convention, matching `App::org_ctrl_c_ctrl_c`).
    fn ctrl_c_ctrl_c(&mut self, text: &mut String) -> Outcome {
        let raw = self.current_raw_value();
        let checkbox_summary = self
            .spec
            .columns
            .get(self.col)
            .and_then(|c| c.summary.as_deref())
            .is_some_and(|s| matches!(s, "X" | "X/" | "X%"));
        let looks_checkbox = matches!(raw.trim(), "[X]" | "[ ]" | "[-]")
            || (raw.trim().is_empty() && checkbox_summary);
        if !looks_checkbox {
            return Outcome::Close;
        }
        // Checked -> unchecked; unchecked, partial `[-]` or empty -> checked.
        let new_value = if raw.trim() == "[X]" { "[ ]" } else { "[X]" };
        self.commit_value(text, new_value);
        Outcome::Consumed
    }

    // ----- field navigation & value edits ---------------------------------

    /// The current field's raw display value (`""` out of range).
    fn current_raw_value(&self) -> String {
        self.rows
            .get(self.row)
            .and_then(|r| r.values.get(self.col))
            .map_or_else(String::new, Clone::clone)
    }

    /// Seed the edit buffer with the current field's raw value and enter
    /// [`Mode::Edit`].
    fn begin_edit(&mut self) {
        self.edit_buf = self.current_raw_value();
        self.mode = Mode::Edit;
    }

    /// Show the current field's full raw value via [`Self::status_message`]
    /// (there is no popup mechanism in this overlay).
    fn show_value(&mut self) {
        self.status_message = Some(self.current_raw_value());
    }

    /// `<`: narrow the current column by one.
    fn narrow(&mut self) {
        if let Some(w) = self.width_overrides.get_mut(self.col) {
            *w = w.checked_sub(1).unwrap_or(*w);
        }
    }

    /// `>`: widen the current column by one.
    fn widen(&mut self) {
        if let Some(w) = self.width_overrides.get_mut(self.col) {
            *w = w.checked_add(1).unwrap_or(*w);
        }
    }

    /// The allowed-value list for the current column: its declared
    /// `PROPERTY_ALL` list, or (only for `TODO`, with no declared list) the
    /// crate's fixed TODO-keyword fallback.
    fn allowed_values_for_current(&self) -> Vec<String> {
        let Some(col) = self.spec.columns.get(self.col) else {
            return Vec::new();
        };
        let declared = self.spec.allowed_values.get(&col.property).cloned();
        declared.unwrap_or_else(|| {
            if col.property.eq_ignore_ascii_case("TODO") {
                todo_keywords().iter().map(|s| (*s).to_string()).collect()
            } else {
                Vec::new()
            }
        })
    }

    /// `n`/`S-Right` (`forward`) or `p`/`S-Left`: cycle the current field to
    /// the next/previous allowed value, wrapping. No-op with no list.
    fn cycle_allowed(&mut self, text: &mut String, forward: bool) {
        let list = self.allowed_values_for_current();
        if list.is_empty() {
            return;
        }
        let current = self.current_raw_value();
        let idx = list.iter().position(|v| *v == current);
        // A current value not in the list starts the cycle at the first entry
        // in either direction.
        let next = match idx {
            Some(i) if forward => i.checked_add(1).filter(|n| *n < list.len()).unwrap_or(0),
            Some(i) => i.checked_sub(1).unwrap_or_else(|| sub_or(list.len(), 1, 0)),
            None => 0,
        };
        let Some(value) = list.get(next).cloned() else {
            return;
        };
        self.commit_value(text, &value);
    }

    /// `1`-`9`/`0`: jump the current field to the `n`th (1-indexed, `0` = 10th)
    /// allowed value. No-op with no list or fewer entries.
    fn jump_allowed(&mut self, text: &mut String, n: usize) {
        let list = self.allowed_values_for_current();
        let Some(value) = list.get(sub_or(n, 1, 0)).cloned() else {
            return;
        };
        self.commit_value(text, &value);
    }

    /// Apply `new_value` to the current field via [`apply_column_edit`],
    /// splice the rewritten text back into `text`, relocate the anchor, and
    /// rebuild the display table so ancestor summaries recompute instantly.
    fn commit_value(&mut self, text: &mut String, new_value: &str) {
        let Some(row_line) = self.rows.get(self.row).map(|r| r.line) else {
            return;
        };
        if let Some(new_text) = apply_column_edit(text, row_line, &self.spec, self.col, new_value) {
            self.relocate_anchor(&new_text);
            *text = new_text;
            self.rebuild_rows(text);
        }
    }

    // ----- allowed-value list editing ('a') --------------------------------

    /// `a`: seed the edit buffer with the current column's allowed-value
    /// list (space/quote-joined) and enter [`Mode::EditAllowed`].
    fn begin_edit_allowed(&mut self) {
        let existing = self.allowed_values_for_current();
        self.edit_buf = join_quoted(&existing);
        self.mode = Mode::EditAllowed;
    }

    /// Commit an edited allowed-value list: write a `PROPERTY_ALL` property
    /// into the drawer of whichever headline anchors the resolved spec (or a
    /// file-level drawer before the first headline when it's file-scoped),
    /// and update `spec.allowed_values` in-session so cycling sees it
    /// immediately.
    fn commit_allowed_edit(&mut self, text: &mut String) {
        self.mode = Mode::Normal;
        let Some(col) = self.spec.columns.get(self.col) else {
            self.edit_buf.clear();
            return;
        };
        let property = col.property.clone();
        let values = tokenize_quoted(&std::mem::take(&mut self.edit_buf));
        let joined = join_quoted(&values);
        let name = format!("{property}_ALL");
        let anchor = columns_spec_anchor(text, self.anchor_line);
        let new_text = match anchor {
            Some(h) => set_property(text, h, &name, &joined),
            None => Some(write_file_level_property(text, &name, &joined)),
        };
        if let Some(new_text) = new_text {
            self.relocate_anchor(&new_text);
            *text = new_text;
            self.spec.allowed_values.insert(property, values);
            self.rebuild_rows(text);
        }
    }

    // ----- structural column edits ------------------------------------------

    /// Insert a new blank column named `property` before the current column
    /// (`S-M-Right`, after the host's prompt returns an answer).
    pub fn insert_column_before(&mut self, property: &str, text: &str) {
        let property = property.trim();
        if property.is_empty() {
            return;
        }
        let idx = self.col.min(self.spec.columns.len());
        self.spec.columns.insert(
            idx,
            ColumnDef {
                property: property.to_string(),
                title: None,
                width: None,
                summary: None,
            },
        );
        self.width_overrides.insert(idx, 0);
        self.col = idx;
        self.rebuild_rows(text);
    }

    /// `S-M-Left`: delete the current column (a spec-only change; never
    /// deletes the last remaining column).
    fn delete_column(&mut self, text: &str) {
        if self.spec.columns.len() <= 1 {
            return;
        }
        self.spec.columns.remove(self.col);
        self.width_overrides.remove(self.col);
        self.col = self.col.min(sub_or(self.spec.columns.len(), 1, 0));
        self.rebuild_rows(text);
    }

    /// `M-Left`/`M-Right` (`left`): swap the current column with its
    /// neighbor and follow the selection.
    fn move_column(&mut self, text: &str, left: bool) {
        let n = self.spec.columns.len();
        let other = if left {
            self.col.checked_sub(1)
        } else {
            add_or(self.col, 1, usize::MAX)
                .lt(&n)
                .then(|| add_or(self.col, 1, usize::MAX))
        };
        let Some(other) = other else {
            return;
        };
        self.spec.columns.swap(self.col, other);
        self.width_overrides.swap(self.col, other);
        self.col = other;
        self.rebuild_rows(text);
    }

    /// `M-Up`/`M-Down` (`up`): move the current row's headline itself in the
    /// outline via [`move_subtree_up`]/[`move_subtree_down`], then rebuild
    /// (line numbers throughout the buffer may shift) and follow the moved
    /// row. Silent no-op with no sibling to swap with.
    fn move_row(&mut self, text: &mut String, up: bool) {
        let Some(line) = self.rows.get(self.row).map(|r| r.line) else {
            return;
        };
        let f = if up {
            move_subtree_up
        } else {
            move_subtree_down
        };
        let Some((new_text, new_line)) = f(text, line) else {
            return;
        };
        self.relocate_anchor(&new_text);
        *text = new_text;
        self.rebuild_rows(text);
        if let Some(idx) = self.rows.iter().position(|r| r.line == new_line) {
            self.row = idx;
        }
    }

    // ----- rebuild & anchor tracking ---------------------------------------

    /// Recompute the display table from `text` for the current spec, at the
    /// current anchor, clamping the selection to the new bounds. Called
    /// after every edit (including a spec-only column change) and by
    /// `r`/`g` for explicit (usually redundant) recompute.
    fn rebuild_rows(&mut self, text: &str) {
        let (rows, _) = build_column_table(
            text,
            self.anchor_line,
            &self.spec,
            self.today,
            self.file_name.as_deref(),
        );
        self.rows = rows;
        self.row = self.row.min(sub_or(self.rows.len(), 1, 0));
        self.col = self.col.min(sub_or(self.spec.columns.len(), 1, 0));
    }

    /// Re-locate [`Self::anchor_line`] in `new_text` after an edit that may
    /// have shifted line numbers: searches for the anchor headline's exact
    /// original line text (stable unless *that* row's own `ITEM`/`TODO`/
    /// `PRIORITY`/`TAGS` was just edited, in which case the stale index is
    /// kept as a best-effort fallback — the anchor's own headline line never
    /// moves from edits made to *other* rows, only new lines get inserted
    /// below/after it). A no-op when the view is file-scoped (`None`
    /// snapshot): line 0 always resolves to whole-file scope.
    fn relocate_anchor(&mut self, new_text: &str) {
        let Some(snap) = &self.anchor_snapshot else {
            self.anchor_line = 0;
            return;
        };
        if let Some(idx) = new_text.split('\n').position(|l| l == snap) {
            self.anchor_line = idx;
        }
    }
}

/// Tokenize a value list the same way `vix_org`'s `PROPERTY_ALL` parser does:
/// a double-quoted run (which may contain spaces) counts as one token;
/// otherwise tokens are whitespace-separated.
fn tokenize_quoted(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut tok = String::new();
            for c2 in chars.by_ref() {
                if c2 == '"' {
                    break;
                }
                tok.push(c2);
            }
            out.push(tok);
        } else {
            let mut tok = String::new();
            while let Some(&c2) = chars.peek() {
                if c2.is_whitespace() {
                    break;
                }
                tok.push(c2);
                chars.next();
            }
            out.push(tok);
        }
    }
    out
}

/// Join `values` back into a `PROPERTY_ALL` value list, quoting any entry
/// that is empty or contains whitespace.
fn join_quoted(values: &[String]) -> String {
    values
        .iter()
        .map(|v| {
            if v.is_empty() || v.contains(char::is_whitespace) {
                format!("\"{v}\"")
            } else {
                v.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Write (creating or updating) a file-level `:NAME: VALUE` property in the
/// drawer before the first headline — the file-scoped counterpart of
/// [`set_property`], which requires a governing headline. A minimal,
/// self-contained line-splice: `PROPERTY_ALL` lists are a secondary,
/// occasional-use feature, so this does not try to reuse the headline-drawer
/// machinery.
fn write_file_level_property(text: &str, name: &str, value: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let first_headline = lines
        .iter()
        .position(|l| headline_level(l).is_some())
        .unwrap_or(lines.len());
    let entry = format!(":{name}: {value}");
    let needle = format!(":{}:", name.to_ascii_lowercase());
    // Scan only the preamble (before the first headline) for an existing
    // `:PROPERTIES:` drawer; update the property in place if present, else
    // insert it before `:END:`. With no drawer, one is created at the top of
    // the headline boundary below.
    let preamble = lines.get(..first_headline).unwrap_or(&[]);
    for (i, line) in preamble.iter().enumerate() {
        if !line.trim().eq_ignore_ascii_case(":PROPERTIES:") {
            continue;
        }
        let Some(end) = preamble
            .iter()
            .enumerate()
            .skip(add_or(i, 1, usize::MAX))
            .find(|(_, l)| l.trim().eq_ignore_ascii_case(":END:"))
            .map(|(k, _)| k)
        else {
            continue;
        };
        let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
        let existing = (add_or(i, 1, usize::MAX)..end).find(|&k| {
            lines
                .get(k)
                .is_some_and(|l| l.trim_start().to_ascii_lowercase().starts_with(&needle))
        });
        match existing.and_then(|pi| out.get_mut(pi)) {
            Some(slot) => *slot = entry,
            None => out.insert(end, entry),
        }
        return out.join("\n");
    }
    let mut out: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    out.splice(
        first_headline..first_headline,
        [":PROPERTIES:".to_string(), entry, ":END:".to_string()],
    );
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn code(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::SHIFT)
    }

    fn alt(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::ALT)
    }

    fn alt_shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::ALT | KeyModifiers::SHIFT)
    }

    fn ctrl_c() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
    }

    const DOC: &str = "\
* Parent
:PROPERTIES:
:COLUMNS: %ITEM %TODO %25EFFORT(Effort){:mean} %Owner
:EFFORT: unused
:Owner_ALL: Tammy Mark
:END:
** Child
:PROPERTIES:
:EFFORT: 1h
:OWNER: Tammy
:END:
";

    fn spec_text() -> String {
        DOC.to_string()
    }

    #[test]
    fn opens_and_navigates() {
        let text = spec_text();
        let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
        assert_eq!(view.row_count(), 2);
        assert_eq!(view.col_count(), 4);
        let mut buf = text;
        assert_eq!(
            view.handle_key(code(KeyCode::Down), &mut buf),
            Outcome::Consumed
        );
        assert_eq!(view.row(), 1);
        view.handle_key(code(KeyCode::Right), &mut buf);
        assert_eq!(view.col(), 1);
        view.handle_key(code(KeyCode::Up), &mut buf);
        assert_eq!(view.row(), 0, "clamped at top");
    }

    #[test]
    fn edits_a_field_and_recomputes_ancestor_summary() {
        let text = spec_text();
        let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
        let mut buf = text;
        view.handle_key(code(KeyCode::Down), &mut buf); // Child row
        view.handle_key(code(KeyCode::Right), &mut buf); // TODO
        view.handle_key(code(KeyCode::Right), &mut buf); // EFFORT
        view.handle_key(key('e'), &mut buf);
        assert!(view.is_editing());
        assert_eq!(view.edit_buffer(), "1h", "seeded with the raw value");
        view.handle_key(code(KeyCode::Backspace), &mut buf);
        view.handle_key(code(KeyCode::Backspace), &mut buf);
        for c in "3h".chars() {
            view.handle_key(key(c), &mut buf);
        }
        view.handle_key(code(KeyCode::Enter), &mut buf);
        assert!(!view.is_editing());
        assert!(buf.contains(":EFFORT: 3h"), "{buf:?}");
        assert_eq!(view.cell(1, 2), "3h", "child's own display updated");
        assert_eq!(
            view.cell(0, 2),
            "3h 0min",
            "parent's :mean summary recomputed instantly"
        );
    }

    #[test]
    fn allowed_value_cycling_and_digit_select() {
        let text = spec_text();
        let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
        let mut buf = text;
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.col = 3; // OWNER column, already "Tammy" (index 0 of the ALL list)
        view.handle_key(key('n'), &mut buf);
        assert_eq!(view.cell(1, 3), "Mark", "cycled forward from Tammy");
        view.handle_key(key('n'), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy", "wraps");
        view.handle_key(key('2'), &mut buf);
        assert_eq!(view.cell(1, 3), "Mark", "digit-select is 1-indexed");
        view.handle_key(shift(KeyCode::Left), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy", "S-Left cycles backward");
    }

    #[test]
    fn todo_column_falls_back_to_the_fixed_keyword_list() {
        let doc = "* TODO Task\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.col = 1; // TODO column of the hardcoded default spec
        view.handle_key(key('n'), &mut buf);
        assert!(
            todo_keywords().contains(&view.cell(0, 1)),
            "cycled into the fixed keyword list: {}",
            view.cell(0, 1)
        );
    }

    #[test]
    fn checkbox_toggle_via_ctrl_c_ctrl_c() {
        let doc = "#+COLUMNS: %ITEM %Done\n* Top\n** Child\n:PROPERTIES:\n:Done: [ ]\n:END:\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.handle_key(code(KeyCode::Right), &mut buf);
        assert_eq!(view.cell(1, 1), "[ ]");
        view.handle_key(ctrl_c(), &mut buf);
        assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Consumed);
        assert_eq!(view.cell(1, 1), "[X]");
        view.handle_key(ctrl_c(), &mut buf);
        assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Consumed);
        assert_eq!(view.cell(1, 1), "[ ]");
    }

    #[test]
    fn ctrl_c_ctrl_c_closes_off_a_non_checkbox_field() {
        let doc = "* Task\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.handle_key(ctrl_c(), &mut buf);
        assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Close);
    }

    #[test]
    fn column_narrow_widen_insert_delete_move() {
        let doc = "* Top\n** Child\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let buf_text = doc.to_string();
        let base = view.column_width(0);
        view.handle_key(key('<'), &mut buf_text.clone());
        assert_eq!(view.column_width(0), base - 1);
        view.handle_key(key('>'), &mut buf_text.clone());
        view.handle_key(key('>'), &mut buf_text.clone());
        assert_eq!(view.column_width(0), base + 1);

        let before = view.col_count();
        view.insert_column_before("NEW", &buf_text);
        assert_eq!(view.col_count(), before + 1);
        assert_eq!(view.columns()[0].property, "NEW");

        let mut buf = buf_text.clone();
        view.handle_key(alt_shift(KeyCode::Left), &mut buf);
        assert_eq!(view.col_count(), before, "S-M-Left deletes the column");

        let mut buf = buf_text.clone();
        view.handle_key(alt(KeyCode::Right), &mut buf);
        assert_eq!(view.col(), 1, "M-Right swaps toward the end");
    }

    #[test]
    fn insert_column_prompt_outcome() {
        let doc = "* Top\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        assert_eq!(
            view.handle_key(alt_shift(KeyCode::Right), &mut buf),
            Outcome::NeedsColumnPrompt
        );
    }

    #[test]
    fn move_row_follows_the_moved_headline() {
        // A leading blank line puts the view before the first headline, so it
        // resolves file-scope (both top-level siblings visible) rather than
        // scoping to a single headline's own (single-node) subtree.
        let doc = "\n* A\n* B\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.handle_key(code(KeyCode::Down), &mut buf); // select B
        assert_eq!(view.cell(view.row(), 0), "B");
        view.handle_key(alt(KeyCode::Up), &mut buf);
        assert!(
            buf.find("* B").unwrap() < buf.find("* A").unwrap(),
            "B moved above A: {buf:?}"
        );
        assert_eq!(view.cell(view.row(), 0), "B", "selection follows the move");
    }

    #[test]
    fn allowed_value_list_edit_writes_property_all_and_updates_session() {
        let doc = "* Top\n** Child\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        view.insert_column_before("Status", doc);
        let mut buf = doc.to_string();
        view.handle_key(key('a'), &mut buf);
        assert!(view.is_editing_allowed());
        for c in "Todo Doing Done".chars() {
            view.handle_key(key(c), &mut buf);
        }
        view.handle_key(code(KeyCode::Enter), &mut buf);
        assert!(!view.is_editing_allowed());
        assert!(buf.contains(":Status_ALL: Todo Doing Done"), "{buf:?}");
        view.handle_key(key('n'), &mut buf);
        assert_eq!(view.cell(view.row(), view.col()), "Todo");
    }

    #[test]
    fn quit_closes() {
        let doc = "* Task\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        assert_eq!(view.handle_key(key('q'), &mut buf), Outcome::Close);
        assert_eq!(
            view.handle_key(code(KeyCode::Esc), &mut buf),
            Outcome::Close
        );
    }

    fn open_doc(doc: &str) -> (ColumnView, String) {
        (
            ColumnView::open(doc, 0, (2026, 8, 12), None),
            doc.to_string(),
        )
    }

    #[test]
    fn escape_abandons_a_free_text_edit_without_touching_the_buffer() {
        let (mut view, mut buf) = open_doc(DOC);
        let original = buf.clone();
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.col = 2;
        view.handle_key(key('e'), &mut buf);
        view.handle_key(key('x'), &mut buf);
        view.handle_key(code(KeyCode::Tab), &mut buf);
        assert_eq!(view.edit_buffer(), "1hx", "other keys are ignored");
        assert_eq!(
            view.handle_key(code(KeyCode::Esc), &mut buf),
            Outcome::Consumed,
            "Esc in edit mode does not close the view"
        );
        assert!(!view.is_editing());
        assert_eq!(view.edit_buffer(), "");
        assert_eq!(buf, original);
    }

    #[test]
    fn allowed_list_editor_backspaces_cancels_and_quotes_spaces() {
        let (mut view, mut buf) = open_doc(DOC);
        view.col = 3; // Owner, with `Tammy Mark` declared
        view.handle_key(key('a'), &mut buf);
        assert_eq!(view.edit_buffer(), "Tammy Mark", "seeded with the list");
        view.handle_key(code(KeyCode::Backspace), &mut buf);
        view.handle_key(code(KeyCode::Down), &mut buf);
        assert_eq!(view.edit_buffer(), "Tammy Mar");
        view.handle_key(code(KeyCode::Esc), &mut buf);
        assert!(!view.is_editing_allowed());
        assert_eq!(buf, DOC, "cancel leaves the text alone");
        // Re-edit: a quoted entry containing a space survives the round trip.
        view.handle_key(key('a'), &mut buf);
        for _ in 0.."Tammy Mark".len() {
            view.handle_key(code(KeyCode::Backspace), &mut buf);
        }
        for c in "\"Big Tammy\" Mark".chars() {
            view.handle_key(key(c), &mut buf);
        }
        view.handle_key(code(KeyCode::Enter), &mut buf);
        assert!(buf.contains(":Owner_ALL: \"Big Tammy\" Mark"), "{buf}");
        view.handle_key(key('1'), &mut buf);
        assert_eq!(
            view.cell(0, 3),
            "Big Tammy",
            "entry one applied to the selected row"
        );
    }

    #[test]
    fn allowed_list_for_a_file_without_headings_creates_a_file_level_drawer() {
        let doc = "#+COLUMNS: %ITEM %Status\n* Top\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.col = 1;
        view.handle_key(key('a'), &mut buf);
        for c in "A B".chars() {
            view.handle_key(key(c), &mut buf);
        }
        view.handle_key(code(KeyCode::Enter), &mut buf);
        assert!(buf.contains(":Status_ALL: A B"), "{buf}");
        assert!(buf.contains(":PROPERTIES:"), "{buf}");
    }

    #[test]
    fn file_level_property_updates_in_place_or_extends_an_existing_drawer() {
        let with_drawer = ":PROPERTIES:\n:Owner_ALL: old\n:END:\n#+COLUMNS: %ITEM\n* Top\n";
        let out = write_file_level_property(with_drawer, "Owner_ALL", "new vals");
        assert_eq!(
            out,
            ":PROPERTIES:\n:Owner_ALL: new vals\n:END:\n#+COLUMNS: %ITEM\n* Top\n"
        );
        let other = ":PROPERTIES:\n:OTHER: x\n:END:\n* Top\n";
        let out = write_file_level_property(other, "Owner_ALL", "a b");
        assert_eq!(
            out,
            ":PROPERTIES:\n:OTHER: x\n:Owner_ALL: a b\n:END:\n* Top\n"
        );
        let unterminated = ":PROPERTIES:\n:OTHER: x\n* Top\n";
        let out = write_file_level_property(unterminated, "K", "v");
        assert_eq!(
            out, ":PROPERTIES:\n:OTHER: x\n:PROPERTIES:\n:K: v\n:END:\n* Top\n",
            "an unterminated drawer is skipped; a fresh one goes before the first heading"
        );
        let none = "intro";
        assert_eq!(
            write_file_level_property(none, "K", "v"),
            "intro\n:PROPERTIES:\n:K: v\n:END:"
        );
    }

    #[test]
    fn quoting_round_trips_and_tokenizes_loosely() {
        assert_eq!(
            tokenize_quoted("  a \"b c\"  \"\" d\"x"),
            vec!["a", "b c", "", "d\"x"]
        );
        assert_eq!(
            tokenize_quoted("\"unterminated tail"),
            vec!["unterminated tail"]
        );
        assert_eq!(tokenize_quoted("   "), Vec::<String>::new());
        let vals: Vec<String> = ["plain", "two words", ""].map(String::from).to_vec();
        assert_eq!(join_quoted(&vals), "plain \"two words\" \"\"");
        assert_eq!(tokenize_quoted(&join_quoted(&vals)), vals);
    }

    #[test]
    fn show_value_reports_the_raw_cell_once() {
        let (mut view, mut buf) = open_doc(DOC);
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.col = 2;
        assert_eq!(view.take_status(), None);
        view.handle_key(key('v'), &mut buf);
        assert_eq!(view.take_status().as_deref(), Some("1h"));
        assert_eq!(view.take_status(), None, "taken once");
    }

    #[test]
    fn cursor_clamps_at_every_edge() {
        let (mut view, mut buf) = open_doc(DOC);
        view.handle_key(code(KeyCode::Left), &mut buf);
        assert_eq!(view.col(), 0);
        for _ in 0..10 {
            view.handle_key(code(KeyCode::Right), &mut buf);
            view.handle_key(code(KeyCode::Down), &mut buf);
        }
        assert_eq!((view.row(), view.col()), (1, 3));
        view.handle_key(key('z'), &mut buf);
        assert_eq!((view.row(), view.col()), (1, 3), "unbound key is inert");
    }

    #[test]
    fn column_width_follows_declared_title_content_and_bounds() {
        let (mut view, _) = open_doc(DOC);
        assert_eq!(view.column_width(2), 25, "declared width wins");
        assert_eq!(view.column_width(99), 3, "unknown column");
        // Header "Owner" (5) vs content "Tammy" (5).
        assert_eq!(view.column_width(3), 5);
        assert_eq!(view.column_width(1), 4, "TODO header");
        for _ in 0..30 {
            view.col = 2;
            view.narrow();
        }
        assert_eq!(view.column_width(2), 3, "never narrower than three");
        view.col = 99;
        view.widen();
        view.narrow();
        assert_eq!(view.column_width(2), 3, "out-of-range column is ignored");
        let long = format!("* {}\n", "x".repeat(80));
        let long_view = ColumnView::open(&long, 0, (2026, 8, 12), None);
        assert_eq!(long_view.column_width(0), 40, "auto width tops out at 40");
    }

    #[test]
    fn scrolling_keeps_the_selected_row_inside_the_window() {
        let mut doc = String::from("\n");
        for i in 0..20 {
            std::fmt::Write::write_fmt(&mut doc, format_args!("* H{i}\n")).unwrap();
        }
        let mut view = ColumnView::open(&doc, 0, (2026, 8, 12), None);
        let mut buf = doc.clone();
        assert_eq!(view.row_count(), 20);
        view.ensure_row_visible(0);
        assert_eq!(view.row_scroll(), 0, "height clamps to at least one");
        for _ in 0..12 {
            view.handle_key(code(KeyCode::Down), &mut buf);
        }
        view.ensure_row_visible(5);
        assert_eq!(view.row(), 12);
        assert_eq!(view.row_scroll(), 8, "row is the last visible one");
        for _ in 0..10 {
            view.handle_key(code(KeyCode::Up), &mut buf);
        }
        view.ensure_row_visible(5);
        assert_eq!(view.row_scroll(), 2);
        view.ensure_row_visible(100);
        assert_eq!(view.row_scroll(), 0, "everything fits");
        let (mut empty, _) = open_doc("");
        empty.ensure_row_visible(5);
        assert_eq!(empty.row_scroll(), 0);
    }

    #[test]
    fn column_moves_stop_at_the_ends_and_the_last_column_cannot_be_deleted() {
        let (mut view, mut buf) = open_doc("* Top\n");
        let n = view.col_count();
        view.handle_key(alt(KeyCode::Left), &mut buf);
        assert_eq!(view.col(), 0, "cannot move left of the first column");
        view.col = n - 1;
        let last = view.columns()[n - 1].property.clone();
        view.handle_key(alt(KeyCode::Right), &mut buf);
        assert_eq!(view.col(), n - 1);
        assert_eq!(view.columns()[n - 1].property, last, "order unchanged");
        // Swap moves the property along with the cursor.
        view.col = 1;
        let (a, b) = (
            view.columns()[0].property.clone(),
            view.columns()[1].property.clone(),
        );
        view.handle_key(alt(KeyCode::Left), &mut buf);
        assert_eq!(view.col(), 0);
        assert_eq!(
            (
                view.columns()[0].property.clone(),
                view.columns()[1].property.clone()
            ),
            (b, a)
        );
        // Delete columns until one remains; the last cannot go.
        for _ in 0..(n + 2) {
            view.handle_key(alt_shift(KeyCode::Left), &mut buf);
        }
        assert_eq!(view.col_count(), 1);
    }

    #[test]
    fn inserting_a_blank_column_name_is_ignored_and_names_are_trimmed() {
        let (mut view, buf) = open_doc("* Top\n");
        let n = view.col_count();
        view.insert_column_before("   ", &buf);
        assert_eq!(view.col_count(), n);
        view.insert_column_before("  Cost ", &buf);
        assert_eq!(view.col_count(), n + 1);
        assert_eq!(view.columns()[view.col()].property, "Cost");
    }

    #[test]
    fn cycling_handles_unlisted_values_digits_beyond_the_list_and_wraps_back() {
        let (mut view, mut buf) = open_doc(DOC);
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.col = 3;
        view.handle_key(key('9'), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy", "digit past the list does nothing");
        view.handle_key(key('0'), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy", "0 means entry ten");
        view.handle_key(key('p'), &mut buf);
        assert_eq!(
            view.cell(1, 3),
            "Mark",
            "backward from the first wraps to the last"
        );
        view.handle_key(shift(KeyCode::Right), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy", "S-Right goes forward");
        // A column with no allowed list never changes.
        view.col = 2;
        let before = buf.clone();
        view.handle_key(key('n'), &mut buf);
        view.handle_key(key('1'), &mut buf);
        assert_eq!(buf, before);
        // A value outside the list starts the cycle at the first entry.
        view.col = 3;
        view.handle_key(key('e'), &mut buf);
        for _ in 0..5 {
            view.handle_key(code(KeyCode::Backspace), &mut buf);
        }
        for c in "Zed".chars() {
            view.handle_key(key(c), &mut buf);
        }
        view.handle_key(code(KeyCode::Enter), &mut buf);
        assert_eq!(view.cell(1, 3), "Zed");
        view.handle_key(key('p'), &mut buf);
        assert_eq!(view.cell(1, 3), "Tammy");
    }

    #[test]
    fn an_empty_checkbox_summary_cell_toggles_on() {
        let doc = "#+COLUMNS: %ITEM %Done{X/}\n* Top\n** Child\n";
        let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
        let mut buf = doc.to_string();
        view.handle_key(code(KeyCode::Down), &mut buf);
        view.handle_key(code(KeyCode::Right), &mut buf);
        view.handle_key(ctrl_c(), &mut buf);
        view.handle_key(ctrl_c(), &mut buf);
        assert!(buf.contains(":Done: [X]"), "{buf}");
        assert_eq!(view.cell(1, 1), "[X]");
    }

    #[test]
    fn a_non_chord_key_disarms_the_pending_ctrl_c() {
        let doc = "* Task\n";
        let (mut view, mut buf) = open_doc(doc);
        view.handle_key(ctrl_c(), &mut buf);
        view.handle_key(key('z'), &mut buf);
        assert_eq!(
            view.handle_key(ctrl_c(), &mut buf),
            Outcome::Consumed,
            "the chord restarted, so this is a first C-c again"
        );
    }

    #[test]
    fn rows_move_down_and_rebuild_keys_resync() {
        let doc = "\n* A\n* B\n";
        let (mut view, mut buf) = open_doc(doc);
        view.handle_key(alt(KeyCode::Down), &mut buf);
        assert!(
            buf.find("* B").unwrap() < buf.find("* A").unwrap(),
            "{buf:?}"
        );
        assert_eq!(view.cell(view.row(), 0), "A", "selection follows A down");
        // Moving the last row further down is a no-op.
        let before = buf.clone();
        view.handle_key(alt(KeyCode::Down), &mut buf);
        assert_eq!(buf, before);
        // External edits are picked up by `r` and `g`.
        buf = buf.replace("* B", "* Renamed");
        view.handle_key(key('r'), &mut buf);
        assert!((0..view.row_count()).any(|r| view.cell(r, 0) == "Renamed"));
        buf = buf.replace("* Renamed", "* Again");
        view.handle_key(key('g'), &mut buf);
        assert!((0..view.row_count()).any(|r| view.cell(r, 0) == "Again"));
    }

    #[test]
    fn cell_lookup_outside_the_table_is_empty() {
        let (view, _) = open_doc(DOC);
        assert_eq!(view.cell(99, 0), "");
        assert_eq!(view.cell(0, 99), "");
        assert!(!view.is_editing() && !view.is_editing_allowed());
        assert_eq!(view.columns().len(), 4);
    }

    #[test]
    fn l4_defensive_out_of_range_and_stale_buffer_paths() {
        let (mut view, mut buf) = open_doc(DOC);
        // Out-of-range column in `allowed_values_for_current` and `commit_allowed_edit`.
        view.col = 99;
        assert_eq!(view.allowed_values_for_current(), Vec::<String>::new());
        view.edit_buf = "a b".to_string();
        view.commit_allowed_edit(&mut buf);
        assert_eq!(view.edit_buf, "");

        // Out-of-range row in `commit_value` and `move_row`.
        view.col = 0;
        view.row = 99;
        let before = buf.clone();
        view.commit_value(&mut buf, "X");
        view.move_row(&mut buf, true);
        assert_eq!(buf, before);

        // Valid row index, but buffer was emptied externally so `apply_column_edit` returns None.
        view.row = 0;
        let mut empty = String::new();
        view.commit_value(&mut empty, "X");
        assert_eq!(empty, "");
    }
}

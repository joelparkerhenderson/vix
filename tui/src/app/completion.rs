//! The completion popup (T612): the full candidate list plus a fuzzy-filtered
//! view that narrows as you type, accepting an item (its `textEdit` range and
//! `additionalTextEdits`), and the debounced auto-trigger after an identifier
//! or server trigger character. Shared by LSP completion and the two non-LSP
//! completers (Org-roam node titles, Org-contacts) in `lsp_dap.rs`. See
//! `crates/vix-lsp/spec/index.md` § Completion.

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

use crate::geo::{Geo, later};
use std::time::{Duration, Instant};

use vix_input::{KeyCode, KeyEvent};

use super::{App, apply_edits_to_text, char_to_lsp_pos, lsp_pos_to_char};
use crate::lsp_core::{CompletionItem, CompletionList, Encoding, Range};

/// How long typing must pause before an auto-triggered completion request is
/// sent, so a burst of keystrokes sends one request rather than one each.
pub(crate) const COMPLETION_DEBOUNCE: Duration = Duration::from_millis(100);

/// Whether `c` continues a word for completion purposes (letter, digit, `_`)
/// — the same set `App::word_prefix_before_cursor` uses.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The completion overlay: the full candidate list, the fuzzy-filtered view
/// of it currently shown, and the highlighted row.
pub struct CompletionPopup {
    /// Every candidate, in server order (the unfiltered list).
    pub items: Vec<CompletionItem>,
    /// The filtered, ranked view: indices into `items`, best match first.
    pub visible: Vec<usize>,
    /// Index into `visible` of the highlighted candidate.
    pub selected: usize,
    /// The server marked the list `isIncomplete`: further typing re-requests
    /// instead of only filtering.
    pub is_incomplete: bool,
    /// Char offset where the typed word began when the list arrived; the
    /// filter query is the text from here to the cursor.
    pub anchor: usize,
}

impl CompletionPopup {
    /// A popup over `items`, anchored at char offset `anchor` and filtered by
    /// `query` (the text already typed from `anchor` to the cursor).
    #[must_use]
    pub fn new(
        items: Vec<CompletionItem>,
        is_incomplete: bool,
        anchor: usize,
        query: &str,
    ) -> Self {
        let mut popup = CompletionPopup {
            items,
            visible: Vec::new(),
            selected: 0,
            is_incomplete,
            anchor,
        };
        popup.refilter(query);
        popup
    }

    /// Recompute the visible view for `query`: every item whose filter text
    /// fuzzy-matches it, best score first, ties (and an empty query) in
    /// `sortText`/label order, then server order. Resets the highlight to the
    /// top row.
    pub fn refilter(&mut self, query: &str) {
        let items = &self.items;
        let mut scored: Vec<(i32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                if query.is_empty() {
                    Some((0, i))
                } else {
                    crate::palette::fuzzy_score(it.filter_key(), query).map(|s| (s, i))
                }
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| {
                    let key = |i: usize| items.get(i).map(vix_lsp_core::CompletionItem::sort_key);
                    key(a.1).cmp(&key(b.1))
                })
                .then(a.1.cmp(&b.1))
        });
        self.visible = scored.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
    }

    /// The candidates currently shown, in display order.
    pub fn visible_items(&self) -> impl Iterator<Item = &CompletionItem> {
        self.visible.iter().filter_map(|&i| self.items.get(i))
    }

    /// The highlighted candidate, if any row is shown.
    #[must_use]
    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.visible
            .get(self.selected)
            .and_then(|&i| self.items.get(i))
    }

    /// The highlighted candidate, mutably (to fill in resolved detail).
    pub fn selected_item_mut(&mut self) -> Option<&mut CompletionItem> {
        let i = *self.visible.get(self.selected)?;
        self.items.get_mut(i)
    }
}

/// Resolve every edit of accepting `item` — inserting `insert` (its text, or
/// a snippet's text with the tabstop markers removed) — to char spans in the
/// buffer, then return them as LSP edits for [`apply_edits_to_text`] plus
/// the cursor's char offset afterwards (just past `insert`). The main edit
/// replaces the item's `textEdit` range — its end stretched to the cursor
/// when the user typed past it — or, with no range, the typed word
/// `[anchor, cursor)`. Additional edits that overlap the main edit are
/// dropped (the protocol forbids them).
fn completion_edits(
    code: &crate::editor_core::code::Code,
    enc: Encoding,
    item: &CompletionItem,
    insert: &str,
    (anchor, cursor): (usize, usize),
) -> (Vec<(Range, String)>, usize) {
    let (start, end) = match item.range {
        Some(r) => {
            let s = lsp_pos_to_char(code, r.start.line, r.start.character, enc);
            let e = lsp_pos_to_char(code, r.end.line, r.end.character, enc);
            let same_line = code.char_to_line(cursor) == code.char_to_line(s);
            (
                s,
                if same_line && cursor > e {
                    cursor
                } else {
                    e.max(s)
                },
            )
        }
        None => (anchor.min(cursor), cursor),
    };
    let to_range = |a: usize, b: usize| {
        let (sl, sc) = char_to_lsp_pos(code, a, enc);
        let (el, ec) = char_to_lsp_pos(code, b, enc);
        Range {
            start: crate::lsp_core::Position {
                line: sl,
                character: sc,
            },
            end: crate::lsp_core::Position {
                line: el,
                character: ec,
            },
        }
    };
    let mut edits = vec![(to_range(start, end), insert.to_string())];
    let mut caret = start.plus(insert.chars().count());
    for (r, text) in &item.additional_edits {
        let a = lsp_pos_to_char(code, r.start.line, r.start.character, enc);
        let b = lsp_pos_to_char(code, r.end.line, r.end.character, enc).max(a);
        if a < end && b > start {
            continue; // overlaps the main edit
        }
        if b <= start {
            // An edit before the insertion (an import) shifts the caret.
            caret = caret
                .plus(text.chars().count())
                .minus(b.minus(a).min(caret));
        }
        edits.push((*r, text.clone()));
    }
    (edits, caret)
}

impl App {
    /// The completion popup, when one is open (read-only, for tests and
    /// front ends).
    #[must_use]
    pub fn completion_popup(&self) -> Option<&CompletionPopup> {
        self.completion.as_ref()
    }

    /// Whether the active editor has extra carets. Completion and snippet
    /// expansion are single-caret features, so they stand aside then (T622).
    pub(super) fn multi_caret_active(&self) -> bool {
        self.editor
            .active_tab()
            .is_some_and(|t| t.editor.has_multi_carets())
    }

    /// The char offset where the word before the cursor starts, and that
    /// word (the filter query for a freshly opened popup).
    pub(super) fn word_anchor(&self) -> (usize, String) {
        let prefix = self.word_prefix_before_cursor();
        let cursor = self
            .editor
            .active_tab()
            .map_or(0, |t| t.editor.get_cursor());
        (cursor.minus(prefix.chars().count()), prefix)
    }

    /// Open a completion popup over `items` (a non-LSP completer's list),
    /// anchored at the word before the cursor and filtered by it.
    pub(super) fn open_completion(&mut self, items: Vec<CompletionItem>) {
        if self.multi_caret_active() {
            return;
        }
        let (anchor, query) = self.word_anchor();
        self.completion = Some(CompletionPopup::new(items, false, anchor, &query));
    }

    /// A `textDocument/completion` reply arrived: open (or, for a re-request
    /// of an incomplete list, refresh) the popup, keeping an open popup's
    /// anchor. An empty reply only matters for an open incomplete popup —
    /// nothing matches any more, so it closes.
    pub(super) fn on_completion_list(&mut self, list: CompletionList) {
        if self.multi_caret_active() {
            return;
        }
        if list.items.is_empty() {
            if self.completion.as_ref().is_some_and(|p| p.is_incomplete) {
                self.completion = None;
            }
            return;
        }
        let (word_anchor, _) = self.word_anchor();
        let anchor = self.completion.as_ref().map_or(word_anchor, |p| p.anchor);
        let Some(query) = self.completion_query(anchor) else {
            return; // the cursor already left the word
        };
        let popup = CompletionPopup::new(list.items, list.is_incomplete, anchor, &query);
        if popup.visible.is_empty() && !popup.is_incomplete {
            self.completion = None;
            return;
        }
        self.completion = Some(popup);
        self.resolve_selected_completion();
    }

    /// The text typed from `anchor` to the cursor, or `None` when the cursor
    /// is before `anchor`, on another line, or past a non-word character.
    fn completion_query(&self, anchor: usize) -> Option<String> {
        let t = self.editor.active_tab()?;
        let code = t.editor.code_ref();
        let cursor = t.editor.get_cursor();
        if cursor < anchor || anchor > code.len() {
            return None;
        }
        if code.char_to_line(cursor) != code.char_to_line(anchor) {
            return None;
        }
        let query: String = code.slice(anchor, cursor);
        query.chars().all(is_word_char).then_some(query)
    }

    /// Accept the highlighted candidate: replace its range (or the typed
    /// word) with its text and apply its additional edits, as one undo step.
    /// A snippet item (`insertTextFormat` 2, T613) inserts its body with the
    /// tabstop markers removed and starts a tabstop session over it, so Tab
    /// walks `$1`, `$2`, … then `$0`.
    ///
    /// Completion is single-caret (T622): accepting drops any extra carets
    /// first, since the edit is computed for the primary caret alone.
    pub(super) fn accept_completion(&mut self) {
        let Some(popup) = self.completion.take() else {
            return;
        };
        let Some(item) = popup.selected_item().cloned() else {
            return;
        };
        let enc = self
            .active_path()
            .map_or(Encoding::Utf16, |p| self.lsp.encoding_for(&p));
        let area = self.layout.editor;
        // Snippet variables resolve from the state before the edit (T802).
        let vars = item.is_snippet().then(|| self.snippet_variables());
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() || tab.read_only {
            return;
        }
        tab.editor.clear_carets();
        let snippet = vars
            .as_ref()
            .map(|v| crate::snippet_tool::parse_with_variables(&item.insert_text, v));
        let insert = snippet
            .as_ref()
            .map_or(item.insert_text.as_str(), |p| &p.text);
        let text = tab.editor.get_content();
        let cursor = tab.editor.get_cursor();
        let (edits, caret) = completion_edits(
            tab.editor.code_ref(),
            enc,
            &item,
            insert,
            (popup.anchor, cursor),
        );
        let new = apply_edits_to_text(&text, enc, &edits);
        if new != text {
            tab.editor.set_content(&new);
            tab.dirty = true;
            tab.preview = false;
        }
        tab.editor.set_cursor(caret.min(new.chars().count()));
        tab.editor.focus(&area);
        if let Some(parsed) = snippet {
            // The caret sits just past the inserted text, wherever additional
            // edits moved it, so the snippet's text begins here.
            let base = caret.minus(parsed.text.chars().count());
            self.start_snippet_session(base, &parsed.stops);
        }
    }

    /// Handle a key while the completion popup is open. Returns true if consumed.
    pub(super) fn completion_key(&mut self, key: KeyEvent) -> bool {
        let Some(p) = self.completion.as_mut() else {
            return false;
        };
        match key.code {
            KeyCode::Up => {
                p.selected = p.selected.minus(1);
                self.resolve_selected_completion();
                true
            }
            KeyCode::Down => {
                if p.selected.plus(1) < p.visible.len() {
                    p.selected = p.selected.plus(1);
                }
                self.resolve_selected_completion();
                true
            }
            KeyCode::Enter | KeyCode::Tab => {
                self.accept_completion();
                true
            }
            KeyCode::Esc => {
                self.completion = None;
                true
            }
            _ => {
                self.completion_typing_key(key);
                false
            }
        }
    }

    /// A key the popup doesn't consume, about to be handled normally: a word
    /// character or Backspace keeps the popup (re-filtered after the edit by
    /// [`App::completion_after_key`]); the selected item's commit character
    /// accepts it first; anything else dismisses it.
    fn completion_typing_key(&mut self, key: KeyEvent) {
        let plain = !Self::ctrl(&key) && !Self::alt(&key);
        match key.code {
            KeyCode::Char(c) if plain => {
                let commits = self
                    .completion
                    .as_ref()
                    .and_then(CompletionPopup::selected_item)
                    .is_some_and(|i| i.is_commit_char(c));
                if commits {
                    self.accept_completion();
                } else if !is_word_char(c) {
                    self.completion = None;
                }
            }
            KeyCode::Backspace if plain => {}
            _ => self.completion = None,
        }
    }

    /// After an editor key: re-filter an open popup (re-requesting an
    /// incomplete list), or — with `lsp_auto_complete` on and no popup open —
    /// schedule a debounced completion request after a word or trigger
    /// character. Any other key cancels a pending auto-request.
    pub(super) fn completion_after_key(&mut self, key: KeyEvent) {
        // Completion is single-caret (T622): with extra carets the popup
        // closes and nothing is requested.
        if self.multi_caret_active() {
            self.completion = None;
            self.completion_due = None;
            return;
        }
        if self.completion.is_some() {
            self.refresh_completion_popup();
            return;
        }
        let typed = match key.code {
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => Some(c),
            _ => None,
        };
        self.completion_due = None;
        let Some(c) = typed else {
            return;
        };
        if !self.settings.completion.lsp_auto_complete {
            return;
        }
        let Some(path) = self.active_path() else {
            return;
        };
        if !self.lsp.handles(&path) {
            return;
        }
        let trigger = self.lsp.is_completion_trigger(&path, c);
        if trigger || is_word_char(c) {
            self.completion_due = Some((
                later(Instant::now(), COMPLETION_DEBOUNCE),
                trigger.then_some(c),
            ));
        }
    }

    /// Re-filter the open popup against the text typed since its anchor,
    /// closing it once the cursor leaves the word or nothing matches a
    /// complete list; an incomplete list is re-requested instead.
    fn refresh_completion_popup(&mut self) {
        let Some(anchor) = self.completion.as_ref().map(|p| p.anchor) else {
            return;
        };
        let Some(query) = self.completion_query(anchor) else {
            self.completion = None;
            return;
        };
        let Some(popup) = self.completion.as_mut() else {
            return;
        };
        popup.refilter(&query);
        if popup.is_incomplete {
            if let Some(path) = self.active_path()
                && self.lsp.handles(&path)
            {
                // Sync first so the server sees what was just typed.
                self.lsp_sync_active();
                let (line, character) = self.cursor_lsp_position(&path);
                self.lsp
                    .request_completion_with(&path, line, character, None, true);
            }
        } else if popup.visible.is_empty() {
            self.completion = None;
        } else {
            self.resolve_selected_completion();
        }
    }

    /// Send a debounced auto-completion request once its delay has passed
    /// (called every event-loop tick from `poll_lsp`).
    pub(super) fn poll_completion_due(&mut self) {
        let Some((due, trigger)) = self.completion_due else {
            return;
        };
        if Instant::now() < due {
            return;
        }
        self.completion_due = None;
        if self.completion.is_some() {
            return;
        }
        let Some(path) = self.active_path() else {
            return;
        };
        if !self.lsp.handles(&path) {
            return;
        }
        let (line, character) = self.cursor_lsp_position(&path);
        self.lsp
            .request_completion_with(&path, line, character, trigger, false);
    }

    /// Lazily fetch fuller detail for the highlighted completion item via
    /// `completionItem/resolve`, when it has no detail yet but carries resolve
    /// data.
    pub(super) fn resolve_selected_completion(&mut self) {
        let Some(path) = self.active_path() else {
            return;
        };
        if !self.lsp.handles(&path) {
            return;
        }
        let Some(item) = self
            .completion
            .as_ref()
            .and_then(CompletionPopup::selected_item)
        else {
            return;
        };
        if item.detail.is_some() {
            return; // already has detail to show
        }
        let Some(data) = item.data.clone() else {
            return;
        };
        let label = item.label.clone();
        self.lsp
            .request_completion_resolve(&path, &label, Some(&data));
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    use crate::app::App;
    use crate::lsp_core::{CompletionItem, CompletionList, Position, Range};
    use crate::settings::Settings;

    /// An `App` editing a fresh plain-text file (no language server handles
    /// it) holding `content`, with the cursor at the end of `content`.
    fn app_with(tag: &str, content: &str) -> (App, PathBuf) {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-t612-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, content).unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&file, false);
        let t = app.editor.active_tab_mut().unwrap();
        let end = t.editor.code_ref().len_chars();
        t.editor.set_cursor(end);
        (app, dir)
    }

    fn key(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn shown(app: &App) -> Vec<String> {
        app.completion_popup()
            .map_or_default(|p| p.visible_items().map(|i| i.label.clone()).collect())
    }

    fn text(app: &App) -> String {
        app.editor.active_tab().unwrap().editor.get_content()
    }

    fn range(line: u32, start: u32, end: u32) -> Range {
        Range {
            start: Position {
                line,
                character: start,
            },
            end: Position {
                line,
                character: end,
            },
        }
    }

    #[test]
    fn typing_narrows_the_list_and_backspace_widens_it() {
        let (mut app, dir) = app_with("narrow", "");
        let items = ["apple", "apricot", "banana"]
            .into_iter()
            .map(|l| CompletionItem::new(l, l))
            .collect();
        app.on_completion_list(CompletionList::new(items, false));
        assert_eq!(shown(&app).len(), 3, "an empty query shows everything");
        key(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('p'));
        assert_eq!(shown(&app), ["apple", "apricot"], "`ap` filters out banana");
        assert_eq!(
            app.completion_popup().unwrap().items.len(),
            3,
            "full list kept"
        );
        key(&mut app, KeyCode::Char('r'));
        assert_eq!(shown(&app), ["apricot"]);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(shown(&app), ["apple", "apricot"], "Backspace re-widens");
        key(&mut app, KeyCode::Char('z'));
        assert!(
            app.completion.is_none(),
            "no match in a complete list closes it"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sort_text_orders_ties_and_filter_text_is_matched() {
        let (mut app, dir) = app_with("sort", "");
        let mut zeta = CompletionItem::new("zeta", "zeta");
        zeta.sort_text = Some("0".into());
        let mut alpha = CompletionItem::new("alpha", "alpha");
        alpha.sort_text = Some("1".into());
        let mut hidden = CompletionItem::new("shown_label", "x");
        hidden.filter_text = Some("qqq".into());
        app.on_completion_list(CompletionList::new(vec![alpha, zeta, hidden], false));
        assert_eq!(shown(&app)[..2], ["zeta", "alpha"], "sortText wins ties");
        key(&mut app, KeyCode::Char('q'));
        assert_eq!(shown(&app), ["shown_label"], "matched on filterText");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_non_word_key_closes_the_popup() {
        let (mut app, dir) = app_with("close", "ab");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        assert!(app.completion.is_some());
        key(&mut app, KeyCode::Char(' '));
        assert!(app.completion.is_none());
        assert_eq!(text(&app), "ab ", "the key is still typed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_replaces_the_range_then_applies_the_import_edit() {
        let (mut app, dir) = app_with("import", "fn main() {\n    let m = Has");
        let mut item = CompletionItem::new("HashMap", "HashMap");
        // The server's range covers `Has` (cols 12..15) as of the request.
        item.range = Some(range(1, 12, 15));
        item.additional_edits = vec![(range(0, 0, 0), "use std::collections::HashMap;\n".into())];
        app.on_completion_list(CompletionList::new(vec![item], false));
        // Typing past the range while the popup is open still replaces it all.
        key(&mut app, KeyCode::Char('h'));
        assert_eq!(shown(&app), ["HashMap"]);
        key(&mut app, KeyCode::Enter);
        assert!(app.completion.is_none());
        let want = "use std::collections::HashMap;\nfn main() {\n    let m = HashMap";
        assert_eq!(text(&app), want);
        let cursor = app.editor.active_tab().unwrap().editor.get_cursor();
        assert_eq!(
            cursor,
            want.chars().count(),
            "caret after the inserted text"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_without_a_range_replaces_the_typed_word() {
        let (mut app, dir) = app_with("word", "x = pri");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("println", "println!")],
            false,
        ));
        key(&mut app, KeyCode::Tab);
        assert_eq!(text(&app), "x = println!");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_commit_character_accepts_then_types() {
        let (mut app, dir) = app_with("commit", "pr");
        let mut item = CompletionItem::new("print", "print");
        item.commit_chars = vec!["(".into()];
        app.on_completion_list(CompletionList::new(vec![item], false));
        key(&mut app, KeyCode::Char('('));
        assert!(app.completion.is_none());
        assert!(text(&app).starts_with("print("), "got {:?}", text(&app));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_incomplete_list_stays_open_until_an_empty_reply() {
        let (mut app, dir) = app_with("incomplete", "");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            true,
        ));
        key(&mut app, KeyCode::Char('z'));
        let popup = app
            .completion_popup()
            .expect("kept open awaiting a re-request");
        assert_eq!(popup.visible.len(), 0);
        // The re-request's reply replaces the full list and is re-filtered.
        app.on_completion_list(CompletionList::new(
            vec![
                CompletionItem::new("zed", "zed"),
                CompletionItem::new("abc", "abc"),
            ],
            true,
        ));
        assert_eq!(shown(&app), ["zed"]);
        assert_eq!(app.completion_popup().unwrap().anchor, 0, "anchor kept");
        app.on_completion_list(CompletionList::new(Vec::new(), true));
        assert!(app.completion.is_none(), "an empty reply closes it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The selected span `(start, end)`, or `(cursor, cursor)` with none.
    fn sel(app: &mut App) -> (usize, usize) {
        let ed = &mut app.editor.active_tab_mut().unwrap().editor;
        match ed.get_selection() {
            Some(s) if !s.is_empty() => s.sorted(),
            _ => (ed.get_cursor(), ed.get_cursor()),
        }
    }

    fn snippet(label: &str, body: &str) -> CompletionItem {
        let mut item = CompletionItem::new(label, body);
        item.insert_text_format = Some(2);
        item
    }

    #[test]
    fn a_snippet_item_starts_a_tabstop_session() {
        let (mut app, dir) = app_with("snippet", "x = fo");
        app.on_completion_list(CompletionList::new(
            vec![snippet("foo", "foo(${1:a}, ${2:b})$0")],
            false,
        ));
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "x = foo(a, b)");
        assert_eq!(sel(&mut app), (8, 9), "$1's placeholder is selected");
        key(&mut app, KeyCode::Char('z'));
        key(&mut app, KeyCode::Char('z'));
        key(&mut app, KeyCode::Tab);
        assert_eq!(text(&app), "x = foo(zz, b)");
        assert_eq!(
            sel(&mut app),
            (12, 13),
            "Tab moves to $2, shifted by the edit"
        );
        key(&mut app, KeyCode::Tab);
        assert_eq!(sel(&mut app), (14, 14), "then to $0");
        key(&mut app, KeyCode::Tab);
        assert!(!app.snippet_active(), "Tab past $0 ends the session");
        assert_eq!(text(&app), "x = foo(zz, b)", "and inserts nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_snippet_item_resolves_variables() {
        let (mut app, dir) = app_with("snippet-vars", "fo");
        app.on_completion_list(CompletionList::new(
            vec![snippet("foo", "foo($TM_LINE_NUMBER, ${NOPE:${1:d}})$0")],
            false,
        ));
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "foo(1, d)");
        assert_eq!(sel(&mut app), (7, 8), "the default's $1 is a stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plain_text_item_is_inserted_verbatim() {
        let (mut app, dir) = app_with("plain", "co");
        let mut item = CompletionItem::new("cost", "cost${1:x}$0");
        item.insert_text_format = Some(1);
        app.on_completion_list(CompletionList::new(vec![item], false));
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "cost${1:x}$0", "format 1 is not a snippet");
        assert!(!app.snippet_active());
        assert_eq!(sel(&mut app), (12, 12));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nested_placeholders_are_visited_unless_typed_over() {
        let (mut app, dir) = app_with("nested", "");
        let body = "f(${1:x, ${2:y}})$0";
        app.on_completion_list(CompletionList::new(vec![snippet("f", body)], false));
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "f(x, y)");
        assert_eq!(sel(&mut app), (2, 6), "$1 spans its nested $2");
        key(&mut app, KeyCode::Tab);
        assert_eq!(
            sel(&mut app),
            (5, 6),
            "kept $1, so Tab reaches the nested $2"
        );
        key(&mut app, KeyCode::Tab);
        assert_eq!(sel(&mut app), (7, 7));

        // Typing over $1 removes the nested $2 with it: Tab goes to $0.
        app.on_completion_list(CompletionList::new(vec![snippet("f", body)], false));
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "f(x, y)f(x, y)");
        key(&mut app, KeyCode::Char('q'));
        key(&mut app, KeyCode::Tab);
        assert_eq!(text(&app), "f(x, y)f(q)");
        assert_eq!(sel(&mut app), (11, 11), "straight to $0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_snippet_with_a_range_and_an_import_edit() {
        let (mut app, dir) = app_with("snippet-range", "fn main() {\n    let m = Has");
        let mut item = snippet("HashMap::new", "HashMap::with_capacity(${1:n})$0");
        item.range = Some(range(1, 12, 15));
        item.additional_edits = vec![(range(0, 0, 0), "use std::collections::HashMap;\n".into())];
        app.on_completion_list(CompletionList::new(vec![item], false));
        key(&mut app, KeyCode::Enter);
        let want =
            "use std::collections::HashMap;\nfn main() {\n    let m = HashMap::with_capacity(n)";
        assert_eq!(text(&app), want);
        let n = want.chars().count() - 2;
        assert_eq!(sel(&mut app), (n, n + 1), "$1 lands after the import shift");
        key(&mut app, KeyCode::Tab);
        assert_eq!(sel(&mut app), (n + 2, n + 2), "then $0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_auto_request_without_a_server() {
        let (mut app, dir) = app_with("noserver", "");
        key(&mut app, KeyCode::Char('a'));
        assert!(app.completion_due.is_none(), "no server handles .txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn arrows_move_the_highlight_within_the_visible_rows_and_escape_closes() {
        let (mut app, dir) = app_with("arrows", "");
        let items = vec![
            CompletionItem::new("alpha", "alpha"),
            CompletionItem::new("beta", "beta"),
            CompletionItem::new("gamma", "gamma"),
        ];
        app.on_completion_list(CompletionList::new(items, false));
        let selected = |app: &App| app.completion_popup().unwrap().selected;
        assert_eq!(selected(&app), 0);
        key(&mut app, KeyCode::Up);
        assert_eq!(selected(&app), 0, "Up stops at the first row");
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Down);
        assert_eq!(selected(&app), 2, "Down stops at the last row");
        assert_eq!(
            app.completion_popup()
                .unwrap()
                .selected_item()
                .map(|i| i.label.as_str()),
            Some("gamma")
        );
        let detail = "now resolved".to_string();
        app.completion
            .as_mut()
            .unwrap()
            .selected_item_mut()
            .unwrap()
            .detail = Some(detail.clone());
        assert_eq!(
            app.completion_popup()
                .unwrap()
                .selected_item()
                .unwrap()
                .detail,
            Some(detail)
        );
        key(&mut app, KeyCode::Enter);
        assert_eq!(text(&app), "gamma");
        assert!(app.completion_popup().is_none());
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("delta", "delta")],
            false,
        ));
        key(&mut app, KeyCode::Esc);
        assert!(app.completion_popup().is_none());
        assert_eq!(text(&app), "gamma", "Esc inserts nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_reply_only_closes_an_incomplete_popup_and_a_complete_one_stays() {
        let (mut app, dir) = app_with("empty", "");
        app.on_completion_list(CompletionList::new(vec![], false));
        assert!(app.completion_popup().is_none(), "nothing to show");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("one", "one")],
            false,
        ));
        app.on_completion_list(CompletionList::new(vec![], false));
        assert!(
            app.completion_popup().is_some(),
            "an empty reply leaves a complete popup alone"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reply_that_matches_nothing_typed_does_not_open() {
        let (mut app, dir) = app_with("nomatch", "zzz");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("apple", "apple")],
            false,
        ));
        assert!(
            app.completion_popup().is_none(),
            "no row survives the filter"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reply_after_the_cursor_left_the_word_is_ignored() {
        let (mut app, dir) = app_with("left", "foo bar");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("foo", "foo")],
            false,
        ));
        // Anchor is at "bar"; move the popup's anchor past the cursor's line.
        app.completion = None;
        app.completion = Some(crate::app::completion::CompletionPopup::new(
            vec![CompletionItem::new("bar", "bar")],
            false,
            0,
            "",
        ));
        // The typed text between the anchor and cursor holds a space, so the
        // stale popup is not refreshed by a late reply.
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("qux", "qux")],
            false,
        ));
        let labels = shown(&app);
        assert_eq!(
            labels,
            vec!["bar".to_string()],
            "the old popup is untouched"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typing_a_non_word_key_with_ctrl_dismisses_and_backspace_keeps_the_popup() {
        let (mut app, dir) = app_with("ctrl", "ab");
        let items = vec![CompletionItem::new("abc", "abc")];
        app.on_completion_list(CompletionList::new(items.clone(), false));
        key(&mut app, KeyCode::Backspace);
        assert!(app.completion_popup().is_some(), "Backspace keeps it");
        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert!(app.completion_popup().is_none(), "a chord dismisses it");
        app.on_completion_list(CompletionList::new(items, false));
        key(&mut app, KeyCode::Left);
        assert!(app.completion_popup().is_none(), "so does a cursor key");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepting_into_a_read_only_tab_changes_nothing() {
        let (mut app, dir) = app_with("ro", "ab");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        app.editor.active_tab_mut().unwrap().read_only = true;
        app.accept_completion();
        assert_eq!(text(&app), "ab");
        assert!(app.completion_popup().is_none(), "the popup is consumed");
        app.accept_completion(); // no popup: nothing
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extra_carets_make_completion_stand_aside() {
        let (mut app, dir) = app_with("carets", "ab\nab");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        assert!(app.completion_popup().is_some());
        app.editor.active_tab_mut().unwrap().editor.add_caret_at(1);
        assert!(app.multi_caret_active());
        // A key now closes the popup and schedules nothing.
        app.completion_after_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert!(app.completion_popup().is_none());
        assert!(app.completion_due.is_none());
        // Neither a reply nor a plain list opens one while carets are split.
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        assert!(app.completion_popup().is_none());
        app.open_completion(vec![CompletionItem::new("abc", "abc")]);
        assert!(app.completion_popup().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plain_list_opens_anchored_at_the_word_before_the_cursor() {
        let (mut app, dir) = app_with("anchor", "let fo");
        app.open_completion(vec![
            CompletionItem::new("foo", "foo"),
            CompletionItem::new("bar", "bar"),
        ]);
        let popup = app.completion_popup().unwrap();
        assert_eq!(popup.anchor, 4);
        assert_eq!(
            shown(&app),
            vec!["foo".to_string()],
            "filtered by the typed word"
        );
        assert_eq!(app.word_anchor(), (4, "fo".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_due_request_is_dropped_without_a_server_and_a_future_one_waits() {
        let (mut app, dir) = app_with("due", "a");
        app.poll_completion_due(); // nothing scheduled
        app.completion_due = Some((
            std::time::Instant::now() + std::time::Duration::from_secs(60),
            None,
        ));
        app.poll_completion_due();
        assert!(app.completion_due.is_some(), "not due yet");
        app.completion_due = Some((std::time::Instant::now(), Some('.')));
        app.poll_completion_due();
        assert!(app.completion_due.is_none(), "taken once it is due");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("a1", "a1")],
            false,
        ));
        app.completion_due = Some((std::time::Instant::now(), None));
        app.poll_completion_due();
        assert!(app.completion_due.is_none());
        assert!(app.completion_popup().is_some(), "an open popup is kept");
        app.resolve_selected_completion(); // no server: nothing
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_import_edit_that_replaces_text_shifts_the_caret_and_an_overlapping_one_is_dropped() {
        let (mut app, dir) = app_with("edits", "use X;\nfoo");
        let mut item = CompletionItem::new("foobar", "foobar");
        // Replace `X` (line 0, cols 4..5) by `YY`: one char longer.
        // The second edit overlaps the main edit (line 1, cols 0..2).
        item.additional_edits = vec![
            (range(0, 4, 5), "YY".into()),
            (range(1, 0, 2), "NOPE".into()),
        ];
        app.on_completion_list(CompletionList::new(vec![item], false));
        key(&mut app, KeyCode::Enter);
        let want = "use YY;\nfoobar";
        assert_eq!(text(&app), want);
        assert_eq!(
            app.editor.active_tab().unwrap().editor.get_cursor(),
            want.chars().count(),
            "the caret follows the text it was after"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepting_with_nothing_open_or_nothing_selectable_is_inert() {
        let (mut app, dir) = app_with("inert", "fo");
        app.accept_completion();
        assert!(app.completion.is_none());
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("foo", "foo")],
            false,
        ));
        assert!(app.completion.is_some());
        app.completion.as_mut().unwrap().visible.clear();
        app.accept_completion();
        assert!(app.completion.is_none(), "the popup is consumed");
        assert_eq!(text(&app), "fo", "nothing was inserted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_popup_closes_when_the_cursor_leaves_the_anchor_word() {
        // Backspacing past the anchor.
        let (mut app, dir) = app_with("past-anchor", "ab ");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        let anchor = app.completion_popup().unwrap().anchor;
        assert_eq!(anchor, 3);
        key(&mut app, KeyCode::Backspace);
        assert!(
            app.completion.is_none(),
            "the cursor went before the anchor"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // The anchor is on another line than the cursor.
        let (mut app, dir) = app_with("other-line", "ab\ncd");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("cde", "cde")],
            false,
        ));
        app.completion.as_mut().unwrap().anchor = 0;
        key(&mut app, KeyCode::Char('e'));
        assert!(app.completion.is_none());
        let _ = std::fs::remove_dir_all(&dir);

        // The anchor is past the end of the buffer.
        let (mut app, dir) = app_with("beyond", "ab");
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        app.completion.as_mut().unwrap().anchor = 99;
        key(&mut app, KeyCode::Char('c'));
        assert!(app.completion.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn k4_completion_edge_branches() {
        let (mut app, dir) = app_with("k4-comp", "abc");

        // refresh_completion_popup when completion is None
        app.refresh_completion_popup();

        // completion_key(Up) when completion is None
        assert!(!app.completion_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));

        // completion_after_key when lsp_auto_complete is false
        app.settings.completion.lsp_auto_complete = false;
        app.completion_after_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));

        // accept_completion with an item that produces identical text (new == text branch)
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc", "abc")],
            false,
        ));
        app.accept_completion();

        // accept_completion with no active tab (prefix matches "abc" so popup stays open)
        app.on_completion_list(CompletionList::new(
            vec![CompletionItem::new("abc_xyz", "abc_xyz")],
            false,
        ));
        assert!(app.completion.is_some());
        app.editor.tabs.clear();
        app.accept_completion();

        // poll_completion_due when due has passed and there is no active path
        app.completion_due = Some((std::time::Instant::now(), None));
        app.poll_completion_due();

        let _ = std::fs::remove_dir_all(&dir);
    }
}

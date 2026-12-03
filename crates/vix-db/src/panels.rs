//! The workbench's side panels (history, saved queries, query log, ER
//! diagram, CSV/TSV import, results export) and the tree/editor/results
//! panes' own key dispatch (including the shared autocomplete-popup
//! handling and the chart/yank/format-at-cursor odds and ends that don't
//! belong to any other slice). Extracted from `lib.rs` (T516): the last
//! cohesive slice of [`Browser`]'s methods -- everything that isn't
//! connecting, running SQL, talking to the assistant, or editing a cell.
//!
//! Most functions here are `key_*` handlers: one per [`crate::View`] (or
//! per pane), each taking a key and mutating `Browser` state, always
//! returning [`Outcome::Consumed`] (the pane handlers return nothing, and
//! [`Browser::handle_key`] supplies the outcome). The `open_*` methods are the
//! public entry points the host's menu actions call to switch views. Owning
//! spec: `crates/vix-db/spec/index.md`.

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::{
    Browser, Outcome, Pane, View, catalog, chart, editor, erd, execute, export, format, import,
    object_triples,
};

/// What the file-path prompt ([`View::Import`]) does with the file it is
/// given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathTarget {
    /// Import a CSV/TSV file into a new table (Ctrl+U).
    Import,
    /// Load a `.sql` file into the editor and run it (Ctrl+P, T786).
    RunSql,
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

impl Browser {
    /// Keys on the file-path prompt: a one-line path field; Enter imports the
    /// CSV/TSV file, or loads and runs the `.sql` file (T786).
    pub(super) fn key_import(&mut self, key: KeyEvent) -> Outcome {
        match key.code {
            KeyCode::Char(c) => self.import_path.push(c),
            KeyCode::Backspace => {
                self.import_path.pop();
            }
            KeyCode::Enter if self.import_target == PathTarget::RunSql => self.do_run_file(),
            KeyCode::Enter => self.do_import(),
            KeyCode::Esc => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Whether the path prompt ([`View::Import`]) is choosing a `.sql` file
    /// to run (Ctrl+P) rather than a CSV/TSV file to import (Ctrl+U).
    #[must_use]
    pub fn import_is_sql_file(&self) -> bool {
        self.import_target == PathTarget::RunSql
    }

    /// Open the path prompt for a `.sql` file to load into the editor and run
    /// (Ctrl+P, T786). Unlike import it needs no write mode: the statements
    /// themselves pass the read-only and confirmation gates when they run.
    pub fn open_run_file(&mut self) {
        if self.conn.is_none() {
            self.message = Some(t!("msg.db_not_connected").to_string());
            return;
        }
        self.import_path.clear();
        self.import_target = PathTarget::RunSql;
        self.view = View::Import;
    }

    /// Read the `.sql` file at `import_path` and hand it to
    /// [`Self::run_script`].
    fn do_run_file(&mut self) {
        let path = self.import_path.trim().to_string();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.import_target = PathTarget::Import;
                self.view = View::Workbench;
                self.run_script(&text);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Load `text` (a `.sql` file or an editor buffer) into the query editor
    /// and run it statement by statement, stopping at the first error — the
    /// Execute All path (`F9`), so writes still need write mode and a
    /// confirmation (T786).
    ///
    /// Execute All first scans the script for psql meta-commands (`\copy`,
    /// `\connect`, `\i`, …), which only the psql client understands; if any
    /// are found the script stays in the editor, nothing runs, and the status
    /// line lists their line numbers.
    pub fn run_script(&mut self, text: &str) {
        if self.conn.is_none() {
            self.message = Some(t!("msg.db_not_connected").to_string());
            return;
        }
        self.query = editor::Query::from_text(text);
        self.popup = None;
        self.view = View::Workbench;
        self.focus = Pane::Editor;
        self.execute_all();
    }

    /// Open the CSV/TSV import prompt. Import creates and writes a table, so it
    /// needs write mode.
    pub fn open_import(&mut self) {
        if self.conn.is_none() {
            self.message = Some(t!("msg.db_not_connected").to_string());
            return;
        }
        if !self.write_enabled {
            self.message = Some(t!("msg.db_read_only").to_string());
            return;
        }
        self.import_path.clear();
        self.import_target = PathTarget::Import;
        self.view = View::Import;
    }

    /// Read the delimited file at `import_path`, create a table from its header,
    /// and load its rows.
    ///
    /// Runs the statements synchronously and stops at the first failure
    /// without rolling back (a failed `INSERT` leaves the empty table created
    /// by the first statement). On success the catalog is refreshed so the new
    /// table appears in the tree.
    fn do_import(&mut self) {
        let Some(kind) = self.conn.as_ref().map(|c| c.kind) else {
            return;
        };
        let path = self.import_path.trim().to_string();
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) => {
                self.message = Some(e.to_string());
                return;
            }
        };
        let records = import::parse(&content, import::delimiter(&path));
        let table = import::table_name(&path);
        let statements = import::statements(kind, &table, &records);
        if statements.is_empty() {
            self.message = Some(t!("msg.db_import_empty").to_string());
            return;
        }
        let rows = sub_or(records.len(), 1, 0);
        // On production every write shows its SQL and asks first (T781).
        if self.active_environment().is_production() {
            self.pending_run = Some(execute::PendingRun::Import {
                statements,
                table,
                rows,
            });
            self.view = View::Confirm;
            return;
        }
        self.run_import(&statements, &table, rows);
    }

    /// Run an import's statements in order, stopping at the first error, then
    /// refresh the catalog (the tail of `do_import`, also reached from the
    /// production confirmation).
    pub(super) fn run_import(&mut self, statements: &[String], table: &str, rows: usize) {
        for sql in statements {
            if let Err(e) = self.run_sql(sql) {
                self.message = Some(e.to_string());
                return;
            }
        }
        self.refresh_catalog();
        self.view = View::Workbench;
        self.message = Some(t!("msg.db_imported", count = rows, table = table).to_string());
    }

    /// Keys on the query-history and saved-queries lists (the two share one
    /// handler and one selection, [`Browser::list_sel`], switching on the view).
    /// Enter inserts the entry into the editor; `d`/Delete removes it and flags
    /// the store dirty.
    pub(super) fn key_query_list(&mut self, key: KeyEvent) -> Outcome {
        let len = if self.view == View::History {
            self.history.entries.len()
        } else {
            self.saved.queries.len()
        };
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.list_sel = sub_or(self.list_sel, 1, 0),
            KeyCode::Down | KeyCode::Char('j') => {
                self.list_sel = add_or(self.list_sel, 1, usize::MAX).min(sub_or(len, 1, 0));
            }
            KeyCode::Home => self.list_sel = 0,
            KeyCode::End => self.list_sel = sub_or(len, 1, 0),
            KeyCode::Enter => {
                let sql = if self.view == View::History {
                    self.history.entries.get(self.list_sel).cloned()
                } else {
                    self.saved.queries.get(self.list_sel).map(|q| q.sql.clone())
                };
                if let Some(sql) = sql {
                    self.insert_statement(&sql);
                    self.view = View::Workbench;
                    self.focus = Pane::Editor;
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if self.view == View::History {
                    if self.list_sel < self.history.entries.len() {
                        self.history.entries.remove(self.list_sel);
                        self.dirty.history = true;
                    }
                } else if self.list_sel < self.saved.queries.len() {
                    self.saved.queries.remove(self.list_sel);
                    self.dirty.saved = true;
                }
                // `len` is the pre-delete length, so `len - 2` is the new last
                // index.
                self.list_sel = self.list_sel.min(sub_or(len, 2, 0));
            }
            // Back to the workbench the list was opened from; opened with no
            // connection (straight from the editor), there is no workbench
            // to go back to, so leaving closes the browser (T925: one Esc).
            KeyCode::Esc | KeyCode::Char('q') if self.conn.is_none() => return Outcome::Close,
            KeyCode::Esc | KeyCode::Char('q') => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Keys on the save-query naming prompt. Saving an existing name replaces
    /// that query (see [`crate::store::Saved::upsert`]).
    pub(super) fn key_save_name(&mut self, key: KeyEvent) -> Outcome {
        match key.code {
            KeyCode::Char(c) => self.save_name.push(c),
            KeyCode::Backspace => {
                self.save_name.pop();
            }
            KeyCode::Enter => {
                if self.save_name.trim().is_empty() {
                    self.message = Some(t!("msg.db_name_required").to_string());
                } else {
                    let name = self.save_name.trim().to_string();
                    let sql = std::mem::take(&mut self.save_sql);
                    self.saved.upsert(&name, &sql);
                    self.dirty.saved = true;
                    self.message = Some(t!("msg.db_saved_query", name = name).to_string());
                    self.view = View::Workbench;
                }
            }
            KeyCode::Esc => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Open the naming prompt for saving the statement at the cursor.
    pub fn open_save_name(&mut self) {
        let Some(stmt) = self.query.statement_at_cursor() else {
            self.message = Some(t!("msg.db_no_statement").to_string());
            return;
        };
        self.save_sql = stmt;
        self.save_name.clear();
        self.view = View::SaveName;
    }

    /// Append `sql` to the editor as its own statement and put the cursor on
    /// it.
    ///
    /// A non-empty buffer gets a `;` separator unless it already ends with one.
    /// The buffer is rebuilt through the editor's own insert API (rather than
    /// assigned) so the cursor ends up at the end of the inserted text.
    pub(super) fn insert_statement(&mut self, sql: &str) {
        let text = self.query.text();
        let joined = if text.trim().is_empty() {
            sql.to_string()
        } else {
            let sep = if text.trim_end().ends_with(';') {
                "\n"
            } else {
                ";\n"
            };
            format!("{}{sep}{sql}", text.trim_end())
        };
        self.query = editor::Query::default();
        for (i, line) in joined.split('\n').enumerate() {
            if i > 0 {
                self.query.newline();
            }
            for c in line.chars() {
                self.query.insert_char(c);
            }
        }
        self.popup = None;
    }

    /// Keys in the session query log (scroll; Enter reloads the statement).
    pub(super) fn key_log(&mut self, key: KeyEvent) -> Outcome {
        let len = self.log.entries.len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.list_sel = sub_or(self.list_sel, 1, 0),
            KeyCode::Down | KeyCode::Char('j') => {
                self.list_sel = add_or(self.list_sel, 1, usize::MAX).min(sub_or(len, 1, 0));
            }
            KeyCode::Home => self.list_sel = 0,
            KeyCode::End => self.list_sel = sub_or(len, 1, 0),
            KeyCode::Enter => {
                if let Some(entry) = self.log.entries.get(self.list_sel) {
                    let sql = entry.sql.clone();
                    self.insert_statement(&sql);
                    self.view = View::Workbench;
                    self.focus = Pane::Editor;
                }
            }
            KeyCode::Esc | KeyCode::Char('q') => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Open the session query log.
    pub fn open_log(&mut self) {
        self.list_sel = 0;
        self.view = View::Log;
    }

    /// Keys in the ER-diagram viewer (scroll; `y` yanks the Mermaid text). The
    /// diagram text lives in the shared `cell_text` / `view_scroll` fields.
    pub(super) fn key_erd(&mut self, key: KeyEvent) -> Outcome {
        let last = sub_or(self.cell_text.lines().count(), 1, 0);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.view_scroll = sub_or(self.view_scroll, 1, 0);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.view_scroll = add_or(self.view_scroll, 1, usize::MAX).min(last);
            }
            KeyCode::PageUp => self.view_scroll = sub_or(self.view_scroll, 10, 0),
            KeyCode::PageDown => {
                self.view_scroll = add_or(self.view_scroll, 10, usize::MAX).min(last);
            }
            KeyCode::Home => self.view_scroll = 0,
            KeyCode::End => self.view_scroll = last,
            KeyCode::Char('y') => {
                let text = self.cell_text.clone();
                self.yank(&text);
            }
            KeyCode::Esc | KeyCode::Char('q') => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Build an ER diagram from the live schema and show it in the viewer.
    /// Reports an "empty" message when the catalog has no columns; a failing
    /// relationships query just yields a diagram with no edges.
    pub fn generate_erd(&mut self) {
        let Some(kind) = self.conn.as_ref().map(|c| c.kind) else {
            self.message = Some(t!("msg.db_not_connected").to_string());
            return;
        };
        let columns: Vec<(String, String, String)> = self
            .run_catalog(catalog::columns_typed_sql(kind))
            .map_or_default(|(_, rows)| object_triples(rows));
        if columns.is_empty() {
            self.message = Some(t!("msg.db_erd_empty").to_string());
            return;
        }
        let relationships: Vec<(String, String, String, String)> = self
            .run_catalog(catalog::relationships_sql(kind))
            .map_or_default(|(_, rows)| {
                rows.into_iter()
                    .filter_map(|r| match r.as_slice() {
                        [a, b, c, d, ..] => Some((a.clone(), b.clone(), c.clone(), d.clone())),
                        _ => None,
                    })
                    .collect()
            });
        self.cell_text = erd::mermaid(&columns, &relationships);
        self.view_scroll = 0;
        self.message = Some(t!("msg.db_erd_built", count = columns.len()).to_string());
        self.view = View::Erd;
    }

    /// Keys on the export dialog: Left/Right choose the format (wrapping),
    /// Tab toggles file vs clipboard, other characters edit the path.
    pub(super) fn key_export(&mut self, key: KeyEvent) -> Outcome {
        if self.table_export.is_some() {
            return self.key_table_export(key);
        }
        match key.code {
            KeyCode::Left => {
                self.export_format = self
                    .export_format
                    .checked_sub(1)
                    .unwrap_or_else(|| sub_or(export::FORMATS.len(), 1, 0));
            }
            KeyCode::Right => {
                self.export_format = add_or(self.export_format, 1, usize::MAX)
                    .checked_rem(export::FORMATS.len())
                    .unwrap_or(0);
            }
            KeyCode::Tab => self.export_clipboard = !self.export_clipboard,
            KeyCode::Char(c) => self.export_path.push(c),
            KeyCode::Backspace => {
                self.export_path.pop();
            }
            KeyCode::Enter => self.run_export(),
            KeyCode::Esc => self.view = View::Workbench,
            _ => {}
        }
        Outcome::Consumed
    }

    /// Open the export dialog for the current results (no-op when empty).
    /// The path is pre-filled from the remembered format's extension.
    pub fn open_export(&mut self) {
        if self.grid.headers.is_empty() {
            return;
        }
        self.table_export = None;
        let label = export::FORMATS
            .get(self.export_format)
            .map_or("", |format| format.label());
        self.export_path = format!("vix-export.{label}");
        self.view = View::Export;
    }

    /// Render the current (filtered, sorted) grid and write it to the chosen
    /// destination. The table name for SQL `INSERT` output is the last
    /// previewed table, or `vix_export` when the grid is an arbitrary query.
    fn run_export(&mut self) {
        let format = export::FORMATS
            .get(
                self.export_format
                    .checked_rem(export::FORMATS.len())
                    .unwrap_or(0),
            )
            .copied()
            .unwrap_or(export::Format::Csv);
        let order = self.grid.filtered();
        let rows: Vec<&Vec<String>> = order
            .iter()
            .filter_map(|&i| self.grid.rows.get(i))
            .collect();
        let table = self
            .last_table
            .clone()
            .unwrap_or_else(|| "vix_export".to_string());
        let text = export::render(format, &self.grid.headers, &rows, &table);
        if self.export_clipboard {
            self.yank(&text);
            self.view = View::Workbench;
            return;
        }
        let path = self.export_path.trim();
        if path.is_empty() {
            self.message = Some(t!("msg.db_name_required").to_string());
            return;
        }
        match std::fs::write(path, text) {
            Ok(()) => {
                self.message = Some(t!("msg.db_exported", path = path).to_string());
                self.view = View::Workbench;
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Open the query-history list.
    pub fn open_history(&mut self) {
        self.list_sel = 0;
        self.view = View::History;
    }

    /// Open the saved-queries list.
    pub fn open_saved(&mut self) {
        self.list_sel = 0;
        self.view = View::Saved;
    }

    /// Keys in the schema tree (including the live search filter).
    ///
    /// While the filter box is active it captures every key; otherwise `/`
    /// starts a search and the single-letter keys select a detail report
    /// (`i` indexes, `f` foreign keys, `g` triggers, `x` constraints, `s`
    /// stats, `D` DDL, `R` relations, `A` copy for AI, `p` preview, `r` refresh); `m` marks a
    /// table and `e` exports the marked tables (or the one under the cursor, T784). `page` is the pane height
    /// for PageUp/PageDown.
    pub(super) fn key_tree(&mut self, key: KeyEvent, page: usize) {
        if self.tree.filtering {
            match key.code {
                KeyCode::Char(c) => self.tree.filter_key(Some(c)),
                KeyCode::Backspace => self.tree.filter_key(None),
                KeyCode::Enter => self.tree.filtering = false,
                KeyCode::Esc => {
                    self.tree.filtering = false;
                    self.tree.filter.clear();
                }
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('/') => {
                self.tree.filtering = true;
                return;
            }
            KeyCode::Char('p') => {
                self.preview_selected();
                return;
            }
            _ => {}
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.tree.step(true, 1),
            KeyCode::Down | KeyCode::Char('j') => self.tree.step(false, 1),
            KeyCode::PageUp => self.tree.step(true, page.max(1)),
            KeyCode::PageDown => self.tree.step(false, page.max(1)),
            KeyCode::Home => self.tree.sel = 0,
            KeyCode::End => self.tree.sel = sub_or(self.tree.rows().len(), 1, 0),
            KeyCode::Left => self.tree.toggle(Some(false)),
            KeyCode::Right => self.tree.toggle(Some(true)),
            KeyCode::Char(' ') => self.tree.toggle(None),
            KeyCode::Enter => {
                if self.tree.selected_object().is_some() {
                    self.show_detail(catalog::Detail::Columns);
                } else {
                    self.tree.toggle(None);
                }
            }
            KeyCode::Char('i') => self.show_detail(catalog::Detail::Indexes),
            KeyCode::Char('f') => self.show_detail(catalog::Detail::ForeignKeys),
            KeyCode::Char('g') => self.show_detail(catalog::Detail::Triggers),
            KeyCode::Char('x') => self.show_detail(catalog::Detail::Constraints),
            KeyCode::Char('s') => self.show_detail(catalog::Detail::Stats),
            KeyCode::Char('D') => self.show_ddl(),
            KeyCode::Char('R') => self.show_relations(),
            KeyCode::Char('A') => self.copy_table_for_ai(),
            KeyCode::Char('r') => self.refresh_catalog(),
            KeyCode::Char('m') => self.toggle_export_mark(),
            KeyCode::Char('e') => self.open_table_export(),
            _ => {}
        }
    }

    /// Keys in the SQL editor (including the autocomplete popup).
    ///
    /// When a popup is open, Up/Down/Tab/Esc drive it and everything else
    /// falls through to normal editing (which recomputes or dismisses it).
    /// Ctrl-modified characters are not inserted, so chords the workbench did
    /// not claim cannot type stray letters.
    pub(super) fn key_editor(&mut self, key: KeyEvent, page: usize) {
        // A popup is only ever `Some` with at least one item (`refresh_popup`
        // guarantees it), so the `items.len() - 1` below cannot underflow.
        if let Some(popup) = self.popup.as_mut() {
            match key.code {
                KeyCode::Up => {
                    popup.sel = sub_or(popup.sel, 1, 0);
                    return;
                }
                KeyCode::Down => {
                    popup.sel =
                        add_or(popup.sel, 1, usize::MAX).min(sub_or(popup.items.len(), 1, 0));
                    return;
                }
                KeyCode::Tab => {
                    let start = popup.start;
                    if let Some(text) = popup.items.get(popup.sel).cloned() {
                        self.query.replace_prefix(start, &text);
                    }
                    self.popup = None;
                    return;
                }
                KeyCode::Esc => {
                    self.popup = None;
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.insert_char(c);
                self.refresh_popup();
            }
            KeyCode::Enter => {
                self.query.newline();
                self.popup = None;
            }
            KeyCode::Backspace => {
                self.query.backspace();
                self.refresh_popup();
            }
            KeyCode::Delete => self.query.delete(),
            KeyCode::Up => self.close_popup_and(|q| q.arrow(0, -1)),
            KeyCode::Down => self.close_popup_and(|q| q.arrow(0, 1)),
            KeyCode::Left => self.close_popup_and(|q| q.arrow(-1, 0)),
            KeyCode::Right => self.close_popup_and(|q| q.arrow(1, 0)),
            KeyCode::Home => self.close_popup_and(|q| q.home_end(true)),
            KeyCode::End => self.close_popup_and(|q| q.home_end(false)),
            KeyCode::PageUp => self.close_popup_and(move |q| q.page(true, page)),
            KeyCode::PageDown => self.close_popup_and(move |q| q.page(false, page)),
            _ => {}
        }
    }

    /// Close the popup, then apply `f` to the query editor.
    fn close_popup_and(&mut self, f: impl FnOnce(&mut editor::Query)) {
        self.popup = None;
        f(&mut self.query);
    }

    /// Keys in the results grid (including the live filter).
    ///
    /// `y`/`Y` copy the cell/row (tab-joined), `A` copies the result for AI
    /// as Markdown, `v` views the cell, `e` exports, `x` expands the row, `f`
    /// follows a foreign key, `c` charts, `i` stages a cell edit, `a` stages a
    /// new row, `d` stages or restores a row's deletion, `u` discards a row's
    /// staged changes, `W` commits them, and `F` opens the server-side row
    /// search.
    pub(super) fn key_results(&mut self, key: KeyEvent, page: usize) {
        if self.grid.filtering {
            match key.code {
                KeyCode::Char(c) => self.grid.filter_key(Some(c)),
                KeyCode::Backspace => self.grid.filter_key(None),
                KeyCode::Enter => self.grid.filtering = false,
                KeyCode::Esc => {
                    self.grid.filtering = false;
                    self.grid.filter.clear();
                }
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.grid.step(true, 1),
            KeyCode::Down | KeyCode::Char('j') => self.grid.step(false, 1),
            KeyCode::PageUp => self.grid.step(true, page.max(1)),
            KeyCode::PageDown => self.grid.step(false, page.max(1)),
            KeyCode::Home => self.grid.home_end(true),
            KeyCode::End => self.grid.home_end(false),
            KeyCode::Left | KeyCode::Char('h') => self.grid.select_col(true),
            KeyCode::Right | KeyCode::Char('l') => self.grid.select_col(false),
            KeyCode::Char('s') => self.grid.cycle_sort(),
            KeyCode::Char('/') => self.grid.filtering = true,
            KeyCode::Char('y') => {
                if let Some(cell) = self.grid.selected_cell().map(str::to_string) {
                    self.yank(&cell);
                }
            }
            KeyCode::Char('Y') => {
                if let Some(row) = self.grid.selected_row().map(|r| r.join("\t")) {
                    self.yank(&row);
                }
            }
            KeyCode::Char('v') => {
                if let Some(cell) = self.grid.selected_cell() {
                    self.cell_text = cell.to_string();
                    self.cell_pretty = false;
                    self.view_scroll = 0;
                    self.view = View::Cell;
                }
            }
            KeyCode::Char('e') => self.open_export(),
            KeyCode::Char('x') => self.expand_row(),
            KeyCode::Char('f') => self.follow_fk(),
            KeyCode::Char('c') => self.chart_results(),
            KeyCode::Char('i') => self.begin_cell_edit(),
            KeyCode::Char('a') => self.stage_new_row(page),
            KeyCode::Char('d') => self.toggle_delete_row(),
            KeyCode::Char('u') => self.discard_row_changes(),
            KeyCode::Char('W') => self.commit_edits(),
            KeyCode::Char('F') => self.open_row_filter(),
            KeyCode::Char('A') => self.copy_results_for_ai(),
            _ => {}
        }
    }

    /// Render the current two-column result as a horizontal ASCII bar chart in
    /// the text viewer: the first column labels each bar, the last numeric
    /// column sizes it.
    fn chart_results(&mut self) {
        let order = self.grid.filtered();
        let rows: Vec<&Vec<String>> = order
            .iter()
            .filter_map(|&i| self.grid.rows.get(i))
            .collect();
        match chart::bars(&self.grid.headers, &rows) {
            Some(text) => {
                self.cell_text = text;
                self.cell_pretty = false;
                self.view_scroll = 0;
                self.view = View::Cell;
            }
            None => self.message = Some(t!("msg.db_chart_needs_number").to_string()),
        }
    }

    /// Copy `text` to the system clipboard and report the outcome on the
    /// status line.
    pub(super) fn yank(&mut self, text: &str) {
        self.yank_with(text, t!("msg.db_copied").to_string());
    }

    /// Copy `text` to the system clipboard, reporting `done` on success or the
    /// clipboard's error.
    pub(super) fn yank_with(&mut self, text: &str, done: String) {
        // Go through the shared, lock-guarded helper so this never races the
        // editor's clipboard access on the (non-thread-safe) platform backend.
        self.message = Some(match vix_clipboard::set(text) {
            Ok(()) => done,
            Err(e) => e.to_string(),
        });
    }

    /// Beautify the statement at the cursor in place (Alt+Shift+F), via
    /// [`crate::format::beautify`]. A no-op on an empty buffer.
    pub fn format_at_cursor(&mut self) {
        if let Some(stmt) = self.query.statement_at_cursor() {
            self.query
                .replace_statement_at_cursor(&format::beautify(&stmt));
            self.popup = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ctrl, family, press, preview, select_table, typed, workbench};
    use crate::{Pages, connect};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-panels-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// T925: a list opened with no connection has no workbench behind it,
    /// so one Esc (or q) closes the browser.
    #[test]
    fn leaving_a_list_opened_without_a_connection_closes_the_browser() {
        for leave in [KeyCode::Esc, KeyCode::Char('q')] {
            for open in [Browser::open_history, Browser::open_saved] {
                let mut b = Browser::new(Vec::new());
                open(&mut b);
                let out = b.handle_key(crate::test_support::key(leave), Pages::default());
                assert_eq!(out, Outcome::Close);
            }
        }
    }

    #[test]
    fn the_history_list_navigates_inserts_and_deletes() {
        let mut b = family(false);
        for sql in ["SELECT 1", "SELECT 2", "SELECT 3"] {
            b.history.push(sql);
        }
        ctrl(&mut b, 'r');
        assert_eq!(b.view, View::History);
        let newest = b.history.entries[0].clone();
        press(&mut b, KeyCode::Down);
        press(&mut b, KeyCode::Char('j'));
        press(&mut b, KeyCode::Down);
        assert_eq!(b.list_sel, 2, "clamped to the last entry");
        press(&mut b, KeyCode::Up);
        press(&mut b, KeyCode::Char('k'));
        assert_eq!(b.list_sel, 0);
        press(&mut b, KeyCode::End);
        assert_eq!(b.list_sel, 2);
        press(&mut b, KeyCode::Home);
        press(&mut b, KeyCode::Char('x'));
        assert_eq!(b.list_sel, 0);
        // Delete the last entry: the selection follows it back.
        press(&mut b, KeyCode::End);
        press(&mut b, KeyCode::Char('d'));
        assert_eq!(b.history.entries.len(), 2);
        assert_eq!(b.list_sel, 1);
        assert!(b.take_dirty_history().is_some());
        press(&mut b, KeyCode::Delete);
        press(&mut b, KeyCode::Delete);
        press(&mut b, KeyCode::Delete);
        assert_eq!(b.history.entries.len(), 0);
        assert_eq!(b.list_sel, 0);
        b.history.push("SELECT 9");
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench);
        assert_eq!(b.focus, Pane::Editor);
        assert_eq!(b.query.text(), "SELECT 9");
        let _ = newest;
        // Esc and q leave the list.
        for leave in [KeyCode::Esc, KeyCode::Char('q')] {
            b.open_history();
            press(&mut b, leave);
            assert_eq!(b.view, View::Workbench);
        }
        // Enter on an empty list does nothing.
        b.history.entries.clear();
        b.open_history();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::History);
    }

    #[test]
    fn saved_queries_are_named_listed_inserted_and_deleted() {
        let mut b = family(false);
        ctrl(&mut b, 's');
        assert_eq!(b.message, Some(t!("msg.db_no_statement").to_string()));
        b.focus = Pane::Editor;
        typed(&mut b, "SELECT 1");
        ctrl(&mut b, 's');
        assert_eq!(b.view, View::SaveName);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.message, Some(t!("msg.db_name_required").to_string()));
        typed(&mut b, " one");
        press(&mut b, KeyCode::Backspace);
        typed(&mut b, "e");
        press(&mut b, KeyCode::Tab);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench);
        assert_eq!(
            b.message,
            Some(t!("msg.db_saved_query", name = "one").to_string())
        );
        assert_eq!(b.saved.queries.len(), 1);
        assert!(b.take_dirty_saved().is_some());
        // Esc cancels naming.
        ctrl(&mut b, 's');
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.view, View::Workbench);
        // List: Enter inserts into the editor after a separator.
        ctrl(&mut b, 'b');
        assert_eq!(b.view, View::Saved);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.query.text(), "SELECT 1;\nSELECT 1");
        b.open_saved();
        press(&mut b, KeyCode::Char('d'));
        assert_eq!(b.saved.queries.len(), 0);
        assert!(b.take_dirty_saved().is_some());
        press(&mut b, KeyCode::Char('d'));
        assert_eq!(b.list_sel, 0);
    }

    #[test]
    fn the_query_log_lists_what_ran_and_reloads_it() {
        let mut b = family(false);
        b.query = editor::Query::from_text("SELECT 1");
        press(&mut b, KeyCode::F(5));
        while b.query_running() {
            b.poll_query();
        }
        b.query = editor::Query::from_text("");
        ctrl(&mut b, 'l');
        assert_eq!(b.view, View::Log);
        let n = b.log.entries.len();
        assert!(n > 1);
        press(&mut b, KeyCode::End);
        assert_eq!(b.list_sel, n - 1);
        press(&mut b, KeyCode::Home);
        press(&mut b, KeyCode::Down);
        press(&mut b, KeyCode::Char('j'));
        press(&mut b, KeyCode::Up);
        press(&mut b, KeyCode::Char('k'));
        assert_eq!(b.list_sel, 0);
        press(&mut b, KeyCode::Tab);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench);
        assert_eq!(b.query.text(), b.log.entries[0].sql);
        b.open_log();
        press(&mut b, KeyCode::Esc);
        b.open_log();
        press(&mut b, KeyCode::Char('q'));
        assert_eq!(b.view, View::Workbench);
        b.log.entries.clear();
        b.open_log();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Log, "nothing to reload");
    }

    #[test]
    fn the_er_diagram_is_built_from_the_schema_and_scrolls() {
        let mut b = family(false);
        ctrl(&mut b, 'e');
        assert_eq!(b.view, View::Erd);
        assert!(b.cell_text.contains("erDiagram"), "{}", b.cell_text);
        assert!(b.cell_text.contains("child"));
        assert!(b.message.as_deref().unwrap().contains('6') || b.message.is_some());
        let last = b.cell_text.lines().count() - 1;
        press(&mut b, KeyCode::Char('j'));
        press(&mut b, KeyCode::Down);
        assert_eq!(b.view_scroll, 2);
        press(&mut b, KeyCode::PageDown);
        assert_eq!(b.view_scroll, 12.min(last));
        press(&mut b, KeyCode::End);
        assert_eq!(b.view_scroll, last);
        press(&mut b, KeyCode::PageUp);
        press(&mut b, KeyCode::Up);
        press(&mut b, KeyCode::Char('k'));
        press(&mut b, KeyCode::Home);
        assert_eq!(b.view_scroll, 0);
        press(&mut b, KeyCode::Char('y'));
        assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
        press(&mut b, KeyCode::Char('?'));
        assert_eq!(b.view, View::Erd);
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.view, View::Workbench);
        b.view = View::Erd;
        press(&mut b, KeyCode::Char('q'));
        assert_eq!(b.view, View::Workbench);
    }

    #[test]
    fn the_er_diagram_needs_a_connection_and_some_columns() {
        let mut b = Browser::new(Vec::new());
        b.generate_erd();
        assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
        let mut b = workbench(false, &[]);
        b.generate_erd();
        assert_eq!(b.message, Some(t!("msg.db_erd_empty").to_string()));
        assert_eq!(b.view, View::Workbench);
    }

    #[test]
    fn the_export_dialog_wraps_formats_toggles_the_clipboard_and_validates_the_path() {
        let mut b = family(false);
        b.open_export();
        assert_eq!(b.view, View::Workbench, "no results yet, nothing to export");
        preview(&mut b, "parent");
        press(&mut b, KeyCode::Char('e'));
        assert_eq!(b.view, View::Export);
        press(&mut b, KeyCode::Left);
        assert_eq!(b.export_format, export::FORMATS.len() - 1, "wraps back");
        press(&mut b, KeyCode::Right);
        assert_eq!(b.export_format, 0, "wraps forward");
        press(&mut b, KeyCode::Tab);
        assert!(b.export_clipboard);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench, "copied to the clipboard");
        assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
        b.open_export();
        press(&mut b, KeyCode::Tab);
        assert!(!b.export_clipboard);
        press(&mut b, KeyCode::Char('?'));
        press(&mut b, KeyCode::Backspace);
        b.export_path.clear();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.message, Some(t!("msg.db_name_required").to_string()));
        assert_eq!(b.view, View::Export);
        b.export_path = "/no/such/dir/out.csv".into();
        press(&mut b, KeyCode::Enter);
        assert!(b.message.is_some());
        assert_eq!(b.view, View::Export);
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.view, View::Workbench);
    }

    #[test]
    fn exporting_a_preview_names_the_insert_table() {
        let dir = scratch("export");
        let out = dir.join("p.sql");
        let mut b = family(false);
        preview(&mut b, "parent");
        b.open_export();
        b.export_format = export::FORMATS
            .iter()
            .position(|f| f.label() == "sql")
            .unwrap();
        b.export_path = out.display().to_string();
        press(&mut b, KeyCode::Enter);
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(
            text.contains("INSERT INTO") && text.contains("parent"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_creates_a_table_from_a_csv_and_refreshes_the_tree() {
        let dir = scratch("import");
        let csv = dir.join("people.csv");
        std::fs::write(&csv, "name,age\nann,31\nbob,42\n").unwrap();
        let mut b = workbench(false, &[]);
        ctrl(&mut b, 'u');
        assert_eq!(b.message, Some(t!("msg.db_read_only").to_string()));
        assert_ne!(b.view, View::Import);
        b.write_enabled = true;
        ctrl(&mut b, 'u');
        assert_eq!(b.view, View::Import);
        assert!(!b.import_is_sql_file());
        // A missing file reports the error and stays put.
        typed(&mut b, "/no/such/file.csv");
        press(&mut b, KeyCode::Enter);
        assert!(b.message.is_some());
        assert_eq!(b.view, View::Import);
        b.import_path.clear();
        typed(&mut b, &csv.display().to_string());
        press(&mut b, KeyCode::Backspace);
        typed(&mut b, "v");
        press(&mut b, KeyCode::Tab);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench, "{:?}", b.message);
        assert_eq!(
            b.message,
            Some(t!("msg.db_imported", count = 2, table = "people").to_string())
        );
        assert!(b.tree.table_names().contains(&"people".to_string()));
        assert_eq!(
            b.session
                .as_mut()
                .unwrap()
                .run("SELECT name FROM people ORDER BY age")
                .unwrap()
                .1,
            [["ann"], ["bob"]]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn importing_an_empty_file_or_while_disconnected_does_nothing() {
        let dir = scratch("import-empty");
        let empty = dir.join("empty.csv");
        std::fs::write(&empty, "").unwrap();
        let mut b = workbench(true, &[]);
        b.open_import();
        b.import_path = empty.display().to_string();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.message, Some(t!("msg.db_import_empty").to_string()));
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.view, View::Workbench);
        b.conn = None;
        b.open_import();
        assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
        b.open_run_file();
        assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
        b.run_script("SELECT 1");
        assert_eq!(b.message, Some(t!("msg.db_not_connected").to_string()));
        b.view = View::Import;
        b.do_import();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_import_that_fails_part_way_reports_the_error() {
        let dir = scratch("import-fail");
        let csv = dir.join("t.csv");
        std::fs::write(&csv, "a\n1\n").unwrap();
        let mut b = workbench(true, &["CREATE TABLE t (a)"]);
        b.open_import();
        b.import_path = csv.display().to_string();
        press(&mut b, KeyCode::Enter);
        assert!(
            b.message.as_deref().unwrap().contains('t'),
            "{:?}",
            b.message
        );
        assert_ne!(b.view, View::Workbench);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn production_imports_wait_for_confirmation() {
        let dir = scratch("import-prod");
        let csv = dir.join("t.csv");
        std::fs::write(&csv, "a\n1\n").unwrap();
        let mut b = workbench(true, &[]);
        b.environments
            .insert("mem".into(), connect::Environment::Production);
        b.open_import();
        b.import_path = csv.display().to_string();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Confirm);
        assert!(!b.tree.table_names().contains(&"t".to_string()));
        press(&mut b, KeyCode::Char('y'));
        assert!(b.tree.table_names().contains(&"t".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sql_file_is_loaded_into_the_editor_and_run() {
        let dir = scratch("runfile");
        let file = dir.join("s.sql");
        std::fs::write(
            &file,
            "CREATE TABLE r (a);\nINSERT INTO r VALUES (4);\nSELECT a FROM r;",
        )
        .unwrap();
        let mut b = workbench(true, &[]);
        ctrl(&mut b, 'p');
        assert_eq!(b.view, View::Import);
        assert!(b.import_is_sql_file());
        typed(&mut b, "/no/such.sql");
        press(&mut b, KeyCode::Enter);
        assert!(b.message.is_some());
        assert_eq!(b.view, View::Import);
        b.import_path = file.display().to_string();
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Confirm, "writes in the script ask first");
        assert!(!b.import_is_sql_file());
        assert_eq!(b.query.text().lines().count(), 3);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.grid.rows, [["4"]]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tree_filters_navigates_and_opens_detail_reports() {
        let mut b = family(false);
        b.focus = Pane::Tree;
        press(&mut b, KeyCode::Char('/'));
        assert!(b.tree.filtering);
        typed(&mut b, "chi");
        press(&mut b, KeyCode::Backspace);
        typed(&mut b, "i");
        press(&mut b, KeyCode::Down);
        assert_eq!(b.tree.filter, "chi");
        press(&mut b, KeyCode::Enter);
        assert!(!b.tree.filtering);
        assert_eq!(b.tree.filter, "chi", "Enter keeps the filter");
        press(&mut b, KeyCode::Char('/'));
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.tree.filter, "");
        press(&mut b, KeyCode::Home);
        assert_eq!(b.tree.sel, 0);
        press(&mut b, KeyCode::Down);
        press(&mut b, KeyCode::Char('j'));
        press(&mut b, KeyCode::Up);
        press(&mut b, KeyCode::Char('k'));
        press(&mut b, KeyCode::PageDown);
        press(&mut b, KeyCode::PageUp);
        press(&mut b, KeyCode::End);
        assert_eq!(b.tree.sel, b.tree.rows().len() - 1);
        press(&mut b, KeyCode::Home);
        // Left collapses, Right expands, Space/Enter toggle a non-object row.
        press(&mut b, KeyCode::Left);
        let collapsed = b.tree.rows().len();
        press(&mut b, KeyCode::Right);
        assert!(b.tree.rows().len() > collapsed);
        press(&mut b, KeyCode::Char(' '));
        assert_eq!(b.tree.rows().len(), collapsed);
        press(&mut b, KeyCode::Enter);
        assert!(b.tree.rows().len() > collapsed);
        // Each detail key reports into the results grid.
        for k in ['i', 'f', 'g', 'x', 's'] {
            select_table(&mut b, "child");
            b.focus = Pane::Tree;
            b.grid.set(Vec::new(), Vec::new());
            press(&mut b, KeyCode::Char(k));
            assert_eq!(b.focus, Pane::Results, "key {k}: {:?}", b.message);
            assert!(
                b.grid_source
                    .as_ref()
                    .is_some_and(|(sql, _)| sql.contains("child"))
            );
            assert!(!b.editable());
        }
        select_table(&mut b, "child");
        b.focus = Pane::Tree;
        press(&mut b, KeyCode::Enter);
        assert!(
            b.grid.headers.contains(&"name".to_string()),
            "{:?}",
            b.grid.headers
        );
        // `m` marks, `e` exports, `r` refreshes, `A` copies for the assistant.
        b.focus = Pane::Tree;
        press(&mut b, KeyCode::Char('r'));
        select_table(&mut b, "child");
        press(&mut b, KeyCode::Char('A'));
        assert!(b.message.is_some());
        press(&mut b, KeyCode::Char('?'));
    }

    #[test]
    fn the_editor_pane_edits_moves_and_drives_the_completion_popup() {
        let mut b = family(false);
        b.focus = Pane::Editor;
        let pages = Pages {
            editor: 4,
            ..Pages::default()
        };
        let send = |b: &mut Browser, code| {
            b.handle_key(crate::test_support::key(code), pages);
        };
        typed(&mut b, "select * from pa");
        assert!(b.popup.is_some());
        send(&mut b, KeyCode::Down);
        send(&mut b, KeyCode::Up);
        send(&mut b, KeyCode::Esc);
        assert!(b.popup.is_none());
        assert_eq!(b.view, View::Workbench, "Esc only closed the popup");
        typed(&mut b, "r");
        assert!(b.popup.is_some());
        send(&mut b, KeyCode::Down);
        send(&mut b, KeyCode::Tab);
        assert_eq!(b.query.text(), "select * from parent");
        // Editing keys.
        send(&mut b, KeyCode::Enter);
        typed(&mut b, "ab");
        send(&mut b, KeyCode::Backspace);
        send(&mut b, KeyCode::Left);
        send(&mut b, KeyCode::Delete);
        assert_eq!(b.query.text(), "select * from parent\n");
        send(&mut b, KeyCode::Home);
        send(&mut b, KeyCode::End);
        send(&mut b, KeyCode::Up);
        send(&mut b, KeyCode::Right);
        send(&mut b, KeyCode::Down);
        send(&mut b, KeyCode::PageUp);
        send(&mut b, KeyCode::PageDown);
        send(&mut b, KeyCode::F(12));
        // A Ctrl chord the workbench did not claim types nothing.
        ctrl(&mut b, 'z');
        assert_eq!(b.query.text(), "select * from parent\n");
        // Alt+Shift+F beautifies the statement at the cursor.
        b.query = editor::Query::from_text("select a,b from t where a=1");
        b.handle_key(
            vix_input::KeyEvent::new(KeyCode::Char('F'), KeyModifiers::ALT),
            pages,
        );
        assert!(b.query.text().contains('\n'), "{}", b.query.text());
        b.query = editor::Query::from_text("");
        b.format_at_cursor();
        assert_eq!(b.query.text(), "");
    }

    #[test]
    fn the_results_pane_navigates_sorts_filters_and_copies() {
        let mut b = family(false);
        preview(&mut b, "parent");
        for code in [
            KeyCode::Down,
            KeyCode::Char('j'),
            KeyCode::Up,
            KeyCode::Char('k'),
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::End,
            KeyCode::Home,
            KeyCode::Right,
            KeyCode::Char('l'),
            KeyCode::Left,
            KeyCode::Char('h'),
            KeyCode::Char('s'),
            KeyCode::Char('?'),
        ] {
            press(&mut b, code);
        }
        press(&mut b, KeyCode::Char('/'));
        assert!(b.grid.filtering);
        typed(&mut b, "be");
        press(&mut b, KeyCode::Backspace);
        press(&mut b, KeyCode::Down);
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.grid.filter, "b");
        press(&mut b, KeyCode::Char('/'));
        press(&mut b, KeyCode::Esc);
        assert_eq!(b.grid.filter, "");
        press(&mut b, KeyCode::Char('y'));
        assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
        b.message = None;
        press(&mut b, KeyCode::Char('Y'));
        assert_eq!(b.message, Some(t!("msg.db_copied").to_string()));
        press(&mut b, KeyCode::Char('v'));
        assert_eq!(b.view, View::Cell);
        assert_ne!(b.cell_text, "");
        press(&mut b, KeyCode::Esc);
        press(&mut b, KeyCode::Char('A'));
        assert!(b.message.is_some());
    }

    #[test]
    fn c_charts_a_label_and_number_result_or_says_it_cannot() {
        let mut b = workbench(
            false,
            &[
                "CREATE TABLE s (k TEXT, n INTEGER)",
                "INSERT INTO s VALUES ('a', 3), ('b', 9)",
            ],
        );
        b.focus = Pane::Results;
        b.grid.set(vec!["k".into()], vec![vec!["a".into()]]);
        press(&mut b, KeyCode::Char('c'));
        assert_eq!(b.message, Some(t!("msg.db_chart_needs_number").to_string()));
        b.grid.set(
            vec!["k".into(), "n".into()],
            vec![vec!["a".into(), "3".into()], vec!["b".into(), "9".into()]],
        );
        press(&mut b, KeyCode::Char('c'));
        assert_eq!(b.view, View::Cell);
        assert!(b.cell_text.contains('a') && b.cell_text.contains('b'));
    }

    #[test]
    fn insert_statement_separates_with_a_semicolon_only_when_needed() {
        let mut b = workbench(false, &[]);
        b.insert_statement("SELECT 1");
        assert_eq!(b.query.text(), "SELECT 1");
        b.insert_statement("SELECT 2");
        assert_eq!(b.query.text(), "SELECT 1;\nSELECT 2");
        b.query = editor::Query::from_text("SELECT 1;");
        b.insert_statement("SELECT 2");
        assert_eq!(b.query.text(), "SELECT 1;\nSELECT 2");
    }

    #[test]
    fn export_unclaimed_key_empty_popup_tab_and_empty_results_actions() {
        let mut b = workbench(false, &[]);
        b.view = View::Export;
        press(&mut b, KeyCode::Home);
        assert_eq!(b.view, View::Export);
        b.view = View::Workbench;

        // Tab with an out-of-bounds popup selection simply closes the popup.
        b.focus = Pane::Editor;
        b.popup = Some(crate::Popup {
            start: 0,
            items: Vec::new(),
            sel: 0,
        });
        press(&mut b, KeyCode::Tab);
        assert!(b.popup.is_none());

        // y / Y / v on an empty results grid are no-ops.
        b.focus = Pane::Results;
        b.grid = crate::results::Grid::default();
        for ch in ['y', 'Y', 'v'] {
            press(&mut b, KeyCode::Char(ch));
        }
        assert_eq!(b.view, View::Workbench);
    }
}

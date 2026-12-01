//! DB workbench glue: the `db.*` action dispatcher, the overlay's key handling,
//! and the pollers for its background query/connect/reconnect tasks.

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

#[cfg(feature = "ai")]
use super::{AiDest, AiReplace};
use super::{App, KeyEvent, Level};

impl App {
    /// Dispatch a `db.*` action (the DB menu / palette). Returns `true` if
    /// handled. Actions that need an open workbench open the overlay first.
    pub(super) fn db_action(&mut self, action: &str) -> bool {
        match action {
            "db.connections" => {
                self.open_db().view = crate::db::View::Connections;
            }
            "db.query" => {
                let b = self.open_db();
                if b.conn.is_some() {
                    b.view = crate::db::View::Workbench;
                }
            }
            "db.execute" => self.with_db(crate::db::Browser::execute),
            "db.execute_all" => self.with_db(crate::db::Browser::execute_all),
            "db.run_buffer" => self.db_run_buffer(),
            "db.explain" => self.with_db(|b| b.explain(false)),
            "db.explain_analyze" => self.with_db(|b| b.explain(true)),
            "db.format" => self.with_db(crate::db::Browser::format_at_cursor),
            "db.history" => self.with_db(crate::db::Browser::open_history),
            "db.saved" => self.with_db(crate::db::Browser::open_saved),
            "db.save_query" => self.with_db(crate::db::Browser::open_save_name),
            "db.export" => self.with_db(crate::db::Browser::open_export),
            "db.begin" => self.with_db(crate::db::Browser::begin_tx),
            "db.commit" => self.with_db(crate::db::Browser::commit_tx),
            "db.rollback" => self.with_db(crate::db::Browser::rollback_tx),
            "db.refresh" => self.with_db(crate::db::Browser::refresh_catalog),
            "db.schema_compare" => self.with_db(crate::db::Browser::open_compare),
            "db.disconnect" => self.with_db(crate::db::Browser::disconnect),
            _ => return false,
        }
        true
    }

    /// Load the active editor buffer into the workbench query editor and run
    /// it statement by statement (T786, `db.run_buffer`): the same path as a
    /// `.sql` file opened with Ctrl+P in the workbench. Without a connection
    /// the overlay opens on the connections list.
    fn db_run_buffer(&mut self) {
        let text = match self.editor.active_tab() {
            Some(tab) if !tab.is_image() => tab.text(),
            _ => {
                self.messages.warn(t!("msg.edit_sql_no_buffer").to_string());
                return;
            }
        };
        let b = self.open_db();
        if b.conn.is_some() {
            b.run_script(&text);
        } else {
            b.view = crate::db::View::Connections;
            b.message = Some(t!("msg.db_not_connected").to_string());
        }
    }

    /// Open the DB overlay (if it is not already), keeping any live session.
    /// A fresh overlay also loads the persisted query history and saved
    /// queries.
    pub(super) fn open_db(&mut self) -> &mut crate::db::Browser {
        self.db.get_or_insert_with(|| {
            let mut browser = crate::db::Browser::new(self.settings.db_connections.clone());
            browser.set_environments(self.settings.db_environments.clone());
            browser.set_mcp_shared(&self.settings.db_mcp_shared);
            browser.history = crate::db::store::load_history();
            browser.saved = crate::db::store::load_saved();
            browser
        })
    }

    /// Apply `f` to the open DB workbench, opening the overlay when needed.
    pub(super) fn with_db(&mut self, f: impl FnOnce(&mut crate::db::Browser)) {
        f(self.open_db());
    }

    /// Offer a bracketed paste to the open DB workbench (a connection string
    /// pasted into its form, T781); `true` when it was used.
    pub(super) fn db_paste(&mut self, text: &str) -> bool {
        self.db.as_mut().is_some_and(|db| db.paste(text))
    }

    /// Route a key to the open DB workbench, persist any connection-list
    /// change, and act on the outcome.
    pub(super) fn db_key(&mut self, key: KeyEvent) {
        let pages = crate::db::Pages {
            tree: usize::from(self.layout.db_tree.height).max(1),
            editor: usize::from(self.layout.db_editor.height).max(1),
            results: usize::from(self.layout.db_results.height).max(1),
        };
        let outcome = match self.db.as_mut() {
            Some(b) => b.handle_key(key, pages),
            None => return,
        };
        let conns = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_dirty_connections);
        let envs = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_dirty_environments);
        let shared = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_dirty_mcp_shared);
        if conns.is_some() || envs.is_some() || shared.is_some() {
            if let Some(conns) = conns {
                self.settings.db_connections = conns;
            }
            if let Some(envs) = envs {
                self.settings.db_environments = envs;
            }
            if let Some(shared) = shared {
                self.settings.db_mcp_shared = shared;
            }
            self.store_settings_or_warn();
        }
        if let Some(history) = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_dirty_history)
        {
            // T545 (Run H): this used to be `let _ = ...`, discarding the
            // error entirely.
            if let Err(e) = crate::db::store::save_history(&history) {
                self.messages.push(
                    Level::Warn,
                    t!("msg.db_data_save_failed", error = e).to_string(),
                );
            }
        }
        if let Some(saved) = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_dirty_saved)
            && let Err(e) = crate::db::store::save_saved(&saved)
        {
            self.messages.push(
                Level::Warn,
                t!("msg.db_data_save_failed", error = e).to_string(),
            );
        }
        self.db_run_ai_request();
        if outcome == crate::db::Outcome::Close {
            self.db = None;
        }
    }

    /// Run a queued natural-language → SQL request: spawn the assistant CLI and
    /// route its reply back into the workbench editor.
    #[cfg(feature = "ai")]
    fn db_run_ai_request(&mut self) {
        if let Some(req) = self
            .db
            .as_mut()
            .and_then(crate::db::Browser::take_ai_request)
        {
            // T730: with AI off the request fails in the workbench, unsent.
            if self.ai_replace.is_some() || self.ai_refused() {
                if let Some(b) = self.db.as_mut() {
                    b.ai_failed();
                }
            } else if let Some(rx) = self.spawn_ai_cmd(&req.prompt, &req.context) {
                let label = t!("menu.ai").to_string();
                self.ai_replace = Some(AiReplace {
                    rx,
                    dest: AiDest::Db,
                    label,
                });
            } else if let Some(b) = self.db.as_mut() {
                b.ai_failed();
            }
        }
    }

    /// Without the `ai` capability a queued request just fails in the workbench.
    #[cfg(not(feature = "ai"))]
    fn db_run_ai_request(&mut self) {
        if let Some(b) = self.db.as_mut()
            && b.take_ai_request().is_some()
        {
            b.ai_failed();
        }
    }

    /// Drain a finished asynchronous DB query into the workbench. Called each
    /// event-loop tick; cheap when nothing is running.
    pub fn poll_db_query(&mut self) {
        if let Some(b) = self.db.as_mut() {
            b.poll_query();
            // A whole-table export (T784) runs on its own connection; its
            // progress drains on the same tick.
            b.poll_table_export();
        }
    }

    /// Whether a DB query or table export is running asynchronously (keeps
    /// the loop polling).
    #[must_use]
    pub fn db_query_running(&self) -> bool {
        self.db
            .as_ref()
            .is_some_and(|b| b.query_running() || b.table_export_running())
    }

    /// Drain a finished asynchronous DB connect (or password-prompted retry)
    /// into the workbench (Run H, T531), and the schema compare's background
    /// work: its target connect and its migration run (T785). Called each
    /// event-loop tick; cheap when nothing is running.
    pub fn poll_db_connect(&mut self) {
        if let Some(b) = self.db.as_mut() {
            b.poll_connect();
            b.poll_compare();
        }
    }

    /// Whether a DB connect, or schema-compare work, is running
    /// asynchronously (keeps the loop polling).
    #[must_use]
    pub fn db_connect_running(&self) -> bool {
        self.db
            .as_ref()
            .is_some_and(|b| b.connect_running() || b.compare_running())
    }

    /// Drain a finished asynchronous DB reconnect (a cancelled query's
    /// recovery, Run H, T531/T532) into the workbench. Called each
    /// event-loop tick; cheap when nothing is running.
    pub fn poll_db_reconnect(&mut self) {
        if let Some(b) = self.db.as_mut() {
            b.poll_reconnect();
        }
    }

    /// Whether a DB reconnect is running asynchronously (keeps the loop
    /// polling).
    #[must_use]
    pub fn db_reconnect_running(&self) -> bool {
        self.db
            .as_ref()
            .is_some_and(crate::db::Browser::reconnect_running)
    }
}

#[cfg(test)]
mod cov_r3;

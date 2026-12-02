//! Query history and saved queries (pgsavvy-style recall) for the workbench.
//!
//! Two small stores, both persisted outside `config.toml` so frequent query
//! runs do not rewrite the settings file: `db_history.toml` keeps the most
//! recent statements (deduplicated, newest first, capped) and
//! `db_queries.toml` keeps named saved queries. The models here are pure and
//! unit-tested; [`load_history`] / [`save_history`] / [`load_saved`] /
//! [`save_saved`] are the thin [`confy`] wrappers the host calls — the
//! workbench itself only mutates in-memory copies and raises dirty flags.
//!
//! The third type, [`Log`], is the in-memory-only session query log (Ctrl+L):
//! it records timing and outcome for every statement, including the
//! workbench's own catalog queries, and is never written to disk.
//!
//! Persisted files can contain literal SQL, which may embed secrets, so saves
//! narrow them to owner-only on Unix (T133). Owning spec:
//! `crates/vix-db/spec/index.md`.

use serde::{Deserialize, Serialize};

/// Application name used by [`confy`] (same config directory as settings).
const APP_NAME: &str = "vix";

/// File stem of the history store (`db_history.toml`).
const HISTORY_NAME: &str = "db_history";

/// File stem of the saved-queries store (`db_queries.toml`).
const SAVED_NAME: &str = "db_queries";

/// Most history entries kept; the oldest fall off (see [`History::push`]).
pub const HISTORY_CAP: usize = 200;

/// Most query-log entries kept in a session; the oldest fall off.
pub const LOG_CAP: usize = 200;

/// Where an executed statement originated, for the query log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The user ran it (F5 / F9 / EXPLAIN).
    User,
    /// The workbench ran it in the background (catalog, preview, ERD).
    App,
}

impl Origin {
    /// Short display tag, shown in the query log. Intentionally not
    /// translated: it is a technical column value, like the SQL itself.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Origin::User => "user",
            Origin::App => "app",
        }
    }
}

/// One executed statement with its timing and outcome (surus-style log line).
#[derive(Debug, Clone)]
pub struct LogEntry {
    /// The statement text.
    pub sql: String,
    /// Wall-clock duration in milliseconds.
    pub ms: u128,
    /// Rows returned (0 for writes / errors).
    pub rows: usize,
    /// Whether the statement succeeded.
    pub ok: bool,
    /// Where the statement came from.
    pub origin: Origin,
}

/// The session query log, newest first (in-memory only; not persisted).
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Executed statements, most recent first, capped at [`LOG_CAP`].
    pub entries: Vec<LogEntry>,
}

impl Log {
    /// Record one execution at the front, dropping the oldest past the cap
    /// ([`LOG_CAP`]). `insert(0, ..)` is O(n) but n is capped at 200.
    pub fn push(&mut self, entry: LogEntry) {
        self.entries.insert(0, entry);
        self.entries.truncate(LOG_CAP);
    }
}

/// Executed-statement history, newest first.
///
/// `#[serde(default)]` lets older or partial files load. The workbench records
/// bind-parameter *templates* here, never substituted values.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Statements, most recent first, no duplicates.
    pub entries: Vec<String>,
}

impl History {
    /// Record `sql` as the most recent entry: an existing duplicate moves to
    /// the front instead of repeating, and the list stays under
    /// [`HISTORY_CAP`]. Whitespace-only statements are ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::store::History;
    /// let mut h = History::default();
    /// h.push("select 1");
    /// h.push("select 2");
    /// h.push("  select 1  "); // trimmed duplicate moves to the front
    /// assert_eq!(h.entries, ["select 1", "select 2"]);
    /// ```
    pub fn push(&mut self, sql: &str) {
        let sql = sql.trim();
        if sql.is_empty() {
            return;
        }
        self.entries.retain(|e| e != sql);
        self.entries.insert(0, sql.to_string());
        self.entries.truncate(HISTORY_CAP);
    }
}

/// One saved query.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedQuery {
    /// Display name.
    pub name: String,
    /// The SQL text.
    pub sql: String,
}

/// The named saved queries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Saved queries, in insertion order.
    pub queries: Vec<SavedQuery>,
}

impl Saved {
    /// Save `sql` under `name`, replacing an existing query of the same name
    /// (keeping its position in the list); new names are appended.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::store::Saved;
    /// let mut s = Saved::default();
    /// s.upsert("top", "select 1");
    /// s.upsert("top", "select 2");
    /// assert_eq!(s.queries.len(), 1);
    /// assert_eq!(s.queries[0].sql, "select 2");
    /// ```
    pub fn upsert(&mut self, name: &str, sql: &str) {
        if let Some(q) = self.queries.iter_mut().find(|q| q.name == name) {
            q.sql = sql.to_string();
        } else {
            self.queries.push(SavedQuery {
                name: name.to_string(),
                sql: sql.to_string(),
            });
        }
    }
}

/// Load the query history from the config directory (default when missing).
#[must_use]
pub fn load_history() -> History {
    vix_fileops::user_dirs::load(APP_NAME, HISTORY_NAME).unwrap_or_default()
}

/// Persist the query history. `db_history.toml` can carry literal sensitive
/// values (a query's own text; bind-parameter *values* are already excluded
/// because the workbench stores the `:name` template, not the substituted
/// statement), so
/// on Unix it's narrowed to owner-only after each save (T133) — best-effort,
/// same caveat as `vix-settings`'s equivalent: `confy` gives no hook to
/// choose the mode as the file is made, only after.
///
/// # Errors
///
/// Returns a [`confy::ConfyError`] if the config directory cannot be
/// determined or the file cannot be written.
pub fn save_history(history: &History) -> Result<(), confy::ConfyError> {
    vix_fileops::user_dirs::store(APP_NAME, HISTORY_NAME, history)?;
    restrict_store_file(HISTORY_NAME);
    Ok(())
}

/// Load the saved queries from the config directory (default when missing).
#[must_use]
pub fn load_saved() -> Saved {
    vix_fileops::user_dirs::load(APP_NAME, SAVED_NAME).unwrap_or_default()
}

/// Persist the saved queries. Same T133 owner-only narrowing as
/// [`save_history`] — a named saved query can just as easily carry a
/// literal sensitive value in its SQL text.
///
/// # Errors
///
/// Returns a [`confy::ConfyError`] if the config directory cannot be
/// determined or the file cannot be written.
pub fn save_saved(saved: &Saved) -> Result<(), confy::ConfyError> {
    vix_fileops::user_dirs::store(APP_NAME, SAVED_NAME, saved)?;
    restrict_store_file(SAVED_NAME);
    Ok(())
}

/// Narrow `<config>/<name>.toml` to owner-only on Unix, best-effort — the
/// shared tail of [`save_history`]/[`save_saved`]. A path lookup failure is
/// ignored: the save itself already succeeded, and tightening permissions is
/// defense in depth, not a precondition.
fn restrict_store_file(name: &str) {
    if let Some(path) = vix_fileops::user_dirs::config_file(APP_NAME, name) {
        vix_fileops::restrict_to_owner(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_dedups_to_front_and_caps() {
        let mut h = History::default();
        h.push("select 1");
        h.push("select 2");
        h.push("select 1"); // duplicate moves to the front
        assert_eq!(h.entries, vec!["select 1", "select 2"]);
        h.push("   "); // whitespace ignored
        assert_eq!(h.entries.len(), 2);
        for i in 0..(HISTORY_CAP + 50) {
            h.push(&format!("select {i}"));
        }
        assert_eq!(h.entries.len(), HISTORY_CAP, "capped");
        assert_eq!(
            h.entries[0],
            format!("select {}", HISTORY_CAP + 49),
            "newest first"
        );
    }

    #[test]
    fn log_keeps_newest_first_and_caps() {
        let mut log = Log::default();
        for i in 0..(LOG_CAP + 10) {
            log.push(LogEntry {
                sql: format!("select {i}"),
                ms: u128::from(i as u64),
                rows: i,
                ok: true,
                origin: Origin::User,
            });
        }
        assert_eq!(log.entries.len(), LOG_CAP, "capped");
        assert_eq!(
            log.entries[0].sql,
            format!("select {}", LOG_CAP + 9),
            "newest first"
        );
        assert_eq!(Origin::App.label(), "app");
    }

    #[test]
    fn saved_upsert_replaces_by_name() {
        let mut s = Saved::default();
        s.upsert("top users", "select * from users");
        s.upsert("top users", "select id from users");
        assert_eq!(s.queries.len(), 1);
        assert_eq!(s.queries[0].sql, "select id from users");
        s.upsert("orders", "select * from orders");
        assert_eq!(s.queries.len(), 2);
    }

    /// The host's save/load pair round-trips both files through the
    /// (test-isolated) config directory, and each save narrows the file to
    /// owner-only on Unix (T133): query text can carry literal secrets.
    #[test]
    fn history_and_saved_queries_round_trip_through_owner_only_files() {
        assert!(
            vix_fileops::user_dirs::is_isolated(),
            "tests never write the real config directory"
        );
        let mut history = History::default();
        history.push("select 'secret' as token");
        history.push("select 42");
        save_history(&history).unwrap();
        assert_eq!(
            load_history().entries,
            ["select 42", "select 'secret' as token"]
        );

        let mut saved = Saved::default();
        saved.upsert("answer", "select 42");
        saved.upsert("users", "select * from users");
        save_saved(&saved).unwrap();
        assert_eq!(load_saved().queries, saved.queries);

        #[cfg(unix)]
        for name in [HISTORY_NAME, SAVED_NAME] {
            use std::os::unix::fs::PermissionsExt as _;
            let path = vix_fileops::user_dirs::config_file(APP_NAME, name).unwrap();
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{name} is owner-only");
        }
    }

    #[test]
    fn origins_have_short_log_tags() {
        assert_eq!(Origin::User.label(), "user");
        assert_eq!(Origin::App.label(), "app");
    }
}

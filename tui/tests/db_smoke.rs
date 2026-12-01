//! End-to-end smoke tests for the DB workbench (the `vix-db` crate spec).
//!
//! Since the workbench moved from CLI clients to embedded sqlx drivers,
//! these tests are fully self-contained: fixtures are seeded through a real
//! [`vix::db::session::Session`] on a `SQLite` file, then the
//! [`vix::db::Browser`] state machine is driven through the whole flow —
//! connect from the saved-connections list, browse the loaded schema tree,
//! type a query (watching autocomplete fire), execute at the cursor with F5,
//! sort, filter, export, EXPLAIN with the plan-doctor insight, and the
//! write-confirmation gate. No external database or CLI is required.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![cfg(feature = "sql")]

use vix::db::{Browser, Pages, Pane, View, connect, session::Session};
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// Drain any async DB work started by the last key press — a streamed query
/// (`F5`/`EXPLAIN`), a background connect, or a cancelled query's background
/// reconnect (Run H, T531 made both of the latter two asynchronous, the same
/// way M3/M4 already made queries asynchronous) — until it finishes, so a
/// test can observe the result synchronously, as a real event loop would.
///
/// Bounded by wall-clock time, not a fixed iteration count (T009): a
/// spin-count budget has no relationship to actual elapsed time — on a
/// contended CI runner (many parallel `cargo test` threads competing for few
/// cores), the worker thread backing `Session` can go unscheduled for longer
/// than a fixed number of `yield_now()` spins take to burn through, and a
/// count-bounded loop would give up (`query_running()` still true) while the
/// grid holds only a half-applied result: the query's `Head` chunk already
/// drained (resetting the grid to empty rows under the new headers), but its
/// `Rows`/`Done` chunks not yet delivered. That is exactly this suite's
/// recurring `sqlite_connect_browse_query_and_filter` flake (`ubuntu-latest`
/// only, never `macos-latest` or locally — consistent with runner
/// contention, not a database-level race: the worker thread serves one
/// connection, one statement at a time, so there is no cross-statement
/// visibility race to chase here). A generous real-time deadline fixes the
/// harness's own wait, not `vix-db`'s non-blocking `poll()`/`poll_query()`/
/// `poll_connect()`/`poll_reconnect()`, which are correctly `try_recv`-based
/// for a real per-frame UI tick and need no change.
fn drain_async(browser: &mut Browser) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while browser.query_running()
        || browser.connect_running()
        || browser.reconnect_running()
        || browser.table_export_running()
        || browser.compare_running()
    {
        browser.poll_query();
        browser.poll_connect();
        browser.poll_reconnect();
        browser.poll_table_export();
        browser.poll_compare();
        assert!(
            std::time::Instant::now() < deadline,
            "async DB work did not finish within 30s — worker thread stalled or deadlocked"
        );
        std::thread::yield_now();
    }
}

fn key(browser: &mut Browser, code: KeyCode) {
    browser.handle_key(KeyEvent::new(code, KeyModifiers::NONE), Pages::default());
    // User statements (F5/EXPLAIN), connects, and reconnects all run
    // asynchronously; see `drain_async`.
    drain_async(browser);
}

fn type_str(browser: &mut Browser, text: &str) {
    for c in text.chars() {
        key(browser, KeyCode::Char(c));
    }
}

/// Seed a fresh `SQLite` file at `path` with `statements`.
fn seed(path: &std::path::Path, statements: &[&str]) {
    let _ = std::fs::remove_file(path);
    let mut session = Session::connect(&format!("sqlite:{}?mode=rwc", path.display()), &[])
        .expect("seed connect");
    for sql in statements {
        session.run(sql).expect("seed statement");
    }
}

fn sqlite_connection(name: &str, file: &std::path::Path) -> connect::Connection {
    connect::Connection {
        name: name.into(),
        kind: connect::Kind::Sqlite,
        file: file.display().to_string(),
        // These flows write (DELETE, rollback); connections open read-only by
        // default, so opt this fixture into write mode.
        writable: true,
        ..connect::Connection::default()
    }
}

/// `SQLite` keeps today's text plan on `F6` and `F7`: only `PostgreSQL` plans
/// become a tree (T776), so the grid holds `EXPLAIN QUERY PLAN`'s own columns
/// and no plan-tree row marks.
#[test]
fn sqlite_explain_keeps_the_text_plan() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-plan-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plan.db");
    seed(
        &file,
        &["CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)"],
    );
    let mut b = Browser::new(vec![sqlite_connection("plan", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    type_str(&mut b, "SELECT * FROM users WHERE name = 'ada'");
    for analyze in [false, true] {
        b.focus = Pane::Editor;
        key(&mut b, KeyCode::F(if analyze { 7 } else { 6 }));
        assert_eq!(b.grid.headers.last().map(String::as_str), Some("detail"));
        assert!(
            b.grid
                .rows
                .iter()
                .any(|r| r.iter().any(|c| c.contains("SCAN users"))),
            "text plan: {:?}",
            b.grid.rows
        );
        assert_eq!(b.plan_marks(), None, "no plan tree on SQLite");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sqlite_connect_browse_query_and_filter() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("smoke.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE VIEW v_names AS SELECT name FROM users",
            "INSERT INTO users VALUES (1,'ada'),(2,'grace'),(3,'radia')",
        ],
    );

    // Connect from the saved-connections list (SQLite needs no password).
    let mut b = Browser::new(vec![sqlite_connection("smoke", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(
        b.view,
        View::Workbench,
        "connect lands in the workbench: {:?}",
        b.message
    );

    // The catalog listed the table and the view.
    let names = b.tree.table_names();
    assert!(
        names.contains(&"users".to_string()),
        "tree has the table: {names:?}"
    );
    assert!(
        names.contains(&"v_names".to_string()),
        "tree has the view: {names:?}"
    );

    // Typing a table prefix pops up schema-fed completions; Tab accepts.
    assert_eq!(b.focus, Pane::Editor);
    type_str(&mut b, "SELECT id, name FROM us");
    let popup = b
        .popup
        .as_ref()
        .expect("autocomplete offers the table name");
    assert!(
        popup.items.contains(&"users".to_string()),
        "{:?}",
        popup.items
    );
    key(&mut b, KeyCode::Tab);
    assert_eq!(b.query.text(), "SELECT id, name FROM users");

    // F5 executes the statement at the cursor and fills the grid.
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.grid.headers, vec!["id", "name"], "{:?}", b.message);
    assert_eq!(b.grid.rows.len(), 3);
    assert_eq!(b.focus, Pane::Results);

    // The live filter narrows the rows.
    key(&mut b, KeyCode::Char('/'));
    type_str(&mut b, "grace");
    assert_eq!(b.grid.filtered(), vec![1]);
    key(&mut b, KeyCode::Esc); // clear the filter

    // Executed statements landed in the recallable history.
    assert_eq!(
        b.history.entries.first().map(String::as_str),
        Some("SELECT id, name FROM users")
    );
    assert!(
        b.take_dirty_history().is_some(),
        "host is told to persist the history"
    );

    // Sorting by name descending puts radia first.
    key(&mut b, KeyCode::Right); // select the name column
    key(&mut b, KeyCode::Char('s')); // ascending
    key(&mut b, KeyCode::Char('s')); // descending
    assert_eq!(b.grid.selected_row().unwrap()[1], "radia");

    // Export the sorted grid to a CSV file.
    key(&mut b, KeyCode::Char('e'));
    b.export_path = dir.join("out.csv").display().to_string();
    key(&mut b, KeyCode::Enter);
    let csv = std::fs::read_to_string(dir.join("out.csv")).unwrap();
    assert_eq!(csv.lines().next().unwrap(), "id,name");
    assert_eq!(
        csv.lines().nth(1).unwrap(),
        "3,radia",
        "export follows the sort"
    );

    // EXPLAIN QUERY PLAN of an unindexed scan raises the plan-doctor insight.
    b.focus = Pane::Editor;
    key(&mut b, KeyCode::F(6));
    assert!(
        b.message.as_deref().is_some_and(|m| m.contains("index")),
        "seq-scan insight: {:?}",
        b.message
    );

    // A write statement is gated behind the confirmation view, then runs.
    // (Explain moved the focus to the results pane; go back to the editor.)
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "DELETE FROM users WHERE id = 1");
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.view, View::Confirm);
    key(&mut b, KeyCode::Char('y'));
    assert_eq!(b.view, View::Workbench);
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT count(*) FROM users");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.grid.rows,
        vec![vec!["2".to_string()]],
        "the delete really ran"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_details_report_columns() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-detail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("detail.db");
    seed(&file, &["CREATE TABLE t (a INTEGER, b TEXT NOT NULL)"]);

    let mut b = Browser::new(vec![sqlite_connection("detail", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // Walk the tree to the table row (schema → Tables → t) and ask for the
    // column report; PRAGMA table_info lists both columns in the grid.
    key(&mut b, KeyCode::BackTab); // Editor → Tree (via prev)
    assert_eq!(b.focus, Pane::Tree);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Enter);
    assert!(
        b.grid.headers.iter().any(|h| h == "name"),
        "{:?}",
        b.grid.headers
    );
    let cols: Vec<&str> = b
        .grid
        .rows
        .iter()
        .filter_map(|r| r.get(1).map(String::as_str))
        .collect();
    assert_eq!(cols, vec!["a", "b"], "table_info reports both columns");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_preview_shows_table_rows() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("preview.db");
    seed(
        &file,
        &[
            "CREATE TABLE songs (id INTEGER PRIMARY KEY, title TEXT)",
            "INSERT INTO songs VALUES (1,'blue'),(2,'green')",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("preview", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down); // schema → Tables → songs
    key(&mut b, KeyCode::Char('p'));
    assert_eq!(b.grid.headers, vec!["id", "title"], "{:?}", b.message);
    assert_eq!(b.grid.rows.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A table whose declared types sqlx's `Any` driver used to reject (T787):
/// the preview and a free-form `SELECT` both show every value.
#[test]
fn preview_and_query_show_boolean_date_decimal_and_json_columns() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-typed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("typed.db");
    seed(
        &file,
        &[
            "CREATE TABLE events (id INTEGER PRIMARY KEY, done BOOLEAN, due DATE, \
             at DATETIME, price DECIMAL(10,2), doc JSON)",
            "INSERT INTO events VALUES (1, TRUE, '2026-11-08', '2026-11-08 10:15:00', 12.5, \
             '{\"a\":1}'), (2, FALSE, NULL, NULL, NULL, NULL)",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("typed", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down); // schema → Tables → events
    key(&mut b, KeyCode::Char('p'));
    assert_eq!(
        b.grid.headers,
        vec!["id", "done", "due", "at", "price", "doc"],
        "{:?}",
        b.message
    );
    let expected = rows(&[
        &[
            "1",
            "1",
            "2026-11-08",
            "2026-11-08 10:15:00",
            "12.5",
            "{\"a\":1}",
        ],
        &["2", "0", "", "", "", ""],
    ]);
    assert_eq!(b.grid.rows, expected);
    let queried = query_rows(&mut b, "SELECT * FROM events ORDER BY id");
    assert_eq!(queried, expected, "{:?}", b.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn query_log_records_metrics_and_erd_maps_foreign_keys() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-log-erd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shop.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id))",
            "INSERT INTO users VALUES (1,'ada')",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("shop", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // Run a user query, then open the log (Ctrl+L).
    type_str(&mut b, "SELECT * FROM users");
    key(&mut b, KeyCode::F(5));
    b.handle_key(
        KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::Log);
    // Newest first: the user SELECT is at the front; catalog queries (App) sit
    // behind it from the connect-time schema load.
    let head = &b.log.entries[0];
    assert!(
        head.sql.contains("SELECT * FROM users"),
        "logged sql: {}",
        head.sql
    );
    assert_eq!(head.rows, 1, "one row logged");
    assert!(head.ok, "success recorded");
    assert!(
        b.log
            .entries
            .iter()
            .any(|e| e.origin == vix::db::store::Origin::App),
        "catalog queries are logged as App origin",
    );
    // Enter reloads the statement into the editor.
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert!(b.query.text().contains("SELECT * FROM users"));

    // Generate the ER diagram (Ctrl+E) and check the FK edge is mapped.
    b.handle_key(
        KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::Erd, "{:?}", b.message);
    assert!(b.cell_text.starts_with("erDiagram"), "{}", b.cell_text);
    assert!(
        b.cell_text.contains("users {"),
        "users entity: {}",
        b.cell_text
    );
    assert!(
        b.cell_text.contains("orders }o--|| users : \"user_id\""),
        "FK edge mapped: {}",
        b.cell_text,
    );
    key(&mut b, KeyCode::Esc);
    assert_eq!(b.view, View::Workbench);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ask_ai_builds_a_schema_only_request_and_applies_the_reply() {
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("vix-db-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ai.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id))",
            // A row whose data must NEVER reach the assistant brief.
            "INSERT INTO users VALUES (1,'top-secret-agent')",
        ],
    );
    // A read-only connection (the default), so the AI brief must say READ-ONLY.
    let conn = connect::Connection {
        name: "ai".into(),
        kind: connect::Kind::Sqlite,
        file: file.display().to_string(),
        ..connect::Connection::default()
    };
    let mut b = Browser::new(vec![conn]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // Ctrl+A opens the Ask prompt; type a question and submit.
    b.handle_key(
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::Ask);
    type_str(&mut b, "how many orders does each user have?");
    key(&mut b, KeyCode::Enter);
    assert!(b.ai_busy(), "a request is queued");

    // The host would drain the request; check it is schema-only and read-only.
    let req = b
        .take_ai_request()
        .expect("a request is queued for the host");
    assert!(
        req.prompt.contains("READ-ONLY"),
        "read-only connection ⇒ read-only instruction"
    );
    assert!(
        req.context.contains("users(id INTEGER, name TEXT)"),
        "schema in brief: {}",
        req.context
    );
    assert!(
        req.context.contains("orders.user_id -> users.id"),
        "FK in brief: {}",
        req.context
    );
    assert!(req.context.contains("how many orders"), "question in brief");
    assert!(
        !req.context.contains("top-secret-agent"),
        "NO row data leaks into the brief"
    );
    assert!(
        b.take_ai_request().is_none(),
        "the request is taken only once"
    );
    assert!(b.ai_busy(), "still busy while the reply is awaited");

    // The assistant reply (fenced) lands in the editor, validated by EXPLAIN.
    b.apply_ai_reply("```sql\nSELECT user_id, count(*) FROM orders GROUP BY user_id\n```");
    assert!(!b.ai_busy(), "no longer busy once applied");
    assert_eq!(
        b.query.text(),
        "SELECT user_id, count(*) FROM orders GROUP BY user_id",
        "recovered SQL is in the editor",
    );

    // Optimize round: feeds the current query plus its EXPLAIN plan back.
    b.focus = Pane::Editor;
    b.handle_key(
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    let opt = b.take_ai_request().expect("optimize queues a request");
    assert!(
        opt.context.contains("EXPLAIN plan:"),
        "optimize brief carries the plan: {}",
        opt.context
    );
    assert!(
        opt.context.contains("GROUP BY user_id"),
        "optimize brief carries the query"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn params_import_fk_and_chart_flows() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-more-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("more.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id))",
            "INSERT INTO users VALUES (1,'ada'),(2,'grace')",
            "INSERT INTO orders VALUES (10,1),(11,2)",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("more", &file)]); // writable fixture
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // --- Bind parameters: :id prompts before running. ---
    type_str(&mut b, "SELECT name FROM users WHERE id = :id");
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.view, View::Params, "a :param opens the prompt");
    type_str(&mut b, "2");
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert_eq!(
        b.grid.rows,
        vec![vec!["grace".to_string()]],
        "param substituted: {:?}",
        b.message
    );

    // --- Expanded row view (x) opens the text viewer. ---
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Char('x'));
    assert_eq!(b.view, View::Cell);
    assert!(
        b.cell_text.contains("name"),
        "expanded row shows the column: {}",
        b.cell_text
    );
    key(&mut b, KeyCode::Esc);

    // --- Preview orders, then follow the user_id foreign key to users. ---
    b.focus = Pane::Tree;
    // main → Tables → (orders, users): step to orders and preview.
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('p'));
    assert_eq!(
        b.grid.headers,
        vec!["id", "user_id"],
        "orders preview: {:?}",
        b.message
    );
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Right); // select the user_id column
    key(&mut b, KeyCode::Char('f')); // follow the FK
    assert_eq!(
        b.grid.headers,
        vec!["id", "name"],
        "followed to users: {:?}",
        b.message
    );
    assert_eq!(b.grid.rows.len(), 1, "one parent row");

    // --- Chart a (label, number) result. ---
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT name, id FROM users ORDER BY id");
    key(&mut b, KeyCode::F(5));
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Char('c'));
    assert_eq!(b.view, View::Cell);
    assert!(
        b.cell_text.contains('█'),
        "chart drew bars: {}",
        b.cell_text
    );
    key(&mut b, KeyCode::Esc);

    // --- CSV import creates and fills a table. ---
    let csv = dir.join("pets.csv");
    std::fs::write(&csv, "id,species\n1,cat\n2,dog\n").unwrap();
    b.handle_key(
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    assert_eq!(b.view, View::Import);
    type_str(&mut b, csv.to_str().unwrap());
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert!(
        b.message.as_deref().unwrap_or("").contains("pets"),
        "import message: {:?}",
        b.message
    );
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT count(*) FROM pets");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.grid.rows,
        vec![vec!["2".to_string()]],
        "imported rows are queryable"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transactions_span_statements_in_the_workbench() {
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("vix-db-tx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("tx.db");
    seed(
        &file,
        &["CREATE TABLE t (a INTEGER)", "INSERT INTO t VALUES (1)"],
    );
    let mut b = Browser::new(vec![sqlite_connection("tx", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // BEGIN, a DELETE, then ROLLBACK — each its own execution. Inside the open
    // transaction the write skips confirmation (it is provisional); the
    // rollback then really undoes the delete.
    for stmt in [
        "BEGIN",
        "DELETE FROM t",
        "ROLLBACK",
        "SELECT count(*) FROM t",
    ] {
        b.focus = Pane::Editor;
        for _ in 0..b.query.text().len() {
            key(&mut b, KeyCode::Backspace);
        }
        type_str(&mut b, stmt);
        key(&mut b, KeyCode::F(5));
        assert_eq!(b.view, View::Workbench, "{stmt}: {:?}", b.message);
    }
    assert_eq!(
        b.grid.rows,
        vec![vec!["1".to_string()]],
        "rollback restored the row"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn large_result_streams_in_batches() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-stream-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stream.db");
    // 1500 rows > one batch (512), so the result arrives in several chunks.
    seed(
        &file,
        &[
            "CREATE TABLE t (n INTEGER)",
            "INSERT INTO t WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 1500) SELECT n FROM c",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("stream", &file)]);
    key(&mut b, KeyCode::Enter);
    type_str(&mut b, "SELECT n FROM t ORDER BY n");
    key(&mut b, KeyCode::F(5)); // key() pumps poll_query until the stream is done
    assert_eq!(b.grid.headers, vec!["n"], "{:?}", b.message);
    assert_eq!(
        b.grid.rows.len(),
        1500,
        "every streamed batch accumulated: {:?}",
        b.message
    );
    assert_eq!(b.grid.rows.first(), Some(&vec!["1".to_string()]));
    assert_eq!(b.grid.rows.last(), Some(&vec!["1500".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Run H, T531: connecting (and, T532, a cancelled query's reconnect) used
/// to run fully synchronously on the UI thread — `Session::connect` alone
/// can block for a real amount of time (an unreachable host's OS TCP
/// timeout is commonly 60-130s). This proves both are now genuinely
/// asynchronous: right after the triggering key/call, the workbench reports
/// the work as still running rather than already finished.
#[test]
fn async_connect_and_reconnect_run_off_the_event_loop() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-db-async-connect-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("async-connect.db");
    seed(
        &file,
        &["CREATE TABLE t (a INTEGER)", "INSERT INTO t VALUES (1)"],
    );

    // Connecting: `handle_key` alone (no `key()`, which would auto-drain)
    // must return with the connect still pending, not already resolved.
    let mut b = Browser::new(vec![sqlite_connection("async-connect", &file)]);
    b.handle_key(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        Pages::default(),
    );
    assert!(
        b.connect_running(),
        "the connect is in flight, not applied synchronously"
    );
    assert_eq!(
        b.view,
        View::Connections,
        "still on the connections list until poll_connect resolves it"
    );
    drain_async(&mut b);
    assert_eq!(b.view, View::Workbench, "connect finished: {:?}", b.message);

    // Reconnecting after a cancel: same story for `cancel_query`. Send a
    // query without draining (so it is caught in flight, mirroring
    // `async_query_runs_off_the_event_loop_and_cancels`), cancel it, and
    // check the reconnect is *itself* still pending immediately after --
    // `cancel_query` returning doesn't mean the reconnect finished.
    type_str(&mut b, "SELECT a FROM t");
    b.handle_key(
        KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE),
        Pages::default(),
    );
    assert!(
        b.query_running(),
        "the query is in flight, not applied synchronously"
    );
    b.cancel_query();
    assert!(
        b.reconnect_running(),
        "the reconnect is in flight right after cancel_query returns, not already finished"
    );
    drain_async(&mut b);
    assert!(
        !b.reconnect_running(),
        "the reconnect resolved once drained"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn async_query_runs_off_the_event_loop_and_cancels() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-async-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("async.db");
    seed(
        &file,
        &[
            "CREATE TABLE t (a INTEGER)",
            "INSERT INTO t VALUES (1),(2),(3)",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("async", &file)]);
    key(&mut b, KeyCode::Enter);

    // F5 sends the query without blocking; the result arrives via poll_query.
    type_str(&mut b, "SELECT count(*) FROM t");
    b.handle_key(
        KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE),
        Pages::default(),
    );
    assert!(
        b.query_running(),
        "the query is in flight, not applied synchronously"
    );
    drain_async(&mut b);
    assert_eq!(
        b.grid.rows,
        vec![vec!["3".to_string()]],
        "async result applied"
    );

    // Cancel returns control immediately and leaves a usable session.
    b.handle_key(
        KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE),
        Pages::default(),
    );
    b.cancel_query();
    assert!(!b.query_running(), "cancel clears the in-flight query");
    // The reconnect itself now runs in the background too (T531/T532); wait
    // for it, or the Backspace presses below race it and get swallowed by
    // the "reconnecting" busy gate.
    drain_async(&mut b);
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT 42");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.grid.rows,
        vec![vec!["42".to_string()]],
        "session works after cancel: {:?}",
        b.message
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn staged_cell_edits_commit_in_a_transaction() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("edit.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "INSERT INTO users VALUES (1,'ada'),(2,'grace')",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("edit", &file)]); // writable
    key(&mut b, KeyCode::Enter);

    // An arbitrary query result is not editable.
    type_str(&mut b, "SELECT name FROM users");
    key(&mut b, KeyCode::F(5));
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.view, View::Workbench, "arbitrary result rejects editing");

    // Preview the table → editable (has a primary key).
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down); // schema → Tables folder
    key(&mut b, KeyCode::Down); // → users
    key(&mut b, KeyCode::Char('p'));
    assert!(b.editable(), "a previewed table with a PK is editable");
    b.focus = Pane::Results;

    // Edit the name of the first row (id=1): select the name column, edit it.
    key(&mut b, KeyCode::Right); // id → name
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.view, View::CellEdit);
    for _ in 0.."ada".len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "Ada Lovelace");
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    assert_eq!(b.edits.len(), 1, "one staged edit");

    // Commit with W → persisted via UPDATE in a transaction.
    key(&mut b, KeyCode::Char('W'));
    assert!(
        b.edits.is_empty(),
        "edits cleared after commit: {:?}",
        b.message
    );
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT name FROM users WHERE id = 1");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.grid.rows,
        vec![vec!["Ada Lovelace".to_string()]],
        "edit persisted: {:?}",
        b.message
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transaction_state_badge_and_relaxed_confirm() {
    use vix::db::TxState;
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("vix-db-tx2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("tx2.db");
    seed(
        &file,
        &["CREATE TABLE t (a INTEGER)", "INSERT INTO t VALUES (1),(2)"],
    );
    let mut b = Browser::new(vec![sqlite_connection("tx2", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.tx_state(), TxState::None, "autocommit at connect");

    // Outside a transaction a write still asks for confirmation.
    type_str(&mut b, "DELETE FROM t WHERE a = 1");
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.view, View::Confirm, "write is gated outside a tx");
    key(&mut b, KeyCode::Esc);

    // Begin a transaction via the menu action path.
    b.begin_tx();
    assert_eq!(b.tx_state(), TxState::Open, "badge shows an open tx");

    // Now the same write runs without a confirmation prompt.
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "DELETE FROM t WHERE a = 1");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.view,
        View::Workbench,
        "no confirm inside a tx: {:?}",
        b.message
    );

    // Roll back and confirm both the state and the data are restored.
    b.rollback_tx();
    assert_eq!(b.tx_state(), TxState::None);
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "SELECT count(*) FROM t");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.grid.rows,
        vec![vec!["2".to_string()]],
        "rollback restored the row"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relations_view_and_alias_completion() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-relations-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("relations.db");
    seed(
        &file,
        &[
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, \
             customer_id INTEGER REFERENCES customers(id), total REAL)",
            // No column list: the key points at orders' primary key.
            "CREATE TABLE line_items (order_id INTEGER REFERENCES orders, product TEXT)",
            "CREATE VIEW big_orders AS SELECT * FROM \"orders\" WHERE total > 100",
            "CREATE VIEW v_customers AS SELECT 'orders' AS label FROM customers",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("relations", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // Tables sort customers, line_items, orders: schema → Tables → orders.
    b.focus = Pane::Tree;
    for _ in 0..4 {
        key(&mut b, KeyCode::Down);
    }
    key(&mut b, KeyCode::Char('R'));
    assert_eq!(b.focus, Pane::Results, "{:?}", b.message);
    assert_eq!(b.grid.headers.len(), 4);
    // Outgoing, then incoming, then dependent views; column 0 is a
    // translated label, so only the untranslated columns are compared.
    let rows: Vec<(&str, &str)> = b
        .grid
        .rows
        .iter()
        .map(|r| (r[2].as_str(), r[3].as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("orders (customer_id)", "customers (id)"),
            ("line_items (order_id)", "orders (id)"),
            ("big_orders", "orders"),
        ],
        "v_customers only mentions 'orders' in a string"
    );
    let labels: Vec<&str> = b.grid.rows.iter().map(|r| r[0].as_str()).collect();
    assert!(
        labels[0] != labels[1] && labels[1] != labels[2],
        "{labels:?}"
    );

    // Alias-aware completion: `o.` on a later line offers orders' columns.
    b.focus = Pane::Editor;
    type_str(&mut b, "SELECT * FROM orders AS o");
    key(&mut b, KeyCode::Enter);
    type_str(&mut b, "WHERE o.");
    let popup = b.popup.as_ref().expect("alias columns offered");
    assert_eq!(popup.items, vec!["id", "customer_id", "total"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Replace the editor's text with `sql`, run it, and return the rows.
fn query_rows(b: &mut Browser, sql: &str) -> Vec<Vec<String>> {
    b.focus = Pane::Editor;
    for _ in 0..b.query.text().chars().count() {
        key(b, KeyCode::Backspace);
    }
    type_str(b, sql);
    key(b, KeyCode::F(5));
    b.grid.rows.clone()
}

/// Preview the first table in the tree (`p`) and focus the results.
fn preview_first_table(b: &mut Browser) {
    b.focus = Pane::Tree;
    key(b, KeyCode::Down); // schema → Tables folder
    key(b, KeyCode::Down); // → the first table
    key(b, KeyCode::Char('p'));
    b.focus = Pane::Results;
}

/// Clear the cell editor's value and type `text` (still in the editor).
fn retype_cell(b: &mut Browser, text: &str) {
    for _ in 0..b.edit_input.chars().count() {
        key(b, KeyCode::Backspace);
    }
    type_str(b, text);
}

fn rows(cells: &[&[&str]]) -> Vec<Vec<String>> {
    cells
        .iter()
        .map(|r| r.iter().map(|c| (*c).to_string()).collect())
        .collect()
}

#[test]
fn staged_inserts_deletes_pickers_and_expressions_commit_together() {
    use vix::db::staging::ChangeKind;
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-stage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stage.db");
    seed(
        &file,
        &[
            "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, \
             size TEXT CHECK (size IN ('S', 'M', 'L')), done INTEGER CHECK (done IN (0, 1)), \
             total INTEGER GENERATED ALWAYS AS (id * 10) VIRTUAL)",
            "INSERT INTO items (id, name, size, done) VALUES \
             (1, 'ada', 'S', 0), (2, 'grace', 'M', 1), (3, 'linus', 'L', 0)",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("stage", &file)]);
    key(&mut b, KeyCode::Enter);
    preview_first_table(&mut b);
    assert!(b.editable(), "{:?}", b.message);
    assert_eq!(b.grid.headers, ["id", "name", "size", "done", "total"]);
    let info = |b: &Browser, name: &str| {
        b.columns
            .iter()
            .find(|c| c.name == name)
            .cloned()
            .unwrap_or_else(|| panic!("no facts for {name}: {:?}", b.columns))
    };
    assert_eq!(info(&b, "size").choices, ["S", "M", "L"], "CHECK IN list");
    assert_eq!(
        info(&b, "done").choices,
        ["0", "1"],
        "numeric CHECK IN list"
    );
    assert!(info(&b, "total").generated, "generated column");

    // A generated column refuses editing.
    for _ in 0..4 {
        key(&mut b, KeyCode::Right);
    }
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.view, View::Workbench, "generated column is read-only");
    assert!(b.message.is_some());

    // Row 1: name becomes a server-computed expression, size is picked.
    key(&mut b, KeyCode::Home);
    for _ in 0..3 {
        key(&mut b, KeyCode::Left);
    }
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.view, View::CellEdit);
    retype_cell(&mut b, "=upper('ada')");
    key(&mut b, KeyCode::Enter);
    key(&mut b, KeyCode::Right); // → size
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.edit_choices(), ["S", "M", "L"]);
    assert_eq!(b.edit_choice, Some(0), "the current value is highlighted");
    key(&mut b, KeyCode::Down);
    assert_eq!(b.edit_input, "M", "↓ picks the next allowed value");
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.staged_value(0, 2), Some("M"));
    assert_eq!(b.row_change(0), Some(ChangeKind::Modified));

    // Row 2 is deleted; editing it is refused while it is.
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('d'));
    assert_eq!(b.row_change(1), Some(ChangeKind::Deleted));
    key(&mut b, KeyCode::Char('i'));
    assert_eq!(b.view, View::Workbench, "a deleted row is not editable");

    // A new row with an explicit id and a literal starting with `=`.
    key(&mut b, KeyCode::Char('a'));
    assert_eq!(b.grid.rows.len(), 4);
    assert_eq!(b.row_change(3), Some(ChangeKind::Inserted));
    assert_eq!(b.grid.selected_index(), Some(3), "the new row is selected");
    assert_eq!(b.grid.cur_col, 0);
    key(&mut b, KeyCode::Char('i'));
    type_str(&mut b, "7");
    key(&mut b, KeyCode::Enter);
    key(&mut b, KeyCode::Right);
    key(&mut b, KeyCode::Char('i'));
    type_str(&mut b, "\\=x");
    key(&mut b, KeyCode::Enter);
    // A second new row, discarded again with `d`.
    key(&mut b, KeyCode::Char('a'));
    assert_eq!(b.grid.rows.len(), 5);
    key(&mut b, KeyCode::Char('d'));
    assert_eq!(b.grid.rows.len(), 4, "d discards a staged new row");
    assert_eq!(b.staged_counts(), (1, 1, 1));

    // W commits all of it in one transaction.
    key(&mut b, KeyCode::Char('W'));
    assert!(!b.has_staged_changes(), "committed: {:?}", b.message);
    assert_eq!(b.grid.rows.len(), 3, "the preview is re-read after commit");
    assert_eq!(
        query_rows(
            &mut b,
            "SELECT id, name, size, total FROM items ORDER BY id"
        ),
        rows(&[
            &["1", "ADA", "M", "10"],
            &["3", "linus", "L", "30"],
            &["7", "=x", "", "70"],
        ]),
        "{:?}",
        b.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_commit_rolls_back_unless_every_statement_touches_exactly_one_row() {
    use vix::db::TxState;
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-one-row-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("one.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "INSERT INTO users VALUES (1, 'ada'), (2, 'grace')",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("one", &file)]);
    key(&mut b, KeyCode::Enter);
    preview_first_table(&mut b);
    // Stage both rows for deletion and a new row.
    key(&mut b, KeyCode::Char('d'));
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('d'));
    key(&mut b, KeyCode::Char('a'));
    key(&mut b, KeyCode::Char('i'));
    type_str(&mut b, "3");
    key(&mut b, KeyCode::Enter);

    // Someone else deletes row 2 first: its DELETE will match no row.
    let mut other = Session::connect(&format!("sqlite:{}", file.display()), &[]).unwrap();
    other.run("DELETE FROM users WHERE id = 2").unwrap();
    drop(other);

    key(&mut b, KeyCode::Char('W'));
    let message = b.message.clone().unwrap_or_default();
    assert!(
        message.contains("DELETE FROM \"users\" WHERE \"id\" = 2"),
        "the message names the statement: {message}"
    );
    assert!(
        b.has_staged_changes(),
        "nothing is cleared after a rollback"
    );
    assert_eq!(b.tx_state(), TxState::None, "no transaction is left open");
    assert_eq!(
        query_rows(&mut b, "SELECT id, name FROM users ORDER BY id"),
        rows(&[&["1", "ada"]]),
        "the DELETE of row 1, which ran first, was rolled back, and the INSERT never ran"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_side_row_search_narrows_the_preview_and_stays_editable() {
    use vix::db::row_filter::{OPS, Op};
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-search-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("search.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 300) \
             INSERT INTO users SELECT x, 'user' || x FROM c",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("search", &file)]);
    key(&mut b, KeyCode::Enter);
    preview_first_table(&mut b);
    assert_eq!(b.grid.rows.len(), 200, "the plain preview is capped");

    // Pick an operator by walking the operator field to it.
    let choose = |b: &mut Browser, op: Op, value: &str| {
        b.row_filter.field = 1;
        while b.row_filter.op() != op {
            key(b, KeyCode::Right);
        }
        key(b, KeyCode::Down); // → value
        for _ in 0..b.row_filter.value.chars().count() {
            key(b, KeyCode::Backspace);
        }
        type_str(b, value);
        key(b, KeyCode::Enter);
    };

    // `id = 250`, a row the capped preview never loaded.
    key(&mut b, KeyCode::Char('F'));
    assert!(b.row_filter_open());
    assert_eq!(b.row_filter.column, 0, "starts on the selected column");
    choose(&mut b, Op::Equals, "250");
    assert!(!b.row_filter_open(), "{:?}", b.message);
    assert_eq!(b.grid.rows, rows(&[&["250", "user250"]]));
    assert_eq!(b.server_filter(), Some("\"id\" = 250"));
    assert!(b.editable(), "a searched preview stays editable");

    // Edit the found row; the commit re-runs the search.
    key(&mut b, KeyCode::Right);
    key(&mut b, KeyCode::Char('i'));
    retype_cell(&mut b, "two-fifty");
    key(&mut b, KeyCode::Enter);
    key(&mut b, KeyCode::Char('W'));
    assert_eq!(
        b.grid.rows,
        rows(&[&["250", "two-fifty"]]),
        "{:?}",
        b.message
    );

    // Contains is case-insensitive, on the name column.
    key(&mut b, KeyCode::Right);
    key(&mut b, KeyCode::Char('F'));
    assert_eq!(b.row_filter.column, 1);
    choose(&mut b, Op::Contains, "USER29");
    assert_eq!(b.grid.rows.len(), 11, "user29 and user290–299");

    // IN with a quoted item.
    key(&mut b, KeyCode::Char('F'));
    assert_eq!(
        b.row_filter.column, 0,
        "the re-run preview selects id again"
    );
    choose(&mut b, Op::In, "1, 2, '3'");
    assert_eq!(b.grid.rows.len(), 3, "{:?}", b.message);

    // A raw condition that writes is refused and nothing changes.
    key(&mut b, KeyCode::Char('F'));
    choose(&mut b, Op::Raw, "1 = 1; DELETE FROM users");
    assert!(b.row_filter_open(), "a writing raw condition is refused");
    assert!(b.message.is_some());
    // A valid raw condition runs as written.
    for _ in 0..b.row_filter.value.chars().count() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "id % 100 = 0");
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.grid.rows.len(), 3, "100, 200, 300: {:?}", b.message);

    // Delete clears the search; `/` still filters the loaded rows locally.
    key(&mut b, KeyCode::Char('F'));
    key(&mut b, KeyCode::Delete);
    assert!(!b.row_filter_open());
    assert_eq!(b.server_filter(), None);
    assert_eq!(b.grid.rows.len(), 200);
    key(&mut b, KeyCode::Char('/'));
    type_str(&mut b, "user19");
    assert_eq!(b.grid.filtered().len(), 11, "user19 and user190–199");
    assert_eq!(b.grid.rows.len(), 200, "/ does not query the server");
    assert_eq!(
        query_rows(&mut b, "SELECT count(*) FROM users"),
        rows(&[&["300"]])
    );
    assert!(OPS.contains(&Op::IsNull));
    let _ = std::fs::remove_dir_all(&dir);
}

fn ctrl(browser: &mut Browser, c: char) {
    browser.handle_key(
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL),
        Pages::default(),
    );
    drain_async(browser);
}

/// Replace the query editor's text and run it with F5.
fn run_in_editor(b: &mut Browser, sql: &str) {
    b.focus = Pane::Editor;
    b.query = vix::db::editor::Query::from_text(sql);
    key(b, KeyCode::F(5));
}

/// T784: mark tables in the tree, export them as one SQL file from a
/// snapshot on a second connection — ordered parents first, every row of a
/// table larger than the grid's row cap, sequences reset — while the user's
/// own transaction stays open and untouched.
#[test]
fn tree_exports_whole_tables_from_a_snapshot_beside_an_open_transaction() {
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-db-table-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shop.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id))",
            "CREATE TABLE items (id INTEGER PRIMARY KEY, order_id INTEGER REFERENCES orders(id))",
            "INSERT INTO users (name) VALUES ('ada'), ('grace')",
            "INSERT INTO orders VALUES (1, 1), (2, 2)",
            "INSERT INTO items WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c \
             WHERE n < 21000) SELECT n, 1 + n % 2 FROM c",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("shop", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // An open transaction with an uncommitted delete in the user's session.
    run_in_editor(&mut b, "BEGIN");
    run_in_editor(&mut b, "DELETE FROM items");
    assert_eq!(b.tx_state(), vix::db::TxState::Open);

    // Tree rows: schema, Tables, items, orders, users. Mark all three.
    b.focus = Pane::Tree;
    for _ in 0..2 {
        key(&mut b, KeyCode::Down);
    }
    for i in 0..3 {
        if i > 0 {
            key(&mut b, KeyCode::Down);
        }
        key(&mut b, KeyCode::Char('m'));
    }
    assert_eq!(b.export_marks.len(), 3);
    key(&mut b, KeyCode::Char('e'));
    assert_eq!(b.view, View::Export);
    let dialog = b
        .table_export
        .as_ref()
        .expect("the table-export dialog is open");
    assert_eq!(dialog.tables.len(), 3);
    key(&mut b, KeyCode::Left); // CSV wraps to SQL
    assert!(b.table_export.as_ref().unwrap().single_file());
    let dump = dir.join("shop.sql");
    b.table_export.as_mut().unwrap().path.clear();
    type_str(&mut b, &dump.display().to_string());
    key(&mut b, KeyCode::Enter); // starts; key() drains the export
    assert_eq!(b.view, View::Workbench);
    assert!(!b.table_export_running());

    let text = std::fs::read_to_string(&dump).unwrap_or_else(|e| panic!("{e}: {:?}", b.message));
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing"))
    };
    assert!(at("-- \"users\"") < at("-- \"orders\""), "parents first");
    assert!(at("-- \"orders\"") < at("-- \"items\""), "parents first");
    assert_eq!(
        text.matches("INSERT INTO \"items\"").count(),
        21_000,
        "every committed row, past the grid's cap; not the uncommitted delete"
    );
    assert!(text.contains("INSERT INTO sqlite_sequence (name, seq) VALUES ('users', 2);"));

    // The user's transaction is still open on their own session.
    assert_eq!(b.tx_state(), vix::db::TxState::Open);
    run_in_editor(&mut b, "SELECT count(*) FROM items");
    assert_eq!(b.grid.rows, vec![vec!["0".to_string()]], "{:?}", b.message);
    run_in_editor(&mut b, "ROLLBACK");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T784: with nothing marked, `e` exports the table under the cursor, one
/// CSV file per table into the chosen directory.
#[test]
fn tree_exports_the_table_under_the_cursor_as_csv() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-table-csv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("songs.db");
    seed(
        &file,
        &[
            "CREATE TABLE songs (id INTEGER PRIMARY KEY, title TEXT)",
            "INSERT INTO songs VALUES (1, 'blue'), (2, NULL)",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("songs", &file)]);
    key(&mut b, KeyCode::Enter);
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('e'));
    let out = dir.join("csv");
    b.table_export.as_mut().unwrap().path = out.display().to_string();
    key(&mut b, KeyCode::Enter);
    assert_eq!(
        std::fs::read_to_string(out.join("songs.csv"))
            .unwrap_or_else(|e| panic!("{e}: {:?}", b.message)),
        "id,title\n1,blue\n2,\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T786: Ctrl+P loads a `.sql` file into the editor and runs it statement by
/// statement (writes still confirmed); a file with psql meta-commands is
/// refused before anything runs.
#[test]
fn run_a_sql_file_and_refuse_psql_meta_commands() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-run-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("run.db");
    seed(&file, &["CREATE TABLE seen (a INTEGER)"]);
    let script = dir.join("setup.sql");
    std::fs::write(
        &script,
        "CREATE TABLE z (a INTEGER);\nINSERT INTO z VALUES (1), (2);\nSELECT count(*) FROM z;\n",
    )
    .unwrap();
    let bad = dir.join("psql.sql");
    std::fs::write(
        &bad,
        "CREATE TABLE never (a INTEGER);\n\\copy never FROM 'x.csv'\nSELECT 1;\n  \\i more.sql\n",
    )
    .unwrap();
    let mut b = Browser::new(vec![sqlite_connection("run", &file)]);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    ctrl(&mut b, 'p');
    assert_eq!(b.view, View::Import);
    assert!(b.import_is_sql_file());
    type_str(&mut b, &script.display().to_string());
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Confirm, "the script writes: {:?}", b.message);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.grid.rows, vec![vec!["2".to_string()]], "{:?}", b.message);

    ctrl(&mut b, 'p');
    type_str(&mut b, &bad.display().to_string());
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "refused, not confirmed");
    assert!(b.message.is_some());
    assert!(
        b.query.text().contains("\\copy"),
        "the script is loaded for fixing"
    );
    run_in_editor(
        &mut b,
        "SELECT count(*) FROM sqlite_master WHERE name = 'never'",
    );
    assert_eq!(b.grid.rows, vec![vec!["0".to_string()]], "nothing ran");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two `SQLite` files for the schema compare: a source with `users`,
/// `orders` (with a foreign key and an index) and a view, and a target with
/// an older `users` (one row, an extra column) and a view on that column.
/// The target connection is read-only. Returns the browser (source first)
/// and the target file.
fn compare_fixture(dir: &std::path::Path) -> (Browser, std::path::PathBuf) {
    let source = dir.join("source.db");
    let target = dir.join("target.db");
    seed(
        &source,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, \
             user_id INTEGER REFERENCES users(id), total REAL DEFAULT 0)",
            "CREATE INDEX orders_user_idx ON orders(user_id)",
            "CREATE VIEW big_orders AS SELECT id, total FROM orders WHERE total > 100",
        ],
    );
    seed(
        &target,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL, legacy TEXT)",
            "INSERT INTO users VALUES (1, 'ada@example.org', 'x')",
            "CREATE VIEW v_legacy AS SELECT legacy FROM users",
        ],
    );
    let mut read_only_target = sqlite_connection("target", &target);
    read_only_target.writable = false;
    let b = Browser::new(vec![sqlite_connection("source", &source), read_only_target]);
    (b, target)
}

#[test]
fn schema_compare_migrates_one_sqlite_file_to_match_another() {
    use vix::db::compare::diff::{Action, Object};
    use vix::db::compare::review::Screen;
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-compare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut b, target) = compare_fixture(&dir);
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);

    // Ctrl+D opens the compare on the other SQLite connection.
    b.handle_key(
        KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    let c = b.compare().expect("compare opens");
    assert_eq!(c.screen, Screen::Pick);
    assert_eq!(c.candidates, vec![1]);
    key(&mut b, KeyCode::Enter);
    let c = b.compare().expect("still open");
    assert_eq!(c.screen, Screen::Review, "{:?}", b.message);
    let find = |object: Object, name: &str| {
        let c = b.compare().unwrap();
        c.changes
            .iter()
            .position(|ch| ch.object == object && ch.name == name)
            .unwrap_or_else(|| panic!("no {object:?} {name}: {:#?}", c.changes))
    };
    let orders = find(Object::Table, "orders");
    let legacy = find(Object::Column, "legacy");
    let old_view = find(Object::View, "v_legacy");
    let new_view = find(Object::View, "big_orders");
    {
        let c = b.compare().unwrap();
        assert_eq!(c.changes[orders].action, Action::Added);
        assert!(c.changes[legacy].destructive);
        assert!(!c.checked[legacy], "destructive changes start unchecked");
        assert!(c.checked[orders] && c.checked[old_view] && c.checked[new_view]);
        // The script drops the old view before it creates anything.
        let script = c.script();
        let at = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("{needle}"));
        assert!(at("DROP VIEW") < at("CREATE TABLE orders"));
        assert!(at("CREATE TABLE orders") < at("CREATE INDEX orders_user_idx"));
        assert!(at("CREATE INDEX orders_user_idx") < at("CREATE VIEW big_orders"));
        assert!(
            !script.contains("DROP COLUMN"),
            "unchecked changes stay out"
        );
    }

    // Save the script to a file.
    key(&mut b, KeyCode::Char('s'));
    assert_eq!(b.compare().unwrap().screen, Screen::SavePath);
    for _ in 0..b.compare().unwrap().path.chars().count() {
        key(&mut b, KeyCode::Backspace);
    }
    let saved = dir.join("migration.sql");
    type_str(&mut b, &saved.display().to_string());
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.compare().unwrap().screen, Screen::Review);
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("BEGIN;") && text.contains("COMMIT;"));

    // The target opened read-only: running is refused until F8.
    key(&mut b, KeyCode::Char('r'));
    assert_eq!(b.compare().unwrap().screen, Screen::Review);
    assert!(b.message.is_some());
    key(&mut b, KeyCode::F(8));
    assert!(b.compare().unwrap().target_write_enabled());
    key(&mut b, KeyCode::Char('r'));
    assert_eq!(b.compare().unwrap().screen, Screen::Confirm);
    key(&mut b, KeyCode::Enter);
    let c = b.compare().unwrap();
    assert_eq!(c.screen, Screen::Review, "{:?}", b.message);
    // Re-read after the run: only the unchecked column drop is left.
    assert_eq!(c.changes.len(), 1, "{:#?}", c.changes);
    assert_eq!(c.changes[0].name, "legacy");

    // Choose it too and run again: the schemas now match.
    key(&mut b, KeyCode::Char(' '));
    key(&mut b, KeyCode::Char('r'));
    key(&mut b, KeyCode::Enter);
    let c = b.compare().unwrap();
    assert!(c.changes.is_empty(), "{:#?} {:?}", c.changes, b.message);

    // The target really changed, and its row survived.
    let mut check = Session::connect(&format!("sqlite:{}", target.display()), &[]).unwrap();
    let (_, rows) = check
        .run("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') ORDER BY name")
        .unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(names, vec!["big_orders", "orders", "users"]);
    let (_, rows) = check.run("SELECT email FROM users").unwrap();
    assert_eq!(rows, vec![vec!["ada@example.org".to_string()]]);

    // Opening the script in the editor closes the compare.
    key(&mut b, KeyCode::Char('o'));
    assert!(b.compare().is_none());
    assert_eq!(b.view, View::Workbench);
    assert!(b.query.text().contains("BEGIN;"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failing_migration_changes_nothing_on_the_target() {
    use vix::db::compare::review::Screen;
    let dir = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-db-compare-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.db");
    let target = dir.join("target.db");
    seed(
        &source,
        &[
            "CREATE TABLE a (id INTEGER PRIMARY KEY)",
            "CREATE TABLE b (id INTEGER PRIMARY KEY, n INTEGER NOT NULL)",
        ],
    );
    // The target's `b` has rows, so adding a NOT NULL column without a
    // default fails after `a` was already created.
    seed(
        &target,
        &[
            "CREATE TABLE b (id INTEGER PRIMARY KEY)",
            "INSERT INTO b VALUES (1)",
        ],
    );
    let mut b = Browser::new(vec![
        sqlite_connection("source", &source),
        sqlite_connection("target", &target),
    ]);
    key(&mut b, KeyCode::Enter);
    b.handle_key(
        KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        Pages::default(),
    );
    key(&mut b, KeyCode::Enter);
    let c = b.compare().unwrap();
    assert_eq!(c.screen, Screen::Review, "{:?}", b.message);
    assert!(
        c.changes.iter().any(|ch| ch.risky),
        "NOT NULL without default is risky"
    );
    key(&mut b, KeyCode::Char('r'));
    key(&mut b, KeyCode::Enter);
    let c = b.compare().unwrap();
    assert_eq!(c.screen, Screen::Review);
    assert!(b.message.is_some());
    // Nothing changed: `a` was rolled back with the rest.
    let mut check = Session::connect(&format!("sqlite:{}", target.display()), &[]).unwrap();
    let (_, rows) = check
        .run("SELECT count(*) FROM sqlite_master WHERE name = 'a'")
        .unwrap();
    assert_eq!(rows, vec![vec!["0".to_string()]]);
    let _ = std::fs::remove_dir_all(&dir);
}

fn clear_editor(b: &mut Browser) {
    b.focus = Pane::Editor;
    for _ in 0..=b.query.text().chars().count() {
        key(b, KeyCode::Backspace);
    }
}

fn production(name: &str) -> std::collections::BTreeMap<String, connect::Environment> {
    std::iter::once((name.to_string(), connect::Environment::Production)).collect()
}

/// T781: on a production connection every write shows its SQL and asks, even
/// inside a transaction; on any connection `DROP`/`TRUNCATE` always ask.
#[test]
fn production_confirms_every_write_and_drop_always_asks() {
    use vix::db::TxState;
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("vix-db-env-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("env.db");
    seed(
        &file,
        &["CREATE TABLE t (a INTEGER)", "INSERT INTO t VALUES (1),(2)"],
    );
    let mut b = Browser::new(vec![sqlite_connection("prod", &file)]);
    b.set_environments(production("prod"));
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    assert_eq!(b.active_environment(), connect::Environment::Production);

    b.begin_tx();
    assert_eq!(b.tx_state(), TxState::Open);
    type_str(&mut b, "DELETE FROM t WHERE a = 1");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.view,
        View::Confirm,
        "production asks inside a transaction"
    );
    assert_eq!(
        b.pending_statements(),
        vec!["DELETE FROM t WHERE a = 1".to_string()]
    );
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench);
    b.rollback_tx();

    clear_editor(&mut b);
    type_str(&mut b, "SELECT count(*) FROM t");
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.view, View::Workbench, "a read never asks");
    assert_eq!(
        b.grid.rows,
        vec![vec!["2".to_string()]],
        "rollback restored the row"
    );

    // A local connection skips the confirmation inside a transaction, but not
    // for DROP.
    let mut b = Browser::new(vec![sqlite_connection("local", &file)]);
    key(&mut b, KeyCode::Enter);
    b.begin_tx();
    type_str(&mut b, "DROP TABLE t");
    key(&mut b, KeyCode::F(5));
    assert_eq!(b.view, View::Confirm, "DROP asks even in a transaction");
    key(&mut b, KeyCode::Esc);
    clear_editor(&mut b);
    type_str(&mut b, "DELETE FROM t WHERE a = 2");
    key(&mut b, KeyCode::F(5));
    assert_eq!(
        b.view,
        View::Workbench,
        "a plain write in a tx runs: {:?}",
        b.message
    );
    b.rollback_tx();
    let _ = std::fs::remove_dir_all(&dir);
}

/// T781: committing staged cell edits on production shows the `UPDATE`s and
/// asks first.
#[test]
fn production_cell_edit_commit_shows_its_updates_first() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-env-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("edit.db");
    seed(
        &file,
        &[
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            "INSERT INTO users VALUES (1,'ada')",
        ],
    );
    let mut b = Browser::new(vec![sqlite_connection("prod", &file)]);
    b.set_environments(production("prod"));
    key(&mut b, KeyCode::Enter);
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('p'));
    assert!(b.editable());
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Right);
    key(&mut b, KeyCode::Char('i'));
    for _ in 0.."ada".len() {
        key(&mut b, KeyCode::Backspace);
    }
    type_str(&mut b, "Ada");
    key(&mut b, KeyCode::Enter);
    key(&mut b, KeyCode::Char('W'));
    assert_eq!(b.view, View::Confirm, "production asks before committing");
    let stmts = b.pending_statements();
    assert_eq!(stmts.len(), 1);
    assert!(stmts[0].starts_with("UPDATE "), "{stmts:?}");
    key(&mut b, KeyCode::Enter);
    assert!(b.edits.is_empty(), "committed: {:?}", b.message);
    assert_eq!(b.grid.rows, vec![vec!["1".to_string(), "Ada".to_string()]]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T781: a pasted `sqlite:` URL fills the add form, and the saved connection
/// connects.
#[test]
fn pasted_sqlite_url_adds_a_working_connection() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-paste-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pasted app.db");
    seed(&file, &["CREATE TABLE t (a INTEGER)"]);
    let mut b = Browser::new(Vec::new());
    key(&mut b, KeyCode::Char('a'));
    let url = format!(
        "sqlite://{}?mode=rwc",
        file.display().to_string().replace(' ', "%20")
    );
    assert!(b.paste(&url));
    assert_eq!(b.form.kind, connect::Kind::Sqlite);
    assert_eq!(b.form.fields[0], "pasted app", "named after the file");
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.connections[0].file, file.display().to_string());
    assert!(b.take_dirty_connections().is_some());
    key(&mut b, KeyCode::Enter);
    assert_eq!(b.view, View::Workbench, "{:?}", b.message);
    assert!(b.tree.table_names().contains(&"t".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T782: `A` copies the result (statement, types for a preview, rows) and a
/// table's structure with its rows as Markdown.
#[test]
fn copy_for_ai_puts_markdown_on_the_clipboard() {
    let dir =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-db-copy-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ai.db");
    let mut seeds = vec![
        "CREATE TABLE ai_people (id INTEGER PRIMARY KEY, name TEXT NOT NULL)".to_string(),
        "CREATE INDEX ai_people_name ON ai_people (name)".to_string(),
    ];
    seeds.extend((1..=60).map(|i| format!("INSERT INTO ai_people VALUES ({i}, 'p{i}')")));
    let refs: Vec<&str> = seeds.iter().map(String::as_str).collect();
    seed(&file, &refs);
    let mut b = Browser::new(vec![sqlite_connection("ai", &file)]);
    key(&mut b, KeyCode::Enter);

    // A query result: statement, rows, capped at 50.
    type_str(&mut b, "SELECT id, name FROM ai_people ORDER BY id");
    key(&mut b, KeyCode::F(5));
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Char('A'));
    let md = vix::clipboard::get().unwrap();
    assert!(
        md.contains("```sql\nSELECT id, name FROM ai_people ORDER BY id\n```"),
        "{md}"
    );
    assert!(md.contains("| id | name |"), "{md}");
    assert!(md.contains("| 50 | p50 |"), "{md}");
    assert!(!md.contains("| 51 | p51 |"), "rows are capped at 50");

    // A table preview also carries the column types.
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Down);
    key(&mut b, KeyCode::Char('p'));
    b.focus = Pane::Results;
    key(&mut b, KeyCode::Char('A'));
    let md = vix::clipboard::get().unwrap();
    assert!(md.contains("| id | INTEGER |"), "{md}");
    assert!(md.contains("| name | TEXT |"), "{md}");

    // On the tree table: structure plus rows.
    b.focus = Pane::Tree;
    key(&mut b, KeyCode::Char('A'));
    let md = vix::clipboard::get().unwrap();
    assert!(md.starts_with("## `ai_people` (sqlite)"), "{md}");
    assert!(md.contains("ai_people_name"), "the index is listed: {md}");
    assert!(md.contains("| 1 | p1 |"), "preview rows follow: {md}");
    assert!(!md.contains("| 51 | p51 |"), "rows are capped at 50");
    let _ = std::fs::remove_dir_all(&dir);
}

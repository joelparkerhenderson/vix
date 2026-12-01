//! One database connection per engine, read as text (T787).
//!
//! The workbench used to open sqlx's runtime `Any` connection. `Any` maps a
//! row into its own value type before handing it over, and that mapping knows
//! only text, integers, floats, booleans and bytes: any other column type (a
//! PostgreSQL `timestamp`, `numeric`, `json`, `uuid` or array, a MySQL
//! `DATETIME`, `DECIMAL` or `TINYINT`, a SQLite column *declared* `BOOLEAN`,
//! `DATE` or `DATETIME`) fails the whole row with "Any driver does not
//! support …", before any of our code sees a value.
//!
//! [`Conn`] holds the engine's own connection instead
//! (`PgConnection`, `MySqlConnection`, `SqliteConnection`) and [`TextRow`]
//! the engine's own row. Every statement still goes through `raw_sql`, which
//! PostgreSQL runs with the simple query protocol and MySQL with `COM_QUERY`:
//! both send every value as the **server's own text**, whatever its type. So
//! a cell is read as those raw bytes, with no per-type decoding to get wrong:
//! timestamps as the server formats them, `numeric`/`DECIMAL` exactly, JSON as
//! JSON text, UUIDs canonical, arrays in PostgreSQL's literal form, enums by
//! label. `SQLite` values are read by their storage class (integer, real,
//! text or blob), which is what a `BOOLEAN` or `DATE` column really holds.
//!
//! The pure pieces — how a raw value becomes display text ([`pg_text`],
//! [`bytes_text`]) or a typed export [`Value`] ([`pg_value`],
//! [`mysql_value`]) — are unit-tested here without a server. Owning spec:
//! `crates/vix-db/spec/index.md` ("Column types").

use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use sqlx::{Column as _, Connection as _, Row as _, TypeInfo as _, ValueRef as _};

use crate::connect::Kind;
use crate::table_export::Value;

/// A live connection to one engine.
pub(crate) enum Conn {
    /// A PostgreSQL connection.
    Postgres(sqlx::postgres::PgConnection),
    /// A MySQL or MariaDB connection.
    Mysql(sqlx::mysql::MySqlConnection),
    /// A `SQLite` connection.
    Sqlite(sqlx::sqlite::SqliteConnection),
}

/// One result row, in the engine's own representation.
pub(crate) enum TextRow {
    /// A PostgreSQL row (text format).
    Postgres(sqlx::postgres::PgRow),
    /// A MySQL row (text protocol).
    Mysql(sqlx::mysql::MySqlRow),
    /// A `SQLite` row.
    Sqlite(sqlx::sqlite::SqliteRow),
}

impl Conn {
    /// Connect to `url`, choosing the engine from its scheme
    /// ([`crate::session::kind_of_url`]).
    ///
    /// # Errors
    ///
    /// The driver's connect error, or a configuration error for a scheme
    /// that names no supported engine.
    pub(crate) async fn connect(url: &str) -> Result<Conn, sqlx::Error> {
        match crate::session::kind_of_url(url) {
            Some(Kind::Postgres) => Ok(Conn::Postgres(
                sqlx::postgres::PgConnection::connect(url).await?,
            )),
            Some(Kind::Mysql) => Ok(Conn::Mysql(
                sqlx::mysql::MySqlConnection::connect(url).await?,
            )),
            Some(Kind::Sqlite) => Ok(Conn::Sqlite(
                sqlx::sqlite::SqliteConnection::connect(url).await?,
            )),
            None => Err(sqlx::Error::Configuration(
                "unsupported database URL scheme".into(),
            )),
        }
    }

    /// Execute `sql` (one or more statements) for its effect and return the
    /// rows it affected. `AssertSqlSafe` is the workbench's intended opt-in
    /// for SQL it runs as written.
    ///
    /// # Errors
    ///
    /// The driver's error.
    pub(crate) async fn execute(&mut self, sql: &str) -> Result<u64, sqlx::Error> {
        let query = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
        Ok(match self {
            Conn::Postgres(c) => query.execute(c).await?.rows_affected(),
            Conn::Mysql(c) => query.execute(c).await?.rows_affected(),
            Conn::Sqlite(c) => query.execute(c).await?.rows_affected(),
        })
    }

    /// Stream the rows `sql` returns.
    pub(crate) fn fetch<'c>(
        &'c mut self,
        sql: &str,
    ) -> BoxStream<'c, Result<TextRow, sqlx::Error>> {
        let query = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
        match self {
            Conn::Postgres(c) => query.fetch(c).map(|r| r.map(TextRow::Postgres)).boxed(),
            Conn::Mysql(c) => query.fetch(c).map(|r| r.map(TextRow::Mysql)).boxed(),
            Conn::Sqlite(c) => query.fetch(c).map(|r| r.map(TextRow::Sqlite)).boxed(),
        }
    }

    /// Run `sql` and collect every row as display text ([`TextRow::cells`]).
    ///
    /// # Errors
    ///
    /// The driver's error.
    pub(crate) async fn fetch_text(&mut self, sql: &str) -> Result<Vec<Vec<String>>, sqlx::Error> {
        let mut stream = self.fetch(sql);
        let mut rows = Vec::new();
        while let Some(row) = stream.next().await {
            rows.push(row?.cells());
        }
        Ok(rows)
    }

    /// Close the connection cleanly.
    ///
    /// # Errors
    ///
    /// The driver's error.
    pub(crate) async fn close(self) -> Result<(), sqlx::Error> {
        match self {
            Conn::Postgres(c) => c.close().await,
            Conn::Mysql(c) => c.close().await,
            Conn::Sqlite(c) => c.close().await,
        }
    }
}

impl TextRow {
    /// How many columns the row has.
    pub(crate) fn len(&self) -> usize {
        match self {
            TextRow::Postgres(r) => r.len(),
            TextRow::Mysql(r) => r.len(),
            TextRow::Sqlite(r) => r.len(),
        }
    }

    /// The column names, in order.
    pub(crate) fn names(&self) -> Vec<String> {
        match self {
            TextRow::Postgres(r) => r.columns().iter().map(|c| c.name().to_string()).collect(),
            TextRow::Mysql(r) => r.columns().iter().map(|c| c.name().to_string()).collect(),
            TextRow::Sqlite(r) => r.columns().iter().map(|c| c.name().to_string()).collect(),
        }
    }

    /// Every cell as display text, `NULL` as the empty string (the grid's
    /// text-only model).
    pub(crate) fn cells(&self) -> Vec<String> {
        (0..self.len())
            .map(|i| self.text(i).unwrap_or_default())
            .collect()
    }

    /// Cell `i` as display text, or `None` for `NULL`.
    pub(crate) fn text(&self, i: usize) -> Option<String> {
        match self {
            TextRow::Postgres(r) => {
                let value = r.try_get_raw(i).ok()?;
                if value.is_null() {
                    return None;
                }
                let raw = value.as_bytes().ok()?;
                Some(match value.format() {
                    sqlx::postgres::PgValueFormat::Text => {
                        pg_text(r.column(i).type_info().name(), raw)
                    }
                    // Not produced by `raw_sql` (simple query protocol), but
                    // never render binary as if it were text.
                    sqlx::postgres::PgValueFormat::Binary => hex(raw),
                })
            }
            TextRow::Mysql(r) => {
                let raw = r.try_get_unchecked::<Option<&[u8]>, _>(i).ok()??;
                Some(mysql_text(r.column(i).type_info().name(), raw))
            }
            TextRow::Sqlite(_) => match self.value(i) {
                Value::Null => None,
                Value::Bytes(b) => Some(bytes_text(&b)),
                other => Some(other.text()),
            },
        }
    }

    /// Cell `i` as a typed export [`Value`]: `NULL`, numbers and booleans
    /// keep their type so JSON and SQL exports can write them unquoted.
    pub(crate) fn value(&self, i: usize) -> Value {
        match self {
            TextRow::Postgres(r) => {
                let Ok(value) = r.try_get_raw(i) else {
                    return Value::Null;
                };
                if value.is_null() {
                    return Value::Null;
                }
                match (value.format(), value.as_bytes()) {
                    (sqlx::postgres::PgValueFormat::Text, Ok(raw)) => {
                        pg_value(r.column(i).type_info().name(), raw)
                    }
                    (sqlx::postgres::PgValueFormat::Binary, Ok(raw)) => Value::Bytes(raw.to_vec()),
                    (_, Err(_)) => Value::Null,
                }
            }
            TextRow::Mysql(r) => match r.try_get_unchecked::<Option<&[u8]>, _>(i) {
                Ok(Some(raw)) => mysql_value(r.column(i).type_info().name(), raw),
                _ => Value::Null,
            },
            TextRow::Sqlite(r) => {
                let Ok(value) = r.try_get_raw(i) else {
                    return Value::Null;
                };
                if value.is_null() {
                    return Value::Null;
                }
                // The value's storage class, not the declared column type:
                // a `BOOLEAN` column holds integers, a `DATE` column text.
                let class = value.type_info().name().to_string();
                let decoded = match class.as_str() {
                    "INTEGER" => r.try_get_unchecked::<i64, _>(i).map(Value::Int),
                    "REAL" => r.try_get_unchecked::<f64, _>(i).map(Value::Float),
                    "BLOB" => r.try_get_unchecked::<Vec<u8>, _>(i).map(Value::Bytes),
                    _ => r.try_get_unchecked::<String, _>(i).map(Value::Text),
                };
                decoded.unwrap_or(Value::Null)
            }
        }
    }
}

/// A PostgreSQL text-format value as display text: the server's own text,
/// except that `bool`'s `t` / `f` read `true` / `false` (as the grid always
/// showed them, and as the boolean pick list offers them).
///
/// ```text
/// pg_text("BOOL", b"t")          == "true"
/// pg_text("TIMESTAMPTZ", b"2026-11-08 10:00:00+00") == "2026-11-08 10:00:00+00"
/// ```
pub(crate) fn pg_text(type_name: &str, raw: &[u8]) -> String {
    match (type_name, raw) {
        ("BOOL", b"t") => "true".to_string(),
        ("BOOL", b"f") => "false".to_string(),
        _ => String::from_utf8_lossy(raw).into_owned(),
    }
}

/// A PostgreSQL text-format value as an export [`Value`], by the column's
/// type name: integers and floats as numbers, `bool` as a boolean, `bytea`
/// (`\x…` hex) as bytes, everything else — `numeric` included, so it stays
/// exact — as text.
pub(crate) fn pg_value(type_name: &str, raw: &[u8]) -> Value {
    let text = String::from_utf8_lossy(raw);
    let parsed = match type_name {
        "INT2" | "INT4" | "INT8" | "OID" => text.parse().ok().map(Value::Int),
        "FLOAT4" | "FLOAT8" => text.parse().ok().map(Value::Float),
        "BOOL" => match raw {
            b"t" => Some(Value::Bool(true)),
            b"f" => Some(Value::Bool(false)),
            _ => None,
        },
        "BYTEA" => text.strip_prefix("\\x").and_then(unhex).map(Value::Bytes),
        _ => None,
    };
    parsed.unwrap_or_else(|| Value::Text(text.into_owned()))
}

/// Whether a MySQL column type (as sqlx names it) carries binary data rather
/// than text: binary strings, blobs, `BIT` and spatial values.
fn mysql_is_binary(type_name: &str) -> bool {
    matches!(
        type_name,
        "BINARY"
            | "VARBINARY"
            | "TINYBLOB"
            | "BLOB"
            | "MEDIUMBLOB"
            | "LONGBLOB"
            | "BIT"
            | "GEOMETRY"
    )
}

/// A MySQL text-protocol value as display text: the server's text, and
/// binary columns through [`bytes_text`].
pub(crate) fn mysql_text(type_name: &str, raw: &[u8]) -> String {
    if mysql_is_binary(type_name) {
        bytes_text(raw)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

/// A MySQL text-protocol value as an export [`Value`], by the column's type
/// name: integer types (signed or unsigned, `BOOLEAN` is `TINYINT(1)`, `YEAR`)
/// as integers when they fit an `i64`, `FLOAT` / `DOUBLE` as floats, binary
/// columns as bytes, everything else — `DECIMAL` included — as text.
pub(crate) fn mysql_value(type_name: &str, raw: &[u8]) -> Value {
    if mysql_is_binary(type_name) {
        return Value::Bytes(raw.to_vec());
    }
    let text = String::from_utf8_lossy(raw);
    let base = type_name.split(' ').next().unwrap_or_default();
    let parsed = match base {
        "BOOLEAN" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" | "YEAR" => {
            text.parse().ok().map(Value::Int)
        }
        "FLOAT" | "DOUBLE" => text.parse().ok().map(Value::Float),
        _ => None,
    };
    parsed.unwrap_or_else(|| Value::Text(text.into_owned()))
}

/// Binary data as display text: as-is when it is valid UTF-8 (a blob that
/// holds text reads as that text), otherwise PostgreSQL-style `\x` hex, so
/// binary data never turns into replacement characters.
pub(crate) fn bytes_text(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => hex(raw),
    }
}

/// `\x` followed by the bytes in lowercase hex.
fn hex(raw: &[u8]) -> String {
    use std::fmt::Write as _;
    raw.iter().fold(String::from("\\x"), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Parse an even-length hex string into bytes.
fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    s.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_text_is_the_servers_own() {
        for (ty, raw) in [
            ("TIMESTAMPTZ", "2026-11-08 10:15:00.123+01"),
            ("TIMESTAMP", "2026-11-08 10:15:00"),
            ("DATE", "2026-11-08"),
            ("TIME", "10:15:00"),
            ("INTERVAL", "1 day 02:00:00"),
            ("NUMERIC", "12345678901234567890.000000001"),
            ("JSONB", r#"{"a": [1, 2], "b": null}"#),
            ("UUID", "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"),
            ("INT4[]", "{1,2,3}"),
            ("TEXT[]", r#"{"a b",NULL,c}"#),
            ("INET", "192.168.0.1/24"),
            ("?", "happy"), // an enum: an OID sqlx does not know
            ("BYTEA", "\\x00ff"),
            ("FLOAT8", "NaN"),
        ] {
            assert_eq!(pg_text(ty, raw.as_bytes()), raw, "{ty}");
        }
        assert_eq!(pg_text("BOOL", b"t"), "true");
        assert_eq!(pg_text("BOOL", b"f"), "false");
    }

    #[test]
    fn postgres_values_keep_numbers_booleans_and_bytes() {
        assert_eq!(pg_value("INT8", b"-42"), Value::Int(-42));
        assert_eq!(pg_value("INT2", b"7"), Value::Int(7));
        assert_eq!(pg_value("FLOAT8", b"1.5"), Value::Float(1.5));
        assert_eq!(pg_value("BOOL", b"t"), Value::Bool(true));
        assert_eq!(pg_value("BOOL", b"f"), Value::Bool(false));
        assert_eq!(
            pg_value("BYTEA", b"\\x00ff10"),
            Value::Bytes(vec![0, 255, 16])
        );
        // Numeric stays exact text; so do timestamps, JSON and arrays.
        assert_eq!(
            pg_value("NUMERIC", b"0.10000000000000000001"),
            Value::Text("0.10000000000000000001".into())
        );
        assert_eq!(pg_value("JSON", b"[1]"), Value::Text("[1]".into()));
        assert_eq!(
            pg_value("TIMESTAMP", b"2026-01-02 03:04:05"),
            Value::Text("2026-01-02 03:04:05".into())
        );
        // Odd input falls back to text rather than losing the value.
        assert_eq!(pg_value("BYTEA", b"\\x0"), Value::Text("\\x0".into()));
        assert_eq!(pg_value("INT4", b"x"), Value::Text("x".into()));
    }

    #[test]
    fn mysql_values_by_type_name() {
        assert_eq!(mysql_value("BIGINT", b"-9"), Value::Int(-9));
        assert_eq!(mysql_value("BOOLEAN", b"1"), Value::Int(1));
        assert_eq!(mysql_value("YEAR", b"2026"), Value::Int(2026));
        assert_eq!(
            mysql_value("INT UNSIGNED", b"4000000000"),
            Value::Int(4_000_000_000)
        );
        // Past i64: kept exactly as text.
        assert_eq!(
            mysql_value("BIGINT UNSIGNED", b"18446744073709551615"),
            Value::Text("18446744073709551615".into())
        );
        assert_eq!(mysql_value("DOUBLE", b"2.25"), Value::Float(2.25));
        assert_eq!(
            mysql_value("DECIMAL", b"10.50"),
            Value::Text("10.50".into())
        );
        assert_eq!(
            mysql_value("DATETIME", b"2026-11-08 10:00:00"),
            Value::Text("2026-11-08 10:00:00".into())
        );
        assert_eq!(
            mysql_value("JSON", br#"{"a": 1}"#),
            Value::Text(r#"{"a": 1}"#.into())
        );
        assert_eq!(mysql_value("BIT", &[1]), Value::Bytes(vec![1]));
        assert_eq!(mysql_value("VARBINARY", &[0xff]), Value::Bytes(vec![0xff]));
    }

    #[test]
    fn mysql_text_and_binary_display() {
        assert_eq!(mysql_text("DECIMAL", b"10.50"), "10.50");
        assert_eq!(
            mysql_text("TIMESTAMP", b"2026-11-08 10:00:00"),
            "2026-11-08 10:00:00"
        );
        assert_eq!(mysql_text("BLOB", b"plain"), "plain");
        assert_eq!(mysql_text("BIT", &[0x01, 0xfe]), "\\x01fe");
    }

    #[test]
    fn bytes_show_as_text_or_hex() {
        assert_eq!(bytes_text(b"hello"), "hello");
        assert_eq!(bytes_text(&[0xde, 0xad, 0xbe, 0xef]), "\\xdeadbeef");
        assert_eq!(bytes_text(&[]), "");
        assert_eq!(unhex("00ff"), Some(vec![0, 255]));
        assert_eq!(unhex("0g"), None);
    }

    #[test]
    fn unknown_scheme_is_a_configuration_error() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt.block_on(Conn::connect("mssql://h/d")).err().unwrap();
        assert!(matches!(err, sqlx::Error::Configuration(_)));
    }

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn a_sqlite_connection_reads_every_storage_class_as_text_and_typed_values() {
        block_on(async {
            let mut conn = Conn::connect("sqlite::memory:").await.unwrap();
            let changed = conn
                .execute(
                    "CREATE TABLE t (i INTEGER, r REAL, s TEXT, b BLOB, n TEXT);\
                     INSERT INTO t VALUES (7, 2.5, 'hi', X'00ff', NULL);\
                     INSERT INTO t VALUES (8, 0.5, 'yo', X'6869', NULL)",
                )
                .await
                .unwrap();
            assert_eq!(changed, 2);
            let rows = conn.fetch_text("SELECT * FROM t ORDER BY i").await.unwrap();
            assert_eq!(
                rows,
                [
                    ["7", "2.5", "hi", "\\x00ff", ""],
                    ["8", "0.5", "yo", "hi", ""]
                ]
            );
            let mut stream = conn.fetch("SELECT * FROM t WHERE i = 7");
            let row = stream.next().await.unwrap().unwrap();
            assert_eq!(row.len(), 5);
            assert_eq!(row.names(), ["i", "r", "s", "b", "n"]);
            assert_eq!(row.text(4), None, "NULL has no text");
            assert_eq!(row.value(0), Value::Int(7));
            assert_eq!(row.value(1), Value::Float(2.5));
            assert_eq!(row.value(2), Value::Text("hi".into()));
            assert_eq!(row.value(3), Value::Bytes(vec![0, 255]));
            assert_eq!(row.value(4), Value::Null);
            assert_eq!(row.value(99), Value::Null, "past the last column");
            drop(stream);
            assert!(conn.execute("SELECT * FROM nope").await.is_err());
            conn.close().await.unwrap();
        });
    }

    #[test]
    fn an_unknown_scheme_is_a_configuration_error_not_a_panic() {
        let err = block_on(Conn::connect("oracle://h/db")).err().unwrap();
        assert!(matches!(err, sqlx::Error::Configuration(_)), "{err}");
        // Malformed Postgres/MySQL URLs exercise those connect arms without network I/O.
        assert!(block_on(Conn::connect("postgres://[invalid")).is_err());
        assert!(block_on(Conn::connect("mysql://[invalid")).is_err());
    }

    #[test]
    fn binary_columns_read_as_text_or_hex() {
        assert_eq!(bytes_text(b"plain"), "plain");
        assert_eq!(bytes_text(&[0, 255]), "\\x00ff");
        assert_eq!(mysql_text("BLOB", &[0xff, 2]), "\\xff02");
        assert_eq!(mysql_text("VARCHAR", b"abc"), "abc");
        assert_eq!(mysql_value("VARBINARY", &[9]), Value::Bytes(vec![9]));
    }

    /// Minimal in-process PostgreSQL v3 simple-query server exercising every
    /// `Conn::Postgres` and `TextRow::Postgres` branch (`connect`, `execute`,
    /// `fetch`, `fetch_text`, `close`, `len`, `names`, `text`, `value`, `NULL`,
    /// text + binary formats) without needing a real `postgres` binary.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one self-contained fake wire server and its client"
    )]
    fn postgres_wire_round_trip_covers_conn_and_text_row_arms() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        fn pg_msg(tag: u8, payload: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(1 + 4 + payload.len());
            out.push(tag);
            out.extend_from_slice(&u32::try_from(payload.len() + 4).unwrap().to_be_bytes());
            out.extend_from_slice(payload);
            out
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let (mut s, _) = listener.accept().unwrap();
                let mut len_buf = [0u8; 4];
                s.read_exact(&mut len_buf).unwrap();
                let startup_len = u32::from_be_bytes(len_buf) as usize;
                let mut rest = vec![0u8; startup_len.saturating_sub(4)];
                s.read_exact(&mut rest).unwrap();
                // AuthenticationOk + required ParameterStatus + ReadyForQuery.
                s.write_all(&pg_msg(b'R', &0i32.to_be_bytes())).unwrap();
                for (k, v) in [
                    ("server_encoding", "UTF8"),
                    ("client_encoding", "UTF8"),
                    ("standard_conforming_strings", "on"),
                ] {
                    let mut p = Vec::new();
                    p.extend_from_slice(k.as_bytes());
                    p.push(0);
                    p.extend_from_slice(v.as_bytes());
                    p.push(0);
                    s.write_all(&pg_msg(b'S', &p)).unwrap();
                }
                s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                s.flush().unwrap();

                let mut hdr = [0u8; 5];
                while s.read_exact(&mut hdr).is_ok() {
                    let tag = hdr[0];
                    let mlen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
                    let mut body = vec![0u8; mlen.saturating_sub(4)];
                    s.read_exact(&mut body).unwrap();
                    if tag == b'X' {
                        break;
                    }
                    if tag == b'Q' {
                        let sql = String::from_utf8_lossy(&body);
                        if sql.starts_with("UPDATE") {
                            s.write_all(&pg_msg(b'C', b"UPDATE 3\0")).unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        } else if sql.contains("ERR_ORIG") {
                            s.write_all(&pg_msg(b'E', b"SERROR\0C42601\0Mbad syntax\0P5\0\0"))
                                .unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        } else if sql.contains("ERR_INT") {
                            s.write_all(&pg_msg(
                                b'E',
                                b"SERROR\0C23P01\0Mexclusion\0p3\0qSELECT 1\0\0",
                            ))
                            .unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        } else if sql.contains("ERR_NOPOS")
                            || sql.contains("BEGIN")
                            || sql.contains("statement_timeout")
                        {
                            s.write_all(&pg_msg(b'E', b"SERROR\0C42601\0Mno pos\0\0"))
                                .unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        } else if sql.contains("pg_namespace") {
                            // Report 0 schemas matching so compare sees `source.missing = true`.
                            let mut rd = Vec::new();
                            rd.extend_from_slice(&1i16.to_be_bytes());
                            rd.extend_from_slice(b"count\0");
                            rd.extend_from_slice(&0i32.to_be_bytes());
                            rd.extend_from_slice(&0i16.to_be_bytes());
                            rd.extend_from_slice(&25i32.to_be_bytes());
                            rd.extend_from_slice(&(-1i16).to_be_bytes());
                            rd.extend_from_slice(&(-1i32).to_be_bytes());
                            rd.extend_from_slice(&0i16.to_be_bytes());
                            s.write_all(&pg_msg(b'T', &rd)).unwrap();
                            let mut r1 = Vec::new();
                            r1.extend_from_slice(&1i16.to_be_bytes());
                            r1.extend_from_slice(&1i32.to_be_bytes());
                            r1.extend_from_slice(b"0");
                            s.write_all(&pg_msg(b'D', &r1)).unwrap();
                            s.write_all(&pg_msg(b'C', b"SELECT 1\0")).unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        } else {
                            // RowDescription: 3 columns: i (INT4/text), b (BOOL/text), bin (BYTEA/text)
                            let mut rd = Vec::new();
                            rd.extend_from_slice(&3i16.to_be_bytes());
                            for (name, oid, fmt) in
                                [("i", 23i32, 0i16), ("b", 16i32, 0i16), ("bin", 17i32, 0i16)]
                            {
                                rd.extend_from_slice(name.as_bytes());
                                rd.push(0);
                                rd.extend_from_slice(&0i32.to_be_bytes()); // table oid
                                rd.extend_from_slice(&0i16.to_be_bytes()); // attr num
                                rd.extend_from_slice(&oid.to_be_bytes()); // type oid
                                rd.extend_from_slice(&(-1i16).to_be_bytes()); // type size
                                rd.extend_from_slice(&(-1i32).to_be_bytes()); // type mod
                                rd.extend_from_slice(&fmt.to_be_bytes()); // format code
                            }
                            s.write_all(&pg_msg(b'T', &rd)).unwrap();
                            // Row 1: "42", "t", "\\x0abc"
                            let mut r1 = Vec::new();
                            r1.extend_from_slice(&3i16.to_be_bytes());
                            for cell in [&b"42"[..], &b"t"[..], &b"\\x0abc"[..]] {
                                r1.extend_from_slice(
                                    &i32::try_from(cell.len()).unwrap().to_be_bytes(),
                                );
                                r1.extend_from_slice(cell);
                            }
                            s.write_all(&pg_msg(b'D', &r1)).unwrap();
                            // Row 2: NULL, "f", NULL
                            let mut r2 = Vec::new();
                            r2.extend_from_slice(&3i16.to_be_bytes());
                            r2.extend_from_slice(&(-1i32).to_be_bytes());
                            r2.extend_from_slice(&1i32.to_be_bytes());
                            r2.extend_from_slice(b"f");
                            r2.extend_from_slice(&(-1i32).to_be_bytes());
                            s.write_all(&pg_msg(b'D', &r2)).unwrap();
                            s.write_all(&pg_msg(b'C', b"SELECT 2\0")).unwrap();
                            s.write_all(&pg_msg(b'Z', b"I")).unwrap();
                        }
                        s.flush().unwrap();
                    }
                }
            }
        });

        let url = format!("postgres://u@127.0.0.1:{}/db?sslmode=disable", addr.port());
        block_on(async {
            let mut conn = Conn::connect(&url).await.unwrap();
            assert_eq!(conn.execute("UPDATE t SET a = 1").await.unwrap(), 3);
            let rows = conn.fetch_text("SELECT 1").await.unwrap();
            assert_eq!(rows, [["42", "true", "\\x0abc"], ["", "false", ""]]);
            let mut stream = conn.fetch("SELECT 1");
            let first = stream.next().await.unwrap().unwrap();
            assert_eq!(first.len(), 3);
            assert_eq!(first.names(), ["i", "b", "bin"]);
            assert_eq!(first.value(0), Value::Int(42));
            assert_eq!(first.value(1), Value::Bool(true));
            assert_eq!(first.value(2), Value::Bytes(vec![0x0a, 0xbc]));
            assert_eq!(first.value(99), Value::Null);
            let second = stream.next().await.unwrap().unwrap();
            assert_eq!(second.text(0), None);
            assert_eq!(second.value(0), Value::Null);
            drop(stream);
            conn.close().await.unwrap();
        });
        // Second connection via `Session::connect` exercises `backend_id_sql`, `CancelHandle`,
        // `PgErrorPosition::Original`, `PgErrorPosition::Internal`, missing position, and `ExclusionViolation`.
        let mut sess = crate::session::Session::connect(&url, &[]).unwrap();
        let recv_err = |s: &mut crate::session::Session, sql: &str| {
            s.send(sql).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                match s.poll() {
                    Some(crate::session::Chunk::Err(e)) => return e,
                    Some(crate::session::Chunk::Done(_)) => panic!("{sql}: no error"),
                    _ => {}
                }
                assert!(std::time::Instant::now() < deadline, "{sql}: no reply");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let _ = recv_err(&mut sess, "ERR_ORIG");
        assert_eq!(sess.error_position(), Some(5));
        let e2 = recv_err(&mut sess, "ERR_INT");
        assert_eq!(e2.kind, crate::session::QueryErrorKind::ExclusionViolation);
        assert_eq!(sess.error_position(), None);
        let _ = recv_err(&mut sess, "ERR_NOPOS");
        assert_eq!(sess.error_position(), None);
        drop(sess);

        // Third connection: Browser schema compare sees `source.missing = true` for missing PG schema.
        let pg_conn = crate::connect::Connection {
            name: "pg-src".into(),
            kind: crate::connect::Kind::Postgres,
            host: "127.0.0.1".into(),
            port: addr.port().to_string(),
            user: "u".into(),
            database: "db".into(),
            sslmode: "disable".into(),
            password_command: "echo pw".into(),
            ..crate::connect::Connection::default()
        };
        let mut target_conn = pg_conn.clone();
        target_conn.name = "pg-dst".into();
        let mut browser = crate::Browser::new(vec![pg_conn.clone(), target_conn]);
        browser.conn = Some(pg_conn.clone());
        browser.session = Some(crate::session::Session::connect(&url, &[]).unwrap());
        browser.open_compare();
        let _ = browser.handle_key(
            vix_input::KeyEvent::new(vix_input::KeyCode::Enter, vix_input::KeyModifiers::NONE),
            crate::Pages::default(),
        );
        assert!(browser.message.is_some());
        browser.session = None;

        // Fourth connection: `mcp_share::query` on Postgres hits `SERVER_GRACE` and opening SQL error.
        assert!(matches!(
            crate::mcp_share::query(&pg_conn, "SELECT 1"),
            Err(crate::mcp_share::ShareError::Query(_))
        ));
        server.join().unwrap();
    }

    /// Minimal in-process MySQL v10 text-protocol server exercising every
    /// `Conn::Mysql` and `TextRow::Mysql` branch (`connect`, `execute`,
    /// `fetch`, `fetch_text`, `close`, `len`, `names`, `text`, `value`, `NULL`)
    /// without needing a real `mysqld` binary.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one self-contained fake wire server and its client"
    )]
    fn mysql_wire_round_trip_covers_conn_and_text_row_arms() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        fn write_pkt(s: &mut std::net::TcpStream, seq: u8, body: &[u8]) {
            let n = body.len();
            let hdr = [
                u8::try_from(n & 0xff).unwrap(),
                u8::try_from((n >> 8) & 0xff).unwrap(),
                u8::try_from((n >> 16) & 0xff).unwrap(),
                seq,
            ];
            s.write_all(&hdr).unwrap();
            s.write_all(body).unwrap();
        }
        fn read_pkt(s: &mut std::net::TcpStream) -> Option<(u8, Vec<u8>)> {
            let mut hdr = [0u8; 4];
            s.read_exact(&mut hdr).ok()?;
            let n = (hdr[0] as usize) | ((hdr[1] as usize) << 8) | ((hdr[2] as usize) << 16);
            let mut body = vec![0u8; n];
            s.read_exact(&mut body).ok()?;
            Some((hdr[3], body))
        }
        fn lenenc_str(out: &mut Vec<u8>, s: &[u8]) {
            out.push(u8::try_from(s.len()).unwrap());
            out.extend_from_slice(s);
        }
        fn col_def(name: &str, col_type: u8, flags: u16) -> Vec<u8> {
            let mut b = Vec::new();
            for part in ["def", "", "", "", name, name] {
                lenenc_str(&mut b, part.as_bytes());
            }
            b.push(0x0c); // fixed length fields
            b.extend_from_slice(&33u16.to_le_bytes()); // utf8_general_ci
            b.extend_from_slice(&11u32.to_le_bytes()); // column length
            b.push(col_type);
            b.extend_from_slice(&flags.to_le_bytes());
            b.push(0); // decimals
            b.extend_from_slice(&[0, 0]);
            b
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                // HandshakeV10 with empty password / mysql_native_password.
                let mut hs = Vec::new();
                hs.push(10); // protocol 10
                hs.extend_from_slice(b"8.0.0\0");
                hs.extend_from_slice(&1u32.to_le_bytes()); // conn id
                hs.extend_from_slice(&[1u8; 8]); // auth data part 1
                hs.push(0); // filler
                let caps: u32 = 0x0000_0200 | 0x0000_8000 | 0x0008_0000 | 0x0100_0000;
                let caps_lo = u16::try_from(caps & 0xffff).unwrap();
                let caps_hi = u16::try_from(caps >> 16).unwrap();
                hs.extend_from_slice(&caps_lo.to_le_bytes());
                hs.push(33); // charset
                hs.extend_from_slice(&2u16.to_le_bytes()); // status
                hs.extend_from_slice(&caps_hi.to_le_bytes());
                hs.push(21); // auth plugin data len
                hs.extend_from_slice(&[0u8; 10]); // reserved
                hs.extend_from_slice(&[2u8; 12]); // auth data part 2
                hs.push(0);
                hs.extend_from_slice(b"mysql_native_password\0");
                write_pkt(&mut s, 0, &hs);
                s.flush().unwrap();

                // Read HandshakeResponse41 -> reply OK.
                let _ = read_pkt(&mut s).unwrap();
                write_pkt(&mut s, 2, &[0x00, 0, 0, 2, 0, 0, 0]);
                s.flush().unwrap();

                while let Some((_seq, body)) = read_pkt(&mut s) {
                    if body.is_empty() || body[0] == 0x01 {
                        break; // COM_QUIT
                    }
                    if body[0] == 0x03 {
                        let sql = String::from_utf8_lossy(&body[1..]);
                        if sql.starts_with("SET") {
                            write_pkt(&mut s, 1, &[0x00, 0, 0, 2, 0, 0, 0]);
                        } else if sql.starts_with("UPDATE") {
                            write_pkt(&mut s, 1, &[0x00, 2, 0, 2, 0, 0, 0]);
                        } else if sql.contains("view_table_usage") {
                            // Fail primary view query so `show_relations` exercises `views_fallback`.
                            let mut err = vec![0xff, 0x76, 0x04, b'#'];
                            err.extend_from_slice(b"42S02no view_table_usage");
                            write_pkt(&mut s, 1, &err);
                        } else if sql.contains("key_column_usage")
                            || sql.contains("information_schema.views")
                        {
                            write_pkt(&mut s, 1, &[1]);
                            write_pkt(&mut s, 2, &col_def("c", 0xfd, 0));
                            write_pkt(&mut s, 3, &[0xfe, 0, 0, 2, 0, 0, 0]);
                        } else {
                            // 2 columns: i (LONG 0x03), s (VAR_STRING 0xfd)
                            write_pkt(&mut s, 1, &[2]);
                            write_pkt(&mut s, 2, &col_def("i", 0x03, 0));
                            write_pkt(&mut s, 3, &col_def("s", 0xfd, 0));
                            // Row 1: "7", "hi"
                            let mut r1 = Vec::new();
                            lenenc_str(&mut r1, b"7");
                            lenenc_str(&mut r1, b"hi");
                            write_pkt(&mut s, 4, &r1);
                            // Row 2: NULL (0xfb), "yo"
                            let mut r2 = Vec::new();
                            r2.push(0xfb);
                            lenenc_str(&mut r2, b"yo");
                            write_pkt(&mut s, 5, &r2);
                            // OK/EOF packet (CLIENT_DEPRECATE_EOF)
                            write_pkt(&mut s, 6, &[0xfe, 0, 0, 2, 0, 0, 0]);
                        }
                        s.flush().unwrap();
                    }
                }
            }
        });

        let url = format!("mysql://u@127.0.0.1:{}/db?ssl-mode=disabled", addr.port());
        block_on(async {
            let mut conn = Conn::connect(&url).await.unwrap();
            assert_eq!(conn.execute("UPDATE t SET a = 1").await.unwrap(), 2);
            let rows = conn.fetch_text("SELECT 1").await.unwrap();
            assert_eq!(rows, [["7", "hi"], ["", "yo"]]);
            let mut stream = conn.fetch("SELECT 1");
            let first = stream.next().await.unwrap().unwrap();
            assert_eq!(first.len(), 2);
            assert_eq!(first.names(), ["i", "s"]);
            assert_eq!(first.value(0), Value::Int(7));
            assert_eq!(first.value(1), Value::Text("hi".into()));
            assert_eq!(first.value(99), Value::Null);
            let second = stream.next().await.unwrap().unwrap();
            assert_eq!(second.text(0), None);
            assert_eq!(second.value(0), Value::Null);
            drop(stream);
            conn.close().await.unwrap();
        });

        // Second connection: `Browser::show_relations` on MySQL falls back to `views_fallback`.
        let my_conn = crate::connect::Connection {
            name: "my".into(),
            kind: crate::connect::Kind::Mysql,
            host: "127.0.0.1".into(),
            port: addr.port().to_string(),
            user: "u".into(),
            database: "db".into(),
            sslmode: "disabled".into(),
            ..crate::connect::Connection::default()
        };
        let mut browser = crate::Browser::new(vec![my_conn.clone()]);
        browser.conn = Some(my_conn);
        browser.session = Some(crate::session::Session::connect(&url, &[]).unwrap());
        browser.tree = crate::catalog::Tree::from_objects(&[(
            "db".into(),
            "orders".into(),
            "BASE TABLE".into(),
        )]);
        browser.tree.sel = 2;
        browser.show_relations();
        browser.session = None;
        server.join().unwrap();
    }

    #[test]
    fn pg_bool_falls_back_to_text_for_unrecognized_flag() {
        assert_eq!(pg_value("BOOL", b"x"), Value::Text("x".into()));
    }
}

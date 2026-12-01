//! The workbench's SQL query editor buffer.
//!
//! A small plain-text editor (lines, cursor, scroll) specialized for SQL:
//! it can find the statement under the cursor — splitting on top-level
//! semicolons, ignoring those inside strings and comments — so Ctrl+Enter /
//! F5 executes only that statement and Alt+Shift+F formats only it
//! (`spec/index.md`: "Execute at Cursor", "Respects Semicolons").
//!
//! # Coordinates
//!
//! The cursor is `(row, col)` where `col` counts **chars**, not bytes, so
//! non-ASCII SQL edits correctly; the private `byte_col` converts when
//! slicing a line. Statement spans from [`statement_spans`] are likewise
//! **char offsets** into [`Query::text`] (lines joined with `\n`), which is
//! what [`Query::cursor_offset`] returns, so the two compare directly.
//!
//! The module also hosts [`is_write_statement`], the client-side guard behind
//! the read-only default and the write-confirmation prompt; it is a
//! conservative lexical scan, not a SQL parser. Owning spec:
//! `crates/vix-db/spec/index.md`.

/// The char at `i`, or NUL past the end: the end-of-text sentinel (the scanners
/// stop at the end before reading it).
fn ch(chars: &[char], i: usize) -> char {
    chars.get(i).copied().unwrap_or('\0')
}

/// The chars between `from` and `to`; empty for a range that is not inside `chars`.
fn span(chars: &[char], from: usize, to: usize) -> &[char] {
    chars.get(from..to).unwrap_or(&[])
}

/// `from + step`; an index past the top of `usize` is past any text.
fn ahead(from: usize, step: usize) -> usize {
    add_or(from, step, usize::MAX)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// The query editor: lines of SQL plus cursor and scroll state.
///
/// Invariant: `lines` is never empty and `row`/`col` always address a valid
/// position (each mutator re-clamps), so indexing `lines[row]` cannot panic.
#[derive(Debug, Clone)]
pub struct Query {
    /// Buffer lines; always at least one (possibly empty) line.
    lines: Vec<String>,
    /// Cursor line index.
    pub row: usize,
    /// Cursor char column within the line.
    pub col: usize,
    /// First visible line.
    pub scroll: usize,
}

impl Default for Query {
    fn default() -> Self {
        Query {
            lines: vec![String::new()],
            row: 0,
            col: 0,
            scroll: 0,
        }
    }
}

impl Query {
    /// A buffer holding `text` (split on `\n`; a trailing `\r` is dropped
    /// from each line), with the cursor at the start — how a `.sql` file or
    /// an editor buffer is loaded into the workbench (T786).
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::editor::Query;
    /// let q = Query::from_text("select 1;\r\nselect 2;");
    /// assert_eq!(q.lines(), ["select 1;", "select 2;"]);
    /// assert_eq!((q.row, q.col), (0, 0));
    /// ```
    #[must_use]
    pub fn from_text(text: &str) -> Query {
        Query {
            lines: text
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .collect(),
            ..Query::default()
        }
    }

    /// The buffer lines.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The whole buffer as one string.
    #[must_use]
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// Insert `c` at the cursor and advance past it. A `\n` is not handled
    /// specially here; use [`Query::newline`] to split lines.
    pub fn insert_char(&mut self, c: char) {
        let col = self.byte_col();
        if let Some(line) = self.lines.get_mut(self.row) {
            line.insert(col, c);
            self.col = ahead(self.col, 1);
        }
    }

    /// Replace the chars from `start` to the cursor on the current line with
    /// `text` (autocomplete acceptance), leaving the cursor after it.
    pub fn replace_prefix(&mut self, start: usize, text: &str) {
        let head: String = self.line().chars().take(start).collect();
        let tail: String = self.line().chars().skip(self.col).collect();
        if let Some(line) = self.lines.get_mut(self.row) {
            *line = format!("{head}{text}{tail}");
            self.col = ahead(start, text.chars().count());
        }
    }

    /// Split the current line at the cursor.
    pub fn newline(&mut self) {
        let col = self.byte_col();
        let Some(line) = self.lines.get_mut(self.row) else {
            return;
        };
        let rest = line.split_off(col);
        let below = ahead(self.row, 1).min(self.lines.len());
        self.lines.insert(below, rest);
        self.row = below;
        self.col = 0;
    }

    /// Delete the char before the cursor (joining lines at column 0).
    pub fn backspace(&mut self) {
        if self.col > 0 {
            self.col = sub_or(self.col, 1, 0);
            self.remove_char_at_cursor();
        } else if self.row > 0 && self.row < self.lines.len() {
            let line = self.lines.remove(self.row);
            self.row = sub_or(self.row, 1, 0);
            self.col = self.line_chars();
            if let Some(above) = self.lines.get_mut(self.row) {
                above.push_str(&line);
            }
        }
    }

    /// Delete the char under the cursor (joining lines at end of line).
    pub fn delete(&mut self) {
        if self.col < self.line_chars() {
            self.remove_char_at_cursor();
        } else if ahead(self.row, 1) < self.lines.len() {
            let next = self.lines.remove(ahead(self.row, 1));
            if let Some(line) = self.lines.get_mut(self.row) {
                line.push_str(&next);
            }
        }
    }

    /// Move the cursor one step in the given direction, clamped.
    ///
    /// `dx`/`dy` are signed step counts. Pure horizontal moves (`dy == 0`)
    /// wrap across line boundaries (left at column 0 goes to the previous
    /// line's end); vertical moves keep the column, clamped to the new line.
    pub fn arrow(&mut self, dx: isize, dy: isize) {
        if dy < 0 {
            self.row = sub_or(self.row, dy.unsigned_abs(), 0);
        } else {
            self.row = ahead(self.row, dy.unsigned_abs()).min(self.last_row());
        }
        if dx < 0 {
            if self.col == 0 && self.row > 0 && dy == 0 {
                self.row = sub_or(self.row, 1, 0);
                self.col = self.line_chars();
            } else {
                self.col = sub_or(self.col, dx.unsigned_abs(), 0);
            }
        } else if dx > 0 {
            let len = self.line_chars();
            if self.col >= len && ahead(self.row, 1) < self.lines.len() && dy == 0 {
                self.row = ahead(self.row, 1);
                self.col = 0;
            } else {
                self.col = ahead(self.col, dx.unsigned_abs()).min(len);
            }
        }
        self.col = self.col.min(self.line_chars());
    }

    /// Move the cursor to the start (`home`) or end of the current line.
    pub fn home_end(&mut self, home: bool) {
        self.col = if home { 0 } else { self.line_chars() };
    }

    /// Move the cursor a page up or down.
    pub fn page(&mut self, up: bool, n: usize) {
        self.row = if up {
            vix_list_state::page_up(self.row, n)
        } else {
            vix_list_state::page_down(self.row, n, self.lines.len())
        };
        self.col = self.col.min(self.line_chars());
    }

    /// Keep the cursor within a window of `height` visible lines.
    pub fn ensure_visible(&mut self, height: usize) {
        self.scroll =
            vix_list_state::ensure_visible(self.row, self.scroll, height, self.lines.len());
    }

    /// The char offset of the cursor within [`Query::text`] (each preceding
    /// line contributes its char count plus one for the joining newline).
    #[must_use]
    pub fn cursor_offset(&self) -> usize {
        let before = self
            .lines
            .get(..self.row)
            .unwrap_or(&[])
            .iter()
            .fold(0, |sum, l| ahead(sum, ahead(l.chars().count(), 1)));
        ahead(before, self.col)
    }

    /// Move the cursor to char offset `offset` of [`Query::text`], clamped
    /// to the end of the buffer (the inverse of [`Query::cursor_offset`]).
    /// Used to put the cursor on a server-reported error position (T775).
    pub fn set_cursor_offset(&mut self, offset: usize) {
        let mut left = offset;
        for (row, line) in self.lines.iter().enumerate() {
            let len = line.chars().count();
            if left <= len {
                self.row = row;
                self.col = left;
                return;
            }
            left = sub_or(left, ahead(len, 1), 0);
        }
        self.row = self.last_row();
        self.col = self.line_chars();
    }

    /// The char offset in [`Query::text`] where the statement under the
    /// cursor starts, after its leading whitespace: where
    /// [`Query::statement_at_cursor`]'s text begins.
    #[must_use]
    pub fn statement_offset_at_cursor(&self) -> Option<usize> {
        let text = self.text();
        let (start, end) = self.span_at_cursor()?;
        let width = sub_or(end, start, 0);
        let lead = text
            .chars()
            .skip(start)
            .take(width)
            .take_while(|c| c.is_whitespace())
            .count();
        (lead < width).then_some(ahead(start, lead))
    }

    /// The statement under the cursor (or the one just before it), trimmed.
    ///
    /// `None` when the buffer holds no non-whitespace statement. Backs
    /// execute-at-cursor (F5/Ctrl+Enter), format, explain and optimize.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::editor::Query;
    /// let mut q = Query::default();
    /// for c in "select 1; select 2".chars() {
    ///     q.insert_char(c);
    /// }
    /// assert_eq!(q.statement_at_cursor().as_deref(), Some("select 2"));
    /// ```
    #[must_use]
    pub fn statement_at_cursor(&self) -> Option<String> {
        let text = self.text();
        let (start, end) = self.span_at_cursor()?;
        let stmt: String = text
            .chars()
            .skip(start)
            .take(sub_or(end, start, 0))
            .collect();
        let stmt = stmt.trim().to_string();
        (!stmt.is_empty()).then_some(stmt)
    }

    /// Replace the statement under the cursor with `new`, moving the cursor to
    /// the start of the replacement.
    ///
    /// Only surrounding text is preserved verbatim (including the leading
    /// whitespace of the replaced span). The cursor lands on the first line of
    /// the replacement, keeping its old column clamped to that line.
    pub fn replace_statement_at_cursor(&mut self, new: &str) {
        let Some((start, end)) = self.span_at_cursor() else {
            return;
        };
        let text = self.text();
        let head: String = text.chars().take(start).collect();
        let tail: String = text.chars().skip(end).collect();
        let row = sub_or(head.split('\n').count(), 1, 0);
        self.lines = format!("{head}{new}{tail}")
            .split('\n')
            .map(str::to_string)
            .collect();
        self.row = row.min(self.last_row());
        self.col = self.col.min(self.line_chars());
    }

    /// The char-offset span of the statement containing (or preceding) the
    /// cursor.
    ///
    /// Fallback order: a span containing the cursor (inclusive of its end, so
    /// a cursor right after the last char counts), else the nearest span
    /// *before* it (cursor in whitespace after a `;`), else the first span.
    fn span_at_cursor(&self) -> Option<(usize, usize)> {
        let text = self.text();
        let spans = statement_spans(&text);
        let at = self.cursor_offset();
        spans
            .iter()
            .find(|(s, e)| at >= *s && at <= *e)
            .or_else(|| spans.iter().rev().find(|(s, _)| *s <= at))
            .or_else(|| spans.first())
            .copied()
    }

    /// The cursor's byte offset within the current line.
    fn byte_col(&self) -> usize {
        let line = self.line();
        line.char_indices()
            .nth(self.col)
            .map_or(line.len(), |(i, _)| i)
    }

    /// The current line (empty when the cursor row is outside the buffer).
    fn line(&self) -> &str {
        self.lines.get(self.row).map_or("", String::as_str)
    }

    /// The char count of the current line.
    fn line_chars(&self) -> usize {
        self.line().chars().count()
    }

    /// The index of the last line (the buffer always holds at least one).
    fn last_row(&self) -> usize {
        sub_or(self.lines.len(), 1, 0)
    }

    /// Remove the char at the cursor; nothing when the cursor is at or past
    /// the end of its line.
    fn remove_char_at_cursor(&mut self) {
        let col = self.byte_col();
        if let Some(line) = self.lines.get_mut(self.row)
            && col < line.len()
        {
            line.remove(col);
        }
    }
}

/// Char-offset spans of the statements in `text`, split on top-level
/// semicolons (ignored inside strings, quoted identifiers, `--` / `/* … */`
/// comments and `PostgreSQL` dollar-quoted bodies). Spans exclude the
/// semicolon; whitespace-only pieces are dropped.
///
/// This is a small lexer, not a parser, and it lexes the way `PostgreSQL` does
/// (nested block comments, `$$ … $$` / `$tag$ … $tag$` bodies, `E'…'` escape
/// strings; `#` is an operator, not a comment). Unterminated strings and
/// comments simply run to the end of the text.
///
/// # Examples
///
/// ```
/// use vix_db::editor::statement_spans;
/// // The `;` inside the string literal does not split.
/// assert_eq!(statement_spans("select ';'; select 2"), vec![(0, 10), (11, 20)]);
/// // Nor does the one inside a dollar-quoted function body.
/// assert_eq!(statement_spans("do $$ begin null; end $$; select 2").len(), 2);
/// ```
#[must_use]
pub fn statement_spans(text: &str) -> Vec<(usize, usize)> {
    statement_spans_with(text, Lexer::POSTGRES)
}

/// [`statement_spans`] under one engine's lexical rules (`lexer`).
pub(crate) fn statement_spans_with(text: &str, lexer: Lexer) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let (classes, _) = lex(&chars, lexer);
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, (c, class)) in chars.iter().zip(&classes).enumerate() {
        if *c == ';' && *class == Class::Code {
            push_span(&mut out, &chars, start, i);
            start = ahead(i, 1);
        }
    }
    push_span(&mut out, &chars, start, chars.len());
    out
}

/// Whether `text` ends inside an unclosed string, quoted identifier, dollar
/// quote, block comment or executable comment under `lexer`'s rules.
pub(crate) fn has_unclosed_sql(text: &str, lexer: Lexer) -> bool {
    let chars: Vec<char> = text.chars().collect();
    lex(&chars, lexer).1
}

/// The first word of `sql`, lowercased, after whitespace, comments and
/// opening parentheses under `lexer`'s rules; `None` when there is none (a
/// comment-only piece). Anything that starts no word (a quote, a symbol) is
/// reported as itself, so a refusal can name what was there.
pub(crate) fn first_word(sql: &str, lexer: Lexer) -> Option<String> {
    let chars: Vec<char> = sql.chars().collect();
    let (classes, _) = lex(&chars, lexer);
    let i = chars
        .iter()
        .zip(&classes)
        .position(|(c, class)| match class {
            Class::Comment => false,
            Class::Code => !(c.is_whitespace() || *c == '('),
            Class::Quoted | Class::Dollar => true,
        })?;
    let word: String = chars
        .iter()
        .zip(&classes)
        .skip(i)
        .take_while(|(c, class)| **class == Class::Code && is_word_char(**c))
        .map(|(c, _)| c.to_ascii_lowercase())
        .collect();
    Some(if word.is_empty() {
        ch(&chars, i).to_string()
    } else {
        word
    })
}

/// One engine's lexical rules for the conservative scans in this module
/// (statement splitting, keyword search, the unclosed check). A set of
/// rule bits; the engines differ in which characters open comments and
/// quotes (`crates/vix-db/spec/index.md`, *SQL lexing per engine*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Lexer(u16);

impl Lexer {
    /// `#` starts a line comment (`MySQL`). Elsewhere it is an operator
    /// (`PostgreSQL`'s `#`, `#>`, `#>>`) or a `SQLite` parameter.
    const HASH_COMMENT: u16 = 1;
    /// `--` starts a comment only before whitespace, a control character or
    /// the end (`MySQL`: `1--1` is `1 - -1`).
    const DASH_NEEDS_SPACE: u16 = 1 << 1;
    /// Block comments nest (`PostgreSQL` only).
    const NESTED_COMMENTS: u16 = 1 << 2;
    /// `$$…$$` / `$tag$…$tag$` dollar quotes and `E'…'` escape strings
    /// (`PostgreSQL`).
    const POSTGRES_QUOTES: u16 = 1 << 3;
    /// `\` escapes the next character inside `'…'` (`MySQL` by default;
    /// `PostgreSQL` with `standard_conforming_strings` off).
    const SINGLE_BACKSLASH: u16 = 1 << 4;
    /// `\` escapes the next character inside `"…"` (`MySQL` without
    /// `ANSI_QUOTES`, where `"…"` is a string).
    const DOUBLE_BACKSLASH: u16 = 1 << 5;
    /// `` `…` `` quoted identifiers (`MySQL`, `SQLite`).
    const BACKTICKS: u16 = 1 << 6;
    /// `[…]` quoted identifiers (`SQLite`).
    const BRACKETS: u16 = 1 << 7;
    /// `/*! … */` and `/*M! … */` bodies run as SQL (`MySQL` / `MariaDB`
    /// executable comments). Without it they are ordinary comments, which is
    /// what `MySQL` does with a version newer than the server's.
    const EXECUTABLE_COMMENTS: u16 = 1 << 8;
    /// `$name`, `@name`, `:name`, `#name` parameters, with `SQLite`'s Tcl
    /// `(…)` suffix that may hold quotes and semicolons.
    const SQLITE_PARAMETERS: u16 = 1 << 9;

    /// `PostgreSQL` with `standard_conforming_strings` on (the default).
    pub(crate) const POSTGRES: Lexer = Lexer(Lexer::NESTED_COMMENTS | Lexer::POSTGRES_QUOTES);
    /// `MySQL` with its default `sql_mode`.
    pub(crate) const MYSQL: Lexer = Lexer(
        Lexer::HASH_COMMENT
            | Lexer::DASH_NEEDS_SPACE
            | Lexer::SINGLE_BACKSLASH
            | Lexer::DOUBLE_BACKSLASH
            | Lexer::BACKTICKS
            | Lexer::EXECUTABLE_COMMENTS,
    );
    /// `SQLite`.
    pub(crate) const SQLITE: Lexer =
        Lexer(Lexer::BACKTICKS | Lexer::BRACKETS | Lexer::SQLITE_PARAMETERS);

    /// Every reading of `PostgreSQL`: `standard_conforming_strings` on or off.
    const POSTGRES_ALL: [Lexer; 2] = [
        Lexer::POSTGRES,
        Lexer(Lexer::POSTGRES.0 | Lexer::SINGLE_BACKSLASH),
    ];
    /// Every reading of `MySQL`: backslash escapes on or off
    /// (`NO_BACKSLASH_ESCAPES`) in each quote (`ANSI_QUOTES`), and executable
    /// comments run or skipped (a version gate the client cannot see).
    const MYSQL_ALL: [Lexer; 8] = [
        Lexer::MYSQL,
        Lexer(Lexer::MYSQL.0 & !Lexer::EXECUTABLE_COMMENTS),
        Lexer(Lexer::MYSQL.0 & !Lexer::DOUBLE_BACKSLASH),
        Lexer(Lexer::MYSQL.0 & !Lexer::DOUBLE_BACKSLASH & !Lexer::EXECUTABLE_COMMENTS),
        Lexer(Lexer::MYSQL.0 & !Lexer::SINGLE_BACKSLASH),
        Lexer(Lexer::MYSQL.0 & !Lexer::SINGLE_BACKSLASH & !Lexer::EXECUTABLE_COMMENTS),
        Lexer(Lexer::MYSQL.0 & !Lexer::SINGLE_BACKSLASH & !Lexer::DOUBLE_BACKSLASH),
        Lexer(
            Lexer::MYSQL.0
                & !Lexer::SINGLE_BACKSLASH
                & !Lexer::DOUBLE_BACKSLASH
                & !Lexer::EXECUTABLE_COMMENTS,
        ),
    ];
    /// Every reading of every engine: a check that must hold whatever the
    /// engine runs it under every one of these.
    pub(crate) const ALL: [Lexer; 11] = [
        Lexer::POSTGRES_ALL[0],
        Lexer::POSTGRES_ALL[1],
        Lexer::MYSQL_ALL[0],
        Lexer::MYSQL_ALL[1],
        Lexer::MYSQL_ALL[2],
        Lexer::MYSQL_ALL[3],
        Lexer::MYSQL_ALL[4],
        Lexer::MYSQL_ALL[5],
        Lexer::MYSQL_ALL[6],
        Lexer::MYSQL_ALL[7],
        Lexer::SQLITE,
    ];

    /// Every reading of `kind`'s SQL that a server configuration could pick;
    /// a safety check must hold under each.
    pub(crate) fn all_for(kind: crate::connect::Kind) -> &'static [Lexer] {
        use crate::connect::Kind;
        match kind {
            Kind::Postgres => &Lexer::POSTGRES_ALL,
            Kind::Mysql => &Lexer::MYSQL_ALL,
            Kind::Sqlite => std::slice::from_ref(&Lexer::SQLITE),
        }
    }

    /// Whether this lexer follows `rule` (one of the rule bits).
    fn has(self, rule: u16) -> bool {
        self.0 & rule != 0
    }
}

/// What a character of SQL text is, as [`lex`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Live SQL: keywords count and `;` ends a statement.
    Code,
    /// A comment, or the opener of an executable comment.
    Comment,
    /// A string, a quoted identifier or a `SQLite` Tcl parameter suffix,
    /// delimiters included.
    Quoted,
    /// A `PostgreSQL` dollar-quoted body, delimiters included. Its words still
    /// count as keywords (it is usually a function or `DO` body), but its `;`
    /// ends nothing.
    Dollar,
}

/// Whether `c` can be part of a keyword.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `c` starts an unquoted identifier or keyword. Every engine takes
/// any non-ASCII character as an identifier character.
fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii()
}

/// Whether `c` continues an unquoted identifier: every engine allows `$`
/// after the first character, so `a$$` is one identifier, not `a` and a
/// dollar quote.
fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

/// Classify every char of `chars` under `lexer`'s rules, and say whether the
/// text ends inside an unclosed string, identifier, comment or dollar quote.
fn lex(chars: &[char], lexer: Lexer) -> (Vec<Class>, bool) {
    let mut classes = vec![Class::Code; chars.len()];
    let mut unclosed = false;
    let mut in_executable = false;
    let mut i = 0;
    while i < chars.len() {
        let (end, class, closed) =
            if in_executable && ch(chars, i) == '*' && chars.get(ahead(i, 1)) == Some(&'/') {
                in_executable = false;
                (ahead(i, 2), Class::Comment, true)
            } else if let Some(open) = executable_opener(chars, i, lexer) {
                in_executable = true;
                (open, Class::Comment, true)
            } else {
                next_token(chars, i, lexer)
            };
        // Every token is at least one char long, so the scan always advances.
        let end = end.max(ahead(i, 1)).min(chars.len());
        if let Some(slots) = classes.get_mut(i..end) {
            slots.fill(class);
        }
        unclosed |= !closed;
        i = end;
    }
    (classes, unclosed || in_executable)
}

/// The end of a `MySQL` executable-comment opener (`/*!` or `/*M!` and an
/// optional version number) at `i`, when `lexer` runs their bodies.
fn executable_opener(chars: &[char], i: usize, lexer: Lexer) -> Option<usize> {
    if !lexer.has(Lexer::EXECUTABLE_COMMENTS)
        || span(chars, i, ahead(i, 2)) != ['/', '*'].as_slice()
    {
        return None;
    }
    let mut j = match (chars.get(ahead(i, 2)), chars.get(ahead(i, 3))) {
        (Some('!'), _) => ahead(i, 3),
        (Some('M'), Some('!')) => ahead(i, 4),
        _ => return None,
    };
    while chars.get(j).is_some_and(char::is_ascii_digit) {
        j = ahead(j, 1);
    }
    Some(j)
}

/// The token at `i` (outside any string or comment): its end, its class and
/// whether it is closed.
fn next_token(chars: &[char], i: usize, lexer: Lexer) -> (usize, Class, bool) {
    let c = ch(chars, i);
    let next = chars.get(ahead(i, 1)).copied();
    match c {
        '-' if next == Some('-') && dash_comment(chars, i, lexer) => {
            (line_end(chars, i), Class::Comment, true)
        }
        '#' if lexer.has(Lexer::HASH_COMMENT) => (line_end(chars, i), Class::Comment, true),
        '/' if next == Some('*') => block_comment_end(chars, i, lexer),
        '\'' => quoted_end(chars, ahead(i, 1), '\'', lexer.has(Lexer::SINGLE_BACKSLASH)),
        'e' | 'E' if next == Some('\'') && lexer.has(Lexer::POSTGRES_QUOTES) => {
            quoted_end(chars, ahead(i, 2), '\'', true)
        }
        '"' => quoted_end(chars, ahead(i, 1), '"', lexer.has(Lexer::DOUBLE_BACKSLASH)),
        '`' if lexer.has(Lexer::BACKTICKS) => quoted_end(chars, ahead(i, 1), '`', false),
        '[' if lexer.has(Lexer::BRACKETS) => {
            match span(chars, i, chars.len()).iter().position(|&c| c == ']') {
                Some(close) => (ahead(i, ahead(close, 1)), Class::Quoted, true),
                None => (chars.len(), Class::Quoted, false),
            }
        }
        '$' if lexer.has(Lexer::POSTGRES_QUOTES) => match dollar_tag(span(chars, i, chars.len())) {
            Some(tag) => dollar_end(chars, i, &tag),
            None => (ahead(i, 1), Class::Code, true),
        },
        '$' | '@' | ':' | '#' if lexer.has(Lexer::SQLITE_PARAMETERS) => sqlite_parameter(chars, i),
        c if is_ident_start(c) => {
            let len = span(chars, i, chars.len())
                .iter()
                .take_while(|&&c| is_ident_char(c))
                .count();
            (ahead(i, len), Class::Code, true)
        }
        _ => (ahead(i, 1), Class::Code, true),
    }
}

/// Whether the `--` at `i` starts a comment: always, except that `MySQL` needs
/// whitespace, a control character or the end after it.
fn dash_comment(chars: &[char], i: usize, lexer: Lexer) -> bool {
    !lexer.has(Lexer::DASH_NEEDS_SPACE)
        || chars
            .get(ahead(i, 2))
            .is_none_or(|c| c.is_whitespace() || c.is_control())
}

/// The index of the newline ending the line comment at `i` (or the end).
fn line_end(chars: &[char], i: usize) -> usize {
    span(chars, i, chars.len())
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |n| ahead(i, n))
}

/// The end of the block comment opening at `i`: nested ones count in
/// `PostgreSQL`; elsewhere the first `*/` closes it.
fn block_comment_end(chars: &[char], i: usize, lexer: Lexer) -> (usize, Class, bool) {
    let nested = lexer.has(Lexer::NESTED_COMMENTS);
    let mut depth = 1usize;
    let mut j = ahead(i, 2);
    while j < chars.len() {
        match (ch(chars, j), chars.get(ahead(j, 1))) {
            ('*', Some('/')) => {
                depth = sub_or(depth, 1, 0);
                j = ahead(j, 2);
                if depth == 0 {
                    return (j, Class::Comment, true);
                }
            }
            ('/', Some('*')) if nested => {
                depth = ahead(depth, 1);
                j = ahead(j, 2);
            }
            _ => j = ahead(j, 1),
        }
    }
    (chars.len(), Class::Comment, false)
}

/// The end of the quoted string or identifier whose body starts at `from` and
/// which `quote` closes; a doubled `quote` is one character, and with
/// `backslash` a `\` escapes the next one.
fn quoted_end(chars: &[char], from: usize, quote: char, backslash: bool) -> (usize, Class, bool) {
    let mut j = from;
    while j < chars.len() {
        let c = ch(chars, j);
        if backslash && c == '\\' {
            j = ahead(j, 2);
        } else if c == quote {
            if chars.get(ahead(j, 1)) == Some(&quote) {
                j = ahead(j, 2);
            } else {
                return (ahead(j, 1), Class::Quoted, true);
            }
        } else {
            j = ahead(j, 1);
        }
    }
    (chars.len(), Class::Quoted, false)
}

/// The end of the dollar quote opened by `tag` at `i`.
fn dollar_end(chars: &[char], i: usize, tag: &str) -> (usize, Class, bool) {
    let tag: Vec<char> = tag.chars().collect();
    let body = ahead(i, tag.len());
    match span(chars, body, chars.len())
        .windows(tag.len())
        .position(|w| w == tag.as_slice())
    {
        Some(at) => (ahead(ahead(body, at), tag.len()), Class::Dollar, true),
        None => (chars.len(), Class::Dollar, false),
    }
}

/// A `SQLite` `$name` / `@name` / `:name` / `#name` parameter at `i`, as
/// `SQLite`'s tokenizer reads it: identifier characters and `::`, then
/// optionally a Tcl `(…)` suffix running to the first whitespace or `)`
/// (quotes and semicolons included). A sigil with no name is one char.
fn sqlite_parameter(chars: &[char], i: usize) -> (usize, Class, bool) {
    let mut j = ahead(i, 1);
    let mut named = false;
    while let Some(&c) = chars.get(j) {
        if is_ident_char(c) {
            named = true;
            j = ahead(j, 1);
        } else if c == ':' && chars.get(ahead(j, 1)) == Some(&':') {
            j = ahead(j, 2);
        } else if c == '(' && named {
            let len = span(chars, j, chars.len())
                .iter()
                .take_while(|c| !c.is_whitespace() && **c != ')')
                .count();
            let close = ahead(j, len);
            let closed = chars.get(close) == Some(&')');
            let end = if closed { ahead(close, 1) } else { close };
            // The suffix is opaque: its quotes and semicolons are not SQL.
            return (end, Class::Quoted, closed);
        } else {
            break;
        }
    }
    (if named { j } else { ahead(i, 1) }, Class::Code, true)
}

/// Record the char-offset span `[start, end)` if it holds any non-whitespace
/// (so blank segments between consecutive `;` never become statements).
fn push_span(out: &mut Vec<(usize, usize)>, chars: &[char], start: usize, end: usize) {
    if span(chars, start, end).iter().any(|c| !c.is_whitespace()) {
        out.push((start, end));
    }
}

/// The psql meta-commands in `text`, as `(line, command)` pairs with
/// one-based line numbers: every line whose first non-blank character is a
/// backslash, outside strings, quoted identifiers, comments and
/// dollar-quoted bodies (`\copy`, `\connect`, `\c`, `\i`, `\set`, …).
///
/// They are commands of the psql client, not SQL, so a server would reject
/// them; the workbench refuses to run a script holding any (T786). `command`
/// is the backslash word, e.g. `\copy`.
///
/// # Examples
///
/// ```
/// use vix_db::editor::meta_commands;
/// let script = "\\set ON_ERROR_STOP on\nselect '\n\\not a command';\n  \\i other.sql\n";
/// assert_eq!(
///     meta_commands(script),
///     vec![(1, "\\set".to_string()), (4, "\\i".to_string())]
/// );
/// ```
#[must_use]
pub fn meta_commands(text: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let (mut single, mut double, mut line_c) = (false, false, false);
    // Block comments nest in PostgreSQL; a dollar quote ends at its own tag.
    let mut block_depth = 0usize;
    let mut dollar: Option<String> = None;
    let mut line = 1usize;
    let mut at_line_start = true;
    let mut i = 0;
    while i < chars.len() {
        let c = ch(&chars, i);
        if c == '\n' {
            line = ahead(line, 1);
            at_line_start = true;
            line_c = false;
            i = ahead(i, 1);
            continue;
        }
        let in_code = !single && !double && !line_c && block_depth == 0 && dollar.is_none();
        if at_line_start && !c.is_whitespace() {
            at_line_start = false;
            if in_code && c == '\\' {
                let end = (ahead(i, 1)..chars.len())
                    .find(|&j| ch(&chars, j).is_whitespace())
                    .unwrap_or(chars.len());
                out.push((line, span(&chars, i, end).iter().collect()));
                // The rest of the line belongs to the command.
                while i < chars.len() && ch(&chars, i) != '\n' {
                    i = ahead(i, 1);
                }
                continue;
            }
        }
        if line_c {
            // Skips to the newline handled above.
        } else if block_depth > 0 {
            if c == '*' && chars.get(ahead(i, 1)) == Some(&'/') {
                block_depth = sub_or(block_depth, 1, 0);
                i = ahead(i, 1);
            } else if c == '/' && chars.get(ahead(i, 1)) == Some(&'*') {
                block_depth = ahead(block_depth, 1);
                i = ahead(i, 1);
            }
        } else if let Some(tag) = &dollar {
            if c == '$'
                && span(&chars, i, chars.len())
                    .iter()
                    .take(tag.chars().count())
                    .copied()
                    .eq(tag.chars())
            {
                i = ahead(i, tag.chars().count());
                dollar = None;
                continue;
            }
        } else if single {
            single = c != '\'';
        } else if double {
            double = c != '"';
        } else {
            match c {
                '\'' => single = true,
                '"' => double = true,
                '-' if chars.get(ahead(i, 1)) == Some(&'-') => line_c = true,
                '/' if chars.get(ahead(i, 1)) == Some(&'*') => {
                    block_depth = 1;
                    i = ahead(i, 1);
                }
                '$' => {
                    if let Some(tag) = dollar_tag(span(&chars, i, chars.len())) {
                        i = ahead(i, tag.chars().count());
                        dollar = Some(tag);
                        continue;
                    }
                }
                _ => {}
            }
        }
        i = ahead(i, 1);
    }
    out
}

/// The dollar-quote opener at the start of `chars` (`$$` or `$tag$`), if any.
/// A tag is letters, digits and `_`, not starting with a digit — so a
/// positional parameter like `$1` is not a quote.
fn dollar_tag(chars: &[char]) -> Option<String> {
    let close = ahead(chars.iter().skip(1).position(|&c| c == '$')?, 1);
    let tag = chars.get(1..close)?;
    let valid = tag.first().is_none_or(|c| !c.is_ascii_digit())
        && tag.iter().all(|c| c.is_alphanumeric() || *c == '_');
    valid.then(|| chars.get(..=close).unwrap_or(&[]).iter().collect())
}

/// Keywords that make a statement a write / DDL (confirmation required).
/// Lowercase; compared case-insensitively against whole words.
pub(crate) const WRITE_KEYWORDS: &[&str] = &[
    "insert", "update", "delete", "drop", "alter", "truncate", "create", "grant", "revoke",
    "merge", "replace", "vacuum", "reindex", "attach", "detach",
];

/// Whether `sql` writes or changes schema, so execution should be confirmed.
/// Scans every keyword outside strings and comments — which also catches a
/// CTE like `WITH … AS (…) DELETE FROM …` whose first word is a harmless
/// `WITH` (pgsavvy calls this CTE detection).
///
/// The scan is deliberately conservative: it matches whole words anywhere
/// outside strings and comments, so a harmless call such as `replace(x, …)`
/// or a column named `update` is reported as a write (an extra confirmation
/// at worst, never a missed one). Words inside a `PostgreSQL` dollar-quoted body
/// count too, so `DO $$ BEGIN DELETE FROM t; END $$` asks. The text is read
/// under every engine's comment and quote rules (`#` is a comment only in
/// `MySQL`, block comments nest only in `PostgreSQL`, …) and a keyword seen
/// under any of them counts. Only a keyword split across tokens could evade
/// it, and the database-level read-only pragma (see
/// [`crate::connect::read_only_sql`]) backs it up.
///
/// # Examples
///
/// ```
/// use vix_db::editor::is_write_statement;
/// assert!(is_write_statement("WITH x AS (SELECT 1) DELETE FROM t"));
/// assert!(!is_write_statement("select 'drop table' -- delete"));
/// ```
#[must_use]
pub fn is_write_statement(sql: &str) -> bool {
    has_keyword(sql, WRITE_KEYWORDS)
}

/// Keywords that destroy data or schema wholesale; these always ask before
/// running, on any connection and inside a transaction too (T781).
const DESTRUCTIVE_KEYWORDS: &[&str] = &["drop", "truncate"];

/// Whether `sql` contains `DROP` or `TRUNCATE` outside strings and comments
/// (the same whole-word scan as [`is_write_statement`]). Such a statement
/// always asks for confirmation, whatever the connection's environment and
/// even inside an explicit transaction, since `TRUNCATE` and most `DROP`s are
/// not undone by `ROLLBACK` on every engine (T781).
///
/// # Examples
///
/// ```
/// use vix_db::editor::is_destructive_statement;
/// assert!(is_destructive_statement("DROP TABLE users"));
/// assert!(is_destructive_statement("truncate orders"));
/// assert!(!is_destructive_statement("DELETE FROM t WHERE id = 1"));
/// assert!(!is_destructive_statement("select 'drop' -- truncate"));
/// ```
#[must_use]
pub fn is_destructive_statement(sql: &str) -> bool {
    has_keyword(sql, DESTRUCTIVE_KEYWORDS)
}

/// Whether running `sql` must first show it and ask (T781), given the
/// connection's `environment` and whether an explicit transaction is open.
///
/// A read never asks. `DROP` and `TRUNCATE` always ask. On
/// [`crate::connect::Environment::Production`] every write asks, even inside
/// a transaction. Elsewhere a write asks only outside a transaction, where
/// `ROLLBACK` cannot undo it.
///
/// # Examples
///
/// ```
/// use vix_db::connect::Environment;
/// use vix_db::editor::needs_confirmation;
/// let update = "UPDATE t SET x = 1";
/// assert!(needs_confirmation(update, Environment::Local, false));
/// assert!(!needs_confirmation(update, Environment::Local, true));
/// assert!(needs_confirmation(update, Environment::Production, true));
/// assert!(needs_confirmation("DROP TABLE t", Environment::Local, true));
/// assert!(!needs_confirmation("SELECT 1", Environment::Production, false));
/// ```
#[must_use]
pub fn needs_confirmation(
    sql: &str,
    environment: crate::connect::Environment,
    in_transaction: bool,
) -> bool {
    if !is_write_statement(sql) {
        return false;
    }
    is_destructive_statement(sql) || environment.is_production() || !in_transaction
}

/// Whether any of `keywords` (lowercase) appears in `sql` as a whole word
/// outside strings and comments under any engine's reading of the text
/// ([`Lexer::ALL`]), so a write hidden from one engine's lexer by another's
/// comment or quote rules is still found. Words inside dollar-quoted bodies
/// count too.
pub(crate) fn has_keyword(sql: &str, keywords: &[&str]) -> bool {
    Lexer::ALL
        .iter()
        .any(|lexer| has_keyword_with(sql, keywords, *lexer))
}

/// [`has_keyword`] under one engine's lexical rules (`lexer`). Words in a
/// `PostgreSQL` dollar-quoted body count: such a body is usually code (a function
/// or `DO` block), and an extra confirmation beats a missed write.
pub(crate) fn has_keyword_with(sql: &str, keywords: &[&str], lexer: Lexer) -> bool {
    let chars: Vec<char> = sql.chars().collect();
    let (classes, _) = lex(&chars, lexer);
    let mut word = String::new();
    let mut word_class = Class::Code;
    for (c, class) in chars.iter().zip(&classes) {
        let counts = matches!(class, Class::Code | Class::Dollar) && is_word_char(*c);
        if !counts || (!word.is_empty() && *class != word_class) {
            if keywords.contains(&word.as_str()) {
                return true;
            }
            word.clear();
        }
        if counts {
            word.push(c.to_ascii_lowercase());
            word_class = *class;
        }
    }
    keywords.contains(&word.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect::Environment;

    #[test]
    fn destructive_statements_are_drop_and_truncate_only() {
        assert!(is_destructive_statement("drop table t"));
        assert!(is_destructive_statement("WITH x AS (SELECT 1) TRUNCATE t"));
        assert!(is_destructive_statement("/* c */ DROP INDEX i"));
        assert!(!is_destructive_statement("delete from t"));
        assert!(!is_destructive_statement("update t set dropped = 1"));
        assert!(!is_destructive_statement(
            "select 'drop' from t -- truncate"
        ));
        assert!(!is_destructive_statement("select 1 /* drop */"));
    }

    #[test]
    fn confirmation_policy_per_environment_and_transaction() {
        for env in Environment::ALL {
            // Reads never ask.
            assert!(!needs_confirmation("select * from t", env, false));
            assert!(!needs_confirmation("select * from t", env, true));
            // DROP and TRUNCATE always ask.
            assert!(needs_confirmation("drop table t", env, true));
            assert!(needs_confirmation("truncate t", env, false));
            // Any write outside a transaction asks.
            assert!(needs_confirmation("insert into t values (1)", env, false));
        }
        // Inside a transaction only production asks for a plain write.
        assert!(!needs_confirmation(
            "delete from t",
            Environment::Local,
            true
        ));
        assert!(!needs_confirmation(
            "delete from t",
            Environment::Staging,
            true
        ));
        assert!(needs_confirmation(
            "delete from t",
            Environment::Production,
            true
        ));
    }

    fn query(text: &str) -> Query {
        Query {
            lines: text.split('\n').map(str::to_string).collect(),
            ..Query::default()
        }
    }

    #[test]
    fn set_cursor_offset_is_the_inverse_of_cursor_offset() {
        let mut q = query("select 1;\nselect  é;\n");
        for offset in 0..=q.text().chars().count() {
            q.set_cursor_offset(offset);
            assert_eq!(q.cursor_offset(), offset, "round-trips at {offset}");
        }
        q.set_cursor_offset(10_000);
        assert_eq!((q.row, q.col), (2, 0), "clamped to the end of the buffer");
    }

    #[test]
    fn statement_offset_skips_leading_whitespace() {
        let mut q = query("select 1;\n   select 2");
        q.row = 1;
        q.col = 5;
        assert_eq!(q.statement_offset_at_cursor(), Some(13));
        let text = q.text();
        let stmt: String = text.chars().skip(13).collect();
        assert_eq!(stmt, q.statement_at_cursor().unwrap());
        assert_eq!(query("   ").statement_offset_at_cursor(), None);
    }

    #[test]
    fn meta_commands_are_found_outside_strings_comments_and_dollar_bodies() {
        let script = "\\connect app\n\
                      select 1; -- \\not this\n\
                      /* outer /* nested */\n\
                      \\still a comment */\n\
                      create function f() returns int as $body$\n\
                      \\inside the body\n\
                      $body$ language sql;\n\
                      select $1, $$\n\
                      \\in dollar\n\
                      $$;\n\
                      \t\\copy t to 'x.csv'\n\
                      select \"a\n\
                      \\b\";\n\
                      \\c other";
        assert_eq!(
            meta_commands(script),
            vec![
                (1, "\\connect".to_string()),
                (11, "\\copy".to_string()),
                (14, "\\c".to_string()),
            ]
        );
        assert!(
            meta_commands("select 1 \\gset").is_empty(),
            "only a line's first character counts"
        );
        assert_eq!(meta_commands(""), Vec::new());
    }

    #[test]
    fn from_text_loads_lines_and_keeps_the_invariant() {
        let q = Query::from_text("");
        assert_eq!(q.lines(), [""]);
        let q = Query::from_text("a\nb\n");
        assert_eq!(q.lines(), ["a", "b", ""]);
        assert_eq!(q.text(), "a\nb\n");
    }

    #[test]
    fn typing_newlines_and_backspace_edit_the_buffer() {
        let mut q = Query::default();
        for c in "select 1".chars() {
            q.insert_char(c);
        }
        q.newline();
        q.insert_char('x');
        assert_eq!(q.text(), "select 1\nx");
        q.backspace();
        q.backspace(); // joins the lines
        assert_eq!(q.text(), "select 1");
        assert_eq!((q.row, q.col), (0, 8));
    }

    #[test]
    fn statement_at_cursor_picks_the_one_under_the_cursor() {
        let mut q = query("select 1;\nselect 2;\nselect 3;");
        q.row = 1;
        q.col = 3;
        assert_eq!(q.statement_at_cursor().unwrap(), "select 2");
        // A cursor at the very end belongs to the last statement.
        q.row = 2;
        q.col = 9;
        assert_eq!(q.statement_at_cursor().unwrap(), "select 3");
    }

    #[test]
    fn semicolons_in_strings_and_comments_do_not_split() {
        let q = query("select ';' -- tail; here");
        let spans = statement_spans(&q.text());
        assert_eq!(spans.len(), 1);
        assert_eq!(q.statement_at_cursor().unwrap(), "select ';' -- tail; here");
    }

    #[test]
    fn replace_statement_swaps_only_the_cursor_statement() {
        let mut q = query("select 1; select 2");
        q.row = 0;
        q.col = 14; // inside "select 2"
        q.replace_statement_at_cursor("SELECT\n    2");
        assert_eq!(q.text(), "select 1;SELECT\n    2");
    }

    #[test]
    fn replace_prefix_accepts_a_completion() {
        let mut q = query("select us");
        q.col = 9;
        q.replace_prefix(7, "users");
        assert_eq!(q.text(), "select users");
        assert_eq!(q.col, 12);
    }

    #[test]
    fn write_detection_sees_through_ctes_but_not_strings() {
        assert!(is_write_statement("DELETE FROM t"));
        assert!(
            is_write_statement("with old as (select 1) delete from t"),
            "CTE write"
        );
        assert!(is_write_statement("CREATE TABLE t (a int)"));
        assert!(!is_write_statement("SELECT * FROM users"));
        assert!(
            !is_write_statement("select 'drop table t'"),
            "keyword inside a string"
        );
        assert!(
            !is_write_statement("select 1 -- delete later"),
            "keyword inside a comment"
        );
        assert!(
            !is_write_statement("select deleted, updated from audit"),
            "substrings"
        );
    }

    #[test]
    fn arrows_clamp_and_wrap_line_ends() {
        let mut q = query("ab\ncd");
        q.arrow(1, 0);
        q.arrow(1, 0);
        q.arrow(1, 0); // wraps to line 2 start
        assert_eq!((q.row, q.col), (1, 0));
        q.arrow(-1, 0); // wraps back to line 1 end
        assert_eq!((q.row, q.col), (0, 2));
    }

    #[test]
    fn backspace_and_delete_join_lines_and_stop_at_the_buffer_ends() {
        let mut q = Query::from_text("ab\ncd");
        q.backspace();
        assert_eq!(q.text(), "ab\ncd", "nothing before the first character");
        q.delete();
        assert_eq!(q.text(), "b\ncd");
        q.arrow(1, 1);
        q.home_end(true);
        q.backspace();
        assert_eq!(q.text(), "bcd", "column 0 joins with the line above");
        q.home_end(false);
        q.delete();
        assert_eq!(q.text(), "bcd", "nothing after the last character");
        let mut q = Query::from_text("ab\ncd");
        q.home_end(false);
        q.delete();
        assert_eq!(q.text(), "abcd", "end of line joins the next line");
    }

    #[test]
    fn the_scroll_follows_the_cursor() {
        let mut q = Query::from_text(&"x\n".repeat(20));
        q.page(false, 8);
        assert_eq!(q.row, 8);
        q.ensure_visible(5);
        assert_eq!(q.scroll, 4);
        q.page(true, 100);
        q.ensure_visible(5);
        assert_eq!(q.scroll, 0);
    }

    #[test]
    fn replacing_a_statement_needs_one_under_the_cursor() {
        let mut q = Query::from_text("   ");
        q.replace_statement_at_cursor("SELECT 1");
        assert_eq!(q.text(), "   ", "no statement, no change");
    }

    #[test]
    fn quotes_hide_semicolons_and_meta_commands() {
        assert_eq!(statement_spans("SELECT \"a;b\"; SELECT 'c;d'").len(), 2);
        assert_eq!(statement_spans("SELECT \"a\"\"; b\"").len(), 1);
        assert_eq!(meta_commands("SELECT \"\\x\"\n'\\y'"), []);
        assert_eq!(
            meta_commands("\\dt\nSELECT 'a'\n\\q"),
            [(1, "\\dt".to_string()), (3, "\\q".to_string())]
        );
    }

    #[test]
    fn lexer_covers_dollar_quotes_nested_comments_and_escape_strings() {
        let pg = Lexer::POSTGRES;
        // Dollar-quoted strings with a tag, nested block comments, `E'…'`.
        let sql = "/* outer /* inner */ still comment */ SELECT $tag$a;b$tag$;\nSELECT E'x\\'y';";
        assert_eq!(statement_spans(sql).len(), 2);
        assert!(has_unclosed_sql("SELECT $t$unclosed", pg));
        assert!(has_unclosed_sql("SELECT /* nested /* unclosed */", pg));
        assert!(has_unclosed_sql("SELECT 'unclosed", pg));
        assert!(has_unclosed_sql("SELECT \"unclosed", pg));
        assert!(has_unclosed_sql("SELECT E'unclosed\\'", pg));
        assert!(has_unclosed_sql("SELECT 'a\\'", Lexer::MYSQL));
        assert!(!has_unclosed_sql("SELECT 'a\\'", pg));
        assert!(!has_unclosed_sql(
            "SELECT 'a''b', \"c\"\"d\", E'e\\'f', /* a /* b */ c */ 1",
            pg
        ));
        let rich =
            "/* outer /* inner */ */ SELECT 'a''b', \"c\"\"d\", E'e\\'f'; -- DELETE\nSELECT 2;";
        assert_eq!(statement_spans(rich).len(), 2);
        assert!(!has_keyword(rich, &["delete"]));
        assert!(has_keyword(
            "SELECT \"a\"\"b\" FROM t; DELETE FROM t",
            &["delete"]
        ));
        // `a$$` is one identifier, not `a` and a dollar quote; a parameter
        // `$1` followed by `$$` does open one.
        assert_eq!(
            statement_spans("SELECT 1 AS a$$; DROP TABLE t; --$$").len(),
            3
        );
        assert_eq!(
            statement_spans("SELECT $1$$ ' $$; DROP TABLE t; -- '").len(),
            3
        );
    }

    #[test]
    fn hash_is_a_comment_only_in_mysql() {
        let attack =
            "SELECT 1 # 1; ROLLBACK; SET default_transaction_read_only = off; DROP TABLE t";
        assert_eq!(statement_spans_with(attack, Lexer::POSTGRES).len(), 4);
        assert_eq!(statement_spans_with(attack, Lexer::SQLITE).len(), 4);
        assert_eq!(statement_spans_with(attack, Lexer::MYSQL).len(), 1);
        assert!(has_keyword_with(attack, &["drop"], Lexer::POSTGRES));
        assert!(!has_keyword_with(attack, &["drop"], Lexer::MYSQL));
        // PostgreSQL's `#`, `#>` and `#>>` are operators.
        let json = "SELECT j #> '{a}', j #>> '{b}', 5 # 3 FROM t; DELETE FROM t";
        assert_eq!(statement_spans_with(json, Lexer::POSTGRES).len(), 2);
        assert!(has_keyword_with(json, &["delete"], Lexer::POSTGRES));
        // Any engine's reading counts for the generic scan.
        assert!(has_keyword("SELECT 1 # DELETE", &["delete"]));
        assert!(has_keyword("SELECT 1 # x\n; DELETE FROM t", &["delete"]));
        assert_eq!(
            first_word("# c\nSELECT 1", Lexer::MYSQL).as_deref(),
            Some("select")
        );
        assert_eq!(
            first_word("# c\nSELECT 1", Lexer::POSTGRES).as_deref(),
            Some("#")
        );
    }

    #[test]
    fn block_comments_nest_only_in_postgres() {
        let attack = "SELECT 1 /* /* */; DROP TABLE t; */";
        assert_eq!(statement_spans_with(attack, Lexer::POSTGRES).len(), 1);
        assert!(!has_unclosed_sql(attack, Lexer::POSTGRES));
        assert_eq!(statement_spans_with(attack, Lexer::MYSQL).len(), 3);
        assert_eq!(statement_spans_with(attack, Lexer::SQLITE).len(), 3);
        assert!(has_keyword_with(attack, &["drop"], Lexer::MYSQL));
        assert!(has_keyword(attack, &["drop"]));
        // Dollar quotes are PostgreSQL's alone.
        let dollar = "SELECT $$; DELETE FROM t; $$";
        assert_eq!(statement_spans_with(dollar, Lexer::POSTGRES).len(), 1);
        assert_eq!(statement_spans_with(dollar, Lexer::MYSQL).len(), 3);
        assert_eq!(statement_spans_with(dollar, Lexer::SQLITE).len(), 3);
    }

    #[test]
    fn mysql_and_sqlite_quote_and_comment_rules() {
        // MySQL: `--` needs a space after it; `1--1` is `1 - -1`.
        assert_eq!(
            statement_spans_with("SELECT 1--1; DROP TABLE t", Lexer::MYSQL).len(),
            2
        );
        assert_eq!(
            statement_spans_with("SELECT 1 -- 1; DROP TABLE t", Lexer::MYSQL).len(),
            1
        );
        assert_eq!(
            statement_spans_with("SELECT 1 --\tx; y", Lexer::MYSQL).len(),
            1
        );
        // MySQL: a backslash escapes in "…" strings too; backticks quote identifiers.
        let dq = "SELECT \"\\\" \"; DROP TABLE t; -- \"";
        assert_eq!(statement_spans_with(dq, Lexer::MYSQL).len(), 3);
        let bt = "SELECT `'`; DROP TABLE t; -- '";
        assert_eq!(statement_spans_with(bt, Lexer::MYSQL).len(), 3);
        assert_eq!(statement_spans_with(bt, Lexer::SQLITE).len(), 3);
        // MySQL executable comments: live, or skipped when version-gated.
        let exec = "SELECT /*!50000 1; DROP TABLE t */";
        assert_eq!(statement_spans_with(exec, Lexer::MYSQL).len(), 2);
        assert_eq!(statement_spans_with(exec, Lexer::POSTGRES).len(), 1);
        assert!(has_keyword("SELECT /*!50000 DELETE */ 1", &["delete"]));
        assert!(has_keyword("SELECT /*M!100100 DELETE */ 1", &["delete"]));
        assert!(has_unclosed_sql("SELECT /*! 1", Lexer::MYSQL));
        assert!(!has_unclosed_sql("SELECT /*! 1 */ 2", Lexer::MYSQL));
        let gated = "SELECT 1 /*!99999 ' */; DROP TABLE t; -- '";
        assert!(
            Lexer::all_for(crate::connect::Kind::Mysql)
                .iter()
                .any(|l| statement_spans_with(gated, *l).len() == 3)
        );
        // An executable comment's closer ends it; a following star is code.
        let closer = "SELECT /*!1 1 */*1; DROP TABLE t; -- */";
        assert_eq!(statement_spans_with(closer, Lexer::MYSQL).len(), 3);
        // SQLite: bracketed identifiers and Tcl parameter suffixes.
        let br = "SELECT [']; DROP TABLE t; -- ']";
        assert_eq!(statement_spans_with(br, Lexer::SQLITE).len(), 3);
        let tcl = "SELECT $a(');DROP/**/TABLE/**/t;--')";
        assert_eq!(statement_spans_with(tcl, Lexer::SQLITE).len(), 3);
        assert_eq!(statement_spans_with("SELECT $a(;)", Lexer::SQLITE).len(), 1);
        assert!(has_unclosed_sql("SELECT $a(x y", Lexer::SQLITE));
        assert!(has_unclosed_sql("SELECT [x", Lexer::SQLITE));
        assert_eq!(
            statement_spans_with("SELECT :a::b, @c, #d, $; 1", Lexer::SQLITE).len(),
            2
        );
        assert_eq!(
            first_word("  (( select", Lexer::SQLITE).as_deref(),
            Some("select")
        );
        assert_eq!(first_word("/* x */", Lexer::SQLITE), None);
    }

    #[test]
    fn writes_in_dollar_bodies_still_ask() {
        let body = "DO $$ BEGIN DELETE FROM t; END $$";
        assert!(is_write_statement(body));
        assert!(needs_confirmation(body, Environment::Local, false));
        assert!(needs_confirmation(body, Environment::Production, true));
        assert!(!needs_confirmation(body, Environment::Local, true));
        assert!(is_destructive_statement(
            "DO $f$ BEGIN DROP TABLE t; END $f$"
        ));
        assert!(!is_write_statement("SELECT 'drop' -- delete"));
        // Non-dollar-quote `$` (e.g. positional parameter `$1`) falls through
        // in statement_spans_with, has_unclosed_sql, and has_keyword.
        assert_eq!(
            statement_spans_with("SELECT $1; SELECT $2", Lexer::POSTGRES).len(),
            2
        );
        assert!(!has_unclosed_sql("SELECT $1", Lexer::POSTGRES));
        assert!(!has_keyword("SELECT $1", &["delete"]));

        // Degenerate empty-buffer Query guards never panic.
        let mut empty = Query {
            lines: Vec::new(),
            row: 0,
            col: 0,
            scroll: 0,
        };
        empty.insert_char('a');
        empty.replace_prefix(0, "x");
        empty.newline();
        empty.remove_char_at_cursor();
        empty.lines = vec!["a".into()];
        empty.row = 2;
        empty.col = 0;
        empty.backspace();
        empty.row = 0;
        empty.lines = vec!["a".into(), "b".into()];
        empty.col = 1;
        empty.delete();
        // Out-of-bounds row on join paths is a no-op.
        let mut oob = Query {
            lines: vec!["a".into(), "b".into()],
            row: 1,
            col: 0,
            scroll: 0,
        };
        oob.backspace();
        assert_eq!(oob.text(), "ab");
    }
}

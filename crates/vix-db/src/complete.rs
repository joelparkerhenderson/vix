//! Intelligent autocomplete for the query editor.
//!
//! Three suggestion sources, per `spec/index.md`: SQL keywords (prefix-matched,
//! offered `UPPERCASE`), table names from the connected database, and — when
//! the prefix is `table.partial` — that table's columns. The engine is pure:
//! the workbench feeds it the schema at connect time and asks for suggestions
//! after each keystroke; the UI renders the popup and Tab accepts.
//!
//! A fourth, context-sensitive source — `JOIN` clauses derived from foreign
//! keys — kicks in right after a `JOIN` keyword. The keyword list is shared
//! with the syntax highlighter ([`crate::highlight::KEYWORDS`]) so what is
//! coloured as a keyword is also completable. Qualifiers may be table
//! aliases bound in the statement under the cursor (`FROM orders o`, then
//! `o.`), resolved by [`crate::alias`] (T780). The browser wires this in
//! `lib.rs` (popup state is [`crate::Popup`]); owning spec:
//! `crates/vix-db/spec/index.md` ("Intelligent Autocomplete").

use super::highlight::KEYWORDS;

/// Most suggestions shown in the popup.
const MAX_SUGGESTIONS: usize = 8;

/// Minimum bare-prefix length before suggestions appear (a lone letter would
/// pop up on almost every keystroke). Column completion after `table.` has no
/// minimum.
const MIN_PREFIX: usize = 2;

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// A suggestion list plus where the to-be-replaced prefix starts.
///
/// An empty `items` means "show no popup"; `start` is then meaningless.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Suggestions {
    /// Char column where the replaced prefix begins.
    pub start: usize,
    /// Candidate completions, best-first.
    pub items: Vec<String>,
}

/// The autocomplete engine: keywords plus the connected database's schema.
///
/// Starts empty (keywords only). The browser fills it at connect time via
/// [`Completer::set_schema`] and [`Completer::set_relationships`]; it holds
/// only names, never row data.
#[derive(Debug, Clone, Default)]
pub struct Completer {
    /// Table and view names.
    tables: Vec<String>,
    /// `(table, column)` pairs.
    columns: Vec<(String, String)>,
    /// Foreign-key edges `(child, child_col, parent, parent_col)`.
    rels: Vec<(String, String, String, String)>,
}

impl Completer {
    /// Replace the schema portion (tables and columns) of the engine.
    pub fn set_schema(&mut self, tables: Vec<String>, columns: Vec<(String, String)>) {
        self.tables = tables;
        self.columns = columns;
    }

    /// Replace the foreign-key edges used for `JOIN … ON` suggestions.
    pub fn set_relationships(&mut self, rels: Vec<(String, String, String, String)>) {
        self.rels = rels;
    }

    /// Suggest completions for the identifier ending at char column `col` of
    /// `line`. Empty items means "no popup".
    ///
    /// The "identifier" is the run of ASCII alphanumerics, `_` and `.` ending at
    /// `col`. Resolution order: (1) a `table.partial` token completes that
    /// table's columns; (2) after a `JOIN` keyword, foreign-key `table ON …`
    /// clauses; (3) otherwise, once the token reaches `MIN_PREFIX` chars, table
    /// names followed by uppercased keywords, capped at `MAX_SUGGESTIONS`.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::complete::Completer;
    /// let mut c = Completer::default();
    /// c.set_schema(vec!["users".into()], vec![("users".into(), "name".into())]);
    /// let s = c.suggest("select us", 9);
    /// assert_eq!(s.start, 7);
    /// assert_eq!(s.items[0], "users");
    /// assert_eq!(c.suggest("users.n", 7).items, ["name"]);
    /// ```
    #[must_use]
    pub fn suggest(&self, line: &str, col: usize) -> Suggestions {
        self.suggest_in(line, col, line)
    }

    /// [`Completer::suggest`], resolving table aliases bound anywhere in
    /// `statement` (the statement under the cursor, which may span lines):
    /// after `FROM orders o` or `JOIN customers AS c`, `o.` offers the
    /// columns of `orders` (see [`crate::alias`]). A qualifier that is no alias
    /// is a table name, schema-qualified or not (`public.orders.`).
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_db::complete::Completer;
    /// let mut c = Completer::default();
    /// c.set_schema(vec!["orders".into()], vec![("orders".into(), "total".into())]);
    /// let s = c.suggest_in("SELECT o.", 9, "SELECT o.\nFROM orders AS o");
    /// assert_eq!(s.items, ["total"]);
    /// ```
    #[must_use]
    pub fn suggest_in(&self, line: &str, col: usize, statement: &str) -> Suggestions {
        let chars: Vec<char> = line.chars().collect();
        let col = col.min(chars.len());
        let mut start = col;
        while let Some(before) = start.checked_sub(1)
            && chars
                .get(before)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
        {
            start = before;
        }
        let token: String = chars.get(start..col).unwrap_or(&[]).iter().collect();
        // A dot anywhere in the token means column completion; the replaced
        // prefix is only the part after the last dot, so `users.` + accept
        // keeps the table qualifier.
        if let Some(dot) = token.rfind('.') {
            let (qualifier, rest) = token.split_at_checked(dot).unwrap_or((token.as_str(), ""));
            let partial = rest.strip_prefix('.').unwrap_or(rest);
            let table = crate::alias::resolve(statement, qualifier).unwrap_or_else(|| {
                // `schema.table.` → the columns are keyed by the bare name.
                qualifier
                    .rsplit('.')
                    .next()
                    .unwrap_or(qualifier)
                    .to_string()
            });
            let items = self.column_matches(&table, partial);
            let partial_chars = partial.chars().count();
            return Suggestions {
                start: sub_or(col, partial_chars, 0),
                items,
            };
        }
        // Right after a `JOIN` keyword, offer whole `table ON …` clauses drawn
        // from the foreign-key graph (no minimum prefix — `JOIN ` alone lists
        // the joinable tables).
        let before: String = chars.get(..start).unwrap_or(&[]).iter().collect();
        let prev_word = before.split_whitespace().last().unwrap_or("");
        if prev_word.eq_ignore_ascii_case("join") {
            let items = self.join_matches(&token);
            if !items.is_empty() {
                return Suggestions { start, items };
            }
        }
        if token.chars().count() < MIN_PREFIX {
            return Suggestions::default();
        }
        let mut items: Vec<String> = self
            .tables
            .iter()
            .filter(|t| starts_ci(t, &token))
            .cloned()
            .collect();
        items.extend(
            KEYWORDS
                .iter()
                .filter(|k| starts_ci(k, &token))
                .map(|k| k.to_ascii_uppercase()),
        );
        // `dedup` only removes *adjacent* repeats (tables come first, then
        // keywords), which is enough for the common table-named-like-keyword
        // case without a sort that would lose the best-first ordering.
        items.dedup();
        items.truncate(MAX_SUGGESTIONS);
        Suggestions { start, items }
    }

    /// `table ON child.fk = parent.pk` clauses for foreign keys touching a
    /// table whose name starts with `partial` (either side of each edge).
    fn join_matches(&self, partial: &str) -> Vec<String> {
        let mut items = Vec::new();
        for (child, child_col, parent, parent_col) in &self.rels {
            let on = format!("{child}.{child_col} = {parent}.{parent_col}");
            if starts_ci(parent, partial) {
                items.push(format!("{parent} ON {on}"));
            }
            if starts_ci(child, partial) {
                items.push(format!("{child} ON {on}"));
            }
        }
        items.dedup();
        items.truncate(MAX_SUGGESTIONS);
        items
    }

    /// Columns of `table` starting with `partial` (both case-insensitive).
    fn column_matches(&self, table: &str, partial: &str) -> Vec<String> {
        let mut items: Vec<String> = self
            .columns
            .iter()
            .filter(|(t, _)| t.eq_ignore_ascii_case(table))
            .filter(|(_, c)| partial.is_empty() || starts_ci(c, partial))
            .map(|(_, c)| c.clone())
            .collect();
        items.truncate(MAX_SUGGESTIONS);
        items
    }
}

/// ASCII case-insensitive `starts_with` (non-ASCII boundaries never match).
/// `get(..n)` is byte-based and returns `None` when `n` falls inside a
/// multi-byte char, which is what makes that case a safe non-match rather
/// than a panic.
fn starts_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Completer {
        let mut c = Completer::default();
        c.set_schema(
            vec!["orders".into(), "users".into()],
            vec![
                ("users".into(), "id".into()),
                ("users".into(), "name".into()),
                ("users".into(), "email".into()),
                ("orders".into(), "id".into()),
            ],
        );
        c
    }

    #[test]
    fn keywords_and_tables_match_by_prefix() {
        let s = engine().suggest("SELECT * FROM us", 16);
        assert!(s.items.contains(&"users".to_string()));
        assert!(
            s.items.contains(&"USING".to_string()),
            "keywords offered uppercase: {:?}",
            s.items
        );
        assert_eq!(s.start, 14, "prefix 'us' starts at column 14");
    }

    #[test]
    fn dot_completes_columns_of_that_table() {
        let s = engine().suggest("SELECT users.", 13);
        assert_eq!(
            s.items,
            vec!["id", "name", "email"],
            "all columns right after the dot"
        );
        assert_eq!(s.start, 13);
        let s = engine().suggest("SELECT users.na", 15);
        assert_eq!(s.items, vec!["name"]);
        assert_eq!(s.start, 13, "only the partial after the dot is replaced");
    }

    #[test]
    fn join_offers_on_clauses_from_foreign_keys() {
        let mut c = engine();
        c.set_relationships(vec![(
            "orders".into(),
            "user_id".into(),
            "users".into(),
            "id".into(),
        )]);
        // `JOIN ` with no prefix lists both joinable sides.
        let s = c.suggest("SELECT * FROM orders JOIN ", 26);
        assert!(
            s.items
                .contains(&"users ON orders.user_id = users.id".to_string()),
            "{:?}",
            s.items
        );
        // Typing the parent name narrows to it and replaces from the prefix.
        let s = c.suggest("SELECT * FROM orders JOIN us", 28);
        assert_eq!(s.items, vec!["users ON orders.user_id = users.id"]);
        assert_eq!(s.start, 26);
    }

    #[test]
    fn short_or_unknown_prefixes_stay_quiet() {
        assert!(
            engine().suggest("SELECT u", 8).items.is_empty(),
            "one char is too eager"
        );
        assert!(
            engine().suggest("SELECT nosuch.", 14).items.is_empty(),
            "unknown table"
        );
        assert_eq!(
            engine().suggest("", 0).items,
            [] as [std::string::String; 0]
        );
    }

    #[test]
    fn aliases_resolve_to_their_table_columns() {
        let c = engine();
        let stmt = "SELECT o., u.na FROM orders o JOIN users AS u ON u.id = o.id";
        let s = c.suggest_in("SELECT o., u.na", 9, stmt);
        assert_eq!(s.items, vec!["id"], "o is orders");
        assert_eq!(s.start, 9);
        let s = c.suggest_in("SELECT o., u.na", 15, stmt);
        assert_eq!(s.items, vec!["name"], "u is users");
        assert_eq!(s.start, 13);
        // The FROM clause may sit on a later line of the same statement.
        let s = c.suggest_in("  u.", 4, "SELECT\n  u.\nFROM users, orders x");
        assert!(s.items.is_empty(), "users has no alias here: {:?}", s.items);
        let s = c.suggest_in("  x.", 4, "SELECT\n  x.\nFROM users, orders x");
        assert_eq!(s.items, vec!["id"]);
        // `suggest` resolves aliases on its own line too.
        assert_eq!(c.suggest("UPDATE users u SET u.e", 22).items, vec!["email"]);
    }

    #[test]
    fn keywords_and_schemas_do_not_confuse_alias_lookup() {
        let c = engine();
        // `WHERE` is no alias, so `where.` is just an unknown table.
        let s = c.suggest_in("where.", 6, "SELECT * FROM users WHERE");
        assert!(s.items.is_empty(), "{:?}", s.items);
        // Schema-qualified table names still complete without an alias.
        assert_eq!(c.suggest("SELECT public.users.em", 22).items, vec!["email"]);
        assert_eq!(
            c.suggest_in("q.", 2, "SELECT q. FROM public.\"users\" q")
                .items,
            vec!["id", "name", "email"]
        );
    }

    #[test]
    fn suggestion_count_is_capped() {
        let s = engine().suggest("se", 2);
        assert!(s.items.len() <= MAX_SUGGESTIONS);
        assert!(s.items.contains(&"SELECT".to_string()));
    }

    #[test]
    fn join_completion_falls_back_on_no_match_and_matches_child_side() {
        let mut c = engine();
        c.set_relationships(vec![(
            "orders".into(),
            "user_id".into(),
            "users".into(),
            "id".into(),
        )]);
        let miss = c.suggest("SELECT * FROM users JOIN zzz", 28);
        assert_eq!(miss.items, Vec::<String>::new());
        let child = c.suggest("SELECT * FROM users JOIN ord", 28);
        assert_eq!(child.items, vec!["orders ON orders.user_id = users.id"]);
    }
}

//! Information about the active editor file and the panel's row-selection state.
//!
//! Vix's Tools menu offers a *File Information* panel: a small table of facts
//! about the file in the active tab — name, path, language, character / word /
//! line counts, on-disk size, Unix permissions, and last-modified time. The host
//! gathers the raw values (it owns the buffer and does the filesystem stat) into
//! a [`FileInfo`]; this crate formats them into [`Row`]s and tracks the selection
//! so a value can be inserted into the editor.
//!
//! Labels and the Modified / Unsaved wording are translated via `t!` (T563);
//! the formatting helpers delegate to `vix-byte-size` and `vix-civil-date`.
//! Spec: `crates/vix-file-information-panel/spec/index.md`.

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

// Shared workspace i18n: brings `t!` into scope unqualified and surfaces the
// translation lookup fns at this crate root (see the vix_i18n crate). T563:
// this crate originally called `t!` zero times -- every row label was
// hardcoded English, shown in the real Tools -> File Information panel.
#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

/// Raw facts the host gathers about the active file.
///
/// `Default` is an empty, clean, unsaved buffer; the optional fields are `None`
/// exactly when the host has no on-disk data (unsaved file, or a platform
/// without the concept).
#[derive(Clone, Debug, Default)]
pub struct FileInfo {
    /// File name (e.g. `main.rs`), or a placeholder for an unsaved buffer.
    pub name: String,
    /// Full path, or empty if the buffer has never been saved.
    pub path: String,
    /// Editor language id (e.g. `rust`, `text`).
    pub language: String,
    /// Character count of the buffer.
    pub chars: usize,
    /// Word count (whitespace-separated) of the buffer.
    pub words: usize,
    /// Line count of the buffer.
    pub lines: usize,
    /// On-disk size in bytes, or `None` when the file is not saved.
    pub bytes: Option<u64>,
    /// Unix permission bits, or `None` (e.g. unsaved, or non-Unix).
    pub mode: Option<u32>,
    /// Last-modified time in seconds since the Unix epoch, or `None`.
    pub modified_secs: Option<i64>,
    /// Whether the buffer has unsaved changes.
    pub dirty: bool,
}

/// One row of the table: a `label` and its `value`.
#[derive(Clone, Debug)]
pub struct Row {
    /// Left-hand label.
    pub label: String,
    /// Right-hand value (empty rows insert nothing).
    pub value: String,
}

impl Row {
    /// Build a row from an already-translated `label` and its `value`.
    fn new(label: &str, value: impl Into<String>) -> Self {
        Row {
            label: label.to_string(),
            value: value.into(),
        }
    }
}

/// Build the display rows for `info`.
///
/// Always emits Name, Path, Language, Modified (the dirty flag, not a time),
/// Characters, Words and Lines; Size, Permissions and Last Modified are
/// appended only when the matching `Option` is `Some`. An empty name or path is
/// shown as the translated "unsaved" placeholder. Labels and wording follow the
/// active locale.
///
/// # Examples
/// ```
/// use vix_file_information_panel::{rows, FileInfo};
///
/// let info = FileInfo { lines: 1, ..Default::default() };
/// // Unsaved, so no Size/Permissions/Last-Modified rows.
/// assert_eq!(rows(&info).len(), 7);
/// ```
#[must_use]
pub fn rows(info: &FileInfo) -> Vec<Row> {
    let unsaved = t!("info.unsaved").to_string();
    let mut rows = vec![
        Row::new(
            &t!("info.name"),
            if info.name.is_empty() {
                unsaved.clone()
            } else {
                info.name.clone()
            },
        ),
        Row::new(
            &t!("info.path"),
            if info.path.is_empty() {
                unsaved
            } else {
                info.path.clone()
            },
        ),
        Row::new(&t!("info.language"), info.language.clone()),
        Row::new(
            &t!("info.modified"),
            if info.dirty {
                t!("info.modified_yes").to_string()
            } else {
                t!("info.modified_no").to_string()
            },
        ),
        Row::new(&t!("info.characters"), info.chars.to_string()),
        Row::new(&t!("info.words"), info.words.to_string()),
        Row::new(&t!("info.lines"), info.lines.to_string()),
    ];
    if let Some(bytes) = info.bytes {
        rows.push(Row::new(
            &t!("info.size"),
            t!("info.size_value", human = human_bytes(bytes), bytes = bytes).to_string(),
        ));
    }
    if let Some(mode) = info.mode {
        rows.push(Row::new(
            &t!("info.permissions"),
            t!(
                "info.permissions_value",
                formatted = format_unix_mode(mode),
                octal = format!("{:o}", mode & 0o7777)
            )
            .to_string(),
        ));
    }
    if let Some(secs) = info.modified_secs {
        rows.push(Row::new(&t!("info.last_modified"), format_unix_time(secs)));
    }
    rows
}

/// The **Code owners** row (T800i): who owns the file, from the repository's
/// `CODEOWNERS` file. Each group is a GitLab section name (`None` for rules
/// before any `[Section]` header) and its owners; the groups are joined with
/// `; `, a section shown as `[Name] @a @b`, and a group with no owners (or no
/// group at all) as the translated "none". The host appends the row to
/// [`Panel::rows`] when the repository has a `CODEOWNERS` file.
///
/// # Examples
/// ```
/// let owners = ["@a".to_string(), "@b".to_string()];
/// let row = vix_file_information_panel::code_owners_row(&[(None, &owners[..])]);
/// assert_eq!(row.value, "@a @b");
/// let row = vix_file_information_panel::code_owners_row(&[(Some("Docs"), &owners[..1])]);
/// assert_eq!(row.value, "[Docs] @a");
/// ```
#[must_use]
pub fn code_owners_row(groups: &[(Option<&str>, &[String])]) -> Row {
    Row::new(&t!("info.code_owners"), code_owners_value(groups))
}

/// The value of [`code_owners_row`]: the groups' owners as one line.
#[must_use]
pub fn code_owners_value(groups: &[(Option<&str>, &[String])]) -> String {
    let none = || t!("info.code_owners_none").to_string();
    if groups.is_empty() {
        return none();
    }
    groups
        .iter()
        .map(|(section, owners)| {
            let who = if owners.is_empty() {
                none()
            } else {
                owners.join(" ")
            };
            match section {
                Some(name) => format!("[{name}] {who}"),
                None => who,
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Format a byte count as a human-readable size (`16.0 KiB`), using the
/// active locale's decimal-separator convention (T567).
///
/// The separator depends on the process-global locale, so there is no doctest.
///
/// Delegates to `vix-byte-size` (Run H, T521) — this crate and
/// `vix-system-information-panel` used to each hand-roll an identical copy.
#[must_use]
pub fn human_bytes(n: u64) -> String {
    vix_byte_size::human_bytes_for_locale(n, &rust_i18n::locale())
}

/// Format Unix permission bits as a `rwxr-xr-x`-style string (low 9 bits).
///
/// Only the rwx triplets are shown; setuid/setgid/sticky and the file-type bits
/// are ignored here (the octal form shown beside it keeps the low 12 bits).
///
/// # Examples
/// ```
/// assert_eq!(vix_file_information_panel::format_unix_mode(0o755), "rwxr-xr-x");
/// assert_eq!(vix_file_information_panel::format_unix_mode(0o600), "rw-------");
/// ```
#[must_use]
pub fn format_unix_mode(mode: u32) -> String {
    let bit = |shift: u32, ch: char| if mode & (1 << shift) != 0 { ch } else { '-' };
    [
        bit(8, 'r'),
        bit(7, 'w'),
        bit(6, 'x'),
        bit(5, 'r'),
        bit(4, 'w'),
        bit(3, 'x'),
        bit(2, 'r'),
        bit(1, 'w'),
        bit(0, 'x'),
    ]
    .iter()
    .collect()
}

/// Format seconds since the Unix epoch as `YYYY-MM-DD HH:MM:SS UTC`.
///
/// Delegates to `vix-civil-date` (Run H, T520) — this crate, `vix-git`, and
/// `vix-org` used to each hand-roll an independent copy of the same
/// day-count-to-calendar-date algorithm. Only the date part is delegated; the
/// time of day is computed here. Negative (pre-1970) `secs` work because
/// `div_euclid`/`rem_euclid` floor toward negative infinity.
///
/// # Examples
/// ```
/// assert_eq!(vix_file_information_panel::format_unix_time(0), "1970-01-01 00:00:00 UTC");
/// assert_eq!(
///     vix_file_information_panel::format_unix_time(1_609_459_200),
///     "2021-01-01 00:00:00 UTC"
/// );
/// ```
#[must_use]
pub fn format_unix_time(secs: i64) -> String {
    // FILEINFO-F1: the divisors are constants above zero, so these never
    // fail; 0 is the declared answer if they ever did.
    let days = secs.checked_div_euclid(86_400).unwrap_or(0);
    let rem = secs.checked_rem_euclid(86_400).unwrap_or(0);
    let hour = rem.checked_div(3600).unwrap_or(0);
    let minute = rem
        .checked_rem(3600)
        .and_then(|rest| rest.checked_div(60))
        .unwrap_or(0);
    let second = rem.checked_rem(60).unwrap_or(0);
    // A day count from i64 seconds always fits; the epoch date is the declared
    // answer if it ever did not.
    let (year, month, day) = vix_civil_date::civil_from_days(days).unwrap_or((1970, 1, 1));
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Selection + scroll state for the File Information overlay.
///
/// The rows are fixed at [`Panel::open`] time; the panel is a snapshot and does
/// not track later edits to the file.
pub struct Panel {
    /// The rows, in display order.
    pub rows: Vec<Row>,
    /// Index of the highlighted row.
    pub selected: usize,
    /// First visible row, kept in sync by [`Panel::ensure_visible`].
    pub scroll: usize,
}

impl Panel {
    /// Open the panel over the rows built from `info`.
    #[must_use]
    pub fn open(info: &FileInfo) -> Self {
        Panel {
            rows: rows(info),
            selected: 0,
            scroll: 0,
        }
    }

    /// Number of rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the table has no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Move the highlight up one row.
    pub fn up(&mut self) {
        self.selected = vix_list_state::up(self.selected);
    }

    /// Move the highlight down one row.
    pub fn down(&mut self) {
        self.selected = vix_list_state::down(self.selected, self.rows.len());
    }

    /// Move up one page.
    pub fn page_up(&mut self, page: usize) {
        self.selected = vix_list_state::page_up(self.selected, page);
    }

    /// Move down one page.
    pub fn page_down(&mut self, page: usize) {
        self.selected = vix_list_state::page_down(self.selected, page, self.rows.len());
    }

    /// Select a row directly (e.g. from a click); returns whether `idx` was real.
    pub fn select_index(&mut self, idx: usize) -> bool {
        match vix_list_state::select_index(idx, self.rows.len()) {
            Some(i) => {
                self.selected = i;
                true
            }
            None => false,
        }
    }

    /// Keep the highlighted row within a window of `height` visible rows.
    pub fn ensure_visible(&mut self, height: usize) {
        self.scroll =
            vix_list_state::ensure_visible(self.selected, self.scroll, height, self.rows.len());
    }

    /// The highlighted row's value (what insertion uses).
    #[must_use]
    pub fn selected_value(&self) -> String {
        self.rows
            .get(self.selected)
            .map_or_default(|r| r.value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_bits_format() {
        assert_eq!(format_unix_mode(0o644), "rw-r--r--");
        assert_eq!(format_unix_mode(0o755), "rwxr-xr-x");
        assert_eq!(format_unix_mode(0o600), "rw-------");
    }

    #[test]
    fn epoch_and_known_dates_format() {
        assert_eq!(format_unix_time(0), "1970-01-01 00:00:00 UTC");
        // 2021-01-01 00:00:00 UTC = 1609459200.
        assert_eq!(format_unix_time(1_609_459_200), "2021-01-01 00:00:00 UTC");
        // 2000-02-29 (leap day) 12:34:56 UTC = 951827696.
        assert_eq!(format_unix_time(951_827_696), "2000-02-29 12:34:56 UTC");
    }

    #[test]
    fn rows_cover_counts_and_optional_fields() {
        let info = FileInfo {
            name: "main.rs".into(),
            path: "/p/main.rs".into(),
            language: "rust".into(),
            chars: 10,
            words: 3,
            lines: 2,
            bytes: Some(2048),
            mode: Some(0o644),
            modified_secs: Some(0),
            dirty: true,
        };
        let r = rows(&info);
        // Never assert on translated text directly (the active locale is
        // process-global and races other tests) -- compare against the same
        // t! calls the code under test made.
        let characters = t!("info.characters").to_string();
        let permissions = t!("info.permissions").to_string();
        let size = t!("info.size").to_string();
        let modified = t!("info.modified").to_string();
        let modified_yes_prefix = t!("info.modified_yes").to_string();
        assert!(r.iter().any(|x| x.label == characters && x.value == "10"));
        assert!(
            r.iter()
                .any(|x| x.label == permissions && x.value.starts_with("rw-r--r--"))
        );
        assert!(
            r.iter()
                .any(|x| x.label == size && x.value.contains("2.0 KiB"))
        );
        assert!(
            r.iter()
                .any(|x| x.label == modified && x.value.starts_with(&modified_yes_prefix))
        );
    }

    #[test]
    fn unsaved_buffer_omits_disk_fields() {
        let info = FileInfo {
            language: "text".into(),
            lines: 1,
            ..Default::default()
        };
        let r = rows(&info);
        let name = t!("info.name").to_string();
        let unsaved = t!("info.unsaved").to_string();
        let size = t!("info.size").to_string();
        let permissions = t!("info.permissions").to_string();
        assert!(r.iter().any(|x| x.label == name && x.value == unsaved));
        assert!(!r.iter().any(|x| x.label == size));
        assert!(!r.iter().any(|x| x.label == permissions));
    }

    #[test]
    fn code_owners_value_joins_groups() {
        let none = t!("info.code_owners_none").to_string();
        let a = ["@a".to_string()];
        let empty: [String; 0] = [];
        assert_eq!(code_owners_value(&[]), none);
        assert_eq!(code_owners_value(&[(None, &empty[..])]), none);
        assert_eq!(
            code_owners_value(&[(None, &a[..]), (Some("Docs"), &empty[..])]),
            format!("@a; [Docs] {none}")
        );
        assert_eq!(
            code_owners_row(&[(None, &a[..])]).label,
            t!("info.code_owners").to_string()
        );
    }

    #[test]
    fn panel_navigation_clamps() {
        let info = FileInfo {
            language: "text".into(),
            ..Default::default()
        };
        let mut p = Panel::open(&info);
        let last = p.len() - 1;
        p.up();
        assert_eq!(p.selected, 0);
        p.page_down(100);
        assert_eq!(p.selected, last);
        assert!(p.select_index(0));
        assert!(!p.select_index(p.len()));
    }
}

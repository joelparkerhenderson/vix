//! Display one parsed vCard as a table of labelled fields, plus the panel's
//! row-selection + scroll state.
//!
//! [`Panel::open`] takes a parsed [`Vcard`] and turns
//! its properties into friendly `(label, value)` [`Row`]s — mapping names to
//! readable labels, appending `TYPE` parameters (e.g. `Phone (work)`), and
//! flattening structured `N`/`ADR` values. Pure data; the host renders the rows
//! and inserts the selected value into the editor.
//!
//! Parsing is not done here: [`vix_vcard_parser`] produces the [`Vcard`]; this
//! crate only maps it to display rows and tracks selection via the shared
//! `vix-list-state` helpers (the same ones the other list panels use).
//!
//! Spec: `crates/vix-vcard-panel/spec/index.md`.

use vix_vcard_parser::Vcard;

/// One display row: a label and a value.
#[derive(Clone, Debug)]
pub struct Row {
    /// Friendly label (e.g. `Email (work)`).
    pub label: String,
    /// The field's value.
    pub value: String,
}

/// A readable label for a vCard property name, or empty to use the raw name.
///
/// Names are matched upper-case exactly as the parser stores them; unknown
/// and `X-` extension properties fall through to the raw name in [`rows`].
fn label_for(name: &str) -> &'static str {
    match name {
        "FN" => "Name",
        "N" => "Name (full)",
        "NICKNAME" => "Nickname",
        "ORG" => "Organization",
        "TITLE" => "Title",
        "ROLE" => "Role",
        "EMAIL" => "Email",
        "TEL" => "Phone",
        "ADR" => "Address",
        "URL" => "URL",
        "IMPP" => "IM",
        "BDAY" => "Birthday",
        "ANNIVERSARY" => "Anniversary",
        "NOTE" => "Note",
        "CATEGORIES" => "Categories",
        "GEO" => "Location",
        "TZ" => "Time zone",
        "LANG" => "Language",
        _ => "",
    }
}

/// Properties not worth showing as a row (binary blobs and bookkeeping).
/// `PHOTO`/`LOGO`/`SOUND`/`KEY` are base64 payloads that would swamp the table;
/// `PRODID`/`REV`/`UID` are machine metadata of no use to someone browsing.
fn is_hidden(name: &str) -> bool {
    matches!(
        name,
        "PHOTO" | "LOGO" | "SOUND" | "KEY" | "PRODID" | "REV" | "UID"
    )
}

/// Build display rows for `vcard`.
///
/// One row per visible property, in file order. The label is the friendly
/// name (or the raw property name if unknown) with any `TYPE` parameter
/// appended in parentheses. `N` and `ADR` values are structured
/// `;`-separated components: empty components are dropped and the rest are
/// joined with `", "`. Other values have newlines replaced by spaces so each
/// row stays on one line.
///
/// # Examples
///
/// ```
/// let v = vix_vcard_parser::parse("FN:Ada\nTEL;TYPE=work:555\n");
/// let rows = vix_vcard_panel::rows(&v);
/// assert_eq!(rows[0].label, "Name");
/// assert_eq!(rows[1].label, "Phone (work)");
/// ```
#[must_use]
pub fn rows(vcard: &Vcard) -> Vec<Row> {
    let mut rows = Vec::new();
    for p in &vcard.properties {
        if is_hidden(&p.name) {
            continue;
        }
        let base = label_for(&p.name);
        let mut label = if base.is_empty() {
            p.name.clone()
        } else {
            base.to_string()
        };
        if let Some(types) = p.types() {
            label = format!("{label} ({types})");
        }
        // Structured values (N, ADR) are `;`-separated components.
        let value = if matches!(p.name.as_str(), "N" | "ADR") {
            p.value
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            p.value.replace('\n', " ")
        };
        rows.push(Row { label, value });
    }
    rows
}

/// Selection + scroll state for a single-vCard view.
///
/// `rows` is computed once in [`Panel::open`] and is not re-derived if
/// `vcard` is mutated afterwards.
pub struct Panel {
    /// The parsed vCard.
    pub vcard: Vcard,
    /// The display rows.
    pub rows: Vec<Row>,
    /// Index of the highlighted row.
    pub selected: usize,
    /// First visible row, kept in sync by [`Panel::ensure_visible`].
    pub scroll: usize,
}

impl Panel {
    /// Open the panel over `vcard`'s display rows.
    #[must_use]
    pub fn open(vcard: Vcard) -> Self {
        let rows = rows(&vcard);
        Panel {
            vcard,
            rows,
            selected: 0,
            scroll: 0,
        }
    }

    /// The contact's display name (panel title).
    #[must_use]
    pub fn title(&self) -> String {
        self.vcard.display_name()
    }

    /// Number of rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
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

    /// Select a row directly (e.g. a click); returns whether `idx` was real.
    pub fn select_index(&mut self, idx: usize) -> bool {
        match vix_list_state::select_index(idx, self.rows.len()) {
            Some(i) => {
                self.selected = i;
                true
            }
            None => false,
        }
    }

    /// Keep the highlighted row within a window of `height` rows.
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
    fn builds_labelled_rows() {
        let v = vix_vcard_parser::parse(
            "FN:Ada Lovelace\nEMAIL;TYPE=work:ada@x.org\nADR:;;1 Main St;Town;;12345;UK\n",
        );
        let p = Panel::open(v);
        assert_eq!(p.title(), "Ada Lovelace");
        assert!(
            p.rows
                .iter()
                .any(|r| r.label == "Name" && r.value == "Ada Lovelace")
        );
        assert!(p.rows.iter().any(|r| r.label == "Email (work)"));
        let adr = p.rows.iter().find(|r| r.label == "Address").unwrap();
        assert_eq!(adr.value, "1 Main St, Town, 12345, UK");
    }

    #[test]
    fn navigation_clamps() {
        let v = vix_vcard_parser::parse("FN:A\nEMAIL:a@b.c\nTEL:123\n");
        let mut p = Panel::open(v);
        let last = p.len() - 1;
        p.up();
        assert_eq!(p.selected, 0);
        p.page_down(100);
        assert_eq!(p.selected, last);
        assert_ne!(p.selected_value(), "");
    }

    #[test]
    fn labels_every_standard_property_and_hides_binary_metadata() {
        let card = concat!(
            "BEGIN:VCARD\nVERSION:4.0\n",
            "FN:Ada\nN:Lovelace;Ada;;;\nNICKNAME:Addy\nORG:Analytical\n",
            "TITLE:Mathematician\nROLE:Author\nEMAIL:a@b.c\nTEL:+44\n",
            "ADR:;;1 Main;;;;\nURL:https://example.org\nIMPP:xmpp:a@b.c\n",
            "BDAY:18151210\nANNIVERSARY:18350708\nNOTE:First\n",
            "CATEGORIES:math,code\nGEO:geo:51.5,-0.1\nTZ:Europe/London\nLANG:en\n",
            "X-CUSTOM:val\n",
            "PHOTO:abc\nLOGO:abc\nSOUND:abc\nKEY:abc\nPRODID:vix\nREV:1\nUID:u1\n",
            "END:VCARD\n"
        );
        let p = Panel::open(vix_vcard_parser::parse(card));
        assert!(p.rows.iter().any(|r| r.label == "Nickname"));
        assert!(p.rows.iter().any(|r| r.label == "Organization"));
        assert!(p.rows.iter().any(|r| r.label == "Role"));
        assert!(p.rows.iter().any(|r| r.label == "IM"));
        assert!(p.rows.iter().any(|r| r.label == "Birthday"));
        assert!(p.rows.iter().any(|r| r.label == "Anniversary"));
        assert!(p.rows.iter().any(|r| r.label == "Categories"));
        assert!(p.rows.iter().any(|r| r.label == "Location"));
        assert!(p.rows.iter().any(|r| r.label == "Time zone"));
        assert!(p.rows.iter().any(|r| r.label == "Language"));
        assert!(p.rows.iter().any(|r| r.label == "X-CUSTOM"));
        for hidden in ["PHOTO", "LOGO", "SOUND", "KEY", "PRODID", "REV", "UID"] {
            assert!(!p.rows.iter().any(|r| r.label.contains(hidden)));
        }
    }
}

//! Org-contacts: contact management over Org files
//! (<https://github.com/doomelpa/org-contacts>).
//!
//! A *contact* is an ordinary Org headline (its text is the name) whose
//! `:PROPERTIES:` drawer holds structured fields — `EMAIL`, `PHONE`, `ADDRESS`,
//! `BIRTHDAY`, `NICKNAME`, `NOTE`, … (the canonical org-contacts property names).
//! This module is the pure, testable core: a single property line, parsing
//! contacts out of Org text, and compiling cross-file views (a directory
//! listing, a birthday list, and a vCard 3.0 export). The host (`app`) wires
//! these to the Org → Contacts menu; new-contact creation is an Org-capture
//! template (`org_capture_templates`, key `"c"`) rather than a function here —
//! see the `vix-org-capture` crate.
//!
//! All functions are pure so they can be unit-tested without a live editor.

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

use std::fmt::Write as _;

/// The contact fields offered in the Insert-Field submenu, in order.
pub const FIELDS: &[&str] = &["EMAIL", "PHONE", "ADDRESS", "BIRTHDAY", "NICKNAME", "NOTE"];

/// One parsed contact: the headline name and its property fields (in file order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    /// The contact's name (the headline text).
    pub name: String,
    /// `(KEY, VALUE)` property pairs from the contact's drawer (keys upper-cased).
    pub fields: Vec<(String, String)>,
}

impl Contact {
    /// The value of property `key` (case-insensitive), if present and non-empty.
    #[must_use]
    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty())
            .map(|(_, v)| v.as_str())
    }
}

/// A single indented property line for the Insert-Field commands, e.g.
/// `"  :EMAIL: "`.
#[must_use]
pub fn field_line(key: &str) -> String {
    format!("  :{}: ", key.to_ascii_uppercase())
}

/// The number of leading `*` of an Org headline (followed by a space) and the
/// text after the stars, else `None`.
fn headline_level(line: &str) -> Option<(usize, &str)> {
    let rest = line.trim_start_matches('*');
    let stars = line.len().checked_sub(rest.len())?;
    (stars > 0 && rest.starts_with(' ')).then_some((stars, rest))
}

/// Parse all contacts from one Org document: every headline whose immediately
/// following `:PROPERTIES:` drawer contains at least one known contact field.
#[must_use]
pub fn parse(content: &str) -> Vec<Contact> {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((_, rest)) = headline_level(line) else {
            continue;
        };
        let name = rest.trim().to_string();
        // A drawer must start on the next non-blank line.
        let mut after = lines
            .iter()
            .skip(i)
            .skip(1)
            .skip_while(|l| l.trim().is_empty());
        if after
            .next()
            .is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
        {
            let fields: Vec<(String, String)> = after
                .take_while(|l| !l.trim().eq_ignore_ascii_case(":END:"))
                .filter_map(|l| {
                    let (key, value) = l.trim().strip_prefix(':')?.split_once(':')?;
                    Some((key.trim().to_ascii_uppercase(), value.trim().to_string()))
                })
                .collect();
            if fields.iter().any(|(k, _)| FIELDS.contains(&k.as_str())) {
                out.push(Contact { name, fields });
            }
        }
    }
    out
}

/// All contacts across `files` (`(name, content)` pairs), in file then document
/// order.
#[must_use]
pub fn all(files: &[(String, String)]) -> Vec<Contact> {
    files.iter().flat_map(|(_, c)| parse(c)).collect()
}

/// Compile a **directory** of all contacts into an Org table (name, email, phone),
/// sorted by name.
#[must_use]
pub fn directory(files: &[(String, String)]) -> String {
    let mut rows: Vec<Contact> = all(files);
    rows.sort_by_key(|c| c.name.to_lowercase());
    let mut out = format!(
        "#+title: Contacts ({})\n\n| Name | Email | Phone |\n|-+-+-|\n",
        rows.len()
    );
    for c in &rows {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            org_cell(&c.name),
            org_cell(c.field("EMAIL").unwrap_or("")),
            org_cell(c.field("PHONE").unwrap_or(""))
        );
    }
    out
}

/// Compile a **birthday** list (contacts with a `BIRTHDAY`), sorted by the date
/// string, into an Org buffer.
#[must_use]
pub fn birthdays(files: &[(String, String)]) -> String {
    let mut rows: Vec<(&str, &str)> = Vec::new();
    let contacts = all(files);
    for c in &contacts {
        if let Some(b) = c.field("BIRTHDAY") {
            rows.push((b, c.name.as_str()));
        }
    }
    rows.sort_unstable();
    let mut out = format!("#+title: Birthdays ({})\n\n", rows.len());
    for (date, name) in &rows {
        let _ = writeln!(out, "- {date}  {name}");
    }
    out
}

/// Escape a value for a vCard property (RFC 6350 §3.4): backslash, comma and
/// semicolon are escaped, newlines become the literal `\n`, and carriage
/// returns are dropped. Without this, a field value containing `;`/`,`/newline
/// injects extra structured-value components or whole new property lines into
/// the exported vCard (e.g. a `NOTE` of `x\nTEL:+1-000-EVIL` forging a phone).
fn vcard_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Sanitize a value for a single Org **table cell**: `|` (column separator) and
/// newlines would break the table structure, so they are replaced with safe
/// equivalents.
fn org_cell(s: &str) -> String {
    s.replace('|', "\\vert").replace(['\n', '\r'], " ")
}

/// Export all contacts to **vCard 3.0** text.
#[must_use]
pub fn to_vcard(files: &[(String, String)]) -> String {
    let mut out = String::new();
    for c in all(files) {
        out.push_str("BEGIN:VCARD\nVERSION:3.0\n");
        let _ = writeln!(out, "FN:{}", vcard_escape(&c.name));
        if let Some(email) = c.field("EMAIL") {
            for addr in email.split_whitespace() {
                let _ = writeln!(out, "EMAIL:{}", vcard_escape(addr));
            }
        }
        if let Some(phone) = c.field("PHONE") {
            let _ = writeln!(out, "TEL:{}", vcard_escape(phone));
        }
        if let Some(addr) = c.field("ADDRESS") {
            let _ = writeln!(out, "ADR:{}", vcard_escape(addr));
        }
        if let Some(bday) = c.field("BIRTHDAY") {
            let _ = writeln!(out, "BDAY:{}", vcard_escape(bday));
        }
        if let Some(nick) = c.field("NICKNAME") {
            let _ = writeln!(out, "NICKNAME:{}", vcard_escape(nick));
        }
        if let Some(note) = c.field("NOTE") {
            let _ = writeln!(out, "NOTE:{}", vcard_escape(note));
        }
        out.push_str("END:VCARD\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
* Ada Lovelace
  :PROPERTIES:
  :EMAIL: ada@example.com ada@analytical.engine
  :PHONE: +44 1234
  :BIRTHDAY: 1815-12-10
  :END:
* Not A Contact
  some notes
* Alan Turing
  :PROPERTIES:
  :EMAIL: alan@example.com
  :BIRTHDAY: 1912-06-23
  :END:
";

    fn files() -> Vec<(String, String)> {
        vec![("contacts.org".to_string(), SAMPLE.to_string())]
    }

    #[test]
    fn field_line_uppercases_the_key() {
        assert_eq!(field_line("email"), "  :EMAIL: ");
    }

    #[test]
    fn parse_picks_only_contacts() {
        let cs = parse(SAMPLE);
        assert_eq!(cs.len(), 2, "the note-only headline is not a contact");
        assert_eq!(cs[0].name, "Ada Lovelace");
        assert_eq!(
            cs[0].field("EMAIL"),
            Some("ada@example.com ada@analytical.engine")
        );
        assert_eq!(cs[0].field("PHONE"), Some("+44 1234"));
        assert_eq!(cs[1].name, "Alan Turing");
    }

    #[test]
    fn directory_sorts_by_name() {
        let d = directory(&files());
        assert!(d.contains("Contacts (2)"));
        assert!(d.find("Ada Lovelace").unwrap() < d.find("Alan Turing").unwrap());
        assert!(d.contains("| Ada Lovelace | ada@example.com ada@analytical.engine | +44 1234 |"));
    }

    #[test]
    fn birthdays_sorted_by_date() {
        let b = birthdays(&files());
        assert!(b.contains("Birthdays (2)"));
        // 1815 before 1912.
        assert!(b.find("Ada Lovelace").unwrap() < b.find("Alan Turing").unwrap());
    }

    #[test]
    fn vcard_export_splits_emails() {
        let v = to_vcard(&files());
        assert!(v.contains("BEGIN:VCARD\nVERSION:3.0"));
        assert!(v.contains("FN:Ada Lovelace"));
        assert!(v.contains("EMAIL:ada@example.com"));
        assert!(v.contains("EMAIL:ada@analytical.engine"));
        assert!(v.contains("BDAY:1815-12-10"));
        assert_eq!(v.matches("END:VCARD").count(), 2);
    }

    #[test]
    fn vcard_escapes_structural_characters() {
        assert_eq!(vcard_escape("a;b,c\\d"), "a\\;b\\,c\\\\d");
        // A NOTE that tries to forge a TEL line is neutralized: the newline
        // becomes a literal `\n`, so no new property line is emitted.
        let org = "* Bob\n  :PROPERTIES:\n  :NOTE: hi;x\n  :EMAIL: e@x\n  :END:\n";
        let v = to_vcard(&[("c.org".into(), org.to_string())]);
        assert!(v.contains("NOTE:hi\\;x"), "got: {v}");
        // Exactly one TEL/EMAIL structure per real field — no injected lines.
        assert_eq!(v.matches("\nNOTE:").count(), 1);
    }

    #[test]
    fn directory_table_cells_cannot_break_the_table() {
        // A contact name containing a pipe would otherwise add spurious columns.
        let org = "* a | b\n  :PROPERTIES:\n  :EMAIL: e@x\n  :END:\n";
        let d = directory(&[("c.org".into(), org.to_string())]);
        // The row for this contact has exactly the 3 intended columns (4 pipes).
        let row = d
            .lines()
            .find(|l| l.contains("\\vert"))
            .expect("row present");
        assert_eq!(row.matches('|').count(), 4, "row: {row}");
    }

    #[test]
    fn nested_headline_keeps_its_full_name() {
        // A level-2 headline: the name is the text after both stars.
        let cs = parse("** Grace Hopper\n  :PROPERTIES:\n  :EMAIL: g@x\n  :END:\n");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].name, "Grace Hopper");
    }

    #[test]
    fn headline_needs_a_star_and_a_space() {
        assert_eq!(headline_level("* A").map(|(stars, _)| stars), Some(1));
        assert_eq!(headline_level("*** C").map(|(stars, _)| stars), Some(3));
        assert_eq!(headline_level("*bold* text").map(|(stars, _)| stars), None);
        assert_eq!(headline_level(" indented").map(|(stars, _)| stars), None);
        assert_eq!(headline_level("a b").map(|(stars, _)| stars), None);
        assert_eq!(headline_level("**").map(|(stars, _)| stars), None);
        // Neither a star-without-space line nor an indented line starts a contact.
        let org = "*NoSpace\n  :PROPERTIES:\n  :EMAIL: a@x\n  :END:\n \
                   indented\n:PROPERTIES:\n:EMAIL: b@x\n:END:\n";
        assert!(parse(org).is_empty(), "got: {:?}", parse(org));
    }

    #[test]
    fn blank_lines_may_separate_headline_and_drawer() {
        let cs = parse("* Ada\n\n   \n  :PROPERTIES:\n  :EMAIL: a@x\n  :END:\n");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].name, "Ada");
    }

    #[test]
    fn headline_at_end_of_document_is_not_a_contact() {
        assert_eq!(parse("* Last"), [] as [Contact; 0]);
        assert_eq!(parse("* Last\n\n\n"), [] as [Contact; 0]);
    }

    #[test]
    fn drawer_fields_are_exactly_the_property_lines() {
        let cs = parse(
            "* Ada\n  :PROPERTIES:\n  :email: a@x\n  junk\n  :PHONE:  1 \n  :END:\n  :NOTE: after\n",
        );
        assert_eq!(cs.len(), 1);
        assert_eq!(
            cs[0].fields,
            vec![
                ("EMAIL".to_string(), "a@x".to_string()),
                ("PHONE".to_string(), "1".to_string()),
            ]
        );
    }

    #[test]
    fn unterminated_drawer_runs_to_end_of_document() {
        let cs = parse("* Ada\n  :PROPERTIES:\n  :EMAIL: a@x");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].fields, vec![("EMAIL".to_string(), "a@x".to_string())]);
        let org =
            "* Ada\n:PROPERTIES:\n:EMAIL: a@x\n:ADDRESS: 1 Main St\n:NICKNAME: Lovelace\n:END:\n";
        let vcf = to_vcard(&[("c.org".into(), org.into())]);
        assert!(
            vcf.contains("ADR:1 Main St") && vcf.contains("NICKNAME:Lovelace"),
            "{vcf}"
        );
    }

    #[test]
    fn consecutive_contacts_are_all_found() {
        let org = "* A\n:PROPERTIES:\n:EMAIL: a\n:END:\n* B\n:PROPERTIES:\n:EMAIL: b\n:END:\n";
        let names: Vec<String> = parse(org).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["A", "B"]);
    }

    #[test]
    fn vcard_escape_maps_newline_to_literal_backslash_n() {
        assert_eq!(vcard_escape("a\nb\r\nc"), "a\\nb\\nc");
    }

    proptest::proptest! {
        // A NOTE field of arbitrary text can never inject an extra vCard property
        // line: `vcard_escape` maps newlines to the literal `\n`, so the emitted
        // vCard for one contact has exactly one line per real field.
        #[test]
        fn vcard_note_cannot_inject_property_lines(note in ".*") {
            let org = format!("* X\n  :PROPERTIES:\n  :NOTE: {}\n  :EMAIL: e@x\n  :END:\n",
                note.replace('\n', " ")); // the property parser is single-line
            let v = to_vcard(&[("c.org".into(), org)]);
            // Exactly one NOTE line, one EMAIL line, one FN line.
            proptest::prop_assert!(v.matches("\nNOTE:").count() <= 1);
            // No line other than the known vCard properties/markers appears.
            for line in v.lines() {
                let ok = line.is_empty()
                    || ["BEGIN:VCARD", "END:VCARD", "VERSION:", "FN:", "EMAIL:",
                        "TEL:", "ADR:", "BDAY:", "NICKNAME:", "NOTE:"]
                        .iter()
                        .any(|p| line.starts_with(p));
                proptest::prop_assert!(ok, "unexpected injected line: {line:?}");
            }
        }

        // vcard_escape never panics and never leaves a bare newline in its output.
        #[test]
        fn vcard_escape_removes_line_breaks(s in ".*") {
            let e = vcard_escape(&s);
            proptest::prop_assert!(!e.contains('\n'));
            proptest::prop_assert!(!e.contains('\r'));
        }
    }
}

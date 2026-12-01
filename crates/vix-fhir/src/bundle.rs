//! `Bundle` parsing: one [`Entry`] per `entry`, plus paging links.
//!
//! Parsing is deliberately lenient: it walks a generic [`serde_json::Value`] and
//! tolerates missing or wrongly typed fields (they become empty/`None`) so a
//! hostile or partial server reply can never panic the viewer. Only the
//! top-level `resourceType` is validated. The result feeds
//! [`BundlePanel`](crate::BundlePanel). Spec: `crates/vix-fhir/spec/index.md`.
//!
//! The text is read once (T814): the Bundle and each entry are split into
//! borrowed raw JSON fields, and only the parts a row needs are parsed.
//! [`parse_bundle`] then parses each resource into a [`Value`];
//! [`parse_bundle_lazy`] keeps only its text, which is what the App's viewer
//! uses for large Bundles.

use std::collections::HashMap;

use serde_json::Value;
use serde_json::value::RawValue;

use crate::FhirError;

/// One row of a Bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The entry's `fullUrl`, if any.
    pub full_url: Option<String>,
    /// The resource's `resourceType`; empty when the entry holds no resource
    /// (e.g. a transaction-response entry).
    pub resource_type: String,
    /// The resource's logical `id`.
    pub id: Option<String>,
    /// A short human label drawn from the resource (name, code, title, …);
    /// empty when none applies.
    pub summary: String,
    /// `response.status` of a transaction/batch response entry.
    pub status: Option<String>,
    /// `search.mode` (`match`, `include`, `outcome`) of a searchset entry.
    pub search_mode: Option<String>,
    /// The resource itself: `Value::Null` when absent, and also when the
    /// Bundle was read with [`parse_bundle_lazy`] (then [`Entry::resource_raw`]
    /// holds it and [`Entry::resource_value`] parses it on demand).
    pub resource: Value,
    /// The resource's JSON text exactly as received, so numeric precision
    /// (`2.00`) survives display and export. `None` when the entry has no resource.
    pub resource_raw: Option<String>,
}

impl Entry {
    /// `Type/id` (or whichever parts exist); falls back to `fullUrl`.
    #[must_use]
    pub fn reference(&self) -> String {
        match (self.resource_type.is_empty(), &self.id) {
            (false, Some(id)) => format!("{}/{id}", self.resource_type),
            (false, None) => self.resource_type.clone(),
            // FHIR-F1: an absent full URL is the empty string.
            _ => self.full_url.as_deref().unwrap_or("").to_string(),
        }
    }

    /// Whether the entry carries a resource (parsed or only as text).
    #[must_use]
    pub fn has_resource(&self) -> bool {
        !self.resource.is_null()
            || self
                .resource_raw
                .as_deref()
                .is_some_and(|r| r.trim() != "null")
    }

    /// The resource as a [`Value`]: borrowed when it was parsed with the
    /// Bundle, parsed from [`Entry::resource_raw`] now when the Bundle was read
    /// lazily. `None` for an entry with no resource.
    #[must_use]
    pub fn resource_value(&self) -> Option<std::borrow::Cow<'_, Value>> {
        if !self.resource.is_null() {
            return Some(std::borrow::Cow::Borrowed(&self.resource));
        }
        let raw = self.resource_raw.as_deref()?;
        let value: Value = serde_json::from_str(raw).ok()?;
        (!value.is_null()).then_some(std::borrow::Cow::Owned(value))
    }

    /// The record's name as supplied, its identifiers and `meta.source`
    /// (T815). A lazily read entry parses only its `name`, `identifier` and
    /// `meta` members, so this costs one scan of the resource text.
    ///
    /// # Examples
    /// ```
    /// let b = vix_fhir::parse_bundle_lazy(
    ///     r#"{"resourceType":"Bundle","entry":[{"resource":{"resourceType":"Patient",
    ///     "name":[{"given":["Sukarno"]}],
    ///     "identifier":[{"type":{"text":"MRN"},"system":"urn:x","value":"7"}]}}]}"#,
    /// ).unwrap();
    /// let c = b.entries[0].context();
    /// assert_eq!(c.identifiers[0].label.as_deref(), Some("MRN"));
    /// assert!(matches!(c.name, Some(vix_fhir::PersonName::Parts { family: None, .. })));
    /// ```
    #[must_use]
    pub fn context(&self) -> EntryContext {
        if !self.resource.is_null() {
            return context_of(&self.resource);
        }
        match self.resource_raw.as_deref() {
            Some(raw) => context_of(&pick(raw, &["name", "identifier", "meta"])),
            None => EntryContext::default(),
        }
    }

    /// The resource pretty-printed, or `None` for an entry with no resource.
    #[must_use]
    pub fn resource_pretty(&self) -> Option<String> {
        if !self.has_resource() {
            return None;
        }
        match &self.resource_raw {
            Some(raw) => crate::pretty(raw).ok(),
            None => serde_json::to_string_pretty(&self.resource).ok(),
        }
    }
}

/// A parsed `Bundle`.
#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    /// `Bundle.type` (`searchset`, `history`, `transaction-response`, …).
    pub bundle_type: String,
    /// `Bundle.total`, when the server reports it.
    pub total: Option<u64>,
    /// The entries, in order.
    pub entries: Vec<Entry>,
    /// The `next` page link.
    pub next: Option<String>,
    /// The `previous` page link.
    pub previous: Option<String>,
}

/// The first non-empty string found by trying each of `paths` in `v` in order.
///
/// Each path is a list of keys; a key that parses as a number indexes into an
/// array (so `["code","coding","0","display"]` is `code.coding[0].display`).
fn first_string(v: &Value, paths: &[&[&str]]) -> Option<String> {
    paths.iter().find_map(|path| {
        let mut cur = v;
        for key in *path {
            cur = match key.parse::<usize>() {
                Ok(i) => cur.get(i)?,
                Err(_) => cur.get(*key)?,
            };
        }
        cur.as_str().filter(|s| !s.is_empty()).map(String::from)
    })
}

/// A person's name as the resource supplies it (T815).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PersonName {
    /// Supplied display text (a plain-string `name` or `HumanName.text`),
    /// to be shown exactly as written, in its own order and direction.
    Text(String),
    /// Only parts were supplied. No order between them is implied, so a host
    /// labels each part rather than choosing one.
    Parts {
        /// `family`, when given and non-empty.
        family: Option<String>,
        /// The non-empty `given` parts, in their order.
        given: Vec<String>,
    },
}

/// One `identifier` of a resource, with what names its system (T815).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Identifier {
    /// A label from the identifier's type: `type.text`, else the first
    /// `type.coding` display, else the first coding's code.
    pub label: Option<String>,
    /// The namespace URI (`system`), when stated.
    pub system: Option<String>,
    /// The identifier itself.
    pub value: String,
}

/// What tells one entry's record apart from another with the same name
/// (T815): its name as supplied, its identifiers and the system it came from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct EntryContext {
    /// The person's name, when the resource has a `name`.
    pub name: Option<PersonName>,
    /// Every identifier that has a value, in order.
    pub identifiers: Vec<Identifier>,
    /// `meta.source`: the system the record came from.
    pub source: Option<String>,
}

/// A non-empty string member.
fn str_member<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// The parts of one `HumanName`, or `None` when it has none.
fn name_parts(name: &Value) -> Option<PersonName> {
    let family = str_member(name, "family").map(String::from);
    let given: Vec<String> = name
        .get("given")
        .and_then(Value::as_array)
        .map_or_default(|g| {
            g.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .collect()
        });
    (family.is_some() || !given.is_empty()).then_some(PersonName::Parts { family, given })
}

/// The resource's name: supplied text first (a plain string, else the first
/// `HumanName` with `text`), else the first name's parts. Names in `use`
/// `old` count only when no other name exists.
fn person_name(resource: &Value) -> Option<PersonName> {
    let name = resource.get("name")?;
    if let Some(s) = name.as_str() {
        return (!s.is_empty()).then(|| PersonName::Text(s.to_owned()));
    }
    let names: Vec<&Value> = name.as_array()?.iter().filter(|n| n.is_object()).collect();
    let current: Vec<&Value> = names
        .iter()
        .copied()
        .filter(|n| n.get("use").and_then(Value::as_str) != Some("old"))
        .collect();
    let pool = if current.is_empty() { names } else { current };
    if let Some(text) = pool.iter().find_map(|n| str_member(n, "text")) {
        return Some(PersonName::Text(text.to_owned()));
    }
    pool.iter().find_map(|n| name_parts(n))
}

/// The resource's identifiers that have a value.
fn identifiers_of(resource: &Value) -> Vec<Identifier> {
    let Some(list) = resource.get("identifier").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|id| {
            let value = str_member(id, "value")?.to_owned();
            let ty = id.get("type");
            let codings = ty
                .and_then(|t| t.get("coding"))
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let label = ty
                .and_then(|t| str_member(t, "text"))
                .or_else(|| codings.iter().find_map(|c| str_member(c, "display")))
                .or_else(|| codings.iter().find_map(|c| str_member(c, "code")))
                .map(String::from);
            Some(Identifier {
                label,
                system: str_member(id, "system").map(String::from),
                value,
            })
        })
        .collect()
}

/// The [`EntryContext`] of a resource value.
fn context_of(resource: &Value) -> EntryContext {
    EntryContext {
        name: person_name(resource),
        identifiers: identifiers_of(resource),
        source: resource
            .get("meta")
            .and_then(|m| str_member(m, "source"))
            .map(String::from),
    }
}

/// The name as one plain string: supplied text as written, else
/// `family, given given` (the hosts that label parts use [`PersonName`]).
fn name_of(resource: &Value) -> Option<String> {
    match person_name(resource)? {
        PersonName::Text(text) => Some(text),
        PersonName::Parts { family, given } => {
            let given = given.join(" ");
            match family {
                Some(family) if given.is_empty() => Some(family),
                Some(family) => Some(format!("{family}, {given}")),
                None => Some(given),
            }
        }
    }
}

/// A short human label for a resource: its name if it has one, else the first
/// of a fixed list of descriptive fields (code text, coding display, title,
/// description, type text, status); empty when none apply. Drives the `summary`
/// column of the Bundle list.
fn summary_of(resource: &Value) -> String {
    let found = name_of(resource).or_else(|| {
        first_string(
            resource,
            &[
                &["code", "text"],
                &["code", "coding", "0", "display"],
                &["title"],
                &["description"],
                &["type", "text"],
                &["status"],
            ],
        )
    });
    // FHIR-F1: no descriptive field is the empty summary. (`unwrap_or_default`
    // is forbidden, and Clippy rewrites `unwrap_or(String::new())` into it.)
    let Some(summary) = found else {
        return String::new();
    };
    summary
}

/// The `url` of the first Bundle `link` whose `relation` matches (`next`,
/// `previous`, ...).
fn link(links: &[Value], relation: &str) -> Option<String> {
    links.iter().find_map(|l| {
        (l.get("relation").and_then(Value::as_str) == Some(relation))
            .then(|| l.get("url").and_then(Value::as_str).map(String::from))
            .flatten()
    })
}

/// The members of a JSON object, each left as unparsed text borrowed from
/// `text`; `None` when `text` is not an object. A repeated key keeps its last
/// value, as a full parse would.
fn members(text: &str) -> Option<HashMap<String, &RawValue>> {
    serde_json::from_str(text).ok()
}

/// A member parsed as a string; `None` when absent or not a string.
fn text_of(m: &HashMap<String, &RawValue>, key: &str) -> Option<String> {
    m.get(key)
        .and_then(|r| serde_json::from_str::<String>(r.get()).ok())
}

/// A string member of a nested object member (`response.status`).
fn nested_text(m: &HashMap<String, &RawValue>, outer: &str, key: &str) -> Option<String> {
    m.get(outer)
        .and_then(|r| members(r.get()))
        .and_then(|inner| text_of(&inner, key))
}

/// The resource members a row reads ([`summary_of`], type and id), parsed
/// into a small object; everything else in the resource stays unread.
fn brief(resource: &str) -> Value {
    pick(
        resource,
        &[
            "resourceType",
            "id",
            "name",
            "code",
            "title",
            "description",
            "type",
            "status",
        ],
    )
}

/// Only the `keys` members of a resource's text, parsed into a small object.
fn pick(resource: &str, keys: &[&str]) -> Value {
    let Some(m) = members(resource) else {
        return Value::Null;
    };
    let mut out = serde_json::Map::new();
    for &key in keys {
        if let Some(v) = m
            .get(key)
            .and_then(|r| serde_json::from_str::<Value>(r.get()).ok())
        {
            out.insert(key.to_owned(), v);
        }
    }
    Value::Object(out)
}

/// Build an [`Entry`] from one `Bundle.entry` object's text. Never fails:
/// absent or wrongly typed parts become empty strings, `None`, or
/// `Value::Null`. With `lazy`, the resource is not parsed (only the members a
/// row needs are).
fn parse_entry(text: &str, lazy: bool) -> Entry {
    // A non-object entry has no members at all.
    let m = members(text).unwrap_or_default();
    let raw = m.get("resource").map(|r| r.get());
    let resource = match raw {
        Some(raw) if !lazy => serde_json::from_str(raw).unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let brief_row;
    let row: &Value = match raw {
        Some(raw) if lazy => {
            brief_row = brief(raw);
            &brief_row
        }
        _ => &resource,
    };
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    Entry {
        full_url: text_of(&m, "fullUrl"),
        // FHIR-F1: an absent resource type is the empty string.
        resource_type: text(row, "resourceType").unwrap_or(String::new()),
        id: text(row, "id"),
        summary: summary_of(row),
        status: nested_text(&m, "response", "status"),
        search_mode: nested_text(&m, "search", "mode"),
        resource_raw: raw.map(String::from),
        resource,
    }
}

/// Read the Bundle's top level, then each entry.
fn read_bundle(text: &str, lazy: bool) -> Result<Bundle, FhirError> {
    let top = crate::top_members(text)?;
    match top
        .get("resourceType")
        .and_then(|r| serde_json::from_str::<String>(r.get()).ok())
        .as_deref()
    {
        Some("Bundle") => {}
        Some(_) => return Err(FhirError::NotBundle),
        None => return Err(FhirError::NotFhir),
    }
    let links: Vec<Value> = top
        .get("link")
        .and_then(|r| serde_json::from_str(r.get()).ok())
        .unwrap_or_default();
    let entries: Vec<&RawValue> = top
        .get("entry")
        .and_then(|r| serde_json::from_str(r.get()).ok())
        .unwrap_or_default();
    Ok(Bundle {
        // FHIR-F1: an absent bundle type is the empty string.
        bundle_type: text_of(&top, "type").as_deref().unwrap_or("").to_owned(),
        total: top
            .get("total")
            .and_then(|r| serde_json::from_str::<u64>(r.get()).ok()),
        entries: entries.iter().map(|e| parse_entry(e.get(), lazy)).collect(),
        next: link(&links, "next"),
        previous: link(&links, "previous"),
    })
}

/// Parse a `Bundle` resource.
///
/// The paging links are returned as-is; this function does not check that they
/// stay on the profile's server (see [`FhirError::ForeignLink`] and the request
/// layer for that).
///
/// # Examples
/// ```
/// let b = vix_fhir::parse_bundle(
///     r#"{"resourceType":"Bundle","type":"searchset","total":1,
///         "entry":[{"resource":{"resourceType":"Patient","id":"7"}}]}"#,
/// ).unwrap();
/// assert_eq!(b.entries[0].reference(), "Patient/7");
/// ```
///
/// # Errors
/// [`FhirError::NotJson`], [`FhirError::Incomplete`] (the JSON stops before
/// its end), [`FhirError::NotFhir`] or [`FhirError::NotBundle`].
pub fn parse_bundle(text: &str) -> Result<Bundle, FhirError> {
    read_bundle(text, false)
}

/// Parse a `Bundle` for browsing, leaving each resource unparsed (T814).
///
/// Every row field (`reference`, `summary`, `status`, `search_mode`) is as
/// [`parse_bundle`] gives it, but [`Entry::resource`] is `Value::Null`: the
/// resource is kept only as its text in [`Entry::resource_raw`], and
/// [`Entry::resource_pretty`] / [`Entry::resource_value`] read it when the
/// entry is opened. A parsed `Value` takes many times the memory of its text,
/// so this is what a large Bundle is browsed with.
///
/// # Examples
/// ```
/// let b = vix_fhir::parse_bundle_lazy(
///     r#"{"resourceType":"Bundle","entry":[{"resource":{"resourceType":"Patient","id":"7"}}]}"#,
/// ).unwrap();
/// assert!(b.entries[0].resource.is_null());
/// assert_eq!(b.entries[0].resource_value().unwrap()["id"], "7");
/// ```
///
/// # Errors
/// As [`parse_bundle`].
pub fn parse_bundle_lazy(text: &str) -> Result<Bundle, FhirError> {
    read_bundle(text, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCHSET: &str = r#"{
      "resourceType":"Bundle","type":"searchset","total":3,
      "link":[{"relation":"self","url":"https://s/Patient"},
              {"relation":"next","url":"https://s/Patient?page=2"}],
      "entry":[
        {"fullUrl":"https://s/Patient/1","resource":{"resourceType":"Patient","id":"1",
          "name":[{"family":"Smith","given":["John","Q"]}]},"search":{"mode":"match"}},
        {"resource":{"resourceType":"Observation","id":"o1","code":{"coding":[{"display":"Heart rate"}]}}},
        {"resource":{"resourceType":"Organization","id":"org","name":"Acme"}}
      ]}"#;

    #[test]
    fn bundle_entry_keeps_decimal_precision() {
        let b = parse_bundle(
            r#"{"resourceType":"Bundle","entry":[{"resource":{"resourceType":"Observation",
            "valueQuantity":{"value":2.00,"unit":"mg/L"}}}]}"#,
        )
        .unwrap();
        let shown = b.entries[0].resource_pretty().unwrap();
        assert!(shown.contains("\"value\": 2.00"), "{shown}");
        assert!(shown.contains("mg/L"));
    }

    #[test]
    fn parses_entries_and_links() {
        let b = parse_bundle(SEARCHSET).unwrap();
        assert_eq!(b.bundle_type, "searchset");
        assert_eq!(b.total, Some(3));
        assert_eq!(b.next.as_deref(), Some("https://s/Patient?page=2"));
        assert_eq!(b.previous, None);
        assert_eq!(b.entries.len(), 3);
        assert_eq!(b.entries[0].reference(), "Patient/1");
        assert_eq!(b.entries[0].summary, "Smith, John Q");
        assert_eq!(b.entries[0].search_mode.as_deref(), Some("match"));
        assert_eq!(b.entries[1].summary, "Heart rate");
        assert_eq!(b.entries[2].summary, "Acme");
        assert!(b.entries[0].resource_pretty().unwrap().contains("\n  "));
    }

    #[test]
    fn transaction_response_entries_have_no_resource() {
        let b = parse_bundle(
            r#"{"resourceType":"Bundle","type":"transaction-response",
            "entry":[{"fullUrl":"urn:uuid:1","response":{"status":"201 Created"}}]}"#,
        )
        .unwrap();
        assert_eq!(b.entries[0].status.as_deref(), Some("201 Created"));
        assert_eq!(b.entries[0].reference(), "urn:uuid:1");
        assert_eq!(b.entries[0].resource_pretty(), None);
        assert_eq!(b.next, None);
    }

    #[test]
    fn empty_bundle_and_wrong_kinds() {
        assert_eq!(
            parse_bundle(r#"{"resourceType":"Bundle"}"#)
                .unwrap()
                .entries
                .len(),
            0
        );
        assert_eq!(
            parse_bundle(r#"{"resourceType":"Patient"}"#),
            Err(FhirError::NotBundle)
        );
        assert_eq!(parse_bundle("[]"), Err(FhirError::NotFhir));
        assert_eq!(parse_bundle("{"), Err(FhirError::Incomplete));
        assert_eq!(parse_bundle("{]"), Err(FhirError::NotJson));
    }

    #[test]
    fn hostile_shapes_never_panic() {
        for text in [
            r#"{"resourceType":"Bundle","entry":"x"}"#,
            r#"{"resourceType":"Bundle","entry":[1,null,[],{"resource":5}]}"#,
            r#"{"resourceType":"Bundle","link":[{"relation":1}],"total":-1}"#,
            r#"{"resourceType":"Bundle","entry":[{"resource":{"name":[[]]}}]}"#,
            r#"{"resourceType":"Bundle","entry":[{"fullUrl":7,"response":"x","search":[]}]}"#,
        ] {
            let _ = parse_bundle(text);
            let _ = parse_bundle_lazy(text);
        }
    }

    #[test]
    fn lazy_rows_match_eager_rows_and_keep_resources_as_text() {
        let eager = parse_bundle(SEARCHSET).unwrap();
        let lazy = parse_bundle_lazy(SEARCHSET).unwrap();
        assert_eq!(lazy.entries.len(), eager.entries.len());
        assert_eq!(lazy.next, eager.next);
        assert_eq!(lazy.total, eager.total);
        for (l, e) in lazy.entries.iter().zip(&eager.entries) {
            assert_eq!(l.reference(), e.reference());
            assert_eq!(l.summary, e.summary);
            assert_eq!(l.search_mode, e.search_mode);
            assert_eq!(l.resource_raw, e.resource_raw);
            assert!(l.resource.is_null());
            assert!(l.has_resource());
            assert_eq!(l.resource_value().unwrap().as_ref(), &e.resource);
            assert_eq!(l.resource_pretty(), e.resource_pretty());
        }
        let tx = parse_bundle_lazy(
            r#"{"resourceType":"Bundle","entry":[{"response":{"status":"200"}},{"resource":null}]}"#,
        )
        .unwrap();
        assert!(!tx.entries[0].has_resource());
        assert_eq!(tx.entries[0].resource_value(), None);
        assert!(!tx.entries[1].has_resource());
        assert_eq!(tx.entries[1].resource_pretty(), None);
        assert_eq!(tx.entries[1].resource_value(), None);
    }

    #[test]
    fn a_bundle_that_stops_early_is_incomplete_not_unreadable() {
        let whole = SEARCHSET.to_string();
        let cut = whole.get(..whole.len() / 2).unwrap();
        assert_eq!(parse_bundle(cut), Err(FhirError::Incomplete));
        assert_eq!(parse_bundle_lazy(cut), Err(FhirError::Incomplete));
        assert_eq!(
            parse_bundle("{\"resourceType\":\"Bundle\" x"),
            Err(FhirError::NotJson)
        );
    }

    #[test]
    fn reference_human_name_and_pretty_fallbacks() {
        let b = parse_bundle(
            r#"{"resourceType":"Bundle","entry":[
                {"resource":{"resourceType":"Patient","name":[{"text":"Dr. Ada"}]}},
                {"resource":{"resourceType":"Patient","name":[{"given":["Ada","L."]}]}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(b.entries[0].reference(), "Patient");
        assert_eq!(b.entries[0].summary, "Dr. Ada");
        assert_eq!(b.entries[1].summary, "Ada L.");

        let mut without_raw = b.entries[0].clone();
        without_raw.resource_raw = None;
        let pretty = without_raw.resource_pretty().unwrap();
        assert!(pretty.contains("Dr. Ada"));
    }

    /// Same-name synthetic records (T815): one name, two sources, told apart
    /// by labelled identifiers, `fullUrl` and `meta.source`.
    const SAME_NAME: &str = r##"{"resourceType":"Bundle","entry":[
      {"fullUrl":"https://a.example/fhir/Patient/p1","resource":{"resourceType":"Patient","id":"p1",
        "meta":{"source":"#clinic-a"},
        "identifier":[{"type":{"text":"MRN"},"system":"https://a.example/mrn","value":"A-100"}],
        "name":[{"family":"García","given":["Lucía"]}]}},
      {"fullUrl":"https://b.example/fhir/Patient/p1","resource":{"resourceType":"Patient","id":"p1",
        "meta":{"source":"#clinic-b"},
        "identifier":[{"value":""},{"type":{"coding":[{"code":"MR"}]},"value":"B-200"},
                      {"type":{"coding":[{"code":"NI"},{"display":"National id"}]},"system":"urn:oid:9","value":"9"}],
        "name":[{"family":"García","given":["Lucía"]}]}}
    ]}"##;

    #[test]
    fn same_name_records_differ_by_identifier_and_source() {
        for b in [
            parse_bundle(SAME_NAME).unwrap(),
            parse_bundle_lazy(SAME_NAME).unwrap(),
        ] {
            let (a, c) = (b.entries[0].context(), b.entries[1].context());
            assert_eq!(a.name, c.name);
            assert_eq!(b.entries[0].reference(), b.entries[1].reference());
            assert_eq!(a.source.as_deref(), Some("#clinic-a"));
            assert_eq!(c.source.as_deref(), Some("#clinic-b"));
            assert_eq!(
                a.identifiers,
                vec![Identifier {
                    label: Some("MRN".into()),
                    system: Some("https://a.example/mrn".into()),
                    value: "A-100".into(),
                }]
            );
            // The empty value is dropped; a coding's code labels when no text;
            // a display wins over a code.
            assert_eq!(c.identifiers.len(), 2);
            assert_eq!(c.identifiers[0].label.as_deref(), Some("MR"));
            assert_eq!(c.identifiers[0].system, None);
            assert_eq!(c.identifiers[1].label.as_deref(), Some("National id"));
        }
    }

    #[test]
    fn supplied_text_wins_and_parts_carry_no_order() {
        let b = parse_bundle_lazy(
            r#"{"resourceType":"Bundle","entry":[
              {"resource":{"resourceType":"Patient","name":[
                {"family":"عبد الله","given":["محمد"]},{"text":"محمد عبد الله"}]}},
              {"resource":{"resourceType":"Patient","name":[{"given":["Sukarno"]}]}},
              {"resource":{"resourceType":"Patient","name":[{"family":"山田"}]}},
              {"resource":{"resourceType":"Patient","name":[
                {"use":"old","text":"Old Name"},{"family":"Okafor","given":["Ngozi"]}]}},
              {"resource":{"resourceType":"Patient","name":[{"use":"old","text":"Only Old"}]}},
              {"resource":{"resourceType":"Organization","name":"Clínica Norte"}},
              {"resource":{"resourceType":"Patient","name":[{"text":" "},5,{"given":[""]}]}},
              {"resource":{"resourceType":"Observation"}}
            ]}"#,
        )
        .unwrap();
        let name = |i: usize| b.entries[i].context().name;
        assert_eq!(name(0), Some(PersonName::Text("محمد عبد الله".into())));
        assert_eq!(b.entries[0].summary, "محمد عبد الله");
        assert_eq!(
            name(1),
            Some(PersonName::Parts {
                family: None,
                given: vec!["Sukarno".into()]
            })
        );
        assert_eq!(b.entries[1].summary, "Sukarno");
        assert_eq!(
            name(2),
            Some(PersonName::Parts {
                family: Some("山田".into()),
                given: vec![]
            })
        );
        assert_eq!(b.entries[2].summary, "山田");
        assert_eq!(
            name(3),
            Some(PersonName::Parts {
                family: Some("Okafor".into()),
                given: vec!["Ngozi".into()]
            })
        );
        assert_eq!(name(4), Some(PersonName::Text("Only Old".into())));
        assert_eq!(name(5), Some(PersonName::Text("Clínica Norte".into())));
        assert_eq!(name(6), None);
        assert_eq!(b.entries[7].context(), EntryContext::default());
        let none =
            parse_bundle(r#"{"resourceType":"Bundle","entry":[{"response":{"status":"200"}}]}"#)
                .unwrap();
        assert_eq!(none.entries[0].context(), EntryContext::default());
    }
}

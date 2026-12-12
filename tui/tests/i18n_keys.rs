//! Repository invariants for the i18n catalog: every `t!` key resolves, and
//! every call site fills exactly the placeholders its string declares.
//!
//! `rust_i18n` returns the key itself when a translation is missing, so a typo
//! or a forgotten `locales/` entry does not fail the build — it ships,
//! and the user sees `confirm.delete` where a sentence should be. (That exact
//! bug reached the file explorer's delete dialog.) This test walks the
//! workspace source, collects every `t!("…")` key, and asserts the catalog
//! defines it, so the gate catches the next one.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use vix_i18n::t;

/// The repository root (this test's package lives in `tui/`).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// Every `.rs` file in the workspace, skipping build output and VCS metadata.
fn rust_sources(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                // `.cargo` is skipped because GitLab CI points CARGO_HOME at
                // `$CI_PROJECT_DIR/.cargo` (for caching — see .gitlab-ci.yml),
                // landing the registry source cache, vendored dependency
                // source included, inside the workspace this walks.
                // `.claude` is skipped because agent worktrees live under
                // `.claude/worktrees/`: other branches' checkouts, not this tree.
                if name == "target"
                    || name == ".git"
                    || name == "fuzz"
                    || name == ".cargo"
                    || name == ".claude"
                {
                    continue;
                }
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

/// The i18n keys `text` passes to `t!`, ignoring doc comments (which show the
/// macro's *shape*, e.g. `t!("key")`, rather than naming a real key).
fn keys_in(text: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("///") || trimmed.starts_with("//!") || trimmed.starts_with("//") {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("t!(") {
            // Skip `format!(`, `write!(`, … — only a bare `t!` counts.
            let is_macro_t = rest[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            rest = &rest[at + 3..];
            if !is_macro_t {
                continue;
            }
            let after = rest.trim_start();
            let Some(body) = after.strip_prefix('"') else {
                continue; // a computed key; nothing static to check
            };
            if let Some(end) = body.find('"') {
                keys.insert(body[..end].to_string());
            }
        }
    }
    keys
}

/// Every `.yml` file under `locales/`, parsed and merged into one map — the
/// same thing `rust_i18n::i18n!` does at macro-expansion time (T148 split
/// the single `locales/app.yml` into one file per key namespace). Panics
/// (naming the offending key) if two files define the same key: rust-i18n's
/// own merge silently lets one win, which would hide a real mistake (a key
/// copy-pasted into the wrong namespace file, or moved without deleting its
/// old copy).
fn load_catalog(root: &Path) -> BTreeMap<String, serde_norway::Value> {
    let dir = root.join("crates/vix-i18n/locales");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("locales/ directory")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "yml"))
        .collect();
    paths.sort();

    let mut merged = BTreeMap::new();
    for path in paths {
        let yaml = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let map: BTreeMap<String, serde_norway::Value> = serde_norway::from_str(&yaml)
            .unwrap_or_else(|e| panic!("{} does not parse as YAML: {e}", path.display()));
        for (key, value) in map {
            if key == "_version" {
                continue; // each file's own format marker, not a message
            }
            assert!(
                merged.insert(key.clone(), value).is_none(),
                "key `{key}` is defined in more than one locales/*.yml file \
                 (also seen in {})",
                path.display()
            );
        }
    }
    merged
}

/// Every top-level key defined across `locales/*.yml`.
fn catalog_keys(root: &Path) -> BTreeSet<String> {
    load_catalog(root).into_keys().collect()
}

#[test]
fn every_translation_key_used_in_code_exists_in_the_catalog() {
    let root = workspace_root();
    let catalog = catalog_keys(&root);
    assert!(catalog.len() > 1000, "catalog looks truncated");

    let mut missing: Vec<(String, String)> = Vec::new();
    for path in rust_sources(&root) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for key in keys_in(&text) {
            if !catalog.contains(&key) {
                let shown = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                missing.push((key, shown));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "these `t!` keys are not in locales/, so the UI would show the \
         raw key: {missing:#?}"
    );
}

/// The `(key, argument names)` of every `t!` call in `text`, doc comments aside.
///
/// Only calls whose argument list closes on the same line are returned: the
/// argument list is read with a paren-balanced scan (so `path.display()` does
/// not end it early), and a call continued on the next line is skipped rather
/// than reported with half its arguments.
fn calls_in(text: &str) -> Vec<(String, BTreeSet<String>)> {
    let mut calls = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("t!(") {
            let is_macro_t = rest[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            rest = &rest[at + 3..];
            if !is_macro_t {
                continue;
            }
            let after = rest.trim_start();
            let Some(body) = after.strip_prefix('"') else {
                continue; // a computed key; nothing static to check
            };
            let Some(end) = body.find('"') else { continue };
            let key = body[..end].to_string();

            // Walk to the `)` that closes this `t!(`, skipping string literals
            // and nested calls, and keep the text at this call's own depth —
            // `path.display()` contributes `path.display`, not a stray paren.
            let mut depth = 1usize;
            let mut in_string = false;
            let mut segment = String::new();
            let mut closed = false;
            let mut chars = body[end + 1..].chars().peekable();
            while let Some(c) = chars.next() {
                if in_string {
                    if c == '\\' {
                        chars.next();
                    } else if c == '"' {
                        in_string = false;
                    }
                    continue;
                }
                match c {
                    '"' => in_string = true,
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            closed = true;
                            break;
                        }
                    }
                    _ if depth == 1 => segment.push(c),
                    _ => {}
                }
            }
            // Each `name = value` argument, comma-separated at this depth.
            let names: BTreeSet<String> = segment
                .split(',')
                .filter_map(|arg| arg.split_once('='))
                .map(|(name, _)| name.trim().to_string())
                .filter(|name| {
                    !name.is_empty()
                        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
                        && !name.starts_with(|c: char| c.is_ascii_digit())
                })
                .collect();
            if closed {
                calls.push((key, names));
            }
        }
    }
    calls
}

/// The `%{name}` placeholders in a catalog entry's English text.
fn placeholders(entry: &serde_norway::Value) -> BTreeSet<String> {
    let Some(text) = entry.get("en").and_then(serde_norway::Value::as_str) else {
        return BTreeSet::new();
    };
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("%{") {
        rest = &rest[at + 2..];
        if let Some(end) = rest.find('}') {
            names.insert(rest[..end].to_string());
            rest = &rest[end + 1..];
        }
    }
    names
}

#[test]
fn every_call_site_fills_the_placeholders_its_string_declares() {
    // A `%{name}` nobody fills renders literally in the UI; an argument with no
    // placeholder is silently dropped. Both shipped: `status.locale` declared
    // `%{locale}`, which `t!` reserves for choosing the target locale, so the
    // status line read `Language: %{locale}`; and `msg.git_failed` was handed an
    // `error` it had nowhere to put, so git failures lost their reason.
    let root = workspace_root();
    let catalog = load_catalog(&root);

    let mut problems: Vec<String> = Vec::new();
    for path in rust_sources(&root) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let shown = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (key, mut args) in calls_in(&text) {
            let Some(entry) = catalog.get(&key) else {
                continue; // missing keys are the other test's business
            };
            // `locale` selects the target locale; it is never an interpolation.
            args.remove("locale");
            let declared = placeholders(entry);
            for missing in declared.difference(&args) {
                problems.push(format!("{shown}: {key}: nothing fills %{{{missing}}}"));
            }
            for extra in args.difference(&declared) {
                problems.push(format!("{shown}: {key}: `{extra}` has no placeholder"));
            }
        }
    }
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "i18n interpolation mismatches: {problems:#?}"
    );
}

/// Every non-`en` locale code this branch guarantees a coverage floor for,
/// mapped to the minimum number of `locales/` entries that must
/// carry it — a ratchet (T148): bump a number up when a backfill pass
/// improves that locale's coverage, never down. `i18n_coverage_report_and_
/// floor` fails loudly on a real regression rather than shipping it
/// silently (`rust_i18n` falls back to `en` with no build error at all).
///
/// Only the 14 core locales (`es`/`fr`/`de`/`cy`/`ga`/`gd`/`pl`/`pt`/`ru`/
/// `ar`/`hi`/`bn`/`zh`/`ja`, 100% covered as of T148(b)'s backfill) get a
/// real floor here; `core_locales_translate_every_key` holds them at 100%. `tlh`/`sjn` (Klingon/Sindarin) and
/// `el`/`fa`/`id`/`it`/`ko`/`nl`/`th`/`tr`/`uk`/`vi` sit at single-digit
/// entry counts — an easter egg and an experimental seed batch
/// respectively, neither a real coverage commitment yet — so they're
/// floored at `0` (tracked in the table, never allowed to regress even
/// from near-nothing, but not held to the 14-locale bar until a future
/// task actually commits to them).
const LOCALE_FLOORS: &[(&str, usize)] = &[
    ("ar", 2418),
    ("bn", 2418),
    ("cy", 2418),
    ("de", 2418),
    ("el", 16),
    ("es", 2418),
    ("fa", 16),
    ("fr", 2418),
    ("ga", 2418),
    ("gd", 2418),
    ("hi", 2418),
    ("id", 16),
    ("it", 16),
    ("ja", 2418),
    ("ko", 16),
    ("nl", 16),
    ("pl", 2418),
    ("pt", 2418),
    ("ru", 2418),
    ("sjn", 19),
    ("th", 16),
    ("tlh", 21),
    ("tr", 16),
    ("uk", 16),
    ("vi", 16),
    ("zh", 2418),
];

/// Every catalog entry that's a real message (`load_catalog` already skips
/// `_version`; a malformed non-mapping entry is
/// `catalog_entries_are_maps_of_locale_to_string`'s job to report, so it's
/// just dropped here rather than double-reported).
pub(crate) fn catalog_entries(root: &Path) -> BTreeMap<String, serde_norway::Mapping> {
    load_catalog(root)
        .into_iter()
        .filter_map(|(k, v)| match v {
            serde_norway::Value::Mapping(m) => Some((k, m)),
            _ => None,
        })
        .collect()
}

/// How many `entries` carry each locale code seen anywhere in the catalog.
fn locale_coverage(entries: &BTreeMap<String, serde_norway::Mapping>) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries.values() {
        for key in entry.keys() {
            if let Some(locale) = key.as_str() {
                *counts.entry(locale.to_string()).or_insert(0) += 1;
            }
        }
    }
    counts
}

#[test]
fn i18n_coverage_report_and_floor() {
    let root = workspace_root();
    let entries = catalog_entries(&root);
    let total = entries.len();
    assert!(total > 1000, "catalog looks truncated");
    let counts = locale_coverage(&entries);

    // A table locale-count/percentage table, most-covered first — visible
    // with `cargo test i18n_coverage_report_and_floor -- --nocapture`, or
    // in the failure output below if the ratchet catches a regression.
    let mut report: Vec<(&str, usize)> = counts.iter().map(|(l, &n)| (l.as_str(), n)).collect();
    report.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut table = String::new();
    for (locale, n) in &report {
        let pct = 100.0 * f64::from(u32::try_from(*n).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(total).unwrap_or(1));
        writeln!(table, "  {locale:>4}  {n:>5} / {total} ({pct:5.1}%)")
            .expect("writing to a String cannot fail");
    }
    println!("locales/ coverage ({total} entries):\n{table}");

    // Every locale actually present in the catalog must have a floor
    // entry — an untracked locale (a first key someone just added under a
    // brand new code) can only silently regress later if nothing here
    // ever asserts on it. `en` is exempt: it's the base language every
    // entry already must carry (`catalog_entries_are_maps_of_locale_to_
    // string` enforces that directly), not a coverage concern in the same
    // sense as a translation.
    let untracked: Vec<&str> = counts
        .keys()
        .map(String::as_str)
        .filter(|l| *l != "en" && !LOCALE_FLOORS.iter().any(|(f, _)| f == l))
        .collect();
    assert!(
        untracked.is_empty(),
        "these locale codes appear in locales/ but have no LOCALE_FLOORS \
         entry in tests/i18n_keys.rs: {untracked:#?}"
    );

    let regressed: Vec<String> = LOCALE_FLOORS
        .iter()
        .filter_map(|(locale, floor)| {
            let actual = counts.get(*locale).copied().unwrap_or(0);
            (actual < *floor).then(|| format!("{locale}: {actual} < floor {floor}"))
        })
        .collect();
    assert!(
        regressed.is_empty(),
        "locale coverage regressed below its floor in tests/i18n_keys.rs \
         (lower LOCALE_FLOORS only if the drop is deliberate, e.g. a removed \
         key, never to paper over a real regression): {regressed:#?}"
    );
}

/// The 14 core locales, which translate every key (T863). The
/// [`LOCALE_FLOORS`] ratchet alone cannot hold them there: a floor is only
/// bumped by hand after a backfill, so it sat at 2,418 while the catalog grew
/// past 4,000 keys, and four new keys shipped with English only in every core
/// locale without the floor noticing.
const CORE_LOCALES: &[&str] = &[
    "es", "fr", "de", "cy", "ga", "gd", "pl", "pt", "ru", "ar", "hi", "bn", "zh", "ja",
];

#[test]
fn core_locales_translate_every_key() {
    let root = workspace_root();
    let entries = catalog_entries(&root);
    assert!(entries.len() > 1000, "catalog looks truncated");
    let mut missing = Vec::new();
    for (key, entry) in &entries {
        let absent: Vec<&str> = CORE_LOCALES
            .iter()
            .copied()
            .filter(|locale| {
                entry
                    .get(*locale)
                    .and_then(serde_norway::Value::as_str)
                    .is_none_or(|s| s.trim().is_empty())
            })
            .collect();
        if !absent.is_empty() {
            missing.push(format!("{key}: {}", absent.join(" ")));
        }
    }
    assert!(
        missing.is_empty(),
        "these keys have no text in a core locale, so they would read in English \
         there; add a translation for each locale listed: {missing:#?}"
    );
}

#[test]
fn catalog_entries_are_maps_of_locale_to_string() {
    // A key whose value is a bare string (rather than `locale: text`) silently
    // fails to translate; catch the shape here.
    let root = workspace_root();
    let mut bad = Vec::new();
    for (key, value) in load_catalog(&root) {
        match value {
            serde_norway::Value::Mapping(m) => {
                if !m.contains_key(serde_norway::Value::String("en".into())) {
                    bad.push(format!("{key}: no `en` fallback"));
                }
            }
            _ => bad.push(format!("{key}: not a locale map")),
        }
    }
    assert!(bad.is_empty(), "malformed catalog entries: {bad:#?}");
}

/// Counted messages (T565). `rust-i18n` has no plural rules, so a string like
/// `"%{n} wierszy"` is one fixed form for every number, and Arabic (six number
/// categories), Russian and Polish (three each) read wrongly at most counts. The
/// fix chosen is to phrase these three locales count-invariantly — the number
/// follows a label and a colon (`"Wiersze: %{n}"`) — rather than invent a plural
/// layer. This list is every key whose English text carries a count.
const COUNTED_KEYS: &[&str] = &[
    "confirm.delete",
    "confirm.delete_hard",
    "msg.scripts_reloaded",
    "msg.keybindings_reloaded",
    "msg.db_rows",
    "msg.db_rows_truncated",
    "msg.db_ran_all",
    "msg.db_erd_built",
    "msg.db_imported",
    "msg.db_changes_committed",
    "msg.db_edit_not_one_row",
    "status.session_restored",
    "status.renamed_in",
    "status.highlights_n",
    "status.symbols_n",
    "status.references_n",
    "status.todos_n",
    "status.diagnostics_n",
    "status.org_sparse",
    "status.org_agenda_view",
    "status.roam_synced",
    "status.node_reset",
    "status.workspace_opened_skipped",
    "status.git_reloaded",
    "status.settings_imported",
    "status.cut_n",
    "status.copied_n",
    "status.deleted_n",
    "status.macro_recorded",
    "status.matches",
    "status.matches_n",
    "status.matches_in_files",
    "status.wgrep_opened",
    "status.definitions_n",
    "ui.script_trust_message",
    "ui.file_browser_count",
    "status.reloaded_external",
];

/// A count placeholder directly followed by a noun (`"%{n} wierszy"`), which is
/// grammatically right for only some numbers. An abbreviation (`"%{n} elem."`)
/// is invariant and allowed.
fn count_before_noun(text: &str) -> Option<String> {
    for placeholder in ["%{n}", "%{count}"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(placeholder) {
            let after = &text[from + at + placeholder.len()..];
            from += at + placeholder.len();
            let Some(rest) = after.strip_prefix(' ') else {
                continue;
            };
            let word: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
            let starts_with_letter = word.chars().next().is_some_and(char::is_alphabetic);
            // A one- or two-letter word is a preposition or particle ("в"), not
            // a noun; a trailing `.` (before any closing punctuation) marks an
            // abbreviation.
            let is_short = word.chars().filter(|c| c.is_alphabetic()).count() <= 2;
            let is_abbreviation = word
                .trim_end_matches(['?', '!', ')', ',', ':'])
                .ends_with('.');
            if starts_with_letter && !is_short && !is_abbreviation {
                return Some(format!("{placeholder} {word}"));
            }
        }
    }
    None
}

#[test]
fn counted_messages_in_ar_ru_pl_are_count_invariant() {
    let root = workspace_root();
    let catalog = load_catalog(&root);
    let mut bad = Vec::new();
    for key in COUNTED_KEYS {
        let entry = catalog
            .get(*key)
            .unwrap_or_else(|| panic!("counted key `{key}` is not in the catalog"));
        for locale in ["ar", "ru", "pl"] {
            let Some(text) = entry.get(locale).and_then(serde_norway::Value::as_str) else {
                bad.push(format!("{key} has no {locale} text"));
                continue;
            };
            if let Some(found) = count_before_noun(text) {
                bad.push(format!("{key} [{locale}]: `{found}` in {text:?}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "these counted strings put the number before a noun, which is wrong for most \
         counts in ar/ru/pl (rephrase as `Label: %{{n}}`): {bad:#?}"
    );
}

/// The save decisions (T796, audit PQ-06): the three messages that ask about,
/// or refuse, a save that could lose data, and every label their choices
/// lead to: the dialog's title, the status line each answer leaves, the
/// compare view's title and identical-files notice, and the menu items the
/// messages name. A missing locale here would show a destructive choice in
/// English, so unlike the aggregate [`LOCALE_FLOORS`] these must have direct
/// text in every language the chooser offers.
const SAVE_DECISION_KEYS: &[&str] = &[
    "confirm.save_as_overwrite",
    "confirm.save_conflict",
    "msg.save_unmappable",
    "ui.confirm",
    "status.save_as_cancelled",
    "status.save_conflict_kept",
    "ui.save_conflict_compare",
    "status.diff_identical",
    "menu.file",
    "menu.item.file.save",
    "menu.item.file.save_as",
    "menu.item.file.save_with_encoding",
];

/// The `%{name}` placeholders in `text`.
fn placeholders_in(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("%{") {
        rest = &rest[at + 2..];
        if let Some(end) = rest.find('}') {
            names.insert(rest[..end].to_string());
            rest = &rest[end + 1..];
        }
    }
    names
}

/// The direct (non-fallback) text of `key` in `locale`, if it has any.
fn direct<'a>(
    entries: &'a BTreeMap<String, serde_norway::Mapping>,
    key: &str,
    locale: &str,
) -> Option<&'a str> {
    entries
        .get(key)?
        .get(locale)
        .and_then(serde_norway::Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

#[test]
fn save_decisions_have_direct_text_in_every_chooser_locale() {
    let entries = catalog_entries(&workspace_root());
    let mut missing = Vec::new();
    let mut wrong = Vec::new();
    for key in SAVE_DECISION_KEYS {
        let english = direct(&entries, key, "en").unwrap_or_else(|| panic!("{key} has no en"));
        let want = placeholders_in(english);
        for locale in vix_locale_model::LOCALES {
            match direct(&entries, key, locale.code) {
                // Reported pair by pair, even for a locale whose aggregate
                // coverage clears its floor.
                None => missing.push(format!("({key}, {})", locale.code)),
                Some(text) => {
                    let got = placeholders_in(text);
                    if got != want {
                        wrong.push(format!("({key}, {}): {got:?} != {want:?}", locale.code));
                    }
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "save decisions fall back to English in these (key, locale) pairs: {missing:#?}"
    );
    assert!(
        wrong.is_empty(),
        "placeholders differ from English: {wrong:#?}"
    );
}

#[test]
fn save_decision_key_hints_name_the_keys_the_app_reads() {
    // The answer keys are read as these Latin letters in every language
    // (`confirm_key`, `save_conflict_key`), so each translation must offer
    // exactly them, in the English order.
    let entries = catalog_entries(&workspace_root());
    let hints: &[(&str, &[&str])] = &[
        ("confirm.save_as_overwrite", &["y", "n"]),
        ("confirm.save_conflict", &["o", "c", "n"]),
    ];
    let mut bad = Vec::new();
    for (key, letters) in hints {
        for locale in vix_locale_model::LOCALES {
            let Some(text) = direct(&entries, key, locale.code) else {
                continue; // reported by the direct-text test
            };
            let mut from = 0;
            for letter in *letters {
                // A hint is the letter, an optional space and a colon (a
                // full-width one in Chinese).
                let found = [
                    format!("{letter}:"),
                    format!("{letter} :"),
                    format!("{letter}："),
                ]
                .iter()
                .filter_map(|h| text[from..].find(h.as_str()).map(|i| from + i + h.len()))
                .min();
                let Some(end) = found else {
                    bad.push(format!(
                        "({key}, {}): no `{letter}:` hint in order",
                        locale.code
                    ));
                    break;
                };
                from = end;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_unmappable_message_names_the_menu_item_as_each_locale_shows_it() {
    // "Try File → Save with Encoding…" must match the File menu the person
    // is looking at, in their language.
    let entries = catalog_entries(&workspace_root());
    let mut bad = Vec::new();
    for locale in vix_locale_model::LOCALES {
        let code = locale.code;
        let (Some(msg), Some(file), Some(item)) = (
            direct(&entries, "msg.save_unmappable", code),
            direct(&entries, "menu.file", code),
            direct(&entries, "menu.item.file.save_with_encoding", code),
        ) else {
            continue; // reported by the direct-text test
        };
        if !msg.contains(file) || !msg.contains(item) {
            bad.push(format!(
                "{code}: {msg:?} does not name {file:?} and {item:?}"
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn save_decisions_interpolate_a_non_latin_path_and_an_unmappable_character() {
    // Rendered through the real backend, by explicit locale (never
    // `set_locale`, which is process-global): a path in three scripts and a
    // character windows-1252 has no bytes for come through whole.
    let path = "/home/ünï/日本語/файл-ملف.txt";
    let mut bad = Vec::new();
    for locale in vix_locale_model::LOCALES {
        let code = locale.code;
        let rendered = [
            t!("confirm.save_as_overwrite", locale = code, path = path).to_string(),
            t!("confirm.save_conflict", locale = code, path = path).to_string(),
            t!(
                "msg.save_unmappable",
                locale = code,
                path = path,
                encoding = "windows-1252",
                ch = '日',
                code = "65E5"
            )
            .to_string(),
        ];
        for text in &rendered {
            if !text.contains(path) || text.contains("%{") {
                bad.push(format!("{code}: {text}"));
            }
        }
        let unmappable = &rendered[2];
        if !["windows-1252", "日", "U+65E5"]
            .iter()
            .all(|s| unmappable.contains(s))
        {
            bad.push(format!("{code}: {unmappable}"));
        }
        if code != "en"
            && rendered[0] == t!("confirm.save_as_overwrite", locale = "en", path = path)
        {
            bad.push(format!("{code}: the overwrite question is the English one"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

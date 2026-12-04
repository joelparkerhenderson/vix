//! Repository invariant for the cookbook (`docs/cookbook.md`, T828).
//!
//! The cookbook tells readers which menu item, action id and key does each
//! job. Its first version had been written without looking: it named keys no
//! keymap binds, a `[format]` table no setting reads, and menu paths that
//! did not exist. So every such claim is now checked against the source:
//!
//! 1. A bold menu path (`**File → Save**`) names a real menu, submenu or item,
//!    by its English label, in [`vix_menu::all_menus`]. When an action id in
//!    parentheses follows it (`**File → Save** (` + "`file.save`" + `)`), that item runs it.
//! 2. A key followed by an action id (`` `C-s` (`file.save`) ``) is bound to it in
//!    the default Apple keymap, or in the keymap named after a comma
//!    (`` `C-x C-s` (`file.save`, Emacs) ``), as the generated
//!    `docs/reference/keybindings-*.md` pages list them (the shared bindings
//!    count for every keymap).
//! 3. Every action id in parentheses is in `docs/reference/actions.md`, or
//!    starts with one of the dynamic prefixes (`view.keymap:`, …).
//!
//! The FAQ and the tutorials written in the same forms (`CHECKED_PAGES`) get
//! all three checks too.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use vix_action_catalog::dispatch_scan::DYNAMIC_PREFIXES;

/// The repository root (this test's package lives in `tui/`).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(repo_root().join(relative))
        .unwrap_or_else(|e| panic!("read {relative}: {e}"))
}

/// A menu label in English, whatever locale another test in this binary
/// has switched to. A label that is not a translation key (a locale's own
/// name, a theme's name) is shown as it is.
fn english(key: &str) -> String {
    vix_i18n::_rust_i18n_try_translate("en", key)
        .map_or_else(|| key.to_string(), std::borrow::Cow::into_owned)
}

/// Every menu path, joined with ` → `: the action ids each leaf path runs,
/// and an empty set for a menu or submenu.
fn menu_paths() -> BTreeMap<String, BTreeSet<&'static str>> {
    fn walk(
        prefix: &str,
        items: &'static [vix_menu::Item],
        out: &mut BTreeMap<String, BTreeSet<&'static str>>,
    ) {
        for item in items {
            if item.is_separator() {
                continue;
            }
            let path = format!("{prefix} → {}", english(item.label));
            let entry = out.entry(path.clone()).or_default();
            if let Some(sub) = item.submenu {
                walk(&path, sub, out);
            } else {
                entry.insert(item.action);
            }
        }
    }
    let mut out = BTreeMap::new();
    for menu in vix_menu::all_menus() {
        let title = english(menu.name);
        out.entry(title.clone()).or_default();
        walk(&title, menu.items, &mut out);
    }
    out
}

/// The action ids `docs/reference/actions.md` lists.
fn listed_action_ids() -> BTreeSet<String> {
    let row = Regex::new(r"^\| `([^`]+)` \|").unwrap();
    read("docs/reference/actions.md")
        .lines()
        .filter_map(|l| row.captures(l).map(|c| c[1].to_string()))
        .collect()
}

/// One generated keybindings page: section heading (`Top level`,
/// ``After `C-x` ``) to the `(key, action id)` rows under it.
fn keymap_sections(name: &str) -> BTreeMap<String, BTreeSet<(String, String)>> {
    let row = Regex::new(r"^\| `(.+?)` \| .* \| `([^`]+)` \|$").unwrap();
    let mut out: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();
    let mut section = String::new();
    for line in read(&format!("docs/reference/keybindings-{name}.md")).lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            section = heading.to_string();
        } else if let Some(c) = row.captures(line) {
            out.entry(section.clone())
                .or_default()
                .insert((c[1].replace("\\|", "|"), c[2].to_string()));
        }
    }
    out
}

/// Whether `keys` (space-separated, a chord when more than one) runs `action`
/// in the keymap page `name` or among the shared bindings.
fn bound(keys: &str, action: &str, name: &str) -> bool {
    let tokens: Vec<&str> = keys.split(' ').collect();
    let (last, prefix) = tokens.split_last().expect("a key");
    let section = if prefix.is_empty() {
        "Top level".to_string()
    } else {
        format!("After `{}`", prefix.join(" "))
    };
    let pair = ((*last).to_string(), action.to_string());
    let in_page = keymap_sections(name)
        .get(&section)
        .is_some_and(|rows| rows.contains(&pair));
    // The shared page has a single table of plain keys, under its title.
    let shared = prefix.is_empty()
        && keymap_sections("shared")
            .values()
            .any(|rows| rows.contains(&pair));
    in_page || shared
}

/// Checks every bold menu path in `text` (and the action id in parentheses
/// after one) against `menus`, adding what is wrong to `problems`; returns
/// how many menu paths it found. A bold span that holds a menu path must not
/// wrap: the check reads one line at a time, so a wrapped one would go
/// unchecked.
fn check_menu_paths(
    text: &str,
    menus: &BTreeMap<String, BTreeSet<&'static str>>,
    problems: &mut Vec<String>,
) -> usize {
    let any_bold = Regex::new(r"(?s)\*\*(.+?)\*\*").unwrap();
    for c in any_bold.captures_iter(text) {
        let span = &c[1];
        if (span.contains(" → ") || span.contains("→\n")) && span.contains('\n') {
            problems.push(format!("menu path wraps across lines: **{span}**"));
        }
    }
    let menu_claim = Regex::new(r"\*\*([^*\n]+? → [^*\n]+?)\*\*(?:\s*\(`([^`]+)`\))?").unwrap();
    let mut menu_claims = 0_usize;
    for c in menu_claim.captures_iter(text) {
        menu_claims += 1;
        let path = &c[1];
        match (menus.get(path), c.get(2)) {
            (None, _) => problems.push(format!("no such menu path: **{path}**")),
            (Some(runs), Some(id)) if !runs.contains(id.as_str()) => {
                problems.push(format!("**{path}** runs {runs:?}, not `{}`", id.as_str()));
            }
            _ => {}
        }
    }
    menu_claims
}

/// How many claims of each kind [`check_claims`] found on a page.
struct Claims {
    menu_paths: usize,
    keys: usize,
    ids: usize,
}

/// Checks every claim in `text` the cookbook's rules cover (bold menu paths
/// and the action id after one, keys with an action id, action ids in
/// parentheses), adding what is wrong to `problems`.
fn check_claims(
    text: &str,
    menus: &BTreeMap<String, BTreeSet<&'static str>>,
    actions: &BTreeSet<String>,
    problems: &mut Vec<String>,
) -> Claims {
    // 1. Menu paths, and the action id after one.
    let menu_paths = check_menu_paths(text, menus, problems);

    // 2. Keys, with the keymap they belong to.
    let key_claim = Regex::new(r"`([^`\n]+)` \(`([^`]+)`(?:, ([A-Za-z]+))?\)").unwrap();
    let mut keys = 0_usize;
    for c in key_claim.captures_iter(text) {
        keys += 1;
        let keymap = c
            .get(3)
            .map_or("apple".to_string(), |m| m.as_str().to_lowercase());
        if !bound(&c[1], &c[2], &keymap) {
            problems.push(format!(
                "`{}` is not bound to `{}` in the {keymap} keymap",
                &c[1], &c[2]
            ));
        }
    }

    // 3. Every action id in parentheses.
    let id_claim = Regex::new(r"\(`([a-z][a-z0-9_]*[.:][a-zA-Z0-9_.:-]*)`[,)]").unwrap();
    let mut ids = 0_usize;
    for c in id_claim.captures_iter(text) {
        ids += 1;
        let id = &c[1];
        if !actions.contains(id) && !DYNAMIC_PREFIXES.iter().any(|p| id.starts_with(p)) {
            problems.push(format!("`{id}` is not in docs/reference/actions.md"));
        }
    }
    Claims {
        menu_paths,
        keys,
        ids,
    }
}

#[test]
fn cookbook_menu_paths_actions_and_keys_are_real() {
    let text = read("docs/cookbook.md");
    let menus = menu_paths();
    let actions = listed_action_ids();
    let mut problems = Vec::new();
    let found = check_claims(&text, &menus, &actions, &mut problems);

    let recipes = text.lines().filter(|l| l.starts_with("### ")).count();
    assert!(
        recipes >= 80,
        "only {recipes} recipes: the cookbook lost some"
    );
    assert!(
        found.menu_paths >= 150 && found.keys >= 25 && found.ids >= 150,
        "too few claims found ({} menu paths, {} keys, {} ids): \
         the patterns no longer match how the cookbook is written",
        found.menu_paths,
        found.keys,
        found.ids
    );
    assert!(
        problems.is_empty(),
        "docs/cookbook.md:\n{}",
        problems.join("\n")
    );
}

/// Pages written in the cookbook's forms whose every claim is checked the
/// same way (T828): the FAQ, the tutorials written after the cookbook, and
/// the editing patterns (`docs/patterns/`).
const CHECKED_PAGES: &[&str] = &[
    "docs/faq.md",
    "docs/tutorials/16-advanced-git/index.md",
    "docs/tutorials/17-custom-themes/index.md",
    "docs/tutorials/18-extending-vix-with-a-crate/index.md",
    "docs/patterns/quote-a-list.md",
    "docs/patterns/tidy-a-settings-block.md",
    "docs/patterns/repeat-an-edit-with-a-macro.md",
    "docs/patterns/rename-in-one-file.md",
];

#[test]
fn faq_and_tutorial_menu_paths_actions_and_keys_are_real() {
    let menus = menu_paths();
    let actions = listed_action_ids();
    let mut problems = Vec::new();
    for page in CHECKED_PAGES {
        let mut found = Vec::new();
        let claims = check_claims(&read(page), &menus, &actions, &mut found);
        assert!(
            claims.menu_paths > 0 && claims.ids > 0,
            "{page}: no menu paths or action ids found ({} menu paths, {} keys, {} ids)",
            claims.menu_paths,
            claims.keys,
            claims.ids
        );
        problems.extend(found.into_iter().map(|p| format!("{page}: {p}")));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn key_lookup_reads_top_level_chords_and_shared_bindings() {
    assert!(bound("C-s", "file.save", "apple"));
    assert!(bound("F12", "nav.goto_definition", "apple"), "shared");
    assert!(bound("C-x C-s", "file.save", "emacs"));
    assert!(bound("C-c p c t", "project.test", "emacs"));
    assert!(!bound("C-s", "file.save", "emacs"), "C-s is Find in Emacs");
    assert!(!bound("C-x C-s", "file.save", "apple"));
}

/// User guides whose bold menu paths are checked like the cookbook's
/// (T757): `docs/find` once named an Edit → Find → Search in Workspace → Dock
/// item that no menu has.
const CHECKED_GUIDES: &[&str] = &[
    "docs/find/index.md",
    "docs/bottom-dock/index.md",
    "docs/im/index.md",
    "docs/tutorials/01-your-first-session/index.md",
];

#[test]
fn guide_menu_paths_are_real() {
    let menus = menu_paths();
    let mut problems = Vec::new();
    for guide in CHECKED_GUIDES {
        let mut found = Vec::new();
        let claims = check_menu_paths(&read(guide), &menus, &mut found);
        assert!(claims > 0, "{guide}: no bold menu paths found");
        problems.extend(found.into_iter().map(|p| format!("{guide}: {p}")));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_wrapped_or_missing_menu_path_is_a_problem() {
    let menus = menu_paths();
    let mut problems = Vec::new();
    let text = "Use **Edit →\nFind → Search in Workspace → Dock** or **File → No Such Item**.";
    assert_eq!(check_menu_paths(text, &menus, &mut problems), 1);
    assert_eq!(problems.len(), 2, "{problems:?}");
    problems.clear();
    assert_eq!(
        check_menu_paths("**File → Save** (`file.save`)", &menus, &mut problems),
        1
    );
    assert!(problems.is_empty(), "{problems:?}");
}

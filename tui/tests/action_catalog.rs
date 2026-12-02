//! T147: every action id `App::run_action` can actually dispatch is titled
//! somewhere — by a `vix_menu::Item` leaf, by `vix_action_catalog`, or by
//! its own `palette::COMMANDS` entry.
//!
//! `App::run_action` fans out through a fixed chain of private dispatcher
//! methods (`run_file_action`, `run_edit_action`, …, each trying the next on
//! a `bool` miss); [`vix_action_catalog::dispatch_scan`] walks that same
//! chain by name, brace-balancing each function's body out of its source
//! file, and collects every `"id" =>` match-arm pattern it finds — shared
//! with `examples/list_commands.rs`'s `--write` mode (T305, `tasks.md`), so
//! this test's notion of "every action id" and the generated
//! `docs/reference/actions.md` can never drift apart. A new dispatcher
//! earns its own entry in [`vix_action_catalog::dispatch_scan::DISPATCHERS`]
//! — the list is deliberately explicit (not a blanket source-wide grep) so
//! an arm added to a `match` that *isn't* part of this chain (a keymap id, a
//! vim command char, …) never gets mistaken for an action id. To keep an
//! explicit list from missing a dispatcher (T849, T856),
//! `every_dispatcher_shaped_function_is_scanned_or_excluded` finds every
//! function in `tui/src` shaped like one and requires it to be listed there
//! or in `EXCLUDED` with a reason.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vix_action_catalog::dispatch_scan::{DYNAMIC_PREFIXES, every_dispatchable_action_id};

/// The repository root (this test's package lives in `tui/`).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// Every action id a `vix_menu::Item` leaf runs: in the menus as the source
/// defines them ([`vix_menu::all_menus`]), not as this build filters them.
/// `vix_menu::menus` is filtered by build capability once any test in this
/// binary has built an `App`, which drops the leaves of capabilities a
/// default build leaves out (`ai.agent_conversations`), so reading it made
/// these tests depend on which test ran first (T884).
fn menu_action_ids() -> BTreeSet<String> {
    fn walk(items: &[vix_menu::Item], out: &mut BTreeSet<String>) {
        for it in items {
            if let Some(sub) = it.submenu {
                walk(sub, out);
            } else if !it.action.is_empty() {
                out.insert(it.action.to_string());
            }
        }
    }
    let mut out = BTreeSet::new();
    for m in vix_menu::all_menus() {
        walk(m.items, &mut out);
    }
    out
}

#[test]
fn every_dispatchable_action_is_titled_by_the_menu_the_catalog_or_the_palette() {
    let root = workspace_root();
    let dispatchable = every_dispatchable_action_id(&root).unwrap();
    assert!(
        dispatchable.len() > 600,
        "only found {} action ids — DISPATCHERS is probably missing a function \
         (the dispatch chain had 669+ distinct ids as of T147)",
        dispatchable.len()
    );
    let menu_ids = menu_action_ids();
    let catalog_ids: BTreeSet<&str> = vix_action_catalog::CATALOG.iter().map(|a| a.id).collect();
    // A handful of `palette::COMMANDS` entries have no menu leaf of their
    // own (`nav.goto_workspace_symbol`, …) — titled there instead of in
    // the catalog (`no_catalog_entry_duplicates_a_palette_commands_entry`
    // keeps them from ever being cataloged twice).
    let palette_ids: BTreeSet<&str> = vix_palette::COMMANDS.iter().map(|(_, id)| *id).collect();

    let uncovered: Vec<&str> = dispatchable
        .iter()
        .map(String::as_str)
        .filter(|id| {
            !menu_ids.contains(*id) && !catalog_ids.contains(id) && !palette_ids.contains(id)
        })
        .filter(|id| !DYNAMIC_PREFIXES.iter().any(|p| id.starts_with(p)))
        .collect();
    assert!(
        uncovered.is_empty(),
        "these action ids have no menu leaf, no vix_action_catalog entry, and no \
         palette::COMMANDS entry, so F1 help/the palette would show the raw id: \
         {uncovered:#?}"
    );
}

/// T884: the menu ids these tests read do not depend on whether a test
/// that builds an `App` (which sets the build's action filter) ran first.
#[test]
fn the_menu_ids_ignore_the_build_action_filter() {
    // What `App::new` does; a no-op when an `App` was already built.
    vix::menu::set_action_filter(vix::capability::is_available);
    assert!(menu_action_ids().contains("ai.agent_conversations"));
}

#[test]
fn every_catalog_entry_has_no_menu_leaf_of_its_own() {
    // The catalog exists to cover the gap, not to shadow a menu label — an
    // id in both places would always show its menu label (App::action_title
    // tries the menu tree first), silently making the catalog entry dead
    // weight that could drift from the real title unnoticed.
    let menu_ids = menu_action_ids();
    let shadowed: Vec<&str> = vix_action_catalog::CATALOG
        .iter()
        .map(|a| a.id)
        .filter(|id| menu_ids.contains(*id))
        .collect();
    assert!(
        shadowed.is_empty(),
        "these vix_action_catalog ids already have a menu leaf, so the catalog \
         entry is unreachable dead weight: {shadowed:#?}"
    );
}

#[test]
fn no_catalog_entry_duplicates_a_palette_commands_entry() {
    // `App::catalog_palette_entries` (src/app/command_palette.rs) already
    // filters this out at runtime — this test guards the *reason* it has
    // to: `palette::COMMANDS` isn't purely menu-derived (T147 found
    // `nav.goto_workspace_symbol` there with no menu leaf), so a new
    // COMMANDS entry can silently start shadowing a catalog one, showing
    // the same action twice under two different labels in the palette.
    let shadowed: Vec<&str> = vix_action_catalog::CATALOG
        .iter()
        .map(|a| a.id)
        .filter(|id| vix_palette::COMMANDS.iter().any(|(_, action)| action == id))
        .collect();
    assert!(
        shadowed.is_empty(),
        "these vix_action_catalog ids are already in palette::COMMANDS — the \
         palette would show them twice under two different labels: {shadowed:#?}"
    );
}

/// Every top-level key across `locales/*.yml`, merged (T148 split the single
/// `locales/app.yml` into one file per key namespace — `tests/i18n_keys.rs`
/// has the full merge-with-conflict-detection version of this; this test
/// only needs key *presence*, so a plain union is enough).
fn locale_catalog_keys(root: &Path) -> BTreeSet<String> {
    let dir = root.join("crates/vix-i18n/locales");
    let mut keys = BTreeSet::new();
    for entry in std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "yml") {
            continue;
        }
        let yaml =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let map: std::collections::BTreeMap<String, serde_norway::Value> =
            serde_norway::from_str(&yaml)
                .unwrap_or_else(|e| panic!("{} does not parse as YAML: {e}", path.display()));
        keys.extend(map.into_keys());
    }
    keys
}

#[test]
fn every_catalog_title_key_is_in_the_locale_catalog() {
    let root = workspace_root();
    let keys = locale_catalog_keys(&root);

    let missing: Vec<&str> = vix_action_catalog::CATALOG
        .iter()
        .map(|a| a.title)
        .filter(|key| !keys.contains(*key))
        .collect();
    assert!(
        missing.is_empty(),
        "these vix_action_catalog title keys are not in locales/: {missing:#?}"
    );
}

/// Every built-in keymap binding (each keymap's tables and the shared one)
/// runs an action id `App::run_action` can dispatch: a binding to an id with
/// no arm does nothing when the key is pressed (`edit.delete_line` in the
/// Eclipse, `intellij-windows` and `ttt` keymaps did that, found by T827).
#[test]
fn every_keymap_binding_runs_a_dispatchable_action() {
    let root = workspace_root();
    let dispatchable = every_dispatchable_action_id(&root).unwrap();
    let mut dead: Vec<String> = Vec::new();
    let mut check = |keymap: &str, context: &str, b: &vix_keybindings::Binding| {
        let id = b.action_id;
        if !dispatchable.contains(id) && !DYNAMIC_PREFIXES.iter().any(|p| id.starts_with(p)) {
            dead.push(format!("{keymap} [{context}] {} -> {id}", b.key_token));
        }
    };
    for table in vix_keybindings::TABLES {
        for ctx in table.contexts {
            for b in ctx.bindings {
                check(table.keymap_id, ctx.name, b);
            }
        }
    }
    for b in vix_keybindings::SHARED {
        check("shared", "", b);
    }
    assert!(
        dead.is_empty(),
        "keymap bindings to ids with no run_action arm: {dead:#?}"
    );
}

/// Functions in `tui/src` shaped like a dispatcher (`fn NAME(&mut self,
/// action: &str) -> bool` or the same with `id`) that are deliberately
/// *not* in [`vix_action_catalog::dispatch_scan::DISPATCHERS`], each with
/// the reason (T856).
const EXCLUDED: &[(&str, &str, &str)] = &[
    (
        "tui/src/app/org/tests.rs",
        "run_action_known",
        "test shim that forwards to org_action, which is scanned itself",
    ),
    (
        "tui/src/app/remote_session.rs",
        "remote_trust_blocks",
        "predicate: says whether an action is blocked, never dispatches one",
    ),
];

/// Every `.rs` file under `dir`, recursively, sorted.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let read = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The brace-balanced body of the function whose signature starts at
/// `start` in `text`.
fn body_from(text: &str, start: usize) -> Result<&str, String> {
    let from = &text[start..];
    let open = from.find('{').ok_or("no body")?;
    let mut depth = 0usize;
    for (offset, byte) in from.bytes().enumerate().skip(open) {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(&from[open..=offset]);
                }
            }
            _ => {}
        }
    }
    Err(format!("unbalanced braces after byte {start}"))
}

/// `(file relative to the workspace root, function name, is a candidate)`
/// for every function in `tui/src` with a dispatcher's signature; a
/// candidate's body also matches on its parameter with string-literal arms.
fn dispatcher_shaped_functions(root: &Path) -> Result<Vec<(String, String, bool)>, String> {
    let mut files = Vec::new();
    rust_files(&root.join("tui/src"), &mut files)?;
    let mut found = Vec::new();
    for path in files {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let rel = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let mut pos = 0;
        while let Some(at) = text[pos..].find("fn ") {
            let start = pos + at;
            pos = start + 3;
            let rest = &text[pos..];
            let Some(paren) = rest.find('(') else { break };
            let name = &rest[..paren];
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let sig: String = rest[paren..]
                .split('{')
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let param = if sig == "(&mut self, action: &str) -> bool" {
                "action"
            } else if sig == "(&mut self, id: &str) -> bool" {
                "id"
            } else {
                continue;
            };
            let body = body_from(&text, start)?;
            let matches_param = body.contains(&format!("match {param} {{"));
            let literal_arms = body.lines().any(|l| {
                let l = l.trim_start();
                l.starts_with('"') && l.contains("=>")
            });
            found.push((rel.clone(), name.to_string(), matches_param && literal_arms));
        }
    }
    Ok(found)
}

/// T856: every function in `tui/src` that dispatches string action ids the
/// way the `run_action` chain does is either scanned (`DISPATCHERS`) or
/// excluded above with a reason, so a new dispatcher can't silently leave its
/// ids out of `docs/reference/actions.md` and the keymap check (T849 found
/// three such misses, T856 a fourth: `run_acp_action`).
#[test]
fn every_dispatcher_shaped_function_is_scanned_or_excluded() {
    use vix_action_catalog::dispatch_scan::DISPATCHERS;
    let root = workspace_root();
    let found = dispatcher_shaped_functions(&root).unwrap();
    let listed = |file: &str, name: &str| {
        DISPATCHERS.iter().any(|(f, n)| *f == file && *n == name)
            || EXCLUDED.iter().any(|(f, n, _)| *f == file && *n == name)
    };
    let missing: Vec<String> = found
        .iter()
        .filter(|(file, name, candidate)| *candidate && !listed(file, name))
        .map(|(file, name, _)| format!("{file}: {name}"))
        .collect();
    assert!(
        missing.is_empty(),
        "dispatcher-shaped functions in neither DISPATCHERS nor EXCLUDED \
         (check each is reachable from App::run_action, then add it): {missing:#?}"
    );
    for (file, name, reason) in EXCLUDED {
        assert!(!reason.trim().is_empty(), "{file}: {name} needs a reason");
        assert!(
            found.iter().any(|(f, n, _)| f == file && n == name),
            "EXCLUDED entry {file}: {name} no longer exists"
        );
        assert!(
            !DISPATCHERS.iter().any(|(f, n)| f == file && n == name),
            "{file}: {name} is both scanned and excluded"
        );
    }
}

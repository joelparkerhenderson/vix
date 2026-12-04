//! The per-keymap cheat sheets (T828): `docs/reference/cheat-sheet-<keymap>.md`,
//! one per keymap, generated from the keymap tables (`vix_keybindings::TABLES`
//! and `SHARED`), the menus (`vix_menu::all_menus`, so a
//! host's action filter cannot change the page) and the action catalog. Each
//! lists the commands the keymap binds, under the menu that holds them, with
//! every key that runs them; the commands no menu holds follow, grouped by the
//! first part of their action id (an id with no `.` or `:` under "No prefix"). Shared by `tests/cheat_sheets.rs`, which
//! fails when a committed page is stale, and the `list_commands` example,
//! which writes the pages with `--write`.
#![allow(
    dead_code,
    reason = "shared by a test binary and an example, each using a part"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use vix::action_catalog;
use vix::keybindings::{Binding, ChordContext};
use vix::menu::Item;
use vix::palette::COMMANDS;

/// The command that rewrites the pages.
pub const COMMAND: &str = "cargo run --example list_commands -p vix-tui -- --write";

/// The page for the keymap `id`, relative to the repository root.
#[must_use]
pub fn page_path(keymap_id: &str) -> String {
    format!("docs/reference/cheat-sheet-{keymap_id}.md")
}

/// An English string for the i18n `key`, whatever locale the process is in
/// (a test in the same binary may have switched it); a label that is not a
/// key (a theme's or a locale's own name) is returned as it is.
fn english(key: &str) -> String {
    vix_i18n::_rust_i18n_try_translate("en", key)
        .map_or_else(|| key.to_string(), std::borrow::Cow::into_owned)
}

/// Every key that runs each action in a keymap: its own contexts (a chord is
/// its context's name, a space, then the key) and then the shared bindings,
/// except a shared key the keymap's top level binds itself (the keymap's own
/// dispatch runs first, so that key never reaches the shared table). Keys are
/// listed shortest first, then by name, without repeats.
#[must_use]
pub fn keys_by_action(
    contexts: &[ChordContext],
    shared: &[Binding],
) -> BTreeMap<&'static str, Vec<String>> {
    let mut keys: BTreeMap<&'static str, BTreeSet<(usize, String)>> = BTreeMap::new();
    let mut own_top_level = BTreeSet::new();
    for ctx in contexts {
        for b in ctx.bindings {
            let key = if ctx.name.is_empty() {
                own_top_level.insert(b.key_token);
                b.key_token.to_string()
            } else {
                format!("{} {}", ctx.name, b.key_token)
            };
            keys.entry(b.action_id)
                .or_default()
                .insert((key.chars().count(), key));
        }
    }
    for b in shared {
        if !own_top_level.contains(b.key_token) {
            keys.entry(b.action_id)
                .or_default()
                .insert((b.key_token.chars().count(), b.key_token.to_string()));
        }
    }
    keys.into_iter()
        .map(|(action, set)| (action, set.into_iter().map(|(_, k)| k).collect()))
        .collect()
}

/// One menu leaf: its top-level menu, its path inside that menu
/// (`Lines → Sort`) and its action id.
struct Leaf {
    menu: String,
    path: String,
    action: &'static str,
}

/// Every menu leaf in menu-bar order, labels in English.
fn menu_leaves(menus: &[vix::menu::MenuDef]) -> Vec<Leaf> {
    fn walk(menu: &str, prefix: &str, items: &'static [Item], out: &mut Vec<Leaf>) {
        for item in items {
            if item.is_separator() {
                continue;
            }
            let label = english(item.label);
            let path = if prefix.is_empty() {
                label
            } else {
                format!("{prefix} → {label}")
            };
            match item.submenu {
                Some(sub) => walk(menu, &path, sub, out),
                None if !item.action.is_empty() => out.push(Leaf {
                    menu: menu.to_string(),
                    path,
                    action: item.action,
                }),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for m in menus {
        walk(&english(m.name), "", m.items, &mut out);
    }
    out
}

/// The English title of an action no menu holds: the catalog's, then the
/// command palette's, else the id itself.
fn title(id: &str) -> String {
    if let Some(key) = action_catalog::title_key(id) {
        return english(key);
    }
    if let Some((key, mnemonic)) = action_catalog::dynamic_title_key(id) {
        return english(key).replace("%{mnemonic}", mnemonic);
    }
    if let Some(&(label_key, _)) = COMMANDS.iter().find(|(_, action)| *action == id) {
        return english(label_key);
    }
    id.to_string()
}

/// Escape a value for a markdown table cell.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// The keys as code spans, comma-separated.
fn key_list(keys: &[String]) -> String {
    keys.iter()
        .map(|k| format!("`{}`", cell(k)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The cheat sheet for one keymap, from its contexts, the shared bindings
/// and the menus.
#[must_use]
pub fn render(
    keymap_id: &str,
    keymap_name: &str,
    contexts: &[ChordContext],
    shared: &[Binding],
    menus: &[vix::menu::MenuDef],
) -> String {
    let keys = keys_by_action(contexts, shared);
    let mut out = String::new();
    let _ = writeln!(out, "# {keymap_name} Cheat Sheet\n");
    let _ = writeln!(
        out,
        "Generated by `cargo run --example list_commands -- --write` (T828, \
         `tasks.md`) — do not edit by hand. Every command the {keymap_name} keymap \
         gives a key, under the menu that holds it, with all of its keys; the \
         commands no menu holds come last, grouped by the first part of their \
         action id. Keys are written as in the [{keymap_name} keybindings]\
         (keybindings-{keymap_id}.md): `C-` is Ctrl, `A-` is Alt, `S-` is Shift, \
         and a space separates the keys of a chord. The [shared \
         bindings](keybindings-shared.md) are included, except a key this keymap \
         gives its own meaning. Keys a user rebinds in `keybindings.toml` are \
         not shown.\n"
    );

    let mut placed = BTreeSet::new();
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for leaf in menu_leaves(menus) {
        let Some(k) = keys.get(leaf.action) else {
            continue;
        };
        if !placed.insert(leaf.action) {
            continue;
        }
        let row = format!(
            "| {} | {} | `{}` |",
            cell(&leaf.path),
            key_list(k),
            leaf.action
        );
        match sections.iter_mut().find(|(name, _)| *name == leaf.menu) {
            Some((_, rows)) => rows.push(row),
            None => sections.push((leaf.menu, vec![row])),
        }
    }
    for (menu, rows) in &sections {
        let _ = writeln!(out, "## {menu}\n");
        out.push_str("| Command | Keys | Action ID |\n| --- | --- | --- |\n");
        for row in rows {
            let _ = writeln!(out, "{row}");
        }
        out.push('\n');
    }

    let mut others: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (action, k) in &keys {
        if placed.contains(action) {
            continue;
        }
        let group = action.split_once(['.', ':']).map_or("", |(head, _)| head);
        others.entry(group).or_default().push(format!(
            "| {} | {} | `{action}` |",
            cell(&title(action)),
            key_list(k)
        ));
    }
    if !others.is_empty() {
        out.push_str("## Commands in no menu\n\n");
        for (group, rows) in &others {
            if group.is_empty() {
                out.push_str("### No prefix\n\n");
            } else {
                let _ = writeln!(out, "### `{group}`\n");
            }
            out.push_str("| Command | Keys | Action ID |\n| --- | --- | --- |\n");
            for row in rows {
                let _ = writeln!(out, "{row}");
            }
            out.push('\n');
        }
    }
    let key_count: usize = keys.values().map(Vec::len).sum();
    let _ = writeln!(out, "**{} commands, {key_count} keys.**", keys.len());
    out
}

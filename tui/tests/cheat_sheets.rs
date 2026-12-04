//! The per-keymap cheat sheets (T828, `spec/test` "Cheat sheets") are what
//! `list_commands --write` would write, and the generator reads chords,
//! shared bindings and menus as the spec says.

use std::fs;

use vix::keybindings::{Binding, ChordContext, SHARED, TABLES};
use vix::keymap_model::KEYMAPS;

use crate::cheat_sheet::{COMMAND, keys_by_action, page_path, render};
use crate::spec_refs::repo;

fn table(id: &str) -> &'static [ChordContext] {
    TABLES
        .iter()
        .find(|t| t.keymap_id == id)
        .unwrap_or_else(|| panic!("no table for {id}"))
        .contexts
}

#[test]
fn every_keymap_cheat_sheet_is_current() {
    let mut stale = Vec::new();
    for keymap in KEYMAPS {
        let path = page_path(keymap.id);
        let on_disk = fs::read_to_string(repo().join(&path)).unwrap_or_default();
        let expected = render(
            keymap.id,
            keymap.name,
            table(keymap.id),
            SHARED,
            vix::menu::all_menus(),
        );
        if on_disk != expected {
            stale.push(path);
        }
    }
    assert!(
        stale.is_empty(),
        "stale cheat sheets: {}; run {COMMAND} and commit them",
        stale.join(", ")
    );
}

const PLANTED: &[ChordContext] = &[
    ChordContext {
        name: "",
        bindings: &[
            Binding {
                key_token: "C-s",
                action_id: "file.save",
            },
            Binding {
                key_token: "F12",
                action_id: "edit.find",
            },
        ],
    },
    ChordContext {
        name: "C-x",
        bindings: &[Binding {
            key_token: "C-s",
            action_id: "file.save",
        }],
    },
];

const PLANTED_SHARED: &[Binding] = &[
    Binding {
        key_token: "F12",
        action_id: "nav.goto_definition",
    },
    Binding {
        key_token: "A-j",
        action_id: "nav.recent_locations",
    },
];

#[test]
fn chords_join_their_prefix_and_the_keymap_shadows_a_shared_key() {
    let keys = keys_by_action(PLANTED, PLANTED_SHARED);
    assert_eq!(keys["file.save"], ["C-s", "C-x C-s"]);
    assert_eq!(keys["edit.find"], ["F12"]);
    assert!(
        !keys.contains_key("nav.goto_definition"),
        "the keymap's own F12 wins: {keys:?}"
    );
    assert_eq!(keys["nav.recent_locations"], ["A-j"]);
}

#[test]
fn a_command_sits_under_its_first_menu_and_the_rest_by_id() {
    let page = render(
        "demo",
        "Demo",
        PLANTED,
        PLANTED_SHARED,
        vix::menu::all_menus(),
    );
    assert!(page.starts_with("# Demo Cheat Sheet\n"), "{page}");
    assert!(page.contains("(keybindings-demo.md)"), "{page}");
    let file = page.find("## File\n").expect("a File section");
    let save = page.find("| `file.save` |").expect("file.save listed");
    assert!(save > file, "{page}");
    assert!(
        page.contains("| `C-s`, `C-x C-s` | `file.save` |"),
        "{page}"
    );
    assert_eq!(
        page.matches("`file.save` |").count(),
        1,
        "listed once: {page}"
    );
    assert!(page.ends_with("**3 commands, 4 keys.**\n"), "{page}");
}

#[test]
fn every_keymap_sheet_lists_every_bound_action_once() {
    for keymap in KEYMAPS {
        let keys = keys_by_action(table(keymap.id), SHARED);
        let page = render(
            keymap.id,
            keymap.name,
            table(keymap.id),
            SHARED,
            vix::menu::all_menus(),
        );
        for action in keys.keys() {
            assert_eq!(
                page.matches(&format!("| `{action}` |")).count(),
                1,
                "{}: {action}",
                keymap.id
            );
        }
    }
}

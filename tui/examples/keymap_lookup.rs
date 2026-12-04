//! Keymap lookup (T828): the keymaps Vix offers (`vix_keymap_model`) and the
//! built-in bindings of each (`vix_keybindings`): one key in one keymap, a
//! chord, a Spacemacs leader sequence typed a key at a time, and every key
//! bound to one action across all keymaps.
//!
//! Self-checking: it panics if a lookup does not give the binding the
//! keymap tables hold.
//!
//! Run with: `cargo run --example keymap_lookup`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use vix::keybindings::{SequenceMatch, TABLES, lookup, lookup_sequence, shortcuts_for};
use vix::keymap_model::{KEYMAPS, by_id};

fn main() {
    // Every keymap the View → Keymap submenu lists has a binding table.
    for keymap in KEYMAPS {
        assert!(
            TABLES.iter().any(|t| t.keymap_id == keymap.id),
            "{} has a table",
            keymap.id
        );
    }
    println!(
        "{} keymaps: {}",
        KEYMAPS.len(),
        KEYMAPS.iter().map(|k| k.id).collect::<Vec<_>>().join(", ")
    );
    assert_eq!(by_id("emacs").map(|k| k.name), Some("Emacs"));

    // One key at the top level ("" context), and an Emacs chord: C-x then C-s.
    let vscode = lookup("vscode-macos", "", "C-s");
    let emacs = lookup("emacs", "C-x", "C-s");
    println!("vscode-macos C-s     -> {vscode:?}");
    println!("emacs        C-x C-s -> {emacs:?}");
    assert_eq!(vscode, Some("file.save"));
    assert_eq!(emacs, Some("file.save"));
    assert_eq!(lookup("emacs", "C-x", "no-such-key"), None);

    // A leader sequence grows a key at a time: a prefix, then an action.
    let leader = TABLES
        .iter()
        .find(|t| t.keymap_id == "spacemacs")
        .and_then(|t| {
            t.contexts
                .iter()
                .find(|c| c.bindings.iter().any(|b| b.key_token == "fs"))
        })
        .map(|c| c.name)
        .expect("spacemacs binds fs");
    assert_eq!(
        lookup_sequence("spacemacs", leader, "f"),
        SequenceMatch::Prefix
    );
    assert_eq!(
        lookup_sequence("spacemacs", leader, "fs"),
        SequenceMatch::Action("file.save")
    );
    assert_eq!(
        lookup_sequence("spacemacs", leader, "zz-nothing"),
        SequenceMatch::None
    );
    println!("spacemacs leader context {leader:?}: f -> Prefix, fs -> file.save");

    // Every key bound to one action, across every keymap (what F1 help shows).
    let keys = shortcuts_for("file.save");
    for (keymap, context, key) in &keys {
        assert_eq!(lookup(keymap, context, key), Some("file.save"));
    }
    assert!(
        keys.iter()
            .any(|(k, c, t)| (*k, *c, *t) == ("emacs", "C-x", "C-s"))
    );
    println!("file.save is bound {} times across all keymaps", keys.len());
    println!("ok: keymap_lookup");
}

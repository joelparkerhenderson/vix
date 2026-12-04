//! The action catalog (T828): every id `App::run_action` can dispatch, read
//! out of the source the same way `tui/tests/action_catalog.rs` and the
//! generated `docs/reference/actions.md` read it, and the i18n title key
//! of an id with no menu leaf (`vix_action_catalog::title_key`).
//!
//! Self-checking: it panics if a well-known id is missing from the
//! dispatchable set, if a catalog entry's title key does not resolve to an
//! English title, or if the catalog repeats an id.
//!
//! Run with: `cargo run --example action_catalog`
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

use std::collections::BTreeSet;
use std::path::Path;

use vix::action_catalog::{CATALOG, dispatch_scan, dynamic_title_key, title_key};

// `t!`'s expansion needs `_rust_i18n_try_translate` in this crate's root.
vix_i18n::surface!();

fn main() {
    // The workspace root: this example lives in `tui/`.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tui/ has a parent");
    let ids = dispatch_scan::every_dispatchable_action_id(root).expect("scan the dispatchers");
    println!("dispatchable action ids: {}", ids.len());
    for id in ["file.save", "file.scratch", "edit.undo", "cursor_down"] {
        assert!(ids.contains(id), "{id} is dispatchable");
    }

    // The catalog titles ids that no menu leaf names, such as cursor motions.
    assert_eq!(title_key("cursor_down"), Some("action.cursor_down"));
    assert_eq!(title_key("file.save"), None, "File → Save titles this one");
    assert_eq!(
        dynamic_title_key("bookmark.goto:3"),
        Some(("action.bookmark_goto_mnemonic", "3"))
    );

    let mut seen = BTreeSet::new();
    for action in CATALOG {
        assert!(seen.insert(action.id), "{} is listed once", action.id);
        let title = vix_i18n::t!(action.title, locale = "en", path = "example.rs").to_string();
        assert!(
            !title.is_empty() && title != action.title,
            "{} has an English title",
            action.title
        );
    }
    let title = vix_i18n::t!("action.cursor_down", locale = "en", path = "example.rs");
    println!(
        "catalog entries: {}; cursor_down is {title:?}",
        CATALOG.len()
    );
    println!("ok: action_catalog");
}

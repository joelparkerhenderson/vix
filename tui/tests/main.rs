//! One integration-test binary: every file in `tests/` is a module here, so
//! the workspace links once instead of once per file. Run one file with
//! `cargo test -p vix-tui --test main <module>::`. Tests that install a fake
//! authority live in `authority.rs`: that slot is process-wide.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

// `i18n_keys` calls `t!`, whose expansion looks up the translation functions
// at the crate root.
vix_i18n::surface!();

#[cfg(unix)]
#[path = "support/script.rs"]
#[allow(
    dead_code,
    reason = "each feature set uses a different part of the helper"
)]
mod script;

#[path = "support/cheat_sheet.rs"]
mod cheat_sheet;

#[path = "support/crate_graph.rs"]
mod crate_graph;

mod post_quantum;

#[path = "support/spec_refs.rs"]
mod spec_refs;

#[path = "support/vscode_ledger.rs"]
mod ledger;

#[path = "support/task_status.rs"]
mod task_status;

mod acceptance_links;
mod action_catalog;
mod action_sweep;
mod ai_provider_smoke;
mod blocking_calls;
mod cheat_sheets;
mod code_lints;
mod cookbook;
mod crate_layering;
mod db_smoke;
mod docs_crate_graph;
mod e2e_tmux;
mod example_scripts;
mod i18n_keys;
mod ide_parity_ledger;
mod key_hints;
mod keymap_upstream;
mod keymaps_reference;
mod lsp_file_ops;
mod lsp_smoke;
mod mcp_stdio;
mod menu_bar_locale;
mod network_sites;
mod oc_sandbox;
mod prettier;
mod quality_metrics;
mod rebind_sandbox;
mod secret_scan;
mod snapshots;
mod spawn_sites;
mod spec_test_names;
mod task_status_block;
mod vscode_ledger;

/// The libtest name of the test `name` in the module at `module` (pass
/// `module_path!()`): the path without the crate, so `--exact` finds it when a
/// test re-executes this binary to run itself in a sandbox.
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "only the Unix sandboxes re-execute")
)]
#[must_use]
pub fn test_path(module: &str, name: &str) -> String {
    match module.split_once("::") {
        Some((_, inner)) => format!("{inner}::{name}"),
        None => name.to_string(),
    }
}

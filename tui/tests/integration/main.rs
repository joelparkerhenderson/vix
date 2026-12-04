//! Integration tests for Vix's terminal-independent logic.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::format_collect,
    reason = "tests count and index small fixtures, and build expected text with format! over iterators"
)]

mod acceptance;
mod accessibility;
#[cfg(feature = "ai")]
mod acp;
#[cfg(feature = "ai")]
mod ai;
mod big_buffer;
mod catalog;
// Project → CMake needs the `tasks` capability (T799).
#[cfg(feature = "tasks")]
mod cmake;
mod common;
mod compare;
mod coverage;
#[cfg(feature = "cowork")]
mod cowork;
#[cfg(feature = "sql")]
mod db;
#[cfg(feature = "dap")]
mod debugger;
// Debug targets run their prerequisite through the task runner (T821).
#[cfg(all(feature = "dap", feature = "tasks"))]
mod debug_target;
mod dir_edit;
mod editing;
#[cfg(feature = "http")]
mod fhir;
mod fhir_local;
mod find;
#[cfg(feature = "ai")]
mod ghost;
#[cfg(feature = "git")]
mod git;
mod hl7;
mod hot_exit;
mod ide_parity;
mod im;
mod keybindings;
mod keymaps;
mod large_file;
// The language smoke (T902, T903): real servers, toolchains and adapters,
// every test ignored but one that checks its data files.
#[cfg(all(unix, feature = "lsp", feature = "dap", feature = "tasks"))]
mod lang_smoke;
mod lsp;
mod lsp_file_ops;
mod mcp;
mod menu;
mod modal;
mod notebook;
mod org;
mod palette;
mod panels;
mod patterns;
#[cfg(feature = "image")]
mod pdf;
// The Project menu (and so `project.reload_env`) needs the `tasks` capability.
#[cfg(feature = "tasks")]
mod project_env;
mod project_settings;
#[cfg(feature = "git")]
mod review_panes;
mod save;
#[cfg(feature = "script")]
mod scripting;
mod structural_replace;
// Project → Subproject needs `tasks`; the sparse-checkout fixture needs git.
#[cfg(all(feature = "tasks", feature = "git"))]
mod subproject;
mod task_problems;
mod terminal_protocol;
#[cfg(all(unix, feature = "terminal"))]
mod terminals;
#[cfg(any(
    feature = "syntax-common",
    feature = "syntax-all",
    feature = "lang-rust"
))]
mod textobjects;
mod themes;
mod tutor;
mod undo_tree;
mod vim_exercise;
mod vim_parity;
mod workspace;
#[cfg(feature = "lsp")]
mod workspace_edit;

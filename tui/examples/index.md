# Examples

Runnable programs that use Vix as a library (the `vix-tui` package's
library is named `vix`, and it re-exports the member crates under short
names: `vix::keybindings`, `vix::edit_plan`, `vix::theme_model`, …). Each
one shows one public API a contributor or plugin author would reach for,
and needs no terminal. Run any of them from the repository root:

```sh
cargo run --example keymap_lookup
```

The **gate** column says whether `scripts/check` (step "run headless
examples (T505)"), `scripts/ci` and the GitHub workflow run it on every
change. An example that runs there also checks its own output with
`assert!`, so a change that breaks the API it shows fails the gate instead
of leaving a stale example behind.

## Library APIs (self-checking)

| Example | What it shows | API | Gate |
|---|---|---|---|
| [`scratch_undo`](scratch_undo.rs) | Drive the real `App` headlessly: a scratch buffer, typing through key events, undo and redo through action ids | `vix::app::App::run_action`, `App::on_key` | yes |
| [`action_catalog`](action_catalog.rs) | Every action id `App::run_action` dispatches, and the title of one with no menu leaf | `vix_action_catalog::dispatch_scan`, `title_key`, `CATALOG` | yes |
| [`keymap_lookup`](keymap_lookup.rs) | One key, an Emacs chord, a Spacemacs leader sequence, every key bound to an action | `vix_keybindings::lookup`, `lookup_sequence`, `shortcuts_for`; `vix_keymap_model::KEYMAPS` | yes |
| [`syntax_highlight`](syntax_highlight.rs) | Highlight a Rust string with the editor's Tree-sitter highlighter | `vix_editor_core::code::Code::highlight_interval` | yes |
| [`edit_plan_apply`](edit_plan_apply.rs) | A multi-file edit as data, applied to an in-memory `Target`; a stale edit is skipped | `vix_edit_plan::EditPlan`, `apply`, `Target` | yes |
| [`dependency_scan`](dependency_scan.rs) | Read Cargo, npm and Go manifests and their lock files' versions | `vix_tasks::deps::scan` | yes |
| [`idle_frames`](idle_frames.rs) | When the event loop draws: an idle minute in simulated time, then input and a status change | `vix::frame_gate::FrameGate`, `draw_if_due` | yes |
| [`theme_catalog`](theme_catalog.rs) | Load the bundled themes, make one active, read its colors and contrast | `vix_theme_model::load_custom_themes`, `apply`, `fg`, `contrast_ratio` | yes |
| [`structural_replace`](structural_replace.rs) | Rewrite `assert!(a == b)` as `assert_eq!(a, b)` with holes | `vix_structural_replace::Pattern`, `render_replacement` | yes |
| [`snippet_library`](snippet_library.rs) | Parse a snippet file, layer it over the bundled library, find by prefix, write it back | `vix_snippets::parse_json`, `merge`, `find_by_prefix`, `to_json` | yes |
| [`editorconfig_resolve`](editorconfig_resolve.rs) | Resolve `.editorconfig` sections for files in a scratch folder, and a Vim modeline | `vix_editorconfig::resolve`, `modeline::parse` | yes |
| [`textops_transforms`](textops_transforms.rs) | Increment a number, transpose words, toggle a boolean, rewrap, ROT13 as plain functions | `vix_textops` | yes |
| [`i18n_lookup`](i18n_lookup.rs) | One translation key in all 15 locales | `vix_i18n::t!` with `locale =` | yes |

## Driving the App

| Example | What it shows | Gate |
|---|---|---|
| [`headless_edit`](headless_edit.rs) | Open a file, type, find and replace, save, all through key events | yes |
| [`render_frame`](render_frame.rs) | Draw one 80 x 24 frame of the real TUI as plain text (`-- [file]`) | yes |
| [`textops_pipeline`](textops_pipeline.rs) | Sort, dedupe and upper-case a file through editor methods (`-- <file>`) | yes |
| [`query_search`](query_search.rs) | Workspace search over a folder (`-- <dir> <pattern>`) | yes |
| [`macro_replay`](macro_replay.rs) | Replay a saved keyboard macro onto a scratch buffer | no |
| [`chaos_monkey`](chaos_monkey.rs) | Seeded random input against the `App`, under a watchdog | yes (small seeds) |

## Other library examples

| Example | What it shows |
|---|---|
| [`calculator_eval`](calculator_eval.rs) | The Tools → Calculator engine (`-- "expression"`) |
| [`org_export`](org_export.rs) | Org to Markdown and HTML (`-- [file.org]`) |
| [`vcard_parse`](vcard_parse.rs) | Org contacts to vCard 3.0 |
| [`theme_roundtrip`](theme_roundtrip.rs) | Save a tweaked custom theme and load it back |
| [`lsp_headless`](lsp_headless.rs) | A language server's diagnostics with no UI (a mock server) |

## Generators

| Example | What it writes |
|---|---|
| [`list_commands`](list_commands.rs) | Prints every palette command; `-- --write` regenerates `docs/reference/` (checked by the gate) |
| [`generate_man`](generate_man.rs) | `tui/man/vix.1` from the real CLI definition (checked by the gate) |

## Measurements

These time things, so they never run in the gate or hosted CI; their
numbers are in [`docs/performance`](../../docs/performance/index.md).
`keystroke_cost`, `hot_exit_cost`, `large_syntax`, `monorepo_probe`,
`watch_scan_cost` and `workspace_search_latency`; each file's doc comment
says how to run it.

## Data

- [`config/`](config/README.md): sample `config.toml`, macros, snippets and theme.
- [`scripts/`](scripts/): sample Rhai scripts.
- [`demo-workspace/`](demo-workspace/): the project the demo tapes and `query_search` use.

## Adding an example

Put it in `tui/examples/` with a `//!` doc comment that names the API and
says `Run with:`. If it needs no terminal, network, external tool or
timing, make it check its own output with `assert!`, add it to the
list in `scripts/run-examples` (which the "run headless examples (T505)"
step of `scripts/check` and `job_examples` in `scripts/ci` both run) and to
the same step of `.github/workflows/ci.yml`, and list it here. Files it writes go in a folder under
`vix_fileops::user_dirs::temp_dir()`, never the user's config folder.

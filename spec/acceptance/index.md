# App acceptance tests

Where the App connects features is where the costly failures sit: a tab one
feature creates for another, one action reached by several routes, work
carried across a restart. Each feature's own tests stop at its edge, so each
**cross-feature promise** gets one named App acceptance test here (T813).

A promise is written from the user's side and names both features. Its test
drives the real `App` with actions, keys and clicks only, through the same
dispatch a person uses, and checks what the person would see: which tab is
active, what it holds, whether it is dirty, what is on disk. The test is
linked from **both** owning specs, so a change to either side finds it.

## The promises

| ID | Promise | Test | Owning specs |
|---|---|---|---|
| AT-1 | Find reached from the menu bar (Edit › Find › Find), the command palette and its key is one action, `edit.find`, with one effect | `acceptance::acceptance_find_from_menu_palette_and_key_is_one_action` | [Menus](../../crates/vix-menu/spec/index.md), [Command Palette](../../crates/vix-palette/spec/index.md) |
| AT-2 | A workspace search hit in a file already open with unsaved edits lands in that tab at the match, not in a second copy read from disk | `acceptance::acceptance_search_hit_lands_in_the_open_unsaved_tab` | [Find and Replace](../find-and-replace/index.md), [Tabs](../../crates/vix-editor/spec/tabs/index.md) |
| AT-3 | A problem from a task run opens its file at the reported line and column, in the tab that already holds that file with unsaved edits | `acceptance::acceptance_task_problem_opens_the_open_unsaved_tab_at_its_line` | [Tasks](../../crates/vix-tasks/spec/index.md), [Tabs](../../crates/vix-editor/spec/tabs/index.md) |
| AT-4 | After a crash, the restored session reopens every tab and the focus, and offers the dirty file's backup; nothing reaches the disk until it is saved | `acceptance::acceptance_restart_restores_tabs_and_offers_unsaved_work` | [Session restore](../../crates/vix-session/spec/index.md), [Hot Exit](../../crates/vix-undo-store/spec/hot-exit/index.md) |
| AT-5 | A save that fails part-way leaves the buffer dirty and a recovery record, and the next start restores the file's old bytes | `save::a_failed_in_place_save_is_restored_after_a_restart` | [File operations](../../crates/vix-fileops/spec/index.md), [Hot Exit](../../crates/vix-undo-store/spec/hot-exit/index.md) |
| AT-6 | A language server's multi-file edit opens as a diff tab, applies only what was previewed, and reports the real outcome back to the server | `workspace_edit::a_previewed_multi_file_edit_applies_what_was_reviewed_and_reports_the_outcome` | [Language Server Protocol](../../crates/vix-lsp/spec/index.md), [Tabs](../../crates/vix-editor/spec/tabs/index.md) |
| AT-7 | A failed test row leads by keyboard to its source line, its raw output and a rerun of only that case | `editing::test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output` | [Test Runner](../../crates/vix-test-runner/spec/index.md), [Tasks](../../crates/vix-tasks/spec/index.md) |
| AT-8 | A FHIR Bundle entry opens in its own unsaved, path-less tab, and the viewer reopens from that tab | `fhir::bundle_viewer_lists_entries_and_opens_one_in_a_tab` | [FHIR Client](../../crates/vix-fhir/spec/index.md), [Tabs](../../crates/vix-editor/spec/tabs/index.md) |

AT-1 to AT-4 live in `tui/tests/integration/acceptance.rs`, written for this
table. AT-5 to AT-8 were already the end-to-end test of their promise, so the
table names them where they are rather than repeating them. AT-3 and AT-7 need
the `tasks` capability and Unix, and AT-8 the `http` capability, so they are
compiled out where their feature is not built. AT-6 runs on Unix with
`python3`, which serves its mock language server; without `python3` it
returns early and says so.

## Rules

- **One test per promise, one promise per test.** A test may check more than
  one step of its promise, never two promises.
- **Both owning specs link back.** Each owning spec has an "Acceptance tests
  (T813)" section that names the test, says the promise in one line and links
  this page.
- **Through the App's own routes.** Actions (`run_action`), keys, clicks and
  the restart path (`apply_session`, a new `App` over the same backup or
  recovery directory). Reaching into a feature's internals to set up state is
  allowed; reaching in to skip the step under test is not.
- **Scratch only.** Files go in a `test_scratch::Scratch` workspace (or
  `unique_dir`), never the system temporary directory or this checkout.
- **Adding a promise** adds a row with the next free `AT-` number, the test
  (new, or an existing one that already is the whole promise) and both links.
  A promise that crosses three features names the two whose join it tests.

## How the table is checked

`tui/tests/acceptance_links.rs` (in the `main` test binary) reads this table
and fails when an ID or a test is listed twice, a named test does not exist as a
`#[test]` in `tui/tests/integration/<module>.rs`, a row has fewer than two
distinct owning specs, an owning spec is missing or does not name its test
and link this page, or a test in `acceptance.rs` is not in the table.

## See also

- [Testing](../test/index.md): the test layers; this page is the acceptance layer.
- [Verifying a download](../../docs/verify-release/index.md): the other half of
  T813, the table of distribution routes checked against real downloads.

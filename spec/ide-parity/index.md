# IDE parity ledger: Visual Studio and JetBrains

**Status:** a ledger (T905, 2026-12-03), first written as an assessment on
2026-10-28; T720–T727 implemented (see the [user guide](../../docs/ide-parity/index.md)).
Each feature people miss when they move from Visual Studio or a
JetBrains IDE has one row with a status, the Vix action ids and the tests that
prove it, and what Vix leaves out. The idea of a ledger whose rows name their
proof comes from [OpenIDEA](../lessons/openidea/index.md) (lesson 6) and the
[VS Code migration ledger](../vscode-migration/index.md) (T890). The keymaps
are checked separately against the upstream keymap definitions (T904, T926):
the IntelliJ keymaps in [their upstream table](../../crates/vix-keymap-model/spec/upstream/index.md),
the VS Code keymaps in the VS Code migration ledger.

*Sources: the author's knowledge of Visual Studio and IntelliJ-platform IDEs
(IntelliJ IDEA, RustRover and others), Vix's action catalog and its tests. The
platform ideas behind the rows were checked against the IntelliJ Community
source on 2026-12-02 in [`spec/lessons/intellij`](../lessons/intellij/index.md).*

## Statuses

| Status | Meaning |
|---|---|
| covered | The workflow works in Vix; the Test cell names the tests that prove it, and the Notes say where Vix does less than the IDEs |
| partial | Part of the feature works; the Notes say what is missing |
| won't | Vix will not build it; the Notes say why. Every such row is in [Won't do](#wont-do) |

## How it is checked

`tui/tests/ide_parity_ledger.rs` reads every row whose ID starts `IDE-` and
fails when a row has an unknown status, names an action id Vix does not
dispatch, names a test that does not exist (the forms of
[`spec/test`](../test/index.md#every-test-a-spec-names-exists-t920)), is
`covered` without a test, is `partial` or `won't` without a note, or is
`won't` outside the Won't do section (or anything else inside it). It also
fails when the statuses in the [user guide](../../docs/ide-parity/index.md#how-vix-compares)
are stale: `cargo run --example list_commands -p vix-tui -- --write` rewrites
them from this page.

## Features

| ID | Feature (Visual Studio / JetBrains) | Status | Action | Test | Notes |
|---|---|---|---|---|---|
| IDE-1 | **Local History** (JetBrains: automatic per-file snapshots independent of Git, label, revert a range) | covered | `file.local_history` `file.local_history_label` | `ide_parity::local_history_restores_a_range_opens_a_snapshot_and_takes_the_mouse` | T720. Snapshots are taken on save only; the diff is a unified one, and renamed files start a new history. |
| IDE-2 | **Search Everywhere** (files, symbols, actions in one box) | covered | `nav.search_everywhere` | `ide_parity::search_everywhere_mixes_files_and_commands_and_keeps_prefixes` | T721. No double-Shift key and no settings section; the kinds keep a fixed order instead of one ranking. |
| IDE-3 | **Refactor: rename, extract, inline, move, change signature** | covered | `lsp.refactor` `lsp.rename` | `tui/src/app/ide_parity.rs::code_action_replies_route_by_intent` `tui/src/app/ide_parity.rs::previewing_a_code_action_shows_a_diff_in_a_read_only_tab` | T722. The refactorings are the language server's own; an action that is only a command cannot be applied and says so. |
| IDE-4 | **Optimize imports, code cleanup, reformat on commit** | covered | `lsp.organize_imports` `edit.cleanup_code` `git.changes` | `ide_parity::code_cleanup_trims_whitespace_and_fixes_the_final_newline` `tui/src/app/commit_cleanup/tests.rs::cleanup_on_commit_cleans_and_restages_fully_staged_files_and_skips_partly_staged_ones` `tui/src/app/commit_cleanup/tests.rs::organize_imports_then_formatting_land_before_the_commit` | T723, T938. With `cleanup_on_commit` on, a commit from Git → Changes… (`c`) cleans up the fully staged files, formats them (Prettier, or the language server for a file open in a tab), organizes their imports and stages the result; partly staged files are skipped. Edit → Code Cleanup itself does not chain the formatter, and a file not open in a tab gets no language-server step. |
| IDE-5 | **Run configurations** (named, shareable, compound, before-launch steps) | covered | `project.run_config` `project.run_config_edit` | `ide_parity::run_configuration_runs_its_before_step_first` `run_config_exec::a_failed_first_child_stops_the_stage_and_the_dependent` | T724. A compound's members share one output stream; there is no debug-launch kind of configuration. |
| IDE-6 | **Debugger depth** (conditional and log breakpoints, watches, evaluate, data breakpoints) | covered | `run.edit_breakpoint` `run.watch` `run.data_breakpoint` `run.function_breakpoint` | `debugger::edit_breakpoint_sets_condition_hit_count_and_log_message` `debugger::data_breakpoints_are_set_from_a_panel_variable` | T617. Data and instruction breakpoints need an adapter that supports them. |
| IDE-7 | **TODO tool window** | covered | `tools.todo_tree` | `tui/src/app/picker_panels.rs::todo_tree_lists_comment_tags_navigates_folds_and_jumps` | T682. |
| IDE-8 | **Structure view, breadcrumbs** | covered | `view.outline_dock` `view.breadcrumbs` | `editing::outline_sidebar_lists_symbols_and_follows_toggle` `editing::breadcrumb_shows_file_and_enclosing_symbol` |  |
| IDE-9 | **Bookmarks with mnemonics, numbered** | covered | `bookmark.toggle` `bookmark.list` `bookmark.next` `bookmark.prev` `bookmark.toggle_mnemonic` `bookmark.goto_mnemonic` | `editing::bookmarks_toggle_and_list` `tui/src/app/bookmarks/tests.rs::a_mnemonic_is_set_replaced_moved_and_toggled_off` `tui/src/app/bookmarks/tests.rs::bookmarks_and_mnemonics_survive_a_session_save_and_restart` `tui/src/app/bookmarks/tests.rs::the_intellij_keymaps_bind_the_bookmark_keys` | T936. Digit and letter mnemonics, saved with the session; the IntelliJ keymaps bind IntelliJ's bookmark keys except `Ctrl+7` and macOS's `F3` ([upstream table](../../crates/vix-keymap-model/spec/upstream/index.md)). No bookmark descriptions, gutter marks or Bookmarks tool window. |
| IDE-10 | **Call and type hierarchy** | covered | `lsp.call_hierarchy` `lsp.call_hierarchy_outgoing` `lsp.type_hierarchy_supertypes` `lsp.type_hierarchy_subtypes` | `lsp::hierarchy_actions_list_results_and_alt_d_flips_the_direction` `lsp_smoke::hierarchy_follow_ups_reach_the_server_that_prepared_each_item` | T620. |
| IDE-11 | **Peek Definition** (Visual Studio), **Quick Definition** (JetBrains) | covered | `nav.peek_definition` | `ide_parity::peek_definition_shows_the_definition_without_leaving_the_file` | T725. A read-only popup of the first definition, without syntax colors. |
| IDE-12 | **Inlay hints, Code Vision / CodeLens** | covered | `view.inlay_hints` `view.code_lens` `lsp.code_lens_run` `lsp.code_lens` | `editing::inlay_hints_render_inline` `lsp_smoke::code_lenses_are_requested_resolved_refreshed_and_run_in_a_live_app` | T726. A client-side lens command other than Run (rust-analyzer's Debug) is reported as unsupported. |
| IDE-13 | **Postfix completion and live templates** | covered | `tools.snippets` | `ide_parity::postfix_completion_wraps_the_expression_on_tab` | T727. Postfix templates expand on Tab; they are not offered in the completion popup, and there are no user-defined postfix templates. |
| IDE-14 | **Changelists and Shelve** (JetBrains) | covered | `git.stash` `git.stash_list` `git.changelist_new` `git.changelist_move` `git.changelist_commit` `git.changelist_shelve` `git.changelist_unshelve` `git.changelist_delete` | `git::git_stash_list_chooser_shows_pops_and_drops_after_confirming` `tui/src/app/changelists/tests.rs::changelists_group_the_panel_move_files_and_survive_a_restart` `tui/src/app/changelists/tests.rs::committing_a_changelist_stages_only_its_files_and_refuses_a_mixed_index` `tui/src/app/changelists/tests.rs::shelving_a_changelist_stashes_only_its_files_and_unshelving_restores_them` | T941. Named changelists group the changes panel and are saved per workspace in the session; a list commits alone (refused while another list's file is staged) and shelves as a stash named after it. No active changelist (new changes go to the default one), no per-hunk lists, and a shelf is a whole-file `git stash`, not a patch file. |
| IDE-15 | **Interactive rebase, annotate/blame, three-way merge** | covered | `git.rebase_interactive` `git.blame` `git.blame_inline` `git.conflict_list` `git.merge_editor` | `runners_r3::rebase_todo_overlay_reorders_and_rewords` `git::git_blame_annotates_the_current_line` `git::conflict_list_resolve_key_closes_the_overlay_once_none_remain` `git::merge_editor_resolves_a_real_conflicted_merge_and_stages_it` | T937: a three-pane merge editor (theirs, result, yours; the base on demand) with accept left, right, both or neither per change, apply non-conflicting changes, and `git add` on a save that leaves no marker. The result pane is not edited in place, choices are per change rather than per line, and it takes one conflicted file at a time. |
| IDE-16 | **Services tool window** (Docker, databases, servers) | covered | `oc.containers` `oc.images` `db.connections` | `oc_sandbox::oc_panel_against_a_fake_docker` | The OC menu (T700 onward) for containers; databases are IDE-20. |
| IDE-17 | **Remote Development, Gateway, Remote-SSH** | covered | `file.open_remote` `file.reconnect_remote` `oc.open_workspace` | `remote_ui::open_remote_connects_saves_survives_a_lost_connection_and_reconnects` `remote_container::containers_open_from_the_dialog_and_from_a_dev_container` | Own spec: [remote editing](../../spec/remote-editing/index.md). Runs against a real Kubernetes cluster and WSL are still open (T718a, T718b). |
| IDE-18 | **Code With Me, Live Share** | covered | `cowork.host` `cowork.join` `cowork.follow` | `cowork::an_edit_on_either_side_reaches_the_other_and_cursors_show` | Behind the opt-in `cowork` Cargo feature. Own spec: [cowork](../../spec/cowork/index.md). |
| IDE-19 | **HTTP client** (JetBrains `.http` files) | covered | `tools.http_send` `tools.http_copy_curl` `tools.http_environment` | `crates/vix-http-client/src/rest.rs::splits_on_hashes_and_finds_the_block_at_a_line` `crates/vix-http-client/src/rest.rs::chains_named_responses` `timeouts::send_response_still_reaches_a_live_server_with_the_defaults` | T680. |
| IDE-20 | **Database tools** | covered | `db.connections` `db.execute` `db.schema_compare` | `db_smoke::transactions_span_statements_in_the_workbench` `db::every_db_workbench_view_draws_with_data` |  |
| IDE-21 | **Test runner with gutter icons, coverage** | covered | `tools.test_panel` `tools.test_rerun` `project.test_at_point` `tools.load_coverage_file` | `tui/src/app_tests_r2a.rs::test_panel_toggles_with_its_action` `coverage::load_coverage_file_marks_the_gutter_covered_and_uncovered` | A **Run test** code lens above each test stands in for the gutter icon (IDE-12). |
| IDE-22 | **Scratch files** | covered | `file.scratch` | `editing::scratch_buffer_opens_unsaved_with_a_header` |  |
| IDE-23 | **Presentation mode** | partial | `view.zen` | `editing::zen_mode_hides_then_restores_chrome` | Zen mode hides the chrome. Missing: a larger font, which in a terminal belongs to the terminal. |
| IDE-24 | **IntelliCode, AI-assisted completion** | partial | `inline_completion.trigger` `inline_completion.accept` | `lsp_smoke::lsp_ghost_text_is_drawn_dropped_when_stale_and_accepted` | T618: ghost-text completion from a language server or the AI provider. Missing: AI ranking of the completion list. |
| IDE-25 | **NuGet or package-manager UI, solution explorer** | covered | `view.explorer` `project.dependencies` | `ide_parity::the_dependency_view_lists_manifests_with_locked_versions_and_opens_the_declaring_line` `crates/vix-tasks/src/deps.rs::cargo_sections_members_and_lock_versions` | T939. The file explorer and the project types of `vix-tasks` stand in for the solution explorer; **Project → Dependencies…** lists what `Cargo.toml` (workspace members included), `package.json`, `pyproject.toml` and `go.mod` declare, with the lock file's version, and opens the declaring line. It is read-only: it never asks a registry for newer versions or installs anything ([no network](../../spec/security/index.md#no-network-without-the-user-t891)); a dependency is added or updated by editing the manifest. |

## Won't do

What Vix will not build, and why. Vix is a keyboard-driven terminal editor
that gets its language intelligence from language servers, debug adapters and
the user's own tools; these rows would each need a GUI canvas, a service or an
engine of their own.

| ID | Feature (Visual Studio / JetBrains) | Status | Action | Test | Notes |
|---|---|---|---|---|---|
| IDE-26 | **Profiler, memory and performance tools, snapshot debugging** | won't | — | — | A profiler is a product of its own and its views (flame graphs, allocation timelines) need pixels. Run the platform's profiler (`perf`, Instruments, `samply`) as a task or run configuration (IDE-5). |
| IDE-27 | **GUI designers (WinForms, XAML), UML diagrams** | won't | — | — | A designer is a mouse-driven canvas, which a terminal cannot draw. Diagrams as text (Mermaid in Markdown and Org) stay. |
| IDE-28 | **Decompiler** | won't | — | — | Language servers that can show library code (rust-analyzer's sources, jdtls's decompiled classes) do it through Go to Definition; Vix adds no bytecode tooling of its own. |
| IDE-29 | **An own code-analysis engine** (ReSharper, IntelliJ inspections) | won't | — | — | Diagnostics, quick fixes and refactorings come from language servers and linters (T907 adds Ruff and Biome beside the main servers). A per-language semantic engine is what those servers already are. |
| IDE-30 | **Settings sync** | won't | — | — | Syncing needs an account service, and Vix opens no network connection the user did not start ([security](../../spec/security/index.md#no-network-without-the-user-t891)). **Export Settings…** and **Import Settings…** (T555) move a setup by hand. |

## Advice

1. Re-check this ledger when a task here lands: a row becomes `covered` only
   with a test that shows it, and stays no broader than what Vix does. Vix's
   Local History, Search Everywhere and run configurations are simpler than
   JetBrains'.
2. The `partial` rows are the backlog.
3. Refactor and organize-imports quality depends on the server, so test new
   behavior with `rust-analyzer` and one other (the language smoke, T902).
4. Treat the two big items as products, not features: Cowork and remote
   editing each have their own spec and phases.
5. Say no in the docs: the Won't do rows are in the user guide too, so users
   know they are deliberate.

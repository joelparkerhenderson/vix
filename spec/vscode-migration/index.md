# VS Code migration ledger

What a VS Code user relies on, one row each, with what Vix does about it and
the narrowest test that proves it (T890, after the ledger of
[VSRustium](../lessons/vsrustium/index.md), lesson 5). It covers the default
keys of the VS Code keymaps (`vscode-macos` and `vscode-windows`) by VS Code
command, the fields **Project → Import VS Code Tasks and Launch…**
(`project.import_vscode`) reads from `tasks.json` and `launch.json`, the
settings a VS Code user changes first, and every finding of Run Z's VS Code
migration audit (T817–T822 in [`tasks.md`](../../tasks.md)). The
[VS Code guide](../../docs/vix-for-visual-studio-code-users/index.md) carries
a summary of the statuses, generated from this page.

## Statuses

| Status | Meaning |
|---|---|
| same | Vix does what VS Code does, on the key VS Code uses; the Test cell names the test that proves it |
| different key | Vix has the command on another key; the Notes cell says which and why |
| left out by decision | Vix does not do it on purpose; the Notes cell links the decision |
| missing | Vix does not do it yet (a command with no key, or no command) |

## How it is checked

- `tui/tests/vscode_ledger.rs` fails when a row has an unknown status, names
  a test that does not exist (`module::name` for a test under a `tests/`
  directory, `<path>.rs::name` for one in a file; see
  [`spec/test`](../test/index.md#every-test-a-spec-names-exists-t920)), names
  a Vix action or setting Vix does not have, is `same` without a test, is
  `left out by decision` without a link, or is anything but `same` without a
  note. It also fails when a binding of the VS Code keymap table has no row,
  when an audit task has no row, and when the summary in the VS Code guide is
  stale (`cargo run --example list_commands -p vix-tui -- --write` rewrites it).
- `tui/tests/keymap_upstream.rs` (T904) checks every key row against VS Code's
  own default keybindings, as vendored in [`keymaps/`](../../keymaps/index.md)
  (VS Code 1.144.0), and against Vix's keymap tables: the VS Code command has
  that key upstream, the Vix key runs the Vix action, and a `same` row's
  upstream key runs it in Vix too. On macOS `cmd` and `ctrl` both reach Vix
  as `Ctrl`. A row whose Vix action is `—` is a key the editor handles
  itself; its test proves it.

Facts about VS Code come from its documentation
([key bindings](https://code.visualstudio.com/docs/configure/keybindings),
[tasks](https://code.visualstudio.com/docs/debugtest/tasks),
[launch configurations](https://code.visualstudio.com/docs/debugtest/debugging-configuration),
[settings](https://code.visualstudio.com/docs/configure/settings)) and from its
default keybinding lists in `keymaps/`. Nothing here is copied from VS Code's
source.

## Keys

| ID | VS Code command | macOS | Windows | Vix key | Vix action | Status | Test | Notes |
|---|---|---|---|---|---|---|---|---|
| VSC-1 | `workbench.action.showCommands` | `shift+cmd+p` | `ctrl+shift+p` | `C-S-p` | `tools.palette` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-2 | `workbench.action.showCommands` | `f1` | `f1` | `C-S-p` | `tools.palette` | different key | — | `F1` opens Vix's keyboard help (`help.shortcuts`) in every keymap. |
| VSC-3 | `workbench.action.quickOpen` | `cmd+p` | `ctrl+p` | `C-p` | `file.open` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | The fuzzy file finder. |
| VSC-4 | `workbench.action.gotoSymbol` | `shift+cmd+o` | `ctrl+shift+o` | `C-S-o` | `nav.goto_symbol` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-5 | `workbench.action.showAllSymbols` | `cmd+t` | `ctrl+t` | `C-t` | `nav.goto_workspace_symbol` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-6 | `workbench.action.gotoLine` | `ctrl+g` | `ctrl+g` | `C-g` | `nav.goto_line` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-7 | `workbench.action.files.newUntitledFile` | `cmd+n` | `ctrl+n` | `C-n` | `file.new` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-8 | `workbench.action.files.save` | `cmd+s` | `ctrl+s` | `C-s` | `file.save` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-9 | `workbench.action.files.saveAs` | `shift+cmd+s` | `ctrl+shift+s` | `C-S-s` | `file.save_as` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-10 | `workbench.action.closeActiveEditor` | `cmd+w` | `ctrl+w` | `C-w` | `file.close` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-11 | `workbench.action.closeAllEditors` | `cmd+k cmd+w` | `ctrl+k ctrl+w` | `C-S-w` | `file.close_all` | different key | — | The VS Code keymaps have no `Ctrl+K` chords, so Close All takes `Ctrl+Shift+W` (Close Window in VS Code on Windows). |
| VSC-12 | `workbench.action.reopenClosedEditor` | `shift+cmd+t` | `ctrl+shift+t` | `C-S-t` | `file.reopen_closed` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-13 | `workbench.action.quit` | `cmd+q` | — | `C-q` | `file.quit` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | VS Code on Windows has no default key for Quit; Vix binds `Ctrl+Q` in both keymaps. |
| VSC-14 | `workbench.view.explorer` | `shift+cmd+e` | `ctrl+shift+e` | `C-S-e` | `view.toggle_explorer_focus` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-15 | `workbench.action.toggleSidebarVisibility` | `cmd+b` | `ctrl+b` | `C-b` | `view.explorer` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-16 | `workbench.action.togglePanel` | `cmd+j` | `ctrl+j` | `C-j` | `view.bottom_dock` | same | `keymaps::vscode_keymap_split_panel_and_delete_line` |  |
| VSC-17 | `workbench.action.terminal.toggleTerminal` | `` ctrl+` `` | `` ctrl+` `` | `` C-` `` | `tools.terminal` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-18 | `workbench.action.splitEditor` | `cmd+\` | `ctrl+\` | `C-\` | `view.split_vertical` | same | `keymaps::vscode_keymap_split_panel_and_delete_line` |  |
| VSC-19 | `actions.find` | `cmd+f` | `ctrl+f` | `C-f` | `edit.find` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-20 | `editor.action.startFindReplaceAction` | `alt+cmd+f` | `ctrl+h` | `C-r` | `edit.replace` | different key | — | Replace is `Ctrl+R` in Vix, which costs VS Code's Open Recent (VSC-21). |
| VSC-21 | `workbench.action.openRecent` | `ctrl+r` | `ctrl+r` | — | `file.open_recent` | missing | — | `Ctrl+R` is Replace (VSC-20); Open Recent is a File menu item and a palette command. |
| VSC-22 | `editor.action.nextMatchFindAction` | `cmd+g` | `f3` | `F3` | `edit.find_next` | different key | — | On macOS `Cmd+G` reaches Vix as `Ctrl+G`, which is Go to Line (VSC-6, VS Code's own `Ctrl+G`); `F3` finds the next match on both. |
| VSC-23 | `editor.action.previousMatchFindAction` | `shift+cmd+g` | `shift+f3` | `C-S-g` | `edit.find_prev` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-24 | `workbench.action.findInFiles` | `shift+cmd+f` | `ctrl+shift+f` | `C-S-f` | `search.workspace` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-25 | `workbench.action.replaceInFiles` | `shift+cmd+h` | `ctrl+shift+h` | — | `search.workspace_replace` | missing | — | A menu item and a palette command. |
| VSC-26 | `editor.action.commentLine` | `cmd+/` | `ctrl+/` | `C-/` | `edit.toggle_comment` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-27 | `editor.action.addSelectionToNextFindMatch` | `cmd+d` | `ctrl+d` | `C-d` | — | same | `editing::ctrl_d_adds_a_caret_and_edits_all_occurrences` | The editor handles `Ctrl+D` itself, so no keymap table lists it (T822). |
| VSC-28 | `editor.action.selectHighlights` | `shift+cmd+l` | `ctrl+shift+l` | `C-S-l` | `edit.select_all_occurrences` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-29 | `editor.action.deleteLines` | `shift+cmd+k` | `ctrl+shift+k` | `C-S-k` | `cut_line` | same | `keymaps::vscode_keymap_split_panel_and_delete_line` | Vix also puts the line on the clipboard. |
| VSC-30 | `editor.action.jumpToBracket` | `shift+cmd+\` | `ctrl+shift+\` | `C-S-\` | `edit.match_bracket` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | Vix binds `Ctrl+]` to it too, which is Indent Line in VS Code (VSC-31). |
| VSC-31 | `editor.action.indentLines` | `cmd+]` | `ctrl+]` | — | — | missing | — | `Ctrl+]` is Match Bracket in Vix (VSC-30). |
| VSC-32 | `workbench.actions.view.problems` | `shift+cmd+m` | `ctrl+shift+m` | `C-S-m` | `lsp.diagnostics` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-33 | `editor.action.moveLinesUpAction` | `alt+up` | `alt+up` | — | `edit.move_line_up` | missing | — | Menu only (Edit), as the VS Code guide says. |
| VSC-34 | `editor.action.moveLinesDownAction` | `alt+down` | `alt+down` | — | `edit.move_line_down` | missing | — | Menu only (Edit), as the VS Code guide says. |
| VSC-35 | `editor.action.formatDocument` | `shift+alt+f` | `shift+alt+f` | — | `lsp.format` | missing | — | A menu item and a palette command. |
| VSC-36 | `editor.action.quickFix` | `cmd+.` | `ctrl+.` | — | `lsp.code_action` | missing | — | A menu item and a palette command. |
| VSC-37 | `editor.action.revealDefinition` | `f12` | `f12` | `F12` | `nav.goto_definition` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | A key every Vix keymap shares. |
| VSC-38 | `editor.action.goToReferences` | `shift+f12` | `shift+f12` | — | `lsp.references` | missing | — | A menu item and a palette command. |
| VSC-39 | `editor.action.rename` | `f2` | `f2` | `F2` | `lsp.rename` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | A key every Vix keymap shares. |
| VSC-40 | `editor.action.triggerSuggest` | `ctrl+space` | `ctrl+space` | `C-Space` | `lsp.complete` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | A key every Vix keymap shares. |
| VSC-41 | `workbench.action.navigateBack` | `ctrl+-` | `alt+left` | `A-Left` | `nav.back` | different key | — | Vix uses the Windows key, `Alt+Left`, on macOS too. |
| VSC-42 | `workbench.action.navigateForward` | `ctrl+shift+-` | `alt+right` | `A-Right` | `nav.forward` | different key | — | Vix uses the Windows key, `Alt+Right`, on macOS too. |
| VSC-43 | `workbench.action.quickOpenPreviousRecentlyUsedEditorInGroup` | `ctrl+tab` | `ctrl+tab` | `C-Tab` | `tab.next` | same | `editing::ctrl_tab_switches_tabs` | Vix switches to the next tab at once; VS Code opens a picker. |
| VSC-44 | `workbench.action.focusNextPart` | `f6` | `f6` | `F6` | `view.focus_other_pane` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` | Vix moves between its two editor panes. |
| VSC-45 | `workbench.action.debug.start` | `f5` | `f5` | `F5` | `run.start_or_continue` | same | `debug_target::a_named_target_stops_in_another_package_from_menu_palette_and_f5` |  |
| VSC-46 | `workbench.action.debug.continue` | `f5` | `f5` | `F5` | `run.start_or_continue` | same | `debug_target::a_named_target_stops_in_another_package_from_menu_palette_and_f5` |  |
| VSC-47 | `workbench.action.debug.stop` | `shift+f5` | `shift+f5` | `S-F5` | `run.stop` | same | `keymap_upstream::vscode_keys_match_upstream_and_vix` |  |
| VSC-48 | `editor.debug.action.toggleBreakpoint` | `f9` | `f9` | — | `run.toggle_breakpoint` | missing | — | A Run menu item. |
| VSC-49 | `workbench.action.debug.stepOver` | `f10` | `f10` | — | `run.step_over` | missing | — | `F10` opens the menu bar in every Vix keymap. |
| VSC-50 | `workbench.action.debug.stepInto` | `f11` | `f11` | — | `run.step_into` | missing | — | A Run menu item. |
| VSC-51 | `workbench.action.debug.stepOut` | `shift+f11` | `shift+f11` | — | `run.step_out` | missing | — | A Run menu item. |
| VSC-52 | `workbench.view.scm` | `ctrl+shift+g` | `ctrl+shift+g` | — | `git.status` | missing | — | `Ctrl+Shift+G` is Find Previous in Vix (VSC-23). |
| VSC-53 | `workbench.action.openSettings` | `cmd+,` | `ctrl+,` | — | `vix.settings` | missing | — | A menu item and a palette command. |

Keys every editor keymap shares (undo, the clipboard, select all) are not
listed: the editor handles them the same way in every keymap.

## Tasks and launch configurations

| ID | VS Code | Vix | Status | Test | Notes |
|---|---|---|---|---|---|
| VSC-54 | the import itself: **Project → Import VS Code Tasks and Launch…** | `project.import_vscode` | same | `debug_target::the_vscode_import_previews_then_saves_into_run_toml` | A preview first; Enter appends to `.vix/run.toml`. |
| VSC-55 | task `label` | `[[config]] name` | same | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` |  |
| VSC-56 | task `type` `shell` or `process` | `command` | same | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` |  |
| VSC-57 | task `command` and `args` | `command` | same | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` | Each argument quoted as one POSIX word when it needs it. |
| VSC-58 | task `options.cwd` and `options.env` | `cwd` and `env` | same | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` |  |
| VSC-59 | task `dependsOn` | `before`, or `compound` for a task with no command | same | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` |  |
| VSC-60 | task `type` of an extension (`npm`, `cargo`, …) | — | left out by decision | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` | Skipped and listed in the preview; see [Importing VS Code tasks](../../crates/vix-tasks/spec/index.md#importing-vs-code-tasks-and-launch-configurations-t821). |
| VSC-61 | task `problemMatcher`, `group`, `presentation` | — | left out by decision | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` | Ignored and listed as unsupported fields; see [Importing VS Code tasks](../../crates/vix-tasks/spec/index.md#importing-vs-code-tasks-and-launch-configurations-t821). |
| VSC-62 | launch `name` | `[[debug]] name` | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` |  |
| VSC-63 | launch `type` | `adapter` | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` | `python` becomes `debugpy`. |
| VSC-64 | launch `request` `launch` | `[[debug]]` | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` |  |
| VSC-65 | launch `request` `attach` | — | left out by decision | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` | Skipped and listed; see [Importing VS Code tasks](../../crates/vix-tasks/spec/index.md#importing-vs-code-tasks-and-launch-configurations-t821). |
| VSC-66 | launch `program`, `args`, `cwd`, `env` | the same names | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` |  |
| VSC-67 | launch `preLaunchTask` | `before` | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` |  |
| VSC-68 | launch `compounds` | — | left out by decision | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` | Compound debugging waits for a real two-process workflow (T821 in [`tasks.md`](../../tasks.md)). |
| VSC-69 | variable `${workspaceFolder}` | resolved to the project root | same | `crates/vix-tasks/src/vscode_import.rs::launch_configurations_become_debug_targets` |  |
| VSC-70 | other variables (`${file}`, `${env:NAME}`, `${input:…}`) | — | missing | `crates/vix-tasks/src/vscode_import.rs::tasks_come_across_with_their_issues` | Imported as written and listed as unresolved. |

## Settings

| ID | VS Code setting | Vix setting | Status | Test | Notes |
|---|---|---|---|---|---|
| VSC-71 | `editor.tabSize` | `tab_width` | same | `editing::tab_width_setting_controls_space_count` |  |
| VSC-72 | `editor.insertSpaces` | `indent_style` | same | `editing::indent_style_tabs_inserts_a_tab` |  |
| VSC-73 | `editor.wordWrap` | `soft_wrap` | same | `editing::soft_wrap_toggle` |  |
| VSC-74 | `editor.lineNumbers` | `line_numbers` | same | `editing::line_number_toggle` | `relative_line_numbers` for relative numbers. |
| VSC-75 | `editor.formatOnSave` | `format_on_save` | same | `tui/src/app/lsp_dap.rs::format_on_save_writes_the_formatted_buffer_and_a_stale_reply_cancels_it` |  |
| VSC-76 | `files.autoSave` | `auto_save` | same | `tui/src/app_tests_r3a.rs::auto_save_writes_a_dirty_file_once_per_interval` |  |
| VSC-77 | `files.hotExit` | `hot_exit` | same | `hot_exit::hot_exit_off_writes_and_offers_nothing` |  |
| VSC-78 | `files.trimTrailingWhitespace` | `trim_trailing_whitespace` | same | `tui/src/app_tests_r2a.rs::editorconfig_on_save_rules_override_the_global_settings` | Checked together with the `.editorconfig` rules that override it. |
| VSC-79 | `files.insertFinalNewline` | `ensure_final_newline` | same | `tui/src/app_tests_r2a.rs::editorconfig_on_save_rules_override_the_global_settings` | Checked together with the `.editorconfig` rules that override it. |
| VSC-80 | `workbench.colorTheme` | `theme` | same | `menu::view_theme_submenu_actions_switch_theme` |  |
| VSC-81 | `editor.minimap.enabled` | `show_minimap` | same | `panels::minimap_renders_a_bar_per_line_band_without_panicking` |  |
| VSC-82 | `editor.renderWhitespace` | `show_whitespace` | same | `crates/vix-editor-core/src/render.rs::whitespace_mode_marks_tabs_spaces_and_line_ends` |  |
| VSC-83 | `editor.stickyScroll.enabled` | `sticky_scroll` | same | `tui/src/app.rs::sticky_header_shows_enclosing_scope_when_scrolled` |  |
| VSC-84 | `editor.bracketPairColorization.enabled` | `rainbow_brackets` | same | `crates/vix-editor-core/src/render.rs::rainbow_brackets_color_by_nesting_depth` |  |
| VSC-85 | `editor.autoClosingBrackets` | `auto_pair` | same | `editing::typing_brackets_auto_pairs_and_steps_over` |  |
| VSC-86 | `window.restoreWindows` | `restore_session` | same | `workspace::session_snapshot_and_restore_round_trip` |  |
| VSC-87 | `workbench.startupEditor` | `show_welcome_dialog` | same | `editing::welcome_dialog_shows_on_the_first_launch_only` |  |
| VSC-88 | `editor.fontFamily`, `editor.fontSize` | — | left out by decision | — | The font belongs to the terminal; see [Migrating](../../docs/migrating/index.md). |
| VSC-89 | `telemetry.telemetryLevel` | — | left out by decision | — | Vix sends no telemetry; see [Why Vix?](../../docs/why-vix/index.md). |

## Run Z audit

| ID | Finding | Vix | Status | Test | Notes |
|---|---|---|---|---|---|
| VSC-90 | T817: a failed task in a stage stops the stage and every later one, and names the failed child | `.vix/run.toml` stages | same | `crates/vix-tasks/tests/run_config_exec.rs::a_failed_first_child_blocks_the_dependent_and_is_named` | The `cmd.exe` renderer is checked on Windows CI only. |
| VSC-91 | T818: two tests with one name stay two rows, and a failed row leads to its source, output and rerun | the test panel | same | `editing::test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output` |  |
| VSC-92 | T819: a previewed multi-file edit applies what was reviewed and reports the real outcome | `lsp.apply_previewed_edit` | same | `workspace_edit::a_previewed_multi_file_edit_applies_what_was_reviewed_and_reports_the_outcome` |  |
| VSC-93 | T820: review comments stay with their range and revision | branch review | same | `git::review_comments_stay_with_their_range_and_revision` |  |
| VSC-94 | T821: a named debug target starts from the menu, the palette and `F5` | `[[debug]]` targets | same | `debug_target::a_named_target_stops_in_another_package_from_menu_palette_and_f5` |  |
| VSC-95 | T821: compound (multi-session) debugging | — | left out by decision | — | Waits for a real two-process workflow (T821 in [`tasks.md`](../../tasks.md)). |
| VSC-96 | T822: `Ctrl+D` adds the next occurrence | the editor | same | `editing::ctrl_d_adds_a_caret_and_edits_all_occurrences` |  |
| VSC-97 | T822: pair programming (Live Share) | Cowork | left out by decision | — | Opt-in: built only with the `cowork` Cargo feature; see [Cowork](../cowork/index.md). |

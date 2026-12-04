# Read-Only Buffer

Editor action `view.read_only`; per-tab `Tab::read_only`.

Lock the active buffer against edits: typing, deletes, and editing commands are blocked (with a status note), while navigation, selection, copy, and search still work. Toggling it off restores editing.

## Dependency and toolchain paths (T662)

A file whose canonical path matches a `read_only_paths` glob opens read-only, so Go to Definition into a dependency can't be edited by accident. The defaults cover `~/.cargo/registry/**`, `~/.cargo/git/**`, `~/.rustup/**`, `/nix/store/**`, Homebrew's `/opt/homebrew/Cellar/**` and `/usr/local/Cellar/**`, `**/node_modules/**` and `**/site-packages/**`. Such a tab sets `Tab::path_access` to `PathAccess::Protected` and shows a lock in its title while it stays read-only; the toggle below unlocks it, which also drops the lock. A language server's edit skips a locked tab and a closed file under these globs (T963, `crates/vix-lsp/spec`). Patterns are compiled by `vix_fileops::PathPatterns`: `~/` is the home directory, `**` spans directories, `*` stays within one, and an invalid pattern is skipped.

## Toggle

From **View -> Editor -> Read-Only** or the command palette. Gated at `editor_key`, `insert_str`, `transform_selection_or_buffer`, `run_edit_action` (default-deny over `edit.*` with a read-only-safe allowlist), the keymaps' bare edit names in `run_named_action` (`duplicate`, `delete_line`, `paste`, …), and `org_action` for every Org/node command that rewrites the buffer or prompts only to rewrite it (`org.demote`, `org.cycle_todo`, `org.footnote`, `node.extract_subtree`, …; `App::org_action_edits_buffer`). `safe_actions_handle_no_tabs_readonly_and_image_tabs` runs every swept action on a read-only buffer and checks its text is unchanged.

See `spec/index/index.md` for the project overview and `crates/vix-editor-core/spec/index.md` for the full action catalog.

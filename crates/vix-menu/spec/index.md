# Menus

Top menu bar with keyboard-navigable dropdowns (a dropdown plus two nested submenu levels).

- Open with `F10`, or `Alt+<letter>` for a specific menu: File `Alt+F`, Edit
  `Alt+E`, View `Alt+I`, Go `Alt+N`, Run `Alt+R`, AI `Alt+A`, DB `Alt+D`, Git
  `Alt+G`, Org `Alt+O`, Tools `Alt+T`, Help `Alt+H` (Vix `Alt+V`). Project has
  no mnemonic — `Alt+P` already means "previous selection match" in the editor.
  Mnemonics **toggle**: they work from inside an open dropdown or submenu too,
  where the open menu's own letter closes it and another menu's letter switches
  to that menu.
- Every top-level title stays on screen: each is drawn as ` Title ` (two
  columns of padding) when the whole bar fits beside the dock toggles, and as
  ` Title` (one) when it would not, so at 80 columns Help is still there and
  clickable instead of cut off (`ui::menu_title_pad`; the drawing, the mouse
  hit-test and the dropdown position share it).
- Titles and dropdown entries are measured in **screen cells**, as the
  terminal draws them, not in characters: a translated CJK title such as 文件
  takes four cells. The drawing, the mouse hit-test and the dropdown position
  all use the one measure (`ui::menu_title_cells`), so a click lands on the
  menu drawn under the pointer in every locale.
- Arrows navigate, `Enter` runs, `Esc` closes. In a dropdown, `Up` from the first
  item moves to the **menu title** (nothing highlighted); `Down` from there
  re-enters the first item.
- A mouse click on a menu name opens it, and clicking that same name again closes
  the dropdown (clicking a different name switches menus). A click on a dropdown
  item runs it; a click anywhere else dismisses the menu.
- While a menu is open, moving the pointer follows the selection: hovering a
  dropdown row highlights it, and hovering another top-level name switches menus.
- Dropdowns may contain **separators** — non-selectable divider lines that group
  related items. Arrow navigation, hover, and clicks all skip them.
- An item marked `▸` opens a **submenu** (up to three levels deep). `Right` opens
  it **and highlights its first item**; `Left` or `Esc` backs out to the parent.
  (Opening a submenu by `Enter`, hover, or click highlights nothing until you
  arrow/hover/type.)
- Hovering (or arrowing to) a **View → Theme** item previews that theme live;
  moving off it, or closing the menu without choosing, reverts to the current
  theme.
- A dropdown or submenu taller than the screen **scrolls** to keep the highlight
  visible (arrow keys, type-ahead, or the mouse wheel move it); a `●` scrollbar
  marks the right edge. This matters for long lists like the View → Time Zone and
  View → Theme submenus.
- **Type-ahead:** with a menu open, typing a letter jumps to the next item whose
  label starts with it, cycling. E.g. in File, `S` selects Save, `S` again selects
  Save As. Works inside an open submenu too.

The menus, left to right, are
**Vix · File · Edit · View · Go · Run · AI · DB · JJ · Git · IM · Org · Project ·
OC · Tools · Help**. IM and OC have no Alt mnemonic.
The optional `ai-agents` feature adds **AI → Agent Conversations…**
(`ai.agent_conversations`) to start or resume a workspace conversation.

## Vix menu

- About Vix — modal dialog showing `Vix <version>` and an **Ok** button.
- License — modal dialog with the project license text.
- Website — modal dialog with a selectable/copyable text field
  `https://github.com/vixide/vix` and an **Ok** button.
- Email — modal dialog with a selectable/copyable text field
  `joel@joelparkerhenderson.com` and an **Ok** button.
- *separator*
- Keybindings… — open the editable keybinding overlay: search, rebind
  (type the new key as text), and reset a user override to its built-in
  default (T204, `crates/vix-keybinding-editor-panel/spec/index.md`).
- Settings — open `settings.toml` directly in the editor.
- Export Settings… / Import Settings… — write or restore a settings bundle
  (T555, `crates/vix-settings-bundle/spec/index.md`).
- Plugins… (`script.plugins`) — list installed Rhai plugins and enable or
  disable each (T637, `crates/vix-script/spec/index.md`, "Plugins");
  hidden in a build without the `script` capability.
- *separator*
- Quit (`Ctrl+Q`) — quit Vix.

## File menu

| Item     | Shortcut       | Action                      |
| -------- | -------------- | --------------------------- |
| New          | `Ctrl+N`       | Create a new buffer         |
| *— separator —* | | |
| Open…        | `Ctrl+O`       | Open an existing file       |
| Open Recent… | `Ctrl+Shift+O` | Reopen a recently opened file (chooser) |
| Open in Large File Viewer… | | View a huge file read-only, chunk by chunk (`file.open_large`, T733; `crates/vix-large-file/spec`) |
| Insert File… | | Insert another file's contents at the cursor |
| Save         | `Ctrl+S`       | Save the file               |
| Save As… | `Ctrl+Shift+S` | Save under a different name; asks before overwriting an existing file and refuses a dangling symlink |
| Save All | | Save every dirty file-backed tab; stops at the first failure |
| Rename…  | | Rename the active file on disk (bare name keeps the directory) |
| Edit Directory… | | `explorer.edit_directory`: edit a directory as text; saving applies its renames, creates and deletes after a confirm step (T636, `crates/vix-fileops/spec/index.md`) |
| Revert   | | Reload the file from disk, discarding unsaved edits (undoable) |
| *— separator —* | | |
| Close    | `Ctrl+W`       | Close the active buffer     |
| Close All Tabs | | Close every buffer (leaves one empty) |
| Reopen Closed Tab | `Ctrl+Shift+T` | Reopen the most recently closed file |

(Quit moved to the **Vix** menu.)

## Edit menu

| Item    | Shortcut | Action                       |
| ------- | -------- | ---------------------------- |
| Undo    | `Ctrl+Z` | Undo                         |
| Redo    | `Ctrl+Shift+Z` | Redo                   |
| *— separator —* | | |
| Cut     | `Ctrl+X` | Cut to clipboard             |
| Copy    | `Ctrl+C` | Copy to clipboard            |
| Paste   | `Ctrl+V` | Paste from clipboard         |
| Select ▸ | | Submenu of selection commands (below) |
| Move ▸  | | Submenu of line-move commands (below) |
| Go ▸    | | Submenu of cursor-jump commands (below) |
| *— separator —* | | |
| Find ▸  | | Submenu of find-related items (below) |
| Mode ▸  | | Submenu of type-specific edit surfaces (Table/Outline/JSON/YAML/Bytes/SQL) |
| *— separator —* | | |
| Comment | `Ctrl+/` | Comment/uncomment the line or selection |
| Delete ▸ | | Submenu of delete-a-unit commands (below) |
| Transpose ▸ | | Submenu of swap-two-units commands (below) |
| Wrap | | Hard-wrap the selection, or the paragraph at the cursor, at the `wrap_column` setting (`crates/vix-editor/spec/wrap/index.md`) |
| Macro ▸ | | Submenu: Record / Play / Save… / Play Saved… |

The **Select** submenu, in menu order:

| Item    | Shortcut | Action                       |
| ------- | -------- | ---------------------------- |
| Select More | `Ctrl+Shift+→` | Extend the selection right by a word |
| Select Less | `Ctrl+Shift+←` | Retract the selection left by a word |
| *— separator —* | | |
| Select Line | | Select the cursor's whole line |
| Select Paragraph | | Select the paragraph around the cursor (blank-line delimited) |
| Select Section | | Select the section around the cursor (two or more blank lines delimit) |
| *— separator —* | | |
| Function (Inside) / (Around) | | Select the body, or the whole, of the function around the cursor (Tree-sitter textobject, T616) |
| Class (Inside) / (Around) | | The same for a class, struct, enum, trait, interface or impl block |
| Parameter (Inside) / (Around) | | The parameter or argument under the cursor; Around adds its separating comma |
| *— separator —* | | |
| Select All Occurrences | | Put a caret on every occurrence of the selection, or of the word at the cursor |
| Column Select Up | `Alt+Shift+↑` | Extend a rectangular block of carets upward |
| Column Select Down | `Alt+Shift+↓` | Extend a rectangular block of carets downward |
| Split Selection into Lines | | Turn each selection into one selection per line it covers (T622) |
| Select Regex Matches in Selection | | Prompt for a regex; select each match inside the selections (T622) |
| Select All | `Ctrl+A` | Select the whole buffer |

Up precedes Down, as the arrow keys do — the same order the Move submenu uses.

The **Move** submenu:

| Item    | Shortcut | Action                       |
| ------- | -------- | ---------------------------- |
| Move Up | `Alt+↑` | Move the current line up    |
| Move Down | `Alt+↓` | Move the current line down  |

The **Go** submenu:

| Item            | Action                                              |
| --------------- | --------------------------------------------------- |
| Line Number     | Jump to a line number (opens the `:` palette prompt) |
| *— separator —* |                                                     |
| Line Start      | Move to column 0 of the current line                |
| Line End        | Move to the end of the current line                 |
| Paragraph Start | Move to the first line of the paragraph (blank-line delimited) |
| Paragraph End   | Move to the last line of the paragraph              |
| Section Start   | Move to the first line of the section (2+ blank lines delimit) |
| Section End     | Move to the last line of the section                |
| *— separator —* |                                                     |
| File Start      | Move the cursor to the start of the file            |
| File End        | Move the cursor to the end of the file              |

The **Delete** submenu (each item deletes the unit at the cursor, taking the
separator after it — or, for the last unit, the one before it — so the text
closes up; see `crates/vix-editor/spec/delete-units/index.md`):

| Item       | Action                                                     |
| ---------- | ---------------------------------------------------------- |
| Character  | Delete the character at the cursor                         |
| Word       | Delete the word at the cursor and the spacing after it     |
| Sentence   | Delete the sentence at the cursor and the spacing after it |
| Paragraph  | Delete the paragraph at the cursor and the blank lines after it |
| Section    | Delete the section at the cursor and the break after it    |

The **Transpose** submenu (each item swaps the unit before the cursor with the
unit at it; see `crates/vix-editor/spec/transpose/index.md`):

| Item       | Shortcut | Action                                     |
| ---------- | -------- | ------------------------------------------ |
| Characters | `Ctrl+T` | Swap the two characters around the cursor  |
| Words      | `Alt+T`  | Swap the two neighboring words             |
| Lines      |          | Swap the cursor's line with the line above |
| Sentences  |          | Swap the two sentences around the cursor   |
| Paragraphs |          | Swap the two paragraphs around the cursor  |
| Sections   |          | Swap the two sections around the cursor    |

The **Find** submenu — placed above **Select**, since finding is the more common
errand:

| Item    | Shortcut | Action                       |
| ------- | -------- | ---------------------------- |
| Find…   | `Ctrl+F` | Open the find dialog         |
| Find Next | `Ctrl+G` | Repeat the last search forward (works after the box closes) |
| Find Previous | `Ctrl+Shift+G` | Repeat the last search backward |
| Find Selection | `Alt+N` | Jump to the next occurrence of the selection |
| Toggle Search Highlights | | Keep or clear the match highlights |

**Everything else about finding is an option inside the dialog, not another menu
item.** The find box carries two, both clickable and both on an `Alt` key:

| Option | Key | Effect |
| ------ | --- | ------ |
| **Replace** | `Alt+H` | Turns the find into a find-and-replace in place, focusing the replacement field. Toggling back keeps the query. |
| **In:** | `Alt+I` | Where to look — **Buffer** → **Files** → **Workspace**. Widening carries the query, the replacement, and the case/regex toggles to the surface that can show that many results: the workspace panel for Files, the bottom dock for Workspace. |

That is why there are no **Find in Files…**, **Replace in Files…**, or **Find In
Workspace…** items any more: each was the same search with a different
destination, and reaching them meant closing the box and retyping. The action ids
(`search.workspace`, `search.workspace_replace`, `search.workspace_dock`) still
exist for key bindings (`Ctrl+Shift+F`) and the command palette. See
`crates/vix-find-panel/spec/index.md`.

The **Case** submenu — now under **Tools → Convert** — (applies to the current
selection):

| Item               | Result    |
| ------------------ | --------- |
| Upper (FOO BAR)    | `FOO BAR` |
| Lower (foo bar)    | `foo bar` |
| Title (Foo Bar)    | `Foo Bar` |
| Kebab (foo-bar)    | `foo-bar` |
| Snake (foo_bar)    | `foo_bar` |
| Camel (fooBar)     | `fooBar`  |
| Pascal (FooBar)    | `FooBar`  |

(Workspace-wide search/replace is `Ctrl+Shift+F`; interactive query-replace is
`Ctrl+Alt+R`. Both are reachable from the command palette — see
`crates/vix-find-panel/spec/index.md`.)

## View menu

| Item                             | Action                                        |
| -------------------------------- | --------------------------------------------- |
| Keymap ▸                         | Submenu of keyboard navigation styles (`crates/vix-keymap-model/spec/index.md`) |
| Theme ▸                          | Submenu of available themes — bundled + user JSON (`crates/vix-theme-model/spec/index.md`); pick one to apply |
| Locale ▸                         | Submenu of UI languages (`crates/vix-locale-model/spec/index.md`); pick one to apply |
| Time Zone ▸                      | Submenu of IANA zones, sorted by UTC offset then name (`crates/vix-time-zone-model/spec/index.md`); pick one |
| *— separator —*                  |                                               |
| Split ▸                          | Split the editor into two panes (`split-panes.md`): Vertical / Horizontal / Other Pane (F6) / Unsplit |
| Layout ▸                         | Submenu of dock/status toggles (below)        |
| Editor ▸                         | Submenu of editor display toggles (below)     |
| Zoom ▸                           | Terminal font zoom: In / Out / Reset           |
| Accessibility ▸                  | Accessibility settings (below; `spec/accessibility` §7) |

The **Layout** submenu:

| Item                             | Action                                        |
| -------------------------------- | --------------------------------------------- |
| Show/Hide Left Dock              | Show/hide the file explorer (`Ctrl+B`)        |
| Show/Hide Right Dock             | Show/hide the message drawer                  |
| Show/Hide Bottom Dock            | Show/hide the bottom dock (logs/output/data)  |
| Show/Hide Bottom Status          | Show/hide the bottom status bar               |
| *— separator —*                  |                                               |
| Grow Panel                       | Widen/heighten the focused dock (`view.grow_panel`; keyboard path for an edge drag, `spec/accessibility`) |
| Shrink Panel                     | Narrow/shorten the focused dock (`view.shrink_panel`) |

The **Accessibility** submenu (`spec/accessibility`):

| Item                             | Action                                        |
| -------------------------------- | --------------------------------------------- |
| [x] Screen Reader Mode           | Toggle `screen_reader` (`view.screen_reader_toggle`); check item |
| Terminal Cursor ▸                | (•) Follow / ( ) Steady / ( ) Hidden: set `terminal_cursor` (`view.terminal_cursor_follow` / `_steady` / `_hidden`); radio items |
| *— separator —*                  |                                               |
| High Contrast Theme              | Apply the bundled High Contrast theme (`view.theme_high_contrast`); the status line says to use View → Theme to switch back |

### Check and radio items

An item that changes a setting with a visible on/off state carries a
**mark** (`Item::mark`, `Mark::Check` or `Mark::Radio`). The dropdown draws a
check item as `[x] `/`[ ] ` and a radio item as `(•) `/`( ) ` before its
label; whether it is on is the host's call, by action id
(`App::menu_item_checked`), so the menu crate holds no settings. A dropdown
with any marked item indents its unmarked items by the same width so labels
stay aligned. The command palette lists these items like any other leaf.

The **Editor** submenu:

| Item                             | Action                                        |
| -------------------------------- | --------------------------------------------- |
| Show/Hide Line Numbers           | Show/hide the line-number gutter              |
| Show/Hide Whitespace             | Show/hide visible space, tab, newline, return |
| Show/Hide Scroll Bar             | Show/hide the editor's right-side scroll bar  |
| Show/Hide Soft Wrap              | Wrap long lines vs. scroll horizontally       |
| *— separator —*                  |                                               |
| Toggle Spellcheck                | Underline misspellings in comments/strings (`spellcheck.md`) |
| *— separator —*                  |                                               |
| Next Tab                         | Switch to the next tab (`Ctrl+Tab`)           |
| Previous Tab                     | Switch to the previous tab (`Ctrl+Shift+Tab`) |

## Go menu

Workspace and symbol navigation (distinct from **Edit → Go**'s in-file cursor
jumps). Actions are `nav.*` / `lsp.*` / `git.*` / `go.*`.

| Item                    | Action                                                |
| ----------------------- | ----------------------------------------------------- |
| Symbol…                 | Go to a symbol (the `@` palette)                      |
| Declaration / Implementations / References | LSP navigation for the symbol at the cursor |
| Next / Previous Issue   | Jump between diagnostics                              |
| Next / Previous Error   | Step through problems matched in the last task's output, wrapping (`go.next_error` / `go.prev_error`, T632; `crates/vix-tasks/spec/index.md`) |
| Next / Previous Change  | Jump between git hunks                                |
| Recent Locations        | Position history back / forward                      |
| Jump                    | Leap-style jump to a line by label                   |
| Function ▸ / Class ▸    | Next / Previous function or class (Tree-sitter textobjects, T616; wraps at the file's ends) |
| Matching Tag            | Jump to the matching HTML/XML tag                    |
| Go to Percent / Byte    | Jump to a document percentage or byte offset         |

## Run menu

The debugger (Debug Adapter Protocol); see [`crates/vix-dap/spec/index.md`](../../vix-dap/spec/index.md).
Actions are `run.*`.

| Item              | Action                                                       |
| ----------------- | ------------------------------------------------------------ |
| Start / Stop      | Launch or terminate the session for the active file          |
| Attach            | Start the adapter and send `attach` with its `debug_adapters.attach` table (T617) |
| Debug Target…     | Pick a `[[debug]]` target from `.vix/run.toml`; run its prerequisite, then start its adapter (T821) |
| Toggle Breakpoint | Add/remove a breakpoint on the cursor's line                 |
| Edit Breakpoint…  | Set the cursor line's breakpoint condition, hit condition and log message (T617) |
| Exception Breakpoints… | Toggle the adapter's exception filters (T617)           |
| Continue / Step Over / Step Into / Step Out / Pause | Execution control       |
| Add Watch…        | Evaluate an expression each time execution stops             |
| Evaluate…         | A one-off expression (REPL) into the bottom dock             |
| Toggle Debug Panel | The threads / call stack / variables / watches side panel   |
| Focus Debug Panel | Show the panel and give it the keyboard: select threads and frames, expand variables lazily, `e` sets a value (T617) |
| Jupyter ▸         | Start Kernel…, Run (`Ctrl+Shift+Enter`), Run and Advance, Interrupt / Restart / Shut Down Kernel, Clear Results (`jupyter.*`, the opt-in `jupyter` feature; see [`spec/jupyter`](../../../spec/jupyter/index.md)) |

## Tools menu

| Item               | Action                                            |
| ------------------ | ------------------------------------------------- |
| Command Palette    | Open the palette (`Ctrl+P`)                       |
| Workspace Dashboard… | Live folder/disk/file/commit metrics (`crates/vix-workspace-dashboard-panel/spec/index.md`) |
| System Information… | Host OS/CPU/memory/disk snapshot (`crates/vix-system-information-panel/spec/index.md`) |
| *— separator —*    |                                                   |
| Run Command…       | Run a shell command into the bottom dock          |
| Cancel Command     | Kill the running command                          |
| *— separator —*    |                                                   |
| Calendar…          | Toggle the calendar box                           |
| Clock…             | Toggle the clock box: local/UTC/ISO week/active-zone times (`crates/vix-clock-panel/spec/index.md`) |
| Nerd Font Characters… | Open the glyph picker (`crates/vix-nerd-font-picker/spec/index.md`) |
| ASCII Characters…  | Open the ASCII reference table (`crates/vix-ascii-character-picker/spec/index.md`) |
| X11 Colors…        | Open the X11 color picker; inserts the chosen hex (`crates/vix-x11-color-picker/spec/index.md`) |
| HTML Characters…   | Open the HTML character picker; click a cell to insert it (`crates/vix-html-character-picker/spec/index.md`) |
| *— separator —*    |                                                   |
| Language Server ▸  | Submenu of LSP actions (below); see `lsp.md`      |

The **Language Server** submenu:

| Item             | Shortcut     | Action                                          |
| ---------------- | ------------ | ----------------------------------------------- |
| Go to Definition | `F12`        | Jump to the definition (LSP, else heuristic)    |
| Hover            |              | Show type/doc info for the symbol under the cursor |
| Completion       | `Ctrl+Space` | Open the completion list at the cursor          |

## AI menu

Each item runs the configurable assistant CLI (`ai_command` setting, default
`claude -p {prompt}`) in the background. **Summarize**, **Explain**,
and **Define** open the result in a new editor tab; **Annotate** and **Improve**
**replace** the text with the result (an undoable edit). Only one AI task runs at
a time.

With `ai = "off"` (T730) the whole AI menu is hidden: `Menu::ai_hidden` makes
`Menu::defs` return `menus_without_ai()`, the menu bar minus every `ai.*` leaf
and any menu left empty. Indices in `Menu` always refer to `Menu::defs`.

`menus()` is the menu bar as this build shows it: once the host has called
`set_action_filter` (the App does, with the build's capabilities), leaves of a
capability compiled out are gone, and whether `menus()` was first built before
or after that call is process-wide state. `all_menus()` (T884) is the menu bar
as the source defines it, never filtered: what tests and tools that check the
menus' contents read (`tui/tests/action_catalog.rs`), so their result does not
depend on which test in the binary ran first.

Summarize / Explain / Annotate / Improve act on the selection, or the whole file
when nothing is selected. **Define** instead acts on the selection, or the word
at the cursor (or the next word when the cursor is between words) — never the
whole buffer.

| Item      | Action                                                          |
| --------- | -------------------------------------------------------------- |
| Summarize | Summarize the text → new tab                                   |
| Explain   | Explain the text → new tab                                     |
| Define    | Define the word → new tab                                      |
| *— separator —* |                                                          |
| Annotate  | Annotate the text → replaces the text                         |
| Improve   | Improve the text → replaces the text                         |

## DB menu

The database workbench; see [`crates/vix-db/spec/index.md`](../../vix-db/spec/index.md) and
[`crates/vix-db/spec/session.md`](../../vix-db/spec/session.md). Actions are `db.*`.

| Item                          | Action                                          |
| ----------------------------- | ----------------------------------------------- |
| Connections / New Query       | Open the saved-connections list / the workbench |
| Execute / Execute All         | Run the statement at the cursor / all (`F5`/`F9`) |
| Run Buffer in Workbench       | Load the active buffer into the workbench editor and run it statement by statement (`db.run_buffer`) |
| Explain / Explain Analyze     | `EXPLAIN` the statement (`F6`/`F7`)             |
| Format                        | Beautify the statement (`Alt+Shift+F`)          |
| History / Saved / Save Query… | Recall (`Ctrl+R`/`Ctrl+B`) or save (`Ctrl+S`)   |
| Export…                       | Export the results grid                         |
| Begin / Commit / Rollback     | Transaction control                             |
| Refresh Schema / Disconnect   | Reload the catalog / close the connection       |

## Git menu

| Item            | Action                                                        |
| --------------- | ------------------------------------------------------------- |
| Status          | `git status` (streamed to the bottom dock)                    |
| Changes…        | Open the git changes panel: stage/unstage files and commit (`git-integration.md`) |
| Log ▸           | Submenu: Summary / Since 1 day/week/month ago / All — `git log …` to the dock |
| Grep…           | Prompt for a regex and `git grep -n` the repository (to the dock) |
| *— separator —* |                                                               |
| Branch ▸        | Submenu of branch commands (below)                            |
| Stash / Stash Pop | `git stash push` / `git stash pop`                          |
| Stash List…     | Choose a stash to show, apply, pop, or drop (drop confirms; T634) |
| Worktree ▸      | Submenu of worktree commands (below; T634)                    |
| Rebase ▸        | Submenu of interactive rebase and cherry-pick commands (below; T633) |
| *— separator —* |                                                               |
| Pull            | `git pull` (streamed to the bottom dock)                      |
| Push            | `git push` (streamed to the bottom dock)                      |
| Fetch           | `git fetch` (streamed to the bottom dock)                     |
| *— separator —* |                                                               |
| Init            | `git init` (refuses if a `.git` repo already exists)          |
| Clone…          | Prompt for a URL and `git clone` it                           |

The **Branch** submenu:

| Item              | Action                                                       |
| ----------------- | ------------------------------------------------------------ |
| New…              | Create a new branch and switch to it (`git switch -c`)       |
| Switch…           | Choose a local branch to check out                           |
| Merge…            | Choose a branch to merge into the current one                |
| Delete…           | Prompt for a branch name and `git branch --delete` it        |
| Edit Description… | Prompt for text, set via `git branch --edit-description` (a throwaway `GIT_EDITOR` writes it) |

The **Worktree** submenu (T634; `crates/vix-git/spec/index.md`):

| Item     | Action                                                                  |
| -------- | ----------------------------------------------------------------------- |
| Add…     | Prompt for a folder and `git worktree add` it on a new branch named after it (`git.worktree_add`) |
| List…    | Choose a worktree to switch the workspace to; `d` removes one after a confirmation (`git.worktree_list`) |
| Remove…  | Choose a linked worktree to remove, after a confirmation (`git.worktree_remove`) |

The **Rebase** submenu (T633; `crates/vix-git/spec/index.md`):

| Item                | Action                                                       |
| ------------------- | ------------------------------------------------------------ |
| Interactive Rebase… | Prompt for a base, then edit the todo list (pick, reword, edit, squash, fixup, drop, reorder) and run `git rebase -i` (`git.rebase_interactive`) |
| Continue Rebase     | `git rebase --continue` (`git.rebase_continue`)              |
| Abort Rebase        | `git rebase --abort` (`git.rebase_abort`)                    |
| Cherry-Pick…        | Prompt for a branch, then choose one of its commits the current branch lacks and `git cherry-pick` it (`git.cherry_pick`) |

## IM menu

Code-aware chat (T752; design in `spec/instant-message/index.md`, user guide
`docs/im/index.md`): Chat Panel (`im.panel`); Connect… (`im.connect`),
Disconnect (`im.disconnect`), Join Room… (`im.join`), Leave Room
(`im.leave`), Direct Message… (`im.direct`); Next Unread (`im.next_unread`);
Share Selection (`im.share_selection`), Share Location (`im.share_location`);
Comment on Line… (`im.comment_line`), Threads… (`im.threads`), Next Thread
(`im.next_thread`), Previous Thread (`im.prev_thread`), Resolve or Reopen
Thread (`im.resolve_thread`; T753); Status ▸
Available / Away / Busy (`im.status_*`); Notifications ▸ All Messages /
Mentions Only / Off (`im.notify_*`); Clear History (`im.clear_history`).
Without the `im` capability the five network items are filtered out.

## Org menu

Org-mode editing on the active buffer; see [`crates/vix-org/spec/index.md`](../../vix-org/spec/index.md).
Actions are `org.*`. Grouped after the Emacs Org menu: Capture ▸, Show/Hide ▸
(cycle/fold-all/show-all, sparse TODO/match trees), New Heading, Navigate
Headings ▸, Edit Structure ▸ (promote/demote, move/copy/cut/paste subtree,
sort children, refile via a headline chooser), Table ▸ (the built-in pipe-table
editor — see [`crates/vix-org-table/spec/index.md`](../../vix-org-table/spec/index.md) for the full
key/action-id map: create from selection, export to TSV, row/column insert,
delete, move, and hline commands, a Rectangle ▸ clipboard submenu (copy/cut/
paste), align, recalculate, sum column, sort, transpose, and copy field from
above), Editing ▸ (Emphasis ▸, Insert
Block ▸, edit source block, footnotes), Archive ▸, Hyperlinks ▸
(store/insert/follow, next/previous), Cycle TODO, Priority Up/Down, Mark Done
with Note…, Toggle Checkbox, Update Statistics, Tags & Properties ▸ (set
tags/property, Column View ▸ — Turn On the interactive overlay, Quick Column
Export (the old static-table capture), and the `#+BEGIN: columnview`
dynamic-block commands Insert…/Update at Point/Update All, kept as flat
leaves since menus nest at most three levels deep; see
[`crates/vix-org/spec/index.md`](../../vix-org/spec/index.md#column-view) for the full key/action-id
map), Dates & Scheduling ▸ (timestamps,
schedule/deadline, ±1 day), Clock In / Out, Time Tracker, Agenda ▸, Roam ▸
(nodes / backlinks / dailies), Node ▸, Contacts ▸, Export ▸
(Markdown / HTML / LaTeX / iCalendar), and Refresh Context. Items bound in
the Emacs keymap's `C-c` chord family display that chord in the shortcut
column for reference.

## Project menu

Project task running — project lifecycle commands, named tasks, and
subproject-scoped variants; see [`crates/vix-tasks/spec/index.md`](../../vix-tasks/spec/index.md)
for the full behavior, keybinding, and persistence write-up. Actions are
`project.*`. A top-level menu of its own (not folded into Tools) since the
feature area is large enough to deserve one; it has no `Alt+<letter>`
mnemonic — `Alt+P` already means "previous selection match" in the editor.

Configure, Compile, Test, Test at Point, Install, Package, Run (the six
lifecycle commands, each opening an editable confirm prompt pre-filled with
the resolved command before running, except Test at Point which runs
immediately), Run Task… (the merged user-configured + discovered task
chooser), Repeat Last Task, Subproject ▸ (the same seven commands — plus
Find File — resolved and run at the nearest enclosing subproject instead of
the workspace root), CMake ▸ (T799: Select Configure Preset…, Select Build
Type…, Configure, Select Build Target…, Select Launch Target…, Build, Clean,
Install, Test, Run Test…, Test at Point, Run, Debug and Edit CMake Settings,
`project.cmake.*`; no chords of their own, since the lifecycle chords already
resolve to the CMake commands in a CMake project), and Discard Command Cache
(no keybinding — it's a deliberately rare, palette/menu-only action). Every
lifecycle leaf's shortcut column shows its `C-c p c …` chord.

## Help menu

| Item               | Action                            |
| ------------------ | --------------------------------- |
| Keyboard Shortcuts | Open the help overlay (also `F1`) |

## For all menu items

- Left-align the menu item title (e.g. "Open…").
- Right-align the shortcut (e.g. "Ctrl+O").
- Keep at least one space between the title and the shortcut.

## Planned (not yet built)

These appear in the design but are not implemented yet:

- Separate Edit menu entries for workspace-wide find/replace (today these live on
  shortcuts and the palette, not the menu).

**View ▸ Zoom** (In / Out / Reset, `view.zoom_in` / `view.zoom_out` /
`view.zoom_reset`) is implemented as a **best-effort** terminal font zoom: a TUI
cannot portably resize the font, so Vix emits the font-resize escape for
terminals that support one (xterm `OSC 50`, urxvt `OSC 720/721`, chosen by
`$TERM`) and otherwise reports that font size is controlled by the terminal
itself.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-1**: Find from the menu bar, the command palette and its key is one action, `edit.find`, with one effect: `acceptance_find_from_menu_palette_and_key_is_one_action`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Menu navigation, type-ahead and activation reach items through `get`, a ring-step helper (`wrap_next`/`wrap_prev`, `None` for an empty ring) and `items_of`. **Declared (MENU-F1):** a top-level index with no menu has no items; stepping in a ring with no selectable item stays on the current index; with the theme names unset the Theme submenu offers Dark and Light.

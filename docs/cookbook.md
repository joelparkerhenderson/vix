# Vix Cookbook

Short recipes for everyday jobs in Vix. Each one names the menu item that does
the job, the action id behind it, and a default key when there is one, then
links to the page that explains the feature in full.

## How to read a recipe

- **Menu paths** such as **File → Save** (`file.save`) are the menu bar's own
  labels, followed by the action id that item runs. Open the menu bar with
  `F10` (`view.toggle_menu`) or a click.
- **Action ids** are the names the command palette, `keybindings.toml` and scripts
  use. Every one is listed in the [Action Reference](reference/actions.md).
  Every menu item is also in the command palette: press `C-p` (`tools.palette`),
  type `>` and part of the item's name.
- **Keys** are written the way the generated
  [keybinding references](reference/keybindings-shared.md) write them: `C-` is
  Ctrl, `A-` is Alt, `S-` is Shift, and a space separates the keys of a chord.
  A key is for the default **Apple** keymap unless the recipe names another
  keymap, as in `C-x C-s` (`file.save`, Emacs). Keys shown inside a panel or
  dialog (the Git Changes panel, the DB workbench, the terminal) belong to that
  panel and work in every keymap.

The menu paths, action ids and keymap keys on this page are checked against
the menus and keymaps in the source by `tui/tests/cookbook.rs`, so a renamed menu
item or a moved key fails the build instead of leaving a stale recipe.

## Contents

- [Getting around](#getting-around)
- [Editing text](#editing-text)
- [Transforming text](#transforming-text)
- [Multiple cursors](#multiple-cursors)
- [Find and replace](#find-and-replace)
- [Files, tabs and layout](#files-tabs-and-layout)
- [Git](#git)
- [Language servers](#language-servers)
- [Running, testing and debugging](#running-testing-and-debugging)
- [Databases](#databases)
- [HTTP requests](#http-requests)
- [Org mode](#org-mode)
- [Making Vix yours](#making-vix-yours)
- [Remote work and AI](#remote-work-and-ai)

---

## Getting around

### Run any command by name

1. Press `C-p` (`tools.palette`), or choose **Tools → Command Palette** (`tools.palette`).
2. Type `>` and a few letters of the command, for example `>stage hunk`.
3. Press **Enter** to run the highlighted command.

Every menu item is listed by its menu path, so typing any part of the path
finds it. Under the Emacs keymap `A-x` (`tools.palette`, Emacs) opens the same
palette. See [Command Palette](command-palette/index.md).

### Open a file by name

1. Press `C-p` (`tools.palette`) and type part of the file's path. Space-separated
   words match independently, so `app git` finds `tui/src/app/git.rs`.
2. Add `:line` or `:line:column` to land on a position, for example
   `main.rs:42:10`.
3. Press **Enter**.

See [Command Palette](command-palette/index.md#file-finder).

### Go to a line

- **Go → Line → Number** (`nav.goto_line`) asks for a line number.
- Or press `C-p` (`tools.palette`) and type `:` and the number. The cursor previews
  the line as you type; **Esc** puts it back.

The **Go** menu also jumps by word, sentence, paragraph and section, and
**Go → Go to Percent…** (`nav.goto_percent`) jumps to a point in a long file.

### Jump to a symbol

- In this file: **Go → Go to Symbol** (`nav.goto_symbol`), or the palette with an
  `@` prefix. This works without a language server.
- In the whole workspace: `C-t` (`nav.goto_workspace_symbol`), or
  **Tools → Language Server → Workspace Symbols…** (`lsp.workspace_symbols`) when a
  language server is running.

### Go to a definition and back

1. Put the cursor on a name and press `F12` (`nav.goto_definition`), or choose
   **Tools → Language Server → Go to Definition** (`nav.goto_definition`).
2. Press `A-Left` (`nav.back`) to return, and `A-Right` (`nav.forward`) to go
   forward again.

**Tools → Language Server → Peek Definition** (`nav.peek_definition`) shows the
definition without leaving your place. See
[Language Server Protocol](language-server-protocol/index.md).

### List every reference to a symbol

Put the cursor on the symbol and choose **Go → Go to References**
(`lsp.references`). Pick a row and press **Enter** to jump to it. This needs a
running language server.

### Return to where you were a minute ago

Press `A-j` (`nav.recent_locations`), or choose **Go → Recent Locations…**
(`nav.recent_locations`), and pick a place from the list of recent cursor
positions.

### Bookmark a line and come back to it

1. **Go → Bookmarks → Toggle Bookmark** (`bookmark.toggle`) marks the cursor's line.
2. **Go → Bookmarks → Next Bookmark** (`bookmark.next`) and
   **Go → Bookmarks → Previous Bookmark** (`bookmark.prev`) cycle through them.
3. **Go → Bookmarks → Bookmarks…** (`bookmark.list`) lists them all.
4. **Go → Bookmarks → Toggle Bookmark with Mnemonic…** (`bookmark.toggle_mnemonic`)
   gives the line's bookmark a digit or letter; **Go → Bookmarks → Go to Bookmark…**
   (`bookmark.goto_mnemonic`) and that key jump back to it.

### Jump anywhere on screen with labels

Choose **Go → Jump to Line (labels)** (`nav.jump`). Each visible line gets a short
label; type a label to move the cursor there.

### Switch to another open file

- `C-Tab` (`tab.next`) and `C-BackTab` (`tab.prev`) step through the tabs.
- Or press `C-p` (`tools.palette`), type `#` and part of the buffer's name.

### Find the key for a command

Press `F1` (`help.shortcuts`), or choose **Help → Keyboard Shortcuts**
(`help.shortcuts`), for the keys of the keymap you are using. The menus also
show each item's key on the right. The full tables are in the
[keybinding references](reference/keybindings-apple.md).

---

## Editing text

### Comment out lines

Select the lines (or leave the cursor on one) and press `C-/`
(`edit.toggle_comment`), or choose **Edit → Comment** (`edit.toggle_comment`). Run it
again to uncomment. **Edit → Comment Banner** (`edit.comment_banner`) turns the line
into a boxed banner comment.

### Move or duplicate a line

- **Edit → Lines → Move Up** (`edit.move_line_up`) and **Edit → Lines → Move Down**
  (`edit.move_line_down`) move the line, or every selected line, past its neighbor.
- **Edit → Lines → Duplicate Line** (`edit.duplicate_line`) copies it below.
- **Edit → Lines → Join Lines** (`edit.join_lines`) joins the next line onto this one.

### Wrap a paragraph at a column

Put the cursor in the paragraph (or select several) and choose **Edit → Wrap**
(`edit.wrap`). It hard-wraps at the `wrap_column` setting (80 by default). For
wrapping on screen only, use **View → Editor → Show/Hide Soft Wrap**
(`view.soft_wrap`).

### Surround a selection with brackets or quotes

Select the text, then choose an item under **Edit → Surround**, for example
**Edit → Surround → ( Parentheses )** (`edit.surround.paren`) or
**Edit → Surround → " Double Quotes "** (`edit.surround.double_quote`).

### Bump a number

Put the cursor on a number and choose **Edit → Increment Number**
(`edit.increment_number`) or **Edit → Decrement Number** (`edit.decrement_number`).
**Edit → Toggle Value** (`edit.toggle_value`) flips a word such as `true` to its
opposite.

### Get back text you copied earlier

Choose **Edit → Paste from History…** (`edit.paste_from_history`). It lists your last
30 copies and cuts, newest first; pick one to paste it. See
[Clipboard](clipboard/index.md#clipboard-history).

### Go back to any earlier version of the buffer

Choose **Edit → Undo Tree…** (`edit.undo_tree`). Every state of the buffer is listed,
including the branches you undid away from. Move with **↑**/**↓** to preview a
state, **Enter** to keep it, **Esc** to go back. Undo history survives a
restart while `persistent_undo` is on (the default). See [Undo Tree](undo-tree/index.md).

### Record and replay a macro

1. **Edit → Macro → Record** (`macro.record`) starts recording.
2. Type the edits, then run **Edit → Macro → Record** (`macro.record`) again to stop.
3. **Edit → Macro → Play** (`macro.play`) replays it at the cursor.
4. To keep it, **Edit → Macro → Save…** (`macro.save`) names it, and
   **Edit → Macro → Play Saved…** (`macro.play_saved`) replays it in a later session.

See [Macros](macros/index.md).

### Insert a snippet

- Type a snippet's prefix (for example `fn`) and press **Tab**.
- Or choose **Tools → Snippets…** (`tools.snippets`) and pick one from the list.
- To make a new one, select the text and choose
  **Tools → New Snippet from Selection…** (`tools.snippet_new_from_selection`).

See [Snippets](snippets/index.md).

### Insert a UUID, a date or placeholder text

- **Tools → Insert → UUID → 4 = Random** (`tools.insert.uuid.v4`) or
  **Tools → Insert → UUID → 7 = Time + Random** (`tools.insert.uuid.v7`).
- **Tools → Insert → Date/Time → ISO 8601** (`tools.insert.datetime.iso8601`).
- **Tools → Insert → Lorem ipsum → Paragraph** (`tools.insert.lorem.paragraph`).

See [Insert](insert/index.md).

### Format a file, once or on every save

1. Make sure the file has a formatter: a language server (see
   [Set up a language server](#set-up-a-language-server)) or, for
   JavaScript, TypeScript, CSS, Markdown and friends, your own Prettier listed in
   `prettier_languages`.
2. Choose **Tools → Language Server → Format Document** (`lsp.format`).
3. To format on every save, turn on **View → Editor → Format on Save**
   (`view.format_on_save`), or set `format_on_save = true` in `config.toml`.

See [Format with Prettier](prettier/index.md) and
[Configuration](configuration/index.md).

---

## Transforming text

### Sort lines and drop duplicates

Select the lines and choose **Edit → Lines → Sort** (`edit.sort_lines`),
**Edit → Lines → Sort Unique** (`edit.sort_unique`), or
**Edit → Lines → Remove Duplicate Lines** (`edit.remove_duplicate_lines`) to keep the
order. **Edit → Lines → Reverse Lines** (`edit.reverse_lines`) and
**Edit → Lines → Shuffle** (`edit.shuffle`) are beside them.

### Line up assignments

Select the lines and choose **Edit → Align → On = (equals)** (`edit.align.equals`).
The same submenu aligns on `:`, `,` and `|`.

### Change case: snake, camel, kebab and more

Select the words and pick a case under **Tools → Convert → Case**, for example
**Tools → Convert → Case → Snake (foo_bar)** (`edit.case_snake`) or
**Tools → Convert → Case → Camel (fooBar)** (`edit.case_camel`).

### Run a selection through a shell command

Select the text and choose **Edit → Lines → Pipe Through Command…**
(`edit.pipe_selection`). Type a command such as `sort -n` or `jq .`; its output
replaces the selection. **Edit → Lines → Insert Command Output…**
(`edit.insert_command_output`) inserts a command's output at the cursor instead.

### Clean up whitespace and line endings

- **Edit → Lines → Trim Trailing Whitespace** (`edit.trim_trailing_whitespace`).
- **Edit → Lines → Squeeze Blank Lines** (`edit.squeeze_blank_lines`) collapses runs of
  blank lines.
- **Edit → Lines → Line Endings → To LF (Unix)** (`edit.eol_lf`) or
  **Edit → Lines → Line Endings → To CRLF (Windows)** (`edit.eol_crlf`).

Trailing whitespace and a final newline are also fixed on every save while
`trim_trailing_whitespace` and `ensure_final_newline` are on (both are by default).

### Convert JSON, YAML, TOML and CSV

Select the data (or nothing, for the whole buffer) and choose a conversion, for
example **Tools → Convert → JSON → YAML** (`tools.convert.json.yaml`) or
**Tools → Convert → CSV → JSON** (`tools.convert.csv.json`). To tidy JSON in place, use
**Tools → Format → JSON Pretty** (`tools.format.json_pretty`). See [Convert](convert/index.md).

### Encode and decode Base64, URLs and JWTs

- **Tools → Convert → Base64 → Encode** (`tools.convert.base64.encode`) and
  **Tools → Convert → Base64 → Decode** (`tools.convert.base64.decode`).
- **Tools → Convert → URL → Decode** (`tools.convert.url.decode`).
- **Tools → Convert → JWT Decode** (`tools.convert.jwt`) shows a token's header and claims.

### Edit a CSV file as a table

Open the file and choose **Edit → Mode → Table…** (`tools.edit_table`). The same
submenu opens JSON, YAML, outline and hex (**Edit → Mode → Bytes…**,
`tools.edit_bytes`) editors. See [Edit Table](edit-table/index.md).

---

## Multiple cursors

### Change every occurrence of a word

1. Put the cursor on the word (or select some text).
2. Choose **Edit → Select → Select All Occurrences** (`edit.select_all_occurrences`).
3. Type: every occurrence changes at once. **Esc** returns to one cursor.

See [Multiple Cursors](multiple-cursors/index.md).

### Edit a column of text

Choose **Edit → Select → Column Select Down** (`edit.column_select_down`) or
**Edit → Select → Column Select Up** (`edit.column_select_up`) repeatedly to add a
caret on each line over the same columns, then type or delete.

### Append to the end of many lines

1. Select the lines.
2. Choose **Edit → Select → Split Selection into Lines**
   (`edit.split_selection_into_lines`).
3. Press **End** and type.

### Put a cursor on every regex match in a selection

Select a region and choose **Edit → Select → Select Regex Matches in Selection**
(`edit.select_regex_in_selection`), then type a regular expression. Each match
becomes a selection you can edit together.

---

## Find and replace

### Find in the current file

1. Press `C-f` (`edit.find`), or choose **Edit → Find → Find…** (`edit.find`). Under
   the Vi keymap, `/` (`edit.find`, Vi) opens the same box.
2. Type the text and press **Enter**.
3. `C-g` (`edit.find_next`) or `F3` (`edit.find_next`) finds the next match, and
   `S-F3` (`edit.find_prev`) the previous one, even after the box has closed.

See [Find Panel](find/index.md).

### Replace in the current file

1. Press `C-r` (`edit.replace`).
2. Type the search text, **Tab** to the replacement field, and type the
   replacement.
3. **Enter** in the replacement field replaces every match.

The toolbar toggles case, whole-word and regular-expression matching; `$1`
in the replacement inserts a capture group.

### Search and replace across the workspace

1. Press `C-S-f` (`search.workspace`).
2. Type the search text. Results appear as `path:line: text` as you type.
3. **Tab** on to the **Include path** and **Exclude path** fields to narrow the
   files by regular expression, for example `\.rs$`.
4. Choose a result and press **Enter** to open it.

For a replacement, start from **Search and Replace in Workspace** in the palette
(`search.workspace_replace`). Nothing is written until you confirm the preview.

### Edit search results in place

In workspace search, press **Alt+E** to turn the results into an editable
buffer, one line per match. Change the lines you want, delete the ones to
leave alone, and save: Vix writes each edit back to its file after a summary
asks you to confirm. See [Find Panel](find/index.md#editing-results-directly-wgrep-style).

### Rewrite code by its shape

Choose **Edit → Structural Replace…** (`edit.structural_replace`) and give a
pattern such as `if $COND { $$BODY }` and a replacement that reuses the holes.
Whitespace and formatting in the source do not matter. For every file at once,
use **Edit → Structural Replace in Workspace…**
(`edit.structural_replace_workspace`). See
[Find Panel](find/index.md#structural-search--replace).

### List every TODO in the project

Choose **Tools → Todo Tree** (`tools.todo_tree`). It gathers every `TODO`, `FIXME`,
`HACK`, `XXX`, `BUG` and `NOTE` comment, grouped by tag or by file. See
[Todo Tree](todo-tree/index.md).

---

## Files, tabs and layout

### Open a file you had open recently

- `C-S-o` (`file.open_recent`), or **File → Open Recent…** (`file.open_recent`).
- `C-S-t` (`file.reopen_closed`) reopens the tab you just closed.

### Open files from the command line

```sh
vix src/main.rs            # one file
vix .                      # a folder as the workspace
vix a.rs b.rs              # several files, one tab each
vix src/main.rs:42:5       # at line 42, column 5
vix --diff old.txt new.txt # compare two files
```

See [CLI](cli/index.md).

### Split the editor

Choose **View → Split → Vertical** (`view.split_vertical`) or
**View → Split → Horizontal** (`view.split_horizontal`). Press `F6`
(`view.focus_other_pane`) to move between the panes, and choose
**View → Split → Unsplit** (`view.unsplit`) to go back to one. Under the Emacs keymap
`C-x 3` (`view.split_vertical`, Emacs) and `C-x o` (`view.focus_other_pane`, Emacs) do the
same.

### Show or hide the file explorer

`C-b` (`view.explorer`) shows or hides it and `C-e` (`view.toggle_explorer_focus`)
moves the focus between it and the editor. See [File Explorer](file-explorer/index.md).

### Save everything, or let Vix save for you

- `C-s` (`file.save`) saves this file; under Emacs, `C-x C-s` (`file.save`, Emacs).
- **File → Save All** (`file.save_all`) saves every modified tab.
- **View → Editor → Auto Save** (`view.auto_save`) saves on its own. In
  `config.toml`, `auto_save = "interval"` saves the active buffer every few seconds
  and `auto_save = "focus_lost"` saves when the terminal loses focus.

Unsaved work is also backed up while you are idle (`hot_exit`, on by default)
and offered back the next time you open the file.

### Get back a version from an earlier save

Choose **File → Local History…** (`file.local_history`). Vix keeps a snapshot each
time a save changes the file (50 per file by default, the `local_history_keep`
setting); compare one with the buffer or restore it.
**File → Label Local History Snapshot…** (`file.local_history_label`) names the
current version so it is easy to find. See [IDE parity](ide-parity/index.md).

### Rename, create and delete files by editing a listing

Choose **File → Edit Directory…** (`explorer.edit_directory`). The directory opens as
text, one entry per line, each starting with an id such as `/002` that you leave
alone:

- change the name after the id to rename the entry;
- add a line without an id to create an entry: `notes.md` makes an empty file
  and `drafts/` a directory;
- delete a line to delete the entry (to the OS trash by default).

Save with `C-s` (`file.save`) to see the list of changes, and press **y** to apply
them. See [File Explorer](file-explorer/index.md).

### Compare two files

Choose **Tools → Compare → Compare With File…** (`tools.diff`) and type the other
file's path. **Tools → Compare → Next Difference** (`diff.next`) moves between
changes and **Tools → Compare → Copy Change to Left** (`diff.copy_to_left`) moves a
change across. See [Compare Files](diff-view/index.md).

### Open a multi-gigabyte log

Choose **File → Open in Large File Viewer…** (`file.open_large`). The file is read a
screen at a time and never loaded whole; **/** searches, **:** goes to a line,
a percentage or a byte offset. Files over 1 GiB open there on their own. See
[Large File Viewer](large-file-viewer/index.md).

### Write without distractions

Choose **View → Layout → Zen Mode** (`view.zen`). The docks and the status bar hide
until you choose it again. See [Zen Mode](zen-mode/index.md).

---

## Git

### Commit the files you changed

1. Choose **Git → Changes…** (`git.changes`), or click the branch name in the status
   bar.
2. Press **Space** on each file to stage or unstage it (**s** stages, **u**
   unstages). **Enter** shows the file's diff.
3. Press **c**, type the message (**Alt+Enter** starts a new line) and press
   **Enter** to commit.

See [Git](git-panel/index.md#changes-panel).

### Stage only part of a file

1. Move to a change with **Git → Next Change** (`git.diff_next`) or
   **Git → Previous Change** (`git.diff_prev`).
2. Choose **Git → Stage Hunk** (`git.stage_hunk`). Only that hunk is staged; the
   buffer and the file on disk do not change.
3. **Git → Unstage Hunk** (`git.unstage_hunk`) takes it back out, and
   **Git → Revert Hunk** (`git.revert_hunk`) puts the committed text back in the buffer.
4. **Git → Diff with Staged** (`git.diff_index`) shows what you staged.

See [Hunk Staging and Merge Conflicts](git-hunks-and-conflicts/index.md).

### Resolve a merge conflict

1. **Git → Next Conflict** (`git.conflict_next`) moves to the next conflict block, or
   **Git → List Conflicts…** (`git.conflict_list`) lists them all.
2. Choose **Git → Resolve → Keep Ours** (`git.conflict_ours`),
   **Git → Resolve → Keep Theirs** (`git.conflict_theirs`) or
   **Git → Resolve → Keep Both** (`git.conflict_both`), or edit the block by hand.
3. Save, stage the file in **Git → Changes…** (`git.changes`) and commit.

See [Hunk Staging and Merge Conflicts](git-hunks-and-conflicts/index.md#resolving-one-conflict-at-a-time).

### Create or switch a branch

- **Git → Branch → New…** (`git.new_branch`) creates a branch.
- **Git → Branch → Switch…** (`git.switch_branch`) lists local branches; **Enter**
  checks one out.
- **Git → Branch → Merge…** (`git.merge_branch`) merges another branch into this one.

### Browse history

- **Git → Log → Graph…** (`git.graph`) draws the commit graph; see
  [Git Graph](git-graph/index.md).
- **Git → Log → File History** (`git.file_history`) lists the commits that touched
  this file.
- **Git → Log → Open File at Revision…** (`git.open_at_revision`) opens an old version
  read-only.

### See who changed a line

**Git → Blame Line** (`git.blame`) shows the commit, author and date of the cursor's
line. **Git → Toggle Inline Blame** (`git.blame_inline`) keeps that information
dimmed at the end of the line as you move.

### Review a branch before merging

1. Choose **Git → Review Range…** (`git.review`) and type a range such as
   `main..feature`.
2. Move with **Git → Next Review Hunk** (`git.review_next`).
3. **Git → Comment on Review Line…** (`git.review_comment`) leaves a note, and
   **Git → Export Review Comments** (`git.review_export`) writes them all as Markdown.

See [Branch Review](branch-review/index.md).

### Squash, reorder or reword recent commits

1. Choose **Git → Rebase → Interactive Rebase…** (`git.rebase_interactive`) and type a
   base such as `HEAD~3`.
2. In the list, press **p**, **r**, **e**, **s**, **f** or **d** to pick,
   reword, edit, squash, fixup or drop, and **Alt+↑**/**Alt+↓** to reorder.
3. Press **Enter** to run it. **Git → Rebase → Abort Rebase**
   (`git.rebase_abort`) gives up.

See [Interactive Rebase and Cherry-Pick](interactive-rebase/index.md).

### Put work aside for a moment

**Git → Stash** (`git.stash`) stashes your changes, **Git → Stash Pop**
(`git.stash_pop`) brings the latest back, and **Git → Stash List…**
(`git.stash_list`) shows them all.

---

## Language servers

### Set up a language server

1. Install the server, for example `rust-analyzer` or `pyright-langserver`.
2. Add it to `config.toml`:

   ```toml
   [[lsp_servers]]
   language_id = "rust"
   extensions = ["rs"]
   command = ["rust-analyzer"]
   ```

3. Open a file with one of those extensions. **View → LSP Status…**
   (`lsp.status`) shows whether the server started, and
   **Tools → Language Server → Show Server Log** (`lsp.show_log`) shows what it said.

See [Language Server Protocol](language-server-protocol/index.md) and
[Tutorial 5: Setting Up LSP](tutorials/05-setting-up-lsp/index.md).

### Complete, rename and fix

- `C-Space` (`lsp.complete`) asks for completions (they also appear as you type).
- `F2` (`lsp.rename`) renames the symbol everywhere the server knows of it.
- **Tools → Language Server → Code Action…** (`lsp.code_action`) lists the server's
  fixes and refactors for the cursor's line.
- **Tools → Language Server → Organize Imports** (`lsp.organize_imports`).

### Work through the errors in a file

- **Go → Next Issue** (`nav.next_issue`) and **Go → Previous Issue**
  (`nav.prev_issue`) move between diagnostics.
- **Tools → Language Server → Diagnostics…** (`lsp.diagnostics`) lists them all.
- **Tools → Language Server → Hover** (`lsp.hover`) shows the type and documentation
  under the cursor.

---

## Running, testing and debugging

### Run your tests and jump to a failure

1. Set the command once in `config.toml`, for example `test_command = "pytest -v"`
   (the default is `cargo test`).
2. Choose **Tools → Run Tests** (`tools.test`). The Test panel fills with each test's
   result.
3. **Tools → Next Failed Test** (`tools.test_next_failure`) jumps to the line that
   failed, and **Tools → Rerun Selected Test** (`tools.test_rerun`) runs just one again.

See [Test Runner](test-runner/index.md).

### Give your project's commands names

Write a `tasks.toml` at the workspace root:

```toml
[[task]]
name = "build"
command = "cargo build"

[[task]]
name = "serve docs"
command = "python3 -m http.server -d docs"
```

Then choose **Tools → Tasks…** (`tools.tasks`) and pick one. Output streams to the
bottom dock, and **Go → Next Error** (`go.next_error`) steps through the compiler
errors and failing tests found in it. The **Project**
menu runs the project's build tool directly, for example **Project → Test**
(`project.test`), also `C-c p c t` (`project.test`, Emacs). See [Tasks](tasks/index.md).

### Use a terminal without leaving Vix

1. Choose **Tools → Terminal → Show/Hide Terminal** (`tools.terminal`).
2. Type as in any terminal; full-screen programs work.
3. Press **Ctrl+]** to hide it again; it keeps running.
4. **Tools → Terminal → New Terminal** (`terminal.new`) opens another one.

**Ctrl+click** a `path:line` in the output to open it in the editor. See
[Integrated Terminal](terminal/index.md).

### Send code from the editor to a shell

Select the lines (or leave the cursor on one) and choose
**Tools → Terminal → Send Selection to Terminal** (`terminal.send_selection`). It
runs them in the active terminal, opening one if needed.

### Debug a program

1. Add your debug adapter to `config.toml` as a `[[debug_adapters]]` entry.
2. Put the cursor on a line and choose **Run → Toggle Breakpoint**
   (`run.toggle_breakpoint`).
3. Choose **Run → Start** (`run.start`).
4. Step with **Run → Step Over** (`run.step_over`), **Run → Step Into**
   (`run.step_into`) and **Run → Continue** (`run.continue`); **Run → Evaluate…**
   (`run.repl`) runs an expression in the paused program.

See [Debugger](debugger/index.md) and
[Tutorial 10: Debugging with DAP](tutorials/10-debugging-with-dap/index.md).

---

## Databases

### Open a SQLite database

1. Choose **DB → Connections…** (`db.connections`).
2. Press **a** to add a connection. Press **Space** on the engine row until it
   says `sqlite`, and type the file's path in the *File* field.
3. Press **Enter** to save, then **Enter** on the connection to connect.

Connections open read-only; **F8** turns on writes for the session. A
PostgreSQL or MySQL connection string pasted into the form fills it in. See
[DB](db/index.md#connections).

### Run a query

In the workbench's query editor, type the SQL and press **F5** (or
**Ctrl+Enter**) to run the statement at the cursor, or **F9** to run them all.
Results appear in the grid below. These keys work only inside the workbench;
from a `.sql` buffer, **DB → Run Buffer in Workbench** (`db.run_buffer`) sends it
there.

### Export results or a whole table

With results in the grid, choose **DB → Export Results…** (`db.export`), or press
**e** in the grid. **←**/**→** pick CSV, TSV, JSON, NDJSON, Markdown or SQL
`INSERT`s, **Tab** switches between a file and the clipboard, and **Enter**
exports what the grid shows (its filter and sort applied). To export whole
tables, press **e** in the schema tree instead. See
[DB](db/index.md#exporting-whole-tables).

### Compare two schemas

While connected, choose **DB → Schema Compare…** (`db.schema_compare`) and pick
another saved connection of the same engine (PostgreSQL or SQLite) as the
target. Vix lists every difference with a checkbox and writes the migration
that makes the target match: **y** copies it, **s** saves it as a `.sql` file and
**r** runs it on the target in one transaction. See [DB](db/index.md#schema-compare).

---

## HTTP requests

### Send a request from a text file

1. In any buffer (a `.http` file is easiest), write:

   ```http
   POST https://api.example.com/things
   Content-Type: application/json

   {"name": "widget"}
   ```

2. Choose **Tools → Send HTTP Request** (`tools.http_send`). The response opens in a
   new tab.
3. Separate several requests with a `###` line; the one under the cursor is
   sent.

**Tools → Copy HTTP Request as curl** (`tools.http_copy_curl`) copies it as a
`curl` command, and **Tools → HTTP Environment…** (`tools.http_environment`) switches
between sets of variables. See [HTTP / REST Client](http-client/index.md).

---

## Org mode

### Keep a task list

1. In a `.org` file, write headlines such as `* TODO Write the report`.
2. With the cursor on one, choose **Org → Cycle TODO** (`org.cycle_todo`) to step it
   through `TODO`, `DONE` and none. Under Emacs it is `C-c C-t` (`org.cycle_todo`, Emacs).
3. **Tab** on a headline folds its subtree.

See [Org](org/index.md) and [Tutorial 6: Org Mode & Roam](tutorials/06-org-mode-and-roam/index.md).

### Capture a task without losing your place

Choose **Org → Capture → Task…** (`org.capture.task`), type the task in the review
buffer and press **Enter** to file it. **Org → Capture → Choose Template…**
(`org.capture.select`) offers the other templates. See [Org](org/index.md#capture).

### See this week's agenda

Choose **Org → Agenda → Weekly/Daily Agenda** (`org.agenda`), or `C-c a` (`org.agenda`,
Emacs). It reads every `.org` file in the project unless you add files to
**Org → Agenda → File List for Agenda**.

### Make and align a table

1. Type the rows separated by `|`, or select comma- or tab-separated lines and
   choose **Org → Table → Create Table from Selection** (`org.table.create_from_region`).
2. **Tab** moves to the next field and realigns the table.
3. **Org → Table → Sum Column** (`org.table.sum_column`) adds up the column under the
   cursor.

### Link your notes together

- **Org → Roam → Find Node…** (`roam.node_find`) opens or creates a note by title.
- **Org → Roam → Insert Node Link…** (`roam.node_insert`) links to another note.
- **Org → Roam → Backlinks** (`roam.backlinks`) lists the notes that link here.
- **Org → Roam → Dailies → Today** (`roam.dailies_today`) opens today's journal.

See [Org-Roam](roam/index.md).

### Export Org to HTML or Markdown

Choose **Org → Export → HTML** (`org.export_html`) or **Org → Export → Markdown**
(`org.export_markdown`). The result opens in a new tab for you to save. See
[Org](org/index.md#export).

---

## Making Vix yours

### Switch keymap

Choose a keymap under **View → Keymap**, for example **View → Keymap → Vi**
(`view.keymap:vi`) or **View → Keymap → Emacs** (`view.keymap:emacs`). The choice is
saved. See [Keymaps](keymaps/index.md).

### Rebind a key

Add a binding to `keybindings.toml` next to `config.toml`:

```toml
[[binding]]
key_token = "C-S-k"
action_id = "edit.duplicate_line"
```

then choose **Tools → Reload Keybindings** (`keybindings.reload`). **Vix → Keybindings…**
(`keybindings.editor`) edits the same file without opening it. See
[Keybindings](keybindings/index.md#overrides).

### Pick or make a theme

- **View → Theme** lists the built-in and installed themes, previewing each as
  you move.
- **View → Edit Theme…** (`view.theme_edit`) adjusts the current theme's colors.
- A JSON file in the `themes` directory beside `config.toml` adds your own; see
  [Themes](themes/index.md#writing-your-own).

### Use different settings for one project or one language

Put the keys that differ in `.vix/settings.toml` at the project root, and
per-language values under `[languages.<id>]`:

```toml
tab_width = 2
format_on_save = true

[languages.python]
tab_width = 4
```

A `.editorconfig` file and Vim or Emacs modelines are read too. See
[Configuration](configuration/index.md#project-and-language-settings).

### Add your own command with a script

Save this as `scripts/upper.rhai` in Vix's config directory:

```rhai
register_command("upper", "Uppercase Selection", "on_upper");

fn on_upper() {
    set_selection_text(selection_text().to_upper());
}
```

Choose **Tools → Scripts → Reload** (`script.reload`), then find *Uppercase Selection*
under **Tools → Scripts → Run…** (`script.run`) or in the palette. See
[Scripting](scripting/index.md) and
[Tutorial 13: Scripting with Rhai](tutorials/13-scripting-with-rhai/index.md).

### Change the interface language

Choose a language under **View → Locale**, for example
**View → Locale → Español** (`view.locale:es`), or start once with
`vix --locale fr`. See [Locales](locales/index.md).

---

## Remote work and AI

### Edit files on another machine over SSH

- From a shell: `vix ssh://me@build-box/srv/app`.
- From inside Vix: **File → Open Remote…** (`file.open_remote`), then choose a recent
  host or *New connection…*.

The dialog cannot ask for a password, so load your key with `ssh-add` first or
start Vix from the shell. See [Remote editing](remote-editing/index.md).

### Work inside a container

Choose **OC → Open Workspace in Container…** (`oc.open_workspace`), or
**OC → Reopen in Dev Container** (`oc.devcontainer_reopen`) for a project with a
`.devcontainer` folder. See [OC](oc/index.md).

### Ask an AI about the code

Select the code (or nothing, for the whole file) and choose **AI → Explain**
(`ai.explain`). The answer opens in a new tab. **AI → Chat…** (`ai.chat`) opens a
conversation instead. AI is optional: `ai = "off"` in `config.toml` hides the
AI menu. See [AI panel](agent-panel/index.md).

---

## Still need help?

- [FAQ](faq.md)
- [Tutorials](tutorials/index.md)
- [Keybinding references](reference/keybindings-apple.md) and the
  [Action Reference](reference/actions.md)
- [Issues on GitHub](https://github.com/vixide/vix/issues)

---

Vix™ and Vix IDE™ are trademarks.

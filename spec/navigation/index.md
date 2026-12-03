# Navigation

**Status:** Shipped. The `path:line[:col]` jump works from both the Open prompt
and the command palette; Position History (`Alt+Left`/`Alt+Right`) navigates
back/forward through jump locations; and "Go to Definition" (`F12`) jumps to the
symbol under the cursor. When a language server handles the file, `F12` asks it
for the definition (semantic, precise). Otherwise it falls back to a fast,
offline heuristic (keyword-prefixed declarations like `fn name`, `class name`,
`def name`, `#define name`); those results are text matches, not semantic ones.


Go to Definition: Press `F12`, or use the command palette (Ctrl+P >) and search
for "Go to Definition", to jump to the definition of the symbol under the cursor.
A single match jumps directly; multiple matches open a chooser. The lookup scans
the workspace for declaration-style lines, so it works for any language without a
language server (but this fallback is heuristic, not semantically precise, and
its results are text matches: two modules defining the same name both appear).

Go to Symbol in File: Open the command palette and type `@` (or run the
"Go to Symbol in File" command) to list the current file's declarations —
functions, types, classes, traits, modules, `#define`s, and the like. Type to
fuzzy-filter, then Enter to jump. Like go-to-definition, it is a fast, offline,
language-agnostic heuristic over declaration-style lines (local `let`/`var`
bindings are excluded to keep the outline structural), not a semantic LSP.

Position History: Navigate back and forward through your edit locations using Alt+Left and Alt+Right. It keeps the newest 100 locations (`NAV_HISTORY_CAP`); a jump past that drops the oldest, as Vim's jumplist does (`:help jumplist`, at most 100 entries), so a long session does not grow it without bound (T830).

Recent Locations (jump list): Press Alt+J (or **Go → Recent Locations…**, or the command palette command "Recent Locations") to open a chooser listing the recorded position history, most-recent first with consecutive duplicates removed. Each row shows the file name, line, and directory; ↑/↓ select, Enter (or a click) jumps to the location, Esc cancels. Where Alt+Left/Right step linearly through the history one entry at a time, this lists them all so you can jump straight to any one.

Open File Jump: The Open File prompt and Quick Open (Ctrl+O) support path:line[:col] syntax to jump directly to a location after opening (e.g. tui/src/main.rs:42:10).

## Bookmarks

**Go → Bookmarks** holds a set of bookmarked lines, kept per workspace
(`tui/src/app/bookmarks.rs`):

- **Toggle Bookmark** (`bookmark.toggle`) adds a bookmark on the cursor's
  line, or removes the one there (with its mnemonic, if it has one). A buffer
  without a file has no line to bookmark, and nothing happens.
- **Next Bookmark** / **Previous Bookmark** (`bookmark.next`,
  `bookmark.prev`) step through them in path-then-line order, wrapping.
- **Bookmarks…** (`bookmark.list`) lists them in the location chooser;
  Enter or a click jumps, and typing a bookmark's mnemonic jumps to it.

### Mnemonics (T936)

As in IntelliJ, a bookmark can carry a mnemonic: a digit `0`–`9` or a letter
`A`–`Z` (a lower-case letter is taken as its upper case). A mnemonic names
one bookmark.

- **Toggle Bookmark with Mnemonic…** (`bookmark.toggle_mnemonic`) opens a
  one-key prompt whose preview lists the mnemonics in use and the line's own.
  Pressing a mnemonic gives it to the cursor line's bookmark, adding the
  bookmark when the line has none and replacing a mnemonic it already has.
  Pressing the mnemonic the line already has removes the bookmark. When
  another bookmark held that mnemonic, it keeps its line but loses the
  mnemonic, and the status line says where the mnemonic came from (IntelliJ
  does the same). Any other key is refused with a message; Esc closes the
  prompt.
- **Go to Bookmark…** (`bookmark.goto_mnemonic`) opens a one-key prompt and
  jumps to the bookmark with the mnemonic pressed, recording the jump in
  Position History; with no mnemonic in use it says so instead of opening.
- `bookmark.goto:<c>` and `bookmark.toggle:<c>` do the same for one
  mnemonic `c` without a prompt; the IntelliJ keymaps bind them (below).
- Every location list (**Bookmarks…**, Recent Locations, references) shows a
  line that carries a mnemonic bookmark as `[A] file:line`.
- Bookmarks and their mnemonics are saved with the session, beside it in
  `session.toml` (`crates/vix-session/spec`, "Bookmarks"), and read back at
  startup and when the workspace changes. A run that never read them back
  and made none leaves the saved ones alone.

The IntelliJ keymaps bind IntelliJ's own keys
([upstream table](../../crates/vix-keymap-model/spec/upstream/index.md)):
`intellij-windows` binds `F11` (Toggle Bookmark), `Ctrl+F11` (with
Mnemonic) and `Shift+F11` (Show Bookmarks); `intellij-macos` binds
`Option+F3` (with Mnemonic) and `Cmd+F3` (Show Bookmarks), and leaves `F3`
(Toggle Bookmark in IntelliJ) as Find Next, as in every Vix keymap. Both bind
`Ctrl+<digit>` to Go to Bookmark `<digit>` and `Ctrl+Shift+<digit>` to
Toggle Bookmark `<digit>`, except `7`: some terminals send `Ctrl+/`
(Comment) as `Ctrl+7`, so `Ctrl+7` stays Comment and bookmark 7 is
reached through **Go to Bookmark…**. A terminal without the kitty keyboard
protocol sends most `Ctrl+<digit>` keys as other keys (`Ctrl+2` as
`Ctrl+Space`, `Ctrl+3` as Esc, `Ctrl+8` as Backspace, `Ctrl+1`,
`Ctrl+9` and `Ctrl+0` as the bare digit), and macOS terminals deliver
`Cmd+<digit>` as `Ctrl+<digit>`, so there `Cmd+1` also goes to bookmark 1
rather than IntelliJ's Project window. Labelled tool windows and bookmark
descriptions are not built.

Tests: `tui/src/app/bookmarks/tests.rs::a_mnemonic_is_set_replaced_moved_and_toggled_off`,
`tui/src/app/bookmarks/tests.rs::go_to_bookmark_jumps_by_mnemonic_and_says_when_there_is_none`,
`tui/src/app/bookmarks/tests.rs::the_bookmark_list_jumps_on_a_mnemonic`,
`tui/src/app/bookmarks/tests.rs::bookmarks_and_mnemonics_survive_a_session_save_and_restart`,
`tui/src/app/bookmarks/tests.rs::the_intellij_keymaps_bind_the_bookmark_keys`,
and the `[A]` label check in `tui/src/ui/choosers.rs`; the plain toggle, Next, Previous and the list:
`editing::bookmarks_toggle_and_list`.

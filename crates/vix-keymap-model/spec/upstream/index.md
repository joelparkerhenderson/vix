# Keymaps: parity with IntelliJ upstream

The `intellij-macos` and `intellij-windows` keymaps (see
[Keymaps](../index.md)) promise IntelliJ's default keys. This table holds that
promise to IntelliJ's own keymap files, row by row (T904, widened by T926 and T936): the IntelliJ action id, its default key
upstream, the key Vix binds, and the Vix action. Every row that is not
`same` says why. The table covers the 60 most-used IntelliJ actions (navigation,
search, editing, refactoring, running and debugging) and, since T936, every
bookmark key (Toggle Bookmark with Mnemonic and the twenty numbered Go to and
Toggle Bookmark actions, checked at the same commit), each once per keymap;
the keys every editor keymap shares (undo, the clipboard, select all) are not
listed, since the editor handles them the same way in every keymap. When
IntelliJ gives an action several keys, the row names the main-keyboard one
(not the numeric keypad's).

**Upstream version checked:** JetBrains/intellij-community at commit
`dbf3592016dc` (2026-12-02), the Windows default keymap
[`$default.xml`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-resources/src/keymaps/%24default.xml)
and the macOS keymap
[`Mac OS X 10.5+.xml`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-resources/src/keymaps/Mac%20OS%20X%2010.5%2B.xml).
The macOS keymap names only what it changes; every other action keeps the
Windows key with `control` and `meta` swapped
([`MacOSDefaultKeymap.kt`](https://github.com/JetBrains/intellij-community/blob/dbf3592016dc2036b5be51ad04bc0461f4756f6b/platform/platform-impl/src/com/intellij/openapi/keymap/impl/MacOSDefaultKeymap.kt)),
and the Upstream key column shows the key after that swap. The files are
Apache-2.0; this page records which key runs which action, as facts, and
copies none of their text. The VS Code keymaps are checked the same way, in
the key rows of the [VS Code migration ledger](../../../../spec/vscode-migration/index.md).

## Statuses

| Status | Meaning |
|---|---|
| same | The upstream key runs the Vix action |
| different key | Vix binds the action to another key; the Reason says why |
| not bound | No key runs the action in this keymap; the Reason says what to use |

## How it is checked

`tui/tests/keymap_upstream.rs` reads this table. It turns the upstream key
into Vix's key notation (`meta` and `control` are both `C-`, since a
terminal folds `Cmd` into `Ctrl`; `alt` is `A-`, `shift` is `S-`), then
fails when the Vix key does not run the Vix action in that keymap (its own
table, then the keys every keymap shares), when a `same` row's upstream key
is not the Vix key, when another row's upstream key does run the action (the
row should say `same`), or when a row other than `same` has no reason. It
also fails when a binding in Vix's IntelliJ tables has no row here and is not
one of the test's listed aliases (`Ctrl+7` and `Ctrl+_`, which some
terminals send for `Ctrl+/`). It fails, too, when either IntelliJ keymap has
fewer than 60 actions here, when an action is listed for one keymap only or
twice for one, or when a Vix action id is not a command Vix has (T926). The
coverage figure at the end of each IntelliJ keymap's generated keybinding
reference is counted from this table. The upstream columns are not read from the
files at test time (they are not in this repository); refresh them from a
newer commit by hand and update the commit above.

## The table

| Keymap | IntelliJ action | Upstream key | Vix key | Vix action | Status | Reason |
|---|---|---|---|---|---|---|
| `intellij-windows` | `GotoAction` | `control shift A` | `C-S-a` | `tools.palette` | same |  |
| `intellij-macos` | `GotoAction` | `meta shift A` | `C-S-a` | `tools.palette` | same |  |
| `intellij-windows` | `GotoFile` | `control shift N` | `C-S-n` | `file.open` | same |  |
| `intellij-macos` | `GotoFile` | `meta shift O` | `C-S-o` | `file.open` | same |  |
| `intellij-windows` | `GotoClass` | `control N` | `C-n` | `nav.goto_symbol` | same |  |
| `intellij-macos` | `GotoClass` | `meta O` | `C-o` | `nav.goto_symbol` | same |  |
| `intellij-windows` | `GotoSymbol` | `control shift alt N` | `C-A-o` | `nav.goto_workspace_symbol` | different key | Vix uses the macOS key, `Ctrl+Alt+O`, in both IntelliJ keymaps. |
| `intellij-macos` | `GotoSymbol` | `meta alt O` | `C-A-o` | `nav.goto_workspace_symbol` | same |  |
| `intellij-windows` | `GotoLine` | `control G` | `C-g` | `nav.goto_line` | same |  |
| `intellij-macos` | `GotoLine` | `meta L` | `C-l` | `nav.goto_line` | same |  |
| `intellij-windows` | `GotoDeclaration` | `control B` | `C-b` | `nav.goto_definition` | same |  |
| `intellij-macos` | `GotoDeclaration` | `meta B` | `C-b` | `nav.goto_definition` | same |  |
| `intellij-windows` | `Find` | `control F` | `C-f` | `edit.find` | same |  |
| `intellij-macos` | `Find` | `meta F` | `C-f` | `edit.find` | same |  |
| `intellij-windows` | `Replace` | `control R` | `C-r` | `edit.replace` | same |  |
| `intellij-macos` | `Replace` | `meta R` | `C-r` | `edit.replace` | same |  |
| `intellij-windows` | `FindNext` | `F3` | `F3` | `edit.find_next` | same |  |
| `intellij-macos` | `FindNext` | `meta G` | `C-g` | `edit.find_next` | same |  |
| `intellij-windows` | `FindPrevious` | `shift F3` | `S-F3` | `edit.find_prev` | same |  |
| `intellij-macos` | `FindPrevious` | `meta shift G` | `C-S-g` | `edit.find_prev` | same |  |
| `intellij-windows` | `FindInPath` | `control shift F` | `C-S-f` | `search.workspace` | same |  |
| `intellij-macos` | `FindInPath` | `meta shift F` | `C-S-f` | `search.workspace` | same |  |
| `intellij-windows` | `ReplaceInPath` | `control shift R` | `C-S-r` | `search.workspace_replace` | same |  |
| `intellij-macos` | `ReplaceInPath` | `meta shift R` | `C-S-r` | `search.workspace_replace` | same |  |
| `intellij-windows` | `EditorDuplicate` | `control D` | `C-d` | `edit.duplicate_line` | same |  |
| `intellij-macos` | `EditorDuplicate` | `meta D` | `C-d` | `edit.duplicate_line` | same |  |
| `intellij-windows` | `CommentByLineComment` | `control SLASH` | `C-/` | `edit.toggle_comment` | same |  |
| `intellij-macos` | `CommentByLineComment` | `meta SLASH` | `C-/` | `edit.toggle_comment` | same |  |
| `intellij-windows` | `ReformatCode` | `control alt L` | `C-A-l` | `lsp.format` | same |  |
| `intellij-macos` | `ReformatCode` | `meta alt L` | `C-A-l` | `lsp.format` | same |  |
| `intellij-windows` | `ShowSettings` | `control alt S` | — | `vix.settings` | not bound | Not bound in the Windows table; **Settings…** is a menu item and a palette command. |
| `intellij-macos` | `ShowSettings` | `meta COMMA` | `C-,` | `vix.settings` | same |  |
| `intellij-windows` | `SaveAll` | `control S` | — | `file.save_all` | not bound | `Ctrl+S` saves the active file (`file.save`), as in every Vix keymap; Save All is a File menu item. |
| `intellij-macos` | `SaveAll` | `meta S` | — | `file.save_all` | not bound | `Ctrl+S` saves the active file (`file.save`), as in every Vix keymap; Save All is a File menu item. |
| `intellij-windows` | `SaveAs` | `control shift S` | `C-S-s` | `file.save_as` | same |  |
| `intellij-macos` | `SaveAs` | `meta shift S` | `C-S-s` | `file.save_as` | same |  |
| `intellij-windows` | `CloseContent` | `control F4` | `C-w` | `file.close` | different key | Vix closes the tab with `Ctrl+W` on Windows too, so IntelliJ's Windows `Ctrl+W` (Extend Selection) is not bound. |
| `intellij-macos` | `CloseContent` | `meta W` | `C-w` | `file.close` | same |  |
| `intellij-windows` | `Debug` | `shift F9` | `S-F9` | `run.start_or_continue` | same |  |
| `intellij-macos` | `Debug` | `control D` | `S-F9` | `run.start_or_continue` | different key | In a terminal `Ctrl+D` (Debug on macOS) and `Cmd+D` (Duplicate Line) arrive as one key; Vix keeps Duplicate Line there and debugs with the Windows key, `Shift+F9`. |
| `intellij-windows` | `Resume` | `F9` | `F9` | `run.continue` | same |  |
| `intellij-macos` | `Resume` | `F9` | `F9` | `run.continue` | same |  |
| `intellij-windows` | `Stop` | `control F2` | `C-F2` | `run.stop` | same |  |
| `intellij-macos` | `Stop` | `meta F2` | `C-F2` | `run.stop` | same |  |
| `intellij-windows` | `EditorDeleteLine` | `control Y` | `C-y` | `delete_line` | same |  |
| `intellij-macos` | `EditorDeleteLine` | `meta BACK_SPACE` | — | `delete_line` | not bound | Not bound in the macOS table. |
| `intellij-windows` | `NewElement` | `alt INSERT` | — | `file.new` | not bound | Windows: `Ctrl+N` is Go to Class (GotoClass), and `Alt+Insert` is not bound. On macOS Vix's New makes a file; IntelliJ's asks what to make. |
| `intellij-macos` | `NewElement` | `meta N` | `C-n` | `file.new` | same |  |
| `intellij-windows` | `CodeCompletion` | `control SPACE` | `C-Space` | `lsp.complete` | same |  |
| `intellij-macos` | `CodeCompletion` | `control SPACE` | `C-Space` | `lsp.complete` | same |  |
| `intellij-windows` | `RenameElement` | `shift F6` | `F2` | `lsp.rename` | different key | Vix renames with `F2` in every keymap. |
| `intellij-macos` | `RenameElement` | `shift F6` | `F2` | `lsp.rename` | different key | Vix renames with `F2` in every keymap. |
| `intellij-windows` | `Back` | `control alt LEFT` | `A-Left` | `nav.back` | different key | Vix goes back with `Alt+Left` in every keymap. |
| `intellij-macos` | `Back` | `meta OPEN_BRACKET` | `A-Left` | `nav.back` | different key | Vix goes back with `Alt+Left` in every keymap. |
| `intellij-windows` | `Forward` | `control alt RIGHT` | `A-Right` | `nav.forward` | different key | Vix goes forward with `Alt+Right` in every keymap. |
| `intellij-macos` | `Forward` | `meta CLOSE_BRACKET` | `A-Right` | `nav.forward` | different key | Vix goes forward with `Alt+Right` in every keymap. |
| `intellij-windows` | `ShowIntentionActions` | `alt ENTER` | — | `lsp.code_action` | not bound | Not bound; **Code Action…** is a menu item and a palette command. |
| `intellij-macos` | `ShowIntentionActions` | `alt ENTER` | — | `lsp.code_action` | not bound | Not bound; **Code Action…** is a menu item and a palette command. |
| `intellij-windows` | `FindUsages` | `alt F7` | — | `lsp.references` | not bound | Not bound; **Go to References** is a menu item and a palette command. |
| `intellij-macos` | `FindUsages` | `alt F7` | — | `lsp.references` | not bound | Not bound; **Go to References** is a menu item and a palette command. |
| `intellij-windows` | `ToggleLineBreakpoint` | `control F8` | — | `run.toggle_breakpoint` | not bound | Not bound; **Toggle Breakpoint** is a Run menu item. |
| `intellij-macos` | `ToggleLineBreakpoint` | `meta F8` | — | `run.toggle_breakpoint` | not bound | Not bound; **Toggle Breakpoint** is a Run menu item. |
| `intellij-windows` | `StepOver` | `F8` | — | `run.step_over` | not bound | Not bound; a Run menu item. |
| `intellij-macos` | `StepOver` | `F8` | — | `run.step_over` | not bound | Not bound; a Run menu item. |
| `intellij-windows` | `StepInto` | `F7` | — | `run.step_into` | not bound | Not bound; a Run menu item. |
| `intellij-macos` | `StepInto` | `F7` | — | `run.step_into` | not bound | Not bound; a Run menu item. |
| `intellij-windows` | `StepOut` | `shift F8` | — | `run.step_out` | not bound | Not bound; a Run menu item. |
| `intellij-macos` | `StepOut` | `shift F8` | — | `run.step_out` | not bound | Not bound; a Run menu item. |
| `intellij-windows` | `RecentFiles` | `control E` | — | `file.open_recent` | not bound | Not bound; **Open Recent…** is a File menu item. |
| `intellij-macos` | `RecentFiles` | `meta E` | — | `file.open_recent` | not bound | Not bound; **Open Recent…** is a File menu item. |
| `intellij-windows` | `ActivateTerminalToolWindow` | `alt F12` | — | `tools.terminal` | not bound | Not bound in the IntelliJ keymaps. |
| `intellij-macos` | `ActivateTerminalToolWindow` | `alt F12` | — | `tools.terminal` | not bound | Not bound in the IntelliJ keymaps. |
| `intellij-windows` | `Run` | `shift F10` | — | `run.start` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `Run` | `control R` | — | `run.start` | not bound | In a terminal `Ctrl+R` (Run on macOS) and `Cmd+R` (Replace) arrive as one key, and Vix keeps Replace there; run it from the command palette. |
| `intellij-windows` | `GotoImplementation` | `control alt B` | — | `nav.goto_implementation` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `GotoImplementation` | `meta alt B` | — | `nav.goto_implementation` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `GotoTypeDeclaration` | `control shift B` | — | `nav.goto_type_definition` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `GotoTypeDeclaration` | `meta shift B` | — | `nav.goto_type_definition` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `QuickJavaDoc` | `control Q` | — | `lsp.hover` | not bound | Many terminals keep `Ctrl+Q` for flow control (XON); run Hover from the command palette. |
| `intellij-macos` | `QuickJavaDoc` | `F1` | — | `lsp.hover` | not bound | `F1` opens Keyboard Shortcuts in every Vix keymap; run Hover from the command palette. |
| `intellij-windows` | `ParameterInfo` | `control P` | — | `lsp.signature_help` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `ParameterInfo` | `meta P` | — | `lsp.signature_help` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `EditorSelectWord` | `control W` | — | `edit.expand_selection` | not bound | `Ctrl+W` closes the tab in every Vix keymap (the CloseContent row); run Expand Selection from the command palette. |
| `intellij-macos` | `EditorSelectWord` | `alt UP` | — | `edit.expand_selection` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `EditorUnSelectWord` | `control shift W` | — | `edit.shrink_selection` | not bound | `Ctrl+Shift+W` closes every tab in Vix; run Shrink Selection from the command palette. |
| `intellij-macos` | `EditorUnSelectWord` | `alt DOWN` | — | `edit.shrink_selection` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `MoveLineUp` | `alt shift UP` | — | `edit.move_line_up` | not bound | Not bound in the IntelliJ keymaps; an Edit menu item. |
| `intellij-macos` | `MoveLineUp` | `alt shift UP` | — | `edit.move_line_up` | not bound | Not bound in the IntelliJ keymaps; an Edit menu item. |
| `intellij-windows` | `MoveLineDown` | `alt shift DOWN` | — | `edit.move_line_down` | not bound | Not bound in the IntelliJ keymaps; an Edit menu item. |
| `intellij-macos` | `MoveLineDown` | `alt shift DOWN` | — | `edit.move_line_down` | not bound | Not bound in the IntelliJ keymaps; an Edit menu item. |
| `intellij-windows` | `OptimizeImports` | `control alt O` | — | `lsp.organize_imports` | not bound | `Ctrl+Alt+O` is Go to Symbol in Workspace in Vix (the GotoSymbol row); run Organize Imports from the command palette. |
| `intellij-macos` | `OptimizeImports` | `control alt O` | — | `lsp.organize_imports` | not bound | `Ctrl+Alt+O` is Go to Symbol in Workspace in Vix (the GotoSymbol row); run Organize Imports from the command palette. |
| `intellij-windows` | `GotoNextError` | `F2` | — | `go.next_error` | not bound | `F2` renames in every Vix keymap (the RenameElement row); run Next Error from the command palette. |
| `intellij-macos` | `GotoNextError` | `F2` | — | `go.next_error` | not bound | `F2` renames in every Vix keymap (the RenameElement row); run Next Error from the command palette. |
| `intellij-windows` | `GotoPreviousError` | `shift F2` | — | `go.prev_error` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `GotoPreviousError` | `shift F2` | — | `go.prev_error` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `FileStructurePopup` | `control F12` | — | `lsp.document_symbols` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `FileStructurePopup` | `meta F12` | — | `lsp.document_symbols` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `CallHierarchy` | `control alt H` | — | `lsp.call_hierarchy` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `CallHierarchy` | `control alt H` | — | `lsp.call_hierarchy` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `ShowUsages` | `control alt F7` | — | `lsp.references` | not bound | Not bound; **Go to References** is a menu item and a palette command. |
| `intellij-macos` | `ShowUsages` | `meta alt F7` | — | `lsp.references` | not bound | Not bound; **Go to References** is a menu item and a palette command. |
| `intellij-windows` | `NextTab` | `alt RIGHT` | `C-Tab` | `tab.next` | different key | `Alt+Right` goes forward in every Vix keymap (the Forward row); Vix moves to the next tab with `Ctrl+Tab`. |
| `intellij-macos` | `NextTab` | `meta shift CLOSE_BRACKET` | `C-Tab` | `tab.next` | different key | Vix moves to the next tab with `Ctrl+Tab` in every keymap; many terminals cannot send `Cmd+Shift+]`. |
| `intellij-windows` | `PreviousTab` | `alt LEFT` | `C-BackTab` | `tab.prev` | different key | `Alt+Left` goes back in every Vix keymap (the Back row); Vix moves to the previous tab with `Ctrl+Shift+Tab`. |
| `intellij-macos` | `PreviousTab` | `meta shift OPEN_BRACKET` | `C-BackTab` | `tab.prev` | different key | Vix moves to the previous tab with `Ctrl+Shift+Tab` in every keymap; many terminals cannot send `Cmd+Shift+[`. |
| `intellij-windows` | `EditorJoinLines` | `control shift J` | — | `edit.join_lines` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `EditorJoinLines` | `control shift J` | — | `edit.join_lines` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-windows` | `CollapseRegion` | `control MINUS` | — | `editor.fold` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. Many terminals cannot send `Ctrl+-`. |
| `intellij-macos` | `CollapseRegion` | `meta MINUS` | — | `editor.fold` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. Many terminals cannot send `Ctrl+-`. |
| `intellij-windows` | `ExpandRegion` | `control EQUALS` | — | `editor.unfold` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. Many terminals cannot send `Ctrl+=`. |
| `intellij-macos` | `ExpandRegion` | `meta EQUALS` | — | `editor.unfold` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. Many terminals cannot send `Ctrl+=`. |
| `intellij-windows` | `SelectAllOccurrences` | `control alt shift J` | — | `edit.select_all_occurrences` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `SelectAllOccurrences` | `meta control G` | — | `edit.select_all_occurrences` | not bound | `Cmd+Ctrl+G` reaches a terminal as `Ctrl+G`, which is Find Next in Vix (the FindNext row); run it from the command palette. |
| `intellij-windows` | `ActivateProjectToolWindow` | `alt 1` | — | `view.toggle_explorer_focus` | not bound | Not bound in the IntelliJ keymaps; run it from the command palette. |
| `intellij-macos` | `ActivateProjectToolWindow` | `meta 1` | — | `view.toggle_explorer_focus` | not bound | Many terminals cannot send `Cmd+1` or `Ctrl+1`; run it from the command palette. |
| `intellij-windows` | `ToggleBookmark` | `F11` | `F11` | `bookmark.toggle` | same |  |
| `intellij-macos` | `ToggleBookmark` | `F3` | — | `bookmark.toggle` | not bound | `F3` is Find Next in every Vix keymap; run Toggle Bookmark from the command palette or with `Ctrl+Shift+<digit>`. |
| `intellij-windows` | `ShowBookmarks` | `shift F11` | `S-F11` | `bookmark.list` | same |  |
| `intellij-macos` | `ShowBookmarks` | `meta F3` | `C-F3` | `bookmark.list` | same |  |
| `intellij-windows` | `ToggleBookmarkWithMnemonic` | `control F11` | `C-F11` | `bookmark.toggle_mnemonic` | same |  |
| `intellij-macos` | `ToggleBookmarkWithMnemonic` | `alt F3` | `A-F3` | `bookmark.toggle_mnemonic` | same |  |
| `intellij-windows` | `GotoBookmark0` | `control 0` | `C-0` | `bookmark.goto:0` | same |  |
| `intellij-macos` | `GotoBookmark0` | `control 0` | `C-0` | `bookmark.goto:0` | same |  |
| `intellij-windows` | `GotoBookmark1` | `control 1` | `C-1` | `bookmark.goto:1` | same |  |
| `intellij-macos` | `GotoBookmark1` | `control 1` | `C-1` | `bookmark.goto:1` | same |  |
| `intellij-windows` | `GotoBookmark2` | `control 2` | `C-2` | `bookmark.goto:2` | same |  |
| `intellij-macos` | `GotoBookmark2` | `control 2` | `C-2` | `bookmark.goto:2` | same |  |
| `intellij-windows` | `GotoBookmark3` | `control 3` | `C-3` | `bookmark.goto:3` | same |  |
| `intellij-macos` | `GotoBookmark3` | `control 3` | `C-3` | `bookmark.goto:3` | same |  |
| `intellij-windows` | `GotoBookmark4` | `control 4` | `C-4` | `bookmark.goto:4` | same |  |
| `intellij-macos` | `GotoBookmark4` | `control 4` | `C-4` | `bookmark.goto:4` | same |  |
| `intellij-windows` | `GotoBookmark5` | `control 5` | `C-5` | `bookmark.goto:5` | same |  |
| `intellij-macos` | `GotoBookmark5` | `control 5` | `C-5` | `bookmark.goto:5` | same |  |
| `intellij-windows` | `GotoBookmark6` | `control 6` | `C-6` | `bookmark.goto:6` | same |  |
| `intellij-macos` | `GotoBookmark6` | `control 6` | `C-6` | `bookmark.goto:6` | same |  |
| `intellij-windows` | `GotoBookmark7` | `control 7` | — | `bookmark.goto_mnemonic` | not bound | Some terminals send `Ctrl+/` as `Ctrl+7`, so `Ctrl+7` is Comment in Vix; go to bookmark 7 with **Go to Bookmark…** and `7`. |
| `intellij-macos` | `GotoBookmark7` | `control 7` | — | `bookmark.goto_mnemonic` | not bound | Some terminals send `Ctrl+/` as `Ctrl+7`, so `Ctrl+7` is Comment in Vix; go to bookmark 7 with **Go to Bookmark…** and `7`. |
| `intellij-windows` | `GotoBookmark8` | `control 8` | `C-8` | `bookmark.goto:8` | same |  |
| `intellij-macos` | `GotoBookmark8` | `control 8` | `C-8` | `bookmark.goto:8` | same |  |
| `intellij-windows` | `GotoBookmark9` | `control 9` | `C-9` | `bookmark.goto:9` | same |  |
| `intellij-macos` | `GotoBookmark9` | `control 9` | `C-9` | `bookmark.goto:9` | same |  |
| `intellij-windows` | `ToggleBookmark0` | `control shift 0` | `C-S-0` | `bookmark.toggle:0` | same |  |
| `intellij-macos` | `ToggleBookmark0` | `control shift 0` | `C-S-0` | `bookmark.toggle:0` | same |  |
| `intellij-windows` | `ToggleBookmark1` | `control shift 1` | `C-S-1` | `bookmark.toggle:1` | same |  |
| `intellij-macos` | `ToggleBookmark1` | `control shift 1` | `C-S-1` | `bookmark.toggle:1` | same |  |
| `intellij-windows` | `ToggleBookmark2` | `control shift 2` | `C-S-2` | `bookmark.toggle:2` | same |  |
| `intellij-macos` | `ToggleBookmark2` | `control shift 2` | `C-S-2` | `bookmark.toggle:2` | same |  |
| `intellij-windows` | `ToggleBookmark3` | `control shift 3` | `C-S-3` | `bookmark.toggle:3` | same |  |
| `intellij-macos` | `ToggleBookmark3` | `control shift 3` | `C-S-3` | `bookmark.toggle:3` | same |  |
| `intellij-windows` | `ToggleBookmark4` | `control shift 4` | `C-S-4` | `bookmark.toggle:4` | same |  |
| `intellij-macos` | `ToggleBookmark4` | `control shift 4` | `C-S-4` | `bookmark.toggle:4` | same |  |
| `intellij-windows` | `ToggleBookmark5` | `control shift 5` | `C-S-5` | `bookmark.toggle:5` | same |  |
| `intellij-macos` | `ToggleBookmark5` | `control shift 5` | `C-S-5` | `bookmark.toggle:5` | same |  |
| `intellij-windows` | `ToggleBookmark6` | `control shift 6` | `C-S-6` | `bookmark.toggle:6` | same |  |
| `intellij-macos` | `ToggleBookmark6` | `control shift 6` | `C-S-6` | `bookmark.toggle:6` | same |  |
| `intellij-windows` | `ToggleBookmark7` | `control shift 7` | — | `bookmark.toggle_mnemonic` | not bound | Kept free beside `Ctrl+7`, which is Comment in Vix (some terminals send `Ctrl+/` as `Ctrl+7`); toggle bookmark 7 with **Toggle Bookmark with Mnemonic…** and `7`. |
| `intellij-macos` | `ToggleBookmark7` | `control shift 7` | — | `bookmark.toggle_mnemonic` | not bound | Kept free beside `Ctrl+7`, which is Comment in Vix (some terminals send `Ctrl+/` as `Ctrl+7`); toggle bookmark 7 with **Toggle Bookmark with Mnemonic…** and `7`. |
| `intellij-windows` | `ToggleBookmark8` | `control shift 8` | `C-S-8` | `bookmark.toggle:8` | same |  |
| `intellij-macos` | `ToggleBookmark8` | `control shift 8` | `C-S-8` | `bookmark.toggle:8` | same |  |
| `intellij-windows` | `ToggleBookmark9` | `control shift 9` | `C-S-9` | `bookmark.toggle:9` | same |  |
| `intellij-macos` | `ToggleBookmark9` | `control shift 9` | `C-S-9` | `bookmark.toggle:9` | same |  |

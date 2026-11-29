# Menus

The top menu bar groups every command into dropdown menus. From left to right
the menus are
**Vix™ · File · Edit · View · Go · Run · AI · DB · JJ · Git · IM · Org ·
Project · OC · Tools · Help**.

## Navigating the menus

- Open the bar with **F10**, or jump straight to a menu with its Alt mnemonic:
  File **Alt+F**, Edit **Alt+E**, View **Alt+I**, Go **Alt+N**, Run **Alt+R**,
  AI **Alt+A**, DB **Alt+D**, Git **Alt+G**, Org **Alt+O**, Tools **Alt+T**,
  Help **Alt+H**. **JJ** and **Project** have no Alt mnemonic of their own —
  `Alt+J` is already the recent-locations jump and `Alt+P` is already
  find-selection-backward, so reach these two via **F10** plus the arrow keys,
  or a mouse click. **IM** and **OC** have none either (`Alt+I` is View,
  `Alt+O` is Org).
- **Arrows** navigate, **Enter** runs the highlighted item, **Esc** closes.
- A mouse click on a menu name opens it; a click on a dropdown item runs it.
- While a menu is open, moving the pointer follows the selection: hovering a
  dropdown row highlights it, and hovering another top-level name switches
  menus.
- Dropdowns may contain **separators** — non-selectable divider lines that
  group related items. Arrow navigation, hover, and clicks all skip them.
- An item marked `▸` opens a **submenu** (one level deep). **Right** or a click
  opens it; **Left** or **Esc** backs out to the parent. A submenu opens with
  nothing highlighted — arrow, hover, or type to pick. Long submenus scroll, and
  hovering a Theme item previews it live.
- **Type-ahead:** with a menu open, typing a letter jumps to the next item
  whose label starts with it, cycling. For example, in File, `S` selects Save
  and `S` again selects Save As. This works inside an open submenu too.

## Vix menu

- **About Vix** — modal dialog showing `Vix <version>` and an **Ok** button.
- **Website** — modal dialog with a selectable/copyable text field
  `https://github.com/vixide/vix` and an **Ok** button.
- **Email** — modal dialog with a selectable/copyable text field
  `joel@joelparkerhenderson.com` and an **Ok** button.
- **Quit** (`Ctrl+Q`) — quit Vix.

## File menu

| Item              | Shortcut       | Action                                  |
| ----------------- | -------------- | --------------------------------------- |
| New               | `Ctrl+N`       | Create a new buffer                     |
| Open…             | `Ctrl+O`       | Open an existing file                   |
| Open Recent…      | `Ctrl+Shift+O` | Reopen a recently opened file (chooser) |
| Open in Large File Viewer… |  | View a huge file read-only without loading it ([Large File Viewer](../large-file-viewer/index.md)) |
| Save              | `Ctrl+S`       | Save the file                           |
| Save As…          | `Ctrl+Shift+S` | Save under a different name (asks before overwriting) |
| Save All          |                | Save every tab with unsaved edits       |
| Rename…           |                | Rename the active file on disk          |
| Edit Directory…   |                | Edit a directory as text: rename, create and delete entries, then save |
| Close             | `Ctrl+W`       | Close the active buffer                 |
| Close All Tabs    |                | Close every buffer (leaves one empty)   |
| Reopen Closed Tab | `Ctrl+Shift+T` | Reopen the most recently closed file    |

## Edit menu

| Item        | Shortcut       | Action                                  |
| ----------- | -------------- | --------------------------------------- |
| Undo        | `Ctrl+Z`       | Undo                                    |
| Redo        | `Ctrl+Shift+Z` | Redo                                    |
| Cut         | `Ctrl+X`       | Cut to clipboard                        |
| Copy        | `Ctrl+C`       | Copy to clipboard                       |
| Paste       | `Ctrl+V`       | Paste from clipboard                    |
| Select ▸    |                | Submenu of selection commands (below)   |
| Move ▸      |                | Submenu of line-move commands (below)   |
| Go ▸        |                | Submenu of cursor-jump commands (below) |
| Find ▸      |                | Submenu of find-related items (below)   |
| Mode ▸      |                | Submenu of type-specific edit surfaces (Table/Outline/JSON/YAML/Bytes/SQL) |
| Comment     | `Ctrl+/`       | Comment/uncomment the line or selection |
| Macro ▸     |                | Submenu: Record / Play / Save… / Play Saved… |

(The **Case** submenu of case transforms now lives under **Tools → Convert**.)

The **Select** submenu:

| Item        | Shortcut       | Action                                  |
| ----------- | -------------- | --------------------------------------- |
| Select All  | `Ctrl+A`       | Select the whole buffer                 |
| Select More | `Ctrl+Shift+→` | Extend the selection right by a word    |
| Select Less | `Ctrl+Shift+←` | Retract the selection left by a word    |

The **Move** submenu:

| Item      | Shortcut | Action                   |
| --------- | -------- | ------------------------ |
| Move Up   | `Alt+↑`  | Move the current line up |
| Move Down | `Alt+↓`  | Move the current line down |

The **Go** submenu:

| Item            | Action                                       |
| --------------- | -------------------------------------------- |
| Line Number     | Jump to a line number                        |
| Line Start      | Move to the start of the current line        |
| Line End        | Move to the end of the current line          |
| Paragraph Start | Move to the start of the paragraph           |
| Paragraph End   | Move to the end of the paragraph             |
| Section Start   | Move to the start of the section             |
| Section End     | Move to the end of the section               |
| File Start      | Move the cursor to the start of the file     |
| File End        | Move the cursor to the end of the file       |

The **Find** submenu:

| Item               | Shortcut       | Action                                       |
| ------------------ | -------------- | -------------------------------------------- |
| Find…              | `Ctrl+F`       | Find in the current file                     |
| Find Next          | `Ctrl+G`       | Repeat the last search forward               |
| Find Previous      | `Ctrl+Shift+G` | Repeat the last search backward              |
| Find Selection     | `Alt+N`        | Jump to the next occurrence of the selection |
| Find In Workspace… |                | List workspace-wide hits in the bottom dock    |

Replace is part of the Find panel itself — press `Ctrl+R`, or `Tab` to the
Replace field in the find box, to reveal it.

The **Case** submenu (under **Tools → Convert**) applies a case transform to the
current selection: Upper, Lower, Title, Kebab, Snake, Camel, and Pascal.

## View menu

| Item     | Action                       |
| -------- | ---------------------------- |
| Keymap ▸ | Submenu of keyboard navigation styles (Apple/VSCode/Emacs/Vim) |
| Theme ▸  | Submenu of available themes (bundled + user JSON); pick one to apply |
| Locale ▸ | Submenu of UI languages; pick one to apply |
| Time Zone ▸ | Submenu of IANA zones (sorted by UTC offset, then name); pick one |
| Split ▸  | Split the editor: Vertical / Horizontal / Other Pane (F6) / Unsplit |
| Layout ▸ | Submenu of dock/status toggles |
| Editor ▸ | Submenu of editor display toggles |

The **Layout** submenu toggles **Left Dock** (the file explorer, `Ctrl+B`),
**Right Dock** (the message drawer), **Bottom Dock** (logs/output/data), and
**Bottom Status** (the status bar).

The **Editor** submenu toggles **Line Numbers**, **Whitespace** (visible space,
tab, newline, return), **Scroll Bar**, **Soft Wrap** (wrap long lines vs.
scroll horizontally), and **Spellcheck** (underline misspellings in comments
and strings).

## Go menu

Workspace and symbol navigation (distinct from **Edit → Go**'s in-file jumps):
**Symbol…** (`@` palette), **Declaration / Implementations / References** (LSP),
**Next / Previous Issue** (diagnostics), **Next / Previous Error** (problems in
the last task's output; see [Tasks](../tasks/index.md#problems-in-task-output)),
**Next / Previous Change** (git hunks),
**Recent Locations** (position history), **Jump** (leap-style), **Matching Tag**,
and **Go to Percent / Byte**.

## Run menu

The debugger (Debug Adapter Protocol; see [`../../crates/vix-dap/spec/index.md`](../../crates/vix-dap/spec/index.md)):
**Start / Stop**, **Toggle Breakpoint**, **Continue / Step Over / Step Into /
Step Out / Pause**, **Add Watch…**, **Evaluate…** (REPL), and **Toggle Debug
Panel**.

## Tools menu

| Item                | Action                                       |
| ------------------- | -------------------------------------------- |
| Command Palette     | Open the palette (`Ctrl+P`)                  |
| Workspace Dashboard…  | Live folder/disk/file/commit metrics         |
| System Information… | Host OS/CPU/memory/disk snapshot             |
| *— separator —*     |                                              |
| Run Command…        | Run a shell command into the bottom dock     |
| Cancel Command      | Kill the running command                     |
| *— separator —*     |                                              |
| Calendar…           | Toggle the calendar box                      |
| Clock…              | Toggle the clock box (local/UTC/ISO week/active zone) |
| Nerd Font Characters… | Open the glyph picker                      |
| ASCII Characters…   | Open the ASCII reference table               |
| X11 Colors…         | Pick an X11 color; inserts its hex           |
| HTML Characters…    | Pick an HTML character; click a cell to insert it |
| Language Server ▸   | LSP actions: Go to Definition, Hover, Completion |

## AI menu

AI is optional: with `ai = "off"` in `config.toml` this menu is hidden and
every AI request is refused (see [configuration](../configuration/index.md)).

Each item runs a configurable assistant on the selection, or the whole file
when nothing is selected: a CLI by default (`ai_command`, default `claude -p
{prompt}` — point it at Claude, Codex, Mistral, a local `ollama` model, or
any other CLI), or a provider's HTTP API called directly when `ai_provider`
is set to `"anthropic"`/`"openai"`/`"ollama"` (see
[`../../crates/vix-ai-core/spec/index.md`](../../crates/vix-ai-core/spec/index.md)).
Summarize, Explain, and Define open the result in a new tab; Annotate and
Improve run in the background and **replace** the text with the result
(undoable, and reviewable as a diff first when `ai_diff_review` is on, the
default).

| Item                          | Action                                                                 |
| ------------------------------ | --------------------------------------------------------------------- |
| Summarize                      | Summarize the selection (or the whole file); to a new tab |
| Explain                        | Explain the selection (or the whole file); to a new tab |
| Define                         | Define the selection (or the word at/after the cursor); to a new tab |
| Annotate                       | Annotate the selection (or the whole file); replaces it |
| Improve                        | Improve the selection (or the whole file); replaces it |
| Edit Selection with Instruction… | Prompts for a free-text instruction, applies it to the selection; always opens as a reviewable diff (T125) |
| Generate Doc Comment           | Writes a doc comment for the symbol under the cursor, inserted just above it (T125) |

The Git panel has one more: pressing `g` there generates a commit message
from the staged diff and opens the commit prompt pre-filled with it — it
only fills the message box, it never commits on its own (T125).

## DB menu

The database workbench (see [`../../crates/vix-db/spec/index.md`](../../crates/vix-db/spec/index.md)):
**Connections…** / **Query Editor**, **Execute at Cursor** / **Execute All**
(`F5`/`F9`), **Run Buffer in Workbench**, **Explain** / **Explain Analyze**
(`F6`/`F7`), **Format Query** (`Alt+Shift+F`), **History…** /
**Saved Queries…** / **Save Query…** (`Ctrl+R`/`Ctrl+B`/`Ctrl+S`),
**Export Results…**, **Begin Transaction** / **Commit** / **Rollback**,
**Refresh Schema**, **Schema Compare…** (`db.schema_compare`, `Ctrl+D`), and
**Disconnect**. The overlay itself adds read-only-by-
default access, async/streamed execution, an AI SQL assistant, a query log, an
ER diagram, CSV import, and more.

## JJ menu

Jujutsu (`jj`) — a Git-compatible VCS. Mirrors the Git menu's purpose using
`jj` commands; output streams into the bottom dock.

| Item          | Action                                                  |
| ------------- | -------------------------------------------------------- |
| Init          | `jj git init` (or plain `jj init`)                       |
| Clone…        | Prompt for a URL and `jj git clone` it                    |
| Bookmark ▸    | Submenu: Create… / Set… / Delete… / List (jj's named pointers, akin to git branches) |
| Status        | `jj status`                                               |
| Diff          | `jj diff`                                                 |
| Show          | `jj show`                                                 |
| Log ▸         | Submenu: Log / Log All / Op Log                           |
| New           | `jj new` (start a new, empty change)                      |
| Describe      | `jj describe` (edit the current change's description)     |
| Commit        | `jj commit`                                                |
| Edit          | `jj edit` (switch the working-copy commit)                 |
| Squash        | `jj squash` (fold the current change into its parent)      |
| Abandon       | `jj abandon`                                               |
| Restore       | `jj restore`                                               |
| Rebase        | `jj rebase`                                                |
| Undo          | `jj undo` (undo the last `jj` operation)                    |
| Git ▸         | Submenu: Push / Fetch (`jj git push` / `jj git fetch`)      |

## Git menu

| Item           | Action                                                   |
| -------------- | -------------------------------------------------------- |
| Status         | `git status` (streamed to the bottom dock)               |
| Changes…       | Open the git changes panel: stage/unstage and commit     |
| Log ▸          | Submenu: Summary / Since 1 day/week/month ago / All (`git log …`) |
| Grep…          | Prompt for a regex and `git grep` the repository         |
| In Subproject ▸ | Submenu: Status / Changes… / Log / Grep…, each limited to the active file's nearest subproject (`-- <dir>`, T800d) |
| In Workspace Folder ▸ | Submenu: Status / Changes…, limited to the workspace folder (`-- .`) when it is below the repository's top level |
| Code Owners    | Say who owns the active file, from the repository's `CODEOWNERS` (`.github/`, the top level, `docs/`; GitLab sections too, T800i) |
| Branch ▸       | Submenu of branch commands (below)                       |
| Stash / Stash Pop | Stash the working tree / restore the latest stash     |
| Stash List…    | Choose a stash to show, apply, pop, or drop              |
| Worktree ▸     | Submenu of worktree commands (below)                     |
| Rebase ▸       | Submenu of interactive rebase and cherry-pick commands (below) |
| Pull           | `git pull` (streamed to the bottom dock)                 |
| Push           | `git push` (streamed to the bottom dock)                 |
| Fetch          | `git fetch` (streamed to the bottom dock)                |
| Init           | `git init` (refuses if a `.git` repo already exists)     |
| Clone…         | Prompt for a URL and `git clone` it                      |

The **Branch** submenu:

| Item             | Action                                                |
| ---------------- | ----------------------------------------------------- |
| New…             | Create a new branch and switch to it                  |
| Switch…          | Choose a local branch to check out                    |
| Merge…           | Choose a branch to merge into the current one         |
| Delete…          | Prompt for a branch name and `git branch --delete` it |
| Edit Description… | Prompt for text and set it via `git branch --edit-description` |

The **Worktree** submenu:

| Item    | Action                                                         |
| ------- | -------------------------------------------------------------- |
| Add…    | Prompt for a folder and add a worktree there on a new branch   |
| List…   | Choose a worktree and switch the workspace to it               |
| Remove… | Choose a linked worktree and remove it, after a confirmation   |

The **Rebase** submenu:

| Item                | Action                                                         |
| ------------------- | -------------------------------------------------------------- |
| Interactive Rebase… | Prompt for a base, then reorder, reword, edit, squash, fix up, or drop the commits after it |
| Continue Rebase     | Continue a rebase stopped at an `edit` or a conflict           |
| Abort Rebase        | Abandon a stopped rebase                                       |
| Cherry-Pick…        | Prompt for a branch, then apply one of its commits             |

## IM menu

Code-aware chat: local Notes, IRC rooms and direct messages, shared
selections and locations. IM never opens or focuses anything on its own. See
[IM](../im/index.md).

| Item              | Action                                                        |
| ----------------- | ------------------------------------------------------------- |
| Chat Panel        | Show or hide the IM panel beside the editor                   |
| Connect…          | Connect a configured IRC account (`[[im.accounts]]`)          |
| Disconnect        | Close the selected conversation's account                     |
| Join Room…        | Prompt for a room (`#channel`) and join it                    |
| Leave Room        | Leave the selected room                                       |
| Direct Message…   | Prompt for a nick and open a direct conversation              |
| Next Unread       | Go to the next conversation with unread messages              |
| Share Selection   | Send the selection as a snippet, after showing what and to whom |
| Share Location    | Send the cursor's `path:line:col`                             |
| Comment on Line…  | Start or reply to the thread anchored to the cursor's line    |
| Threads…          | List the workspace's threads; Enter goes there, `r` resolves  |
| Next Thread       | Go to the next thread in this file                            |
| Previous Thread   | Go to the previous thread in this file                        |
| Resolve or Reopen Thread | Resolve the thread on the cursor's line, or reopen it  |
| Status ▸          | Available / Away / Busy (Busy silences notifications)         |
| Notifications ▸   | All Messages / Mentions Only / Off                            |
| Clear History     | Delete the selected conversation's messages, after a confirm  |

## Org menu

Org-mode editing on the active buffer (see [`../../crates/vix-org/spec/index.md`](../../crates/vix-org/spec/index.md)):
**Capture**, **Cycle Visibility**, **Headline ▸**, **Cycle TODO**, **Toggle
Checkbox**, **Update Statistics**, **Clock In / Out**, **Agenda**, **Time
Report**, **Roam ▸** (nodes / backlinks / dailies), **Node ▸**, **Contacts ▸**,
and **Export ▸** (Markdown / HTML).

## Project menu

Project lifecycle commands (see [`../../crates/vix-tasks/spec/index.md`](../../crates/vix-tasks/spec/index.md)):
**Configure** / **Compile** / **Test** / **Test At Point** / **Install** /
**Package** / **Run** (each a Spacemacs-style `C-c p c …` chord — Configure
`C-c p c o`, Compile `C-c p c c`, Test `C-c p c t`, Test At Point `C-c p c .`,
Install `C-c p c i`, Package `C-c p c p`, Run `C-c p c r`), **Run Task…**
(`C-c p c x`, discovered from the project's own build files) / **Repeat Last
Task** (`C-c p c X`), a **Subproject ▸** submenu mirroring the same seven
lifecycle commands plus **Find File** for a monorepo's nested projects
(`C-c p c m …`), and **Discard Command Cache** (forget remembered task
choices).

## Help menu

| Item               | Action                            |
| ------------------ | --------------------------------- |
| Keyboard Shortcuts | Open the help overlay (also `F1`) |

## Layout conventions

Each menu item left-aligns its title (for example, "Open…"), right-aligns its
shortcut (for example, "Ctrl+O"), and keeps at least one space between them.

---

Vix™ and Vix IDE™ are trademarks.

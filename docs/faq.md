# Frequently Asked Questions

Short answers to the questions people ask most, and what to try when
something does not work. Each answer names the menu item, action id and
default key that does the job, and links to the page that explains it in
full.

Keys are written the way the [keybinding references](reference/keybindings-shared.md)
write them: `C-` is Ctrl, `A-` is Alt, `S-` is Shift, and a space separates
the keys of a chord. A key is for the default **Apple** keymap unless the
answer names another one. Menu paths such as **File → Save** (`file.save`)
are the menu bar's own labels, followed by the action id that item runs.
The menu paths, keys and action ids on this page are checked against the
source by `tui/tests/cookbook.rs`, like the [cookbook](cookbook.md)'s.

## Contents

- [Getting started](#getting-started)
- [Settings and files](#settings-and-files)
- [Editing](#editing)
- [Troubleshooting](#troubleshooting)
- [Privacy and safety](#privacy-and-safety)
- [Getting help](#getting-help)

---

## Getting started

### What is Vix?

A keyboard-friendly text editor and IDE that runs in a terminal. It has
the shortcuts most desktop programs use (`C-s` (`file.save`) saves,
`C-f` (`edit.find`) finds) and thirteen other keymaps, including Emacs, Vi,
Helix and VS Code. Language servers, a debugger, Git, a database workbench,
Org mode and an HTTP client are built in. See [Why Vix?](why-vix/index.md).

### How do I install Vix, and how do I update it?

[Getting Started](getting-started/index.md#install) lists every route. The
common ones, with the matching update:

| Installed with | Install | Update |
| --- | --- | --- |
| Cargo | `cargo install vix` | run `cargo install vix` again: it replaces an older version |
| Homebrew | `brew tap vixide/tap`, then `brew install vix` | `brew upgrade vix` |
| npm | `npm install -g @vixide/vix` | `npm update -g @vixide/vix` |
| Linux package | the `.deb`, `.rpm` or `.pkg.tar.zst` from the latest release | install the next release's package; there is no package repository yet |

`vix --version` prints the version you have. [Verifying a
Download](verify-release/index.md) says how to check a file before you
install it.

### I'm new. Where do I start?

- `vix --tutor` starts the interactive tutorial, as does
  **Help → Tutorial…** (`help.tutorial`) in a running Vix.
- **Help → Welcome…** (`help.welcome`) shows the welcome screen again.
- The [tutorials](tutorials/index.md) are hands-on lessons; do the first
  three in order.
- Coming from another editor? [Migrating](migrating/index.md) has a guide
  for each.

### How do I open, save and close files, and quit?

| Job | Apple keymap | Emacs keymap |
| --- | --- | --- |
| Open a file | `C-o` (`file.open`) | `C-x C-f` (`file.open`, Emacs) |
| Save | `C-s` (`file.save`) | `C-x C-s` (`file.save`, Emacs) |
| Close the tab | `C-w` (`file.close`) | |
| Quit | `C-q` (`file.quit`) | `C-x C-c` (`file.quit`, Emacs) |

From the shell, `vix FILE` opens a file, `vix FILE:LINE:COL` opens it at a
position, and `vix .` opens a folder as the workspace. See
[Command line](cli/index.md).

### How do I find a command, or the key for it?

- `C-p` (`tools.palette`) opens the command palette. Type `>` and a few
  letters of any menu item, for example `>stage hunk`. Under Emacs it is
  `A-x` (`tools.palette`, Emacs).
- `F1` (`help.shortcuts`) lists the keys of the keymap you are using,
  in every keymap. **Help → Keyboard Shortcuts** (`help.shortcuts`) is the
  same list.
- `F10` (`view.toggle_menu`) opens the menu bar, in every keymap. The
  menus show each item's key on the right.

### How do I switch to Emacs, Vi or another keymap?

Choose one under **View → Keymap**, for example **View → Keymap → Emacs**
(`view.keymap:emacs`) or **View → Keymap → Vi** (`view.keymap:vi`). The
choice is saved in the `keymap` setting. The [Keymaps](keymaps/index.md)
page compares them, and each has a generated
[reference](reference/keybindings-emacs.md).

### Why does a shortcut do nothing?

The terminal saw the key first, or never sent it:

- **The terminal kept it.** Most terminals keep `Cmd+C`, `Cmd+V` and
  `Cmd+N` on macOS, and some keep `Ctrl+Tab` or `F10`. Free the key in
  the terminal's keyboard settings, or use the menu or the palette.
- **The Command key.** On macOS, `Cmd` does what `Ctrl` does, but only in
  a terminal that speaks the kitty keyboard protocol. Terminal.app does
  not. See [Keybindings](keybindings/index.md#macos-the-command-key).
- **Alt on macOS.** Many terminals send `Option` as a character (`Option+F`
  types `ƒ`) instead of as Alt. Turn on "Use Option as Meta key" (or
  your terminal's equivalent) for Alt shortcuts and the menu mnemonics.
- **tmux or screen in between.** They hold some keys for themselves;
  check their prefix key and key tables.

Every command is still in the palette and the menus, so a missing key never
locks you out of a feature.

---

## Settings and files

### Where is the settings file?

| Platform | Path |
| --- | --- |
| Linux and macOS | `~/.config/vix/config.toml` (`$XDG_CONFIG_HOME/vix/` when that is set) |
| Windows | `%APPDATA%\vix\config\config.toml` |

**Vix → Settings…** (`vix.settings`) opens it in a tab. After you save
changes made there or in another editor, choose **Vix → Reload Settings**
(`vix.reload_settings`). The [Settings Reference](reference/settings.md)
lists every key with its default, and
[Configuration](configuration/index.md) explains the file.

The other files Vix keeps sit beside it: `themes/`, `scripts/`,
`keybindings.toml` (edit it with **Vix → Keybindings…**
(`keybindings.editor`)), `user_dictionary.txt`, `backup/` (unsaved work)
and `session.toml` (open files per workspace).

### Vix says "Could not load settings, using defaults"

Your `config.toml` has a TOML error, such as a missing quote. Vix starts
with the default settings and puts this message, with the line at fault,
in the Messages dock. Fix that line, save, and choose **Vix → Reload Settings**
(`vix.reload_settings`).

### How do I go back to the default settings?

Quit Vix and rename `config.toml` (to keep it) or delete it. A missing file
means every setting takes its default, and Vix writes a new file. A key
left out of the file also takes its default, so you can keep just the lines
you changed.

### Can a project have its own settings?

Yes: `.vix/settings.toml` at the workspace root, with the same keys, applies
over yours, and `[languages.<id>]` tables set keys for one language. A
project file can change which commands Vix runs, so it applies only after
you answer **y** to the "Trust Workspace?" question. See
[Configuration](configuration/index.md).

### How do I take my settings to another computer?

**Vix → Export Settings…** (`vix.export_settings`), or
`vix --export-settings FILE`, writes your settings, macros, key bindings,
user dictionary and active custom theme into one file.
**Vix → Import Settings…** (`vix.import_settings`), or
`vix --import-settings FILE`, restores them on the other machine, keeping a
`.bak` copy of each file it replaces.

### Why didn't Vix reopen my files?

Vix restores the last session of a workspace only when you start it with no
file on the command line (`vix` or `vix .`), and only while
`restore_session` is on, which it is by default.

---

## Editing

### Undo, redo, and getting back older text

- `Ctrl+Z` undoes and `Ctrl+Shift+Z` redoes, as do **Edit → Undo**
  (`edit.undo`) and **Edit → Redo** (`edit.redo`). Under Emacs,
  `C-/` (`edit.undo`, Emacs) undoes.
- **Edit → Undo Tree…** (`edit.undo_tree`) shows every earlier state of the
  buffer, including ones you undid away from. While `persistent_undo` is on
  (the default), it survives closing the file and restarting Vix.
- **File → Local History…** (`file.local_history`) keeps a copy from each
  save that changed the file. See [Undo Tree](undo-tree/index.md) and
  [Persistent Undo](undo-store/index.md).

### How do I edit in several places at once?

Put the cursor on a word and choose **Edit → Select → Select All Occurrences**
(`edit.select_all_occurrences`), then type. **Edit → Select → Column Select Down**
(`edit.column_select_down`) adds a cursor on the next line. See
[Multiple Cursors](multiple-cursors/index.md).

### How do I comment out lines?

Select them, or leave the cursor on one, and press `C-/`
(`edit.toggle_comment`), or choose **Edit → Comment**
(`edit.toggle_comment`). Run it again to uncomment.

### Why can't I type in this file?

The tab is read-only. Files under the `read_only_paths` globs (dependency
sources such as `~/.cargo/registry/**` and `**/node_modules/**`, where
**Go to Definition** often lands) open read-only on purpose.
**View → Editor → Read-Only** (`view.read_only`) unlocks the tab.

### Tabs or spaces, and how wide?

The `indent_style` (`"spaces"` or `"tabs"`) and `tab_width` settings set the
default. A project's `.editorconfig`, a Vim or Emacs modeline in the file,
and a `[languages.<id>]` table override it for the files they cover. See
[EditorConfig](editorconfig/index.md) and [Modelines](modelines/index.md).

### The file shows strange characters

It is probably not UTF-8. **File → Reopen with Encoding…**
(`file.reopen_with_encoding`) reads it again in the encoding you pick, and
**File → Save with Encoding…** (`file.save_with_encoding`) writes it in
another. See [File Encodings](encoding/index.md).

### Brackets and quotes close themselves

That is `auto_pair`. Turn it off with **View → Editor → Auto-Pair Brackets**
(`view.auto_pair`).

### Copy and paste don't reach my computer over SSH

Set `clipboard_provider = "osc52"` (the default, `"auto"`, already uses
OSC 52 when `SSH_TTY` or `SSH_CONNECTION` is set). Your terminal must
allow OSC 52 clipboard writes, and inside tmux, `set -g allow-passthrough on`.
See [Clipboard](clipboard/index.md).

---

## Troubleshooting

### Start with the diagnostics

Run `vix --doctor` in a shell, or choose **Help → Run Diagnostics**
(`help.doctor`). It checks that `git` is on `PATH`, that the language
servers you configured can start, that a spelling dictionary for your
language loads, and how many colors your terminal shows, then prints one
line per check:

```text
[PASS] git -- found on PATH
[SKIP] LSP servers -- none configured
[FAIL] Spellcheck dictionary -- locale 'en': no dictionary found for locale 'en'
[PASS] Terminal -- TERM=xterm-256color
[PASS] build capabilities -- sql, image, script, terminal, http, ai, git, jj, oc, im, lsp, dap, tasks, hunspell
[PASS] terminal colors -- truecolor colors (COLORTERM=truecolor, TERM=xterm-256color, TERM_PROGRAM=tmux)

4 passed, 1 failed, 1 skipped
```

The `build capabilities` line lists what this build of Vix has.
`vix --version --json` prints the same list for scripts.

### "No dictionary found" for spell checking

Vix uses Hunspell dictionaries (an `.aff` and a `.dic` file) and looks for
them in the usual system directories. Install one for your language with
your package manager (for example `hunspell-en-us`), or put the two files in
a directory and set `dictionary_path` to it. Spell checking is off until you turn it on with
**View → Editor → Toggle Spellcheck** (`view.spellcheck`). See
[Dictionaries](dictionaries/index.md).

### The language server doesn't start

1. **Trust the workspace.** The first time you open a file a well-known
   server on `PATH` handles (`rust-analyzer`, `gopls`, …), Vix asks
   whether to trust the workspace and names the server, because the server
   runs the project's build scripts. It starts only after **y**.
2. **Check it is installed.** The program (`rust-analyzer`,
   `pyright-langserver`, `gopls`, …) must be on the `PATH` Vix was
   started with.
3. **Look at its state.** **View → LSP Status…** (`lsp.status`) shows
   each server's state (not started, starting, running or failed), its
   command and its last error, and
   **Tools → Language Server → Show Server Log** (`lsp.show_log`) shows what
   it said.
4. **Check the settings.** `lsp_enabled = false` turns every server off.
   An `[[lsp_servers]]` entry for an extension replaces the built-in
   server for it, and `[lsp_preferred]` picks between alternatives such
   as `pyright-langserver` and `pylsp`.

See [Language Server Protocol](language-server-protocol/index.md) and
[Tutorial 5](tutorials/05-setting-up-lsp/index.md).

### Colors look wrong or washed out

Vix works out how many colors the terminal shows from `COLORTERM`, `TERM`
and `TERM_PROGRAM`, and converts each theme color to the nearest one the
terminal has. Terminal.app gets 256 colors and the Linux console 16. If
your terminal shows full RGB color but Vix chose fewer, start Vix with
`COLORTERM=truecolor`; `vix --doctor` shows what it chose. For the most
contrast pick High Contrast under **View → Theme**, and `theme = "auto"` follows the terminal's light or dark background. See
[Themes](themes/index.md).

### My theme doesn't appear in the list

Vix skips a theme file without a word when:

- it is not in the `themes/` directory beside `config.toml`;
- its name does not end in `.json`;
- it is not valid JSON (a trailing comma is enough);
- it has no `"name"`.

Vix reads the directory when it starts and on **Vix → Reload Settings**
(`vix.reload_settings`). [Tutorial 17](tutorials/17-custom-themes/index.md)
walks through writing one.

### Vix feels slow

- **Note what was slow.** An input that takes longer than
  `stall_threshold_ms` (500 ms by default) to reach the screen is logged
  with its action id in `stalls.log` in Vix's state directory, and the
  first one in a session is mentioned in Messages. Nothing leaves your
  computer.
- **Time a whole session.** `VIX_PROFILE=profile.txt vix` writes a frame
  profile when you quit. See
  [Performance](performance/index.md#profiling-a-session-vix_profile).
- **Very large files.** Vix asks before opening a file over
  `large_file_mb` (50 MB by default), and opens one over 1 GiB in the
  read-only **File → Open in Large File Viewer…** (`file.open_large`),
  which never loads the whole file. See
  [Tutorial 15](tutorials/15-large-files-and-logs/index.md).

### Vix crashed

Vix saves a crash report on your computer (usually
`~/.local/share/vix/crashes/`) and says so the next time it starts. Nothing
is sent. **Help → Report a Crash…** (`help.report_crash`) shows the newest
report and offers to open a GitHub issue with it, which you can edit before
you submit. See [Crash Reports](crash-reports/index.md).

### I lost unsaved work

While `hot_exit` is on (the default), Vix backs up each unsaved buffer
while you are idle and when you quit. The next time you open the file, it
offers the backup with a diff. Saved versions are in
**File → Local History…** (`file.local_history`).

### The file changed on disk while I had it open

Vix reloads a file that changed on disk while its tab has no unsaved edits.
If you have edited it, Vix keeps your edits and warns that the file changed
on disk; save to keep yours, or close the tab without saving and reopen it
to take the file's.

### A menu or command is missing

Some features are left out of some builds. The `vix-minimal` archive, for
example, has no Git, language servers, debugger, terminal, AI, database or
HTTP client. `vix --doctor` lists the capabilities of yours. The
**AI** menu is also hidden while the `ai` setting is `"off"`.

---

## Privacy and safety

### Does Vix connect to the network?

Only when you ask for something that needs it, such as **Git → Push**
(`git.push`), sending an HTTP request, or an AI request to a provider you
configured. Every place in Vix that opens a connection is listed, with the
action that starts it, in `tui/tests/network_sites.rs`, and that test fails
when a new one appears unlisted. The `vix-minimal` build makes no network
connections at all.

### How do I turn off every AI feature?

Set `ai = "off"` in `config.toml`. The AI menu and every AI palette entry
disappear, and any AI request is refused, so no prompt leaves Vix. See
[Agent Panel](agent-panel/index.md).

### What does "Trust Workspace?" mean?

A project can ask Vix to run things: scripts in `.vix/scripts/`, commands in
`.vix/settings.toml`, its own Prettier, a language server that builds the
project. Vix asks before any of that runs and remembers the answer for the
workspace. Answer **y** only for projects you trust. See [Threat Model](threat-model.md).

---

## Getting help

### Where can I ask a question?

In [GitHub Discussions](https://github.com/vixide/vix/discussions). Search
first: someone may have asked already.

### How do I report a bug?

**Help → Report an Issue…** (`help.report_issue`) shows what to include and
the address of the issue tracker. Say what you did, what you expected and what happened, and include the
output of `vix --version` and `vix --doctor`. Report a security
vulnerability privately instead, as [SECURITY.md](../SECURITY.md) explains.

### How do I contribute?

See [CONTRIBUTING.md](../CONTRIBUTING.md) and the
[Development Setup](development.md) guide.

### What license is Vix under?

Your choice of Apache 2.0, BSD 3-Clause, MIT, GPL 2.0, GPL 3.0, the UK Open
Government Licence 3.0 or CC BY-SA 4.0. The last two cover the source code
and documentation, not the distributed programs. See [LICENSE.md](../LICENSE.md).

---

Vix™ and Vix IDE™ are trademarks.

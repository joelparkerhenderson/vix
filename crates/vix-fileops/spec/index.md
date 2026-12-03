# File Explorer

Filesystem helpers for the explorer's copy / cut / paste / delete. The file
explorer is the **left dock**; its tree state lives in the internal
`left_dock` crate (see `crates/vix-left-dock/spec/index.md`), and the host renders it and runs
the file operations.

When the tree is taller than the dock, a vertical **scrollbar** appears in a
one-column gutter on the right edge (its thumb tracks the highlighted entry). It
honors the same **Show/Hide Scroll Bar** toggle (`show_scrollbar`) as the editor.

**Status:** Shipped — keyboard navigation (`→`/`Enter` opens a file or expands a
directory; `←` collapses an expanded directory or jumps to its parent, and never
expands), arrow-scan preview tabs, `Ctrl+B` toggle (revealing the active file),
`Ctrl+E`
focus switching, mouse support (wheel to move the selection; click a file to
preview it and click again to open it permanently; click a directory to
expand/collapse), the file clipboard (`Ctrl+C`/`Ctrl+X`/`Ctrl+V` with same-dir
copy suffixing, cut dimming, and an (o)verwrite/(s)kip/(c)ancel conflict prompt),
`Shift+Up`/`Shift+Down` multi-selection, `Delete` (with confirmation, moving to
the OS trash by default — see "Delete and trash" below), and buffers that
follow files on move and close on delete. Roadmap: per-file buffers-follow on
directory rename is covered; drag-and-drop remains a nice-to-have.

## Delete and trash

`Delete` on a selected explorer entry (or entries, with multi-selection)
prompts for confirmation, then acts per the `explorer_delete` setting:

- `"trash"` (the default) moves each path to the OS trash / Recycle Bin
  (`vix_fileops::trash_path`) — undoable from the platform's own
  trash/recycle view. A path that is not there is `io::ErrorKind::NotFound`
  on every platform (it is looked up before the OS mechanism runs). macOS and Windows use the
  [`trash`](https://docs.rs/trash) crate (macOS through `NSFileManager`, no
  `osascript` child). Linux and the BSDs use Vix's own
  [freedesktop.org Trash](https://specifications.freedesktop.org/trash-spec/latest/)
  implementation (see below).
- `"hard"` removes each path outright (`vix_fileops::remove_path`:
  `fs::remove_file`/`remove_dir_all`) — not undoable.

Any other value (including an older config file that predates this setting)
falls back to `"trash"`, the safer default, rather than silently hard-deleting
on a typo. The confirmation prompt's wording differs by mode (`confirm.delete`
vs. `confirm.delete_hard`) so it always says which will happen. Open buffers
under a deleted path are closed either way (`App::close_buffers_under`).

### The freedesktop.org trash

On Linux and the BSDs (`crates/vix-fileops/src/freedesktop_trash.rs`), Vix writes the trash
itself instead of using the `trash` crate's backend, which needs `chrono`
for the spec's `DeletionDate`; Vix uses `jiff`, so no `chrono` is built.

- **Which trash.** The home trash (`$XDG_DATA_HOME/Trash`, else
  `$HOME/.local/share/Trash`; a relative `XDG_DATA_HOME` is ignored) when
  the path is on the same device. Otherwise the trash at the top of the
  path's own mount: `$topdir/.Trash/$uid` when `$topdir/.Trash` is a real
  directory (not a symlink) with the sticky bit, else `$topdir/.Trash-$uid`,
  which must be a directory owned by the user and not a symlink. Trash
  directories are created `0700`. An item is always renamed, never copied
  across devices.
- **The entry.** `info/<name>.trashinfo` is created exclusively *before* the
  move, so two moves never claim one name (`a`, then `a.2`, `a.3`, …; a
  leftover in `files/` with no info file also holds its name). It holds
  `Path=` (percent-encoded; absolute for the home trash, relative to the
  topdir for a topdir trash) and `DeletionDate=` (local time,
  `YYYY-MM-DDThh:mm:ss`). The item is then renamed to `files/<name>`; if that
  fails, the info file is removed.
- A symlink is trashed itself, not its target.
- `directorysizes` is not written; the spec makes that cache optional.

## Edit Directory (T636)

`explorer.edit_directory` (**File → Edit Directory…**, palette
`cmd.explorer_edit_directory`) opens one directory as an Oil/wdired-style
editable buffer. It lists the explorer's highlighted directory (or a
highlighted file's parent) when the explorer has focus, else the active
file's directory, else the workspace root; run again on the listing, it
re-reads the same directory.

Each entry is one line, `/<id> <name>`, directories first and then by name,
a directory's name ending in `/`. The id is the entry's 1-based position,
zero-padded to at least three digits; it is visible because Vix's editor has
no concealed text, and it is what lets a line keep its identity when its name
changes. Every entry is listed, hidden ones included, except a name that is
not valid Unicode (so it can't be acted on under a mangled spelling).

The buffer carries the synthetic path `*directory*`, the same pattern as
T211's editable search results: `App::save` recognizes it and diffs the text
instead of writing a file, and Save All skips it. The diff
(`vix_fileops::dir_edit::diff`) reads each non-blank line:

| Line | Meaning |
| ---- | ------- |
| a known id, same name | unchanged (the trailing `/` is optional: an entry can't change type) |
| a known id, new name | rename |
| no id | create: an empty file, or a directory when the name ends in `/` |
| an id that no longer appears | delete |

It refuses, with a status-line reason and no confirm step, a repeated id
(copying isn't supported), an unknown id, a name that isn't one entry (empty,
`.`, `..`, or containing `/` or NUL, and `\` on Windows), and two lines that
would end with the same name. A create may reuse a name that a rename or
delete frees.

`vix_fileops::dir_edit::schedule` orders the plan so no step clobbers an
entry a later one still needs: deletes, then renames, then creates. A rename
runs once its target is free; when every remaining rename waits on another
(a cycle, such as two names swapped), one source is first renamed to a
temporary `.vix-dir-edit-<pid>-<n>` name no entry uses, which breaks the
cycle; a chain (`a → b`, `b → c`) needs no temporary.

The confirm step previews one row per rename, create and delete (worded as
trash or permanent delete per `explorer_delete`); `y`/Enter applies, `n`/Esc
cancels. The host runs the steps through the authority (local: this crate's
`trash_path`, `remove_path`, `fs::rename`, `create_dir_all`), deletes honoring
`explorer_delete`. Nothing is overwritten: a rename or create whose target
exists fails (except a rename that only changes case on a case-insensitive
filesystem), and the first failure stops the rest and is reported to
Messages. Open buffers follow renames (`relocate_buffers`) and close for
deletes (`close_buffers_under`), the explorer tree is rebuilt, and the
listing is re-read so saving again does nothing.

Code: `crates/vix-fileops/src/dir_edit.rs` (`render`, `diff`, `schedule`,
unit tests including a swap cycle); host `tui/src/app/dir_edit.rs`; dialog
`tui/src/ui/dialogs.rs` (`draw_dir_edit_confirm`); integration tests
`tui/tests/integration/dir_edit.rs`.

Built-in file explorer.

Toggle Sidebar: Use Ctrl+B to show/hide the file explorer sidebar. When a nested file is active, toggling on expands the tree and reveals the file.

Focus: Use Ctrl+E to switch focus between the file explorer and editor.

Navigation: Use the arrow keys to move up and down the file tree.

## Opening Files

Enter opens the selected file and focuses the editor.

Arrow Up/Down also opens the highlighted file in a preview tab automatically as you move — so you can scan files without leaving the keyboard.

Single-click opens a file in an ephemeral preview tab — the next single-click on another file replaces it instead of piling up tabs. Any real commitment — editing the file, pressing Enter, double-clicking, clicking the tab itself, or a layout action like splitting — promotes the preview to a permanent tab.

Double-click opens the file in a permanent tab and focuses the editor.

Preview tabs are enabled by default. Turn them off via the `preview_tabs` setting (see `docs/configuration/index.md`) if you prefer every click to open a permanent tab.

## Cut / Copy / Paste and Multi-Selection

Ctrl+C / Ctrl+X / Ctrl+V — copy, cut, or paste the selection. Same-directory copy auto-appends copy / copy 2 etc. Same-directory cut is a no-op. Paste into a different directory with a name conflict prompts per-file: (o)verwrite, (O) all, (s)kip, (S) all, (c)ancel.

Cut-pending items are visually dimmed. Cancel a pending cut with Escape or by pasting back into the same directory.

Shift+Up / Shift+Down extend a multi-select range from the current anchor; all clipboard operations (and delete) act on the whole selection.

Buffers follow files — renaming or moving a file (via cut+paste) relocates any open buffers pointing at it; deleting a file closes its buffer. Renaming a directory relocates buffers for every file inside it.

**Symlinks in a copy (T832).** `copy_recursive` copies a source symlink as a
link, never its target's contents. A destination that is a symlink, at the
top or at any level of a copied tree, is removed and replaced by the copy,
never written through: pasting `notes.txt` over a tree's
`notes.txt -> ~/.bashrc` replaces the link and leaves `~/.bashrc` alone
(`cp` would write through it). A dangling symlink at the destination counts
as a name conflict, so the paste asks before replacing it (`exists` alone
follows the link and says no).

## Atomic and private writes

Two crash-safe writers, both write-temp-then-rename (never a truncating
in-place write a reader could observe half-done) and both written through a
symlink rather than following it into some other file:

- **Symlinks on save (T832).** A link to an existing file is written
  through, as above. A **dangling** link cannot be resolved, so the temp
  file is renamed over the link itself: the save replaces the link with a
  regular file and never creates the file it pointed at (Vim would create
  it; Vix chooses the side that cannot be steered outside the directory).
  A save that would follow a symlink another user owns in a sticky,
  world-writable directory such as `/tmp` is refused with
  `PermissionDenied` (both writers, Unix only): Linux's
  `fs.protected_symlinks` rule (the link is followed only when you or the
  directory's owner own it), applied in Vix because the save resolves the
  path with `canonicalize` (`readlink`, which the kernel rule does not
  cover) and then writes the resolved target directly. Otherwise another
  user could swap `/tmp/notes` for `/tmp/notes -> ~/.bashrc` between your
  open and your save.
- `write_atomic(path, data)` — the general-purpose saver used across the
  app (editor save, workspace save, …). An *existing* file's permission
  bits are preserved exactly; a brand-new one gets the process's normal
  umask-default mode, same as a plain `fs::write` — silently narrowing
  every new file to owner-only would be a surprise for a file meant to be
  shared or version-controlled.
  **Hard links and ownership (T663).** A rename replaces the inode, which
  would split a hard link or change the owner/group when saving another
  user's file. So when the target's link count is above 1, or its uid/gid
  differs from the new file's, `write_atomic` writes **in place** instead.
  Every in-place write (this, and the fallback below) first copies the
  original to `recovery_dir()` (`recovery` under `state_dir()`, which is
  `$XDG_STATE_HOME/vix`, else `~/.local/state/vix`, and also holds the
  stall log, T921; under the `isolated-user-dirs` feature the
  per-process stand-in home, so tests never write the real one) and deletes
  the copy once the new data is synced. See "When a save fails" and
  "Interrupted saves" below.
- `write_atomic_private(path, data)` — same mechanics, but a **new** file
  is always created owner-only (0600 on Unix) regardless of umask (T133).
  For persisted files whose content is inherently sensitive even though
  they're not secrets-in-transit the way `write_private_temp` below
  covers: `vix-undo-store`'s per-file undo histories (a full edit history
  can carry text no longer in the current buffer at all) and
  `vix-macros`' `macros.toml` (a recorded macro can carry literally-typed
  text). An existing file's mode is still left alone, exactly like
  `write_atomic`.
- `write_atomic_private_with(path, fill)` — `write_atomic_private` for
  data too large to hold in one buffer (T859): `fill` writes the bytes, in
  any number of pieces, into a 64 KiB buffered writer on the temp file. Same
  `O_EXCL` temp, `0600` for a new file and atomic rename; the in-place
  fallback calls `fill` again. An error from `fill` aborts the write: the
  temp is removed, the target untouched, and that error returned without
  trying the fallback, which is how `vix-undo-store` cancels a superseded
  hot-exit backup.
- `write_atomic_within(root, path, data)` — `write_atomic` for a file that
  must stay inside `root` (T832): an edit an ACP agent proposed, saved
  later. The path is resolved (links inside the root followed, a dangling
  link refused) and must land strictly under the canonical root
  (`PermissionDenied` otherwise). On Unix the write then never looks the
  path up by name again: it opens the root and each directory below it with
  `openat(O_DIRECTORY | O_NOFOLLOW)`, holding each open, refuses a symlink
  now at the file's name (`fstatat(AT_SYMLINK_NOFOLLOW)`), creates the temp
  with `O_CREAT | O_EXCL | O_NOFOLLOW` in the held directory and
  `renameat`s it over the name, so a link swapped in for the file or a
  directory on its way after the check is refused, never followed. Modes
  are kept as `write_atomic` keeps them. When the rename route is not
  available (the temp cannot be created, the rename is refused, or a rename
  would split a hard link or change the owner), the path is resolved once
  more, must name the same file, and `write_atomic` writes it; off Unix
  that is the only route. A test-only hook
  (`fault::between_check_and_write`, `fault-injection` feature) runs
  between the check and the pinned write, where the tests swap a link in.
- `restrict_to_owner(path)` — best-effort, narrow an *already-written*
  file to owner-only on Unix. For persisted files written through
  [confy](https://docs.rs/confy) rather than this crate (`config.toml`,
  `session.toml`, `db_history.toml`, `db_queries.toml`), which give no
  hook to choose the mode as the file is created — only after. Not
  perfectly race-free at creation time, but these are single-user local
  desktop config files, not shared or network-exposed ones.
- `write_private_temp(prefix, data)` — a one-off scratch file in the OS
  temp directory (secrets briefly in transit, e.g. an AI-request payload),
  0600 and `O_EXCL` from creation, unrelated to any of the above. The
  caller deletes it when done. `PrivateTempFile::create(prefix, data)` is the
  same file as a guard that deletes it on `remove()` or when dropped, at most
  once; callers hand it to whatever outlives the call (the thread reading a
  child's output, the running command), so the file goes when the child
  finishes, fails to start, or is cancelled, and `App::on_exit` removes one
  still in use.

### When a save fails (T865)

`write_atomic` falls back to writing in place only when the **atomic route is
unavailable**: the temp file cannot be created (an unwritable directory), the
rename is refused, or a rename would change hard links or ownership (above).
A failure to **write or sync the replacement data** into the temp file (a full
disk, an I/O error, or the `fill` callback's own error) is the save's error:
the temp is removed, the original is not touched and nothing is retried,
because the same bytes written in place would fail the same way after
truncating the file. (Before T865 every atomic error was retried in place.)

An in-place write of an **existing** file never truncates it before a
**complete, verified recovery copy** exists. The copy is written, synced,
read back and decoded, and must give back exactly the file's path and bytes;
only then is it published (renamed to its final name, directory synced) and
the file truncated. If no copy can be kept (no recovery directory is known,
it cannot be created, the disk is full), the save fails with the file left
unchanged and the buffer stays dirty. If the in-place write fails after
truncating, the original bytes are written back; if even that fails the
published copy remains for the next start. Writing in place keeps the inode,
so hard links, owner, group and mode are kept; the copy is `0600` in a `0700`
directory. `write_in_place_with_recovery(target, data, Some(dir))` has the
same rules; with `None` it writes with no copy (what `Recovery::restore`
uses, its record being the safety net).

Tests make chosen steps fail with the `fault-injection` feature
(`vix_fileops::fault::inject(SaveFault::…)`, thread-local, dev-dependencies
only): `TempWrite`, `TempSync`, `Rename`, `Backup`, `InPlaceWrite`.

### Interrupted saves (T663, T865)

A recovery record left behind means an in-place save was interrupted.
Records are written in a **versioned, framed** layout, so any native path and
any bytes come back exactly:

```text
VIXRECOVER 2
path <kind> <length>
<length bytes of path>
data <length>
<length bytes of contents>
end
```

`<kind>` is `unix` (raw path bytes: a newline or non-UTF-8 bytes in a name are
kept), `windows` (UTF-16 code units, little-endian, so unpaired surrogates are
kept) or `utf8` (other platforms). Lengths are plain decimal. The record is
first written as `<pid>-<seq>-<name>.vixrecover-partial` and renamed to
`….vixrecover` only after it validated, so a crash part-way never leaves an
offerable record. A `.vixrecover` that does not decode in full (cut off,
bytes after `end`, a bad length) is rejected and never offered; a `-partial`
file is ignored.

**Legacy records** (before T865: a `VIXRECOVER` line, the path as
`Path::display`, a newline, the bytes) are still read. The layout is
ambiguous: a newline in the path moves the split (so the "path" and the
"contents" both change), and `display` replaces non-UTF-8 bytes. Its path is
taken as the file's identity only when the line has no U+FFFD, is absolute,
names an existing regular file, and its file name equals the one in the
record's own name (`<pid>-<seq>-<file name>.vixrecover`, which the legacy
writer took from the real path): a newline in a file or directory name
shows up as a mismatch. What still passes (a directory literally named
`<x>⏎` beside a file `<x>` whose name repeats the real file's) cannot be told
apart and is accepted. A framed record names its file whenever the path is
this platform's and absolute; a record from another platform does not.

`pending_recoveries(dir)` lists the offerable records; `Recovery::read`
returns a `RecoveryRecord` (`format`, `original: Option<PathBuf>`, the
`recorded` path for display, `contents`), and `Recovery::{contents, restore,
restore_to, discard}` act on one. `restore` refuses (`InvalidData`) when the
record does not establish its file; `restore_to(dest)` writes to a
destination the person chose.

At startup `main` calls `App::notice_interrupted_saves`, which reports the
count in the status line (`status.interrupted_saves`) and queues each record
in T629's recovery prompt (`ConfirmKind::RecoverBackup`): **r** restores the
copy over the file byte for byte and reloads clean tabs; **d** shows the file
on disk against the copy in the diff overlay; **x** discards the copy; **n**
or Esc decides later (offered again next start). When the record does not
establish its file the prompt says so (`confirm.interrupted_save_unknown`)
and **r** never writes a guessed path: the copy opens in a new, unsaved
buffer, so the person chooses where it goes with Save As (Vim's `:recover`
likewise loads into a buffer you then write), and the record is deleted (the
buffer's own hot-exit backup takes over). Contents that are not UTF-8 cannot
become a buffer: that record stays in the recovery directory and the status
line says where. The notice is opt-in and never part of `App::new`, so tests
never read the machine's real recovery directory (they use
`notice_interrupted_saves_in` with a temp directory).

`keybindings.toml` (`vix-keybindings::user_bindings`) is a deliberate
non-fix: its content (a key token paired with an action id) is never
sensitive, so it keeps its original plain, non-private write.

## Guarded text reads (T571)

`read_text_guarded(path, max_bytes)` is how a file becomes a text buffer. It refuses what
would freeze or exhaust Vix with a typed `TextReadError` (inside an `InvalidData`
`io::Error`; recover it with `TextReadError::from_io`): `NotRegular` (a FIFO, socket,
device or directory), `TooLarge` (over `max_bytes`, bounded even if the file grows after the
stat) and `Binary` (a NUL in the first 8 KiB). It returns a `TextFile` (`text`, and
`lossy`, set when no encoding decodes it losslessly and it was decoded as UTF-8 with
replacements, so the caller opens it read-only), and `encoding`: the encoding and BOM
`vix_encoding::detect` chose (a BOM, then UTF-8, then a legacy guess that round-trips byte
for byte, T661). A BOM is sniffed before the NUL-byte check, so UTF-16 opens as text; a
"UTF-16" file whose decoded text still has NULs is refused as `Binary`.
`write_text_in_file_encoding(path, text)` writes text back in the encoding the file already
has (replace across files uses it), refusing a file that only decodes lossily.
Each has a half that touches no file, for bytes read or written some other way (T712's SSH
authority): `decode_text(bytes, max_bytes)` applies the `TooLarge`/`Binary` refusals and
the encoding detection, and `encode_like(existing, text)` returns the bytes
`write_text_in_file_encoding` would write, given the guarded read of the old file.
`stream_text_guarded(path, max_bytes, sink)` is the same read for a caller that builds
its own structure from the text (the editor's rope, T749): plain UTF-8 without a BOM — the
common case — goes to `sink` in 64 KiB blocks as it is read (a character split across two
blocks is held back to the next) and the result is `TextStream::Streamed`, so no file-sized
copy is ever held. Anything else (a BOM, a NUL in the first 8 KiB, invalid UTF-8 anywhere,
or a character cut off at the end) is read again through `read_text_guarded` and returned
as `TextStream::Whole(TextFile)`, and the caller discards what the sink received. The
refusals are the same. `read_text_guarded` itself sizes its buffer from the stat, so the
read is one allocation instead of a doubling series (~264 MB of allocations for a 100 MB
file before T749).
`TextFile` is `#[non_exhaustive]`, so it can gain fields (such as an encoding) without a
breaking change. `MAX_TEXT_BYTES` (50 MiB) is the default
limit and `HARD_MAX_TEXT_BYTES` (1 GiB) the ceiling that applies even after the user
confirms. `read_to_string_guarded(path)` is the same guard for features that only want the
text (insert file, revert, compare, the TODO finder). `which_on_path` resolves a program
against `PATH` only, never the working directory.

`PathPatterns::new(&[..])` compiles a list of path globs (`~/` is the home directory, `**`
spans directories, `*` doesn't cross `/`, invalid patterns are skipped) and
`PathPatterns::matches(path)` tests one. It backs the `read_only_paths` and
`ephemeral_paths` settings (T662).

The host turns `TooLarge` and `Binary` into confirmations (`large_file_mb`; binary files
open in the byte editor, which saves the bytes back exactly) rather than errors. Past
500 MiB the size confirmation carries a memory warning, and past the 1 GiB ceiling the
file opens in the Large File Viewer instead (T830, `crates/vix-large-file/spec`, "Size
thresholds").


## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-5**: a save that fails part-way leaves the buffer dirty and a recovery record, and the next start restores the old bytes: `a_failed_in_place_save_is_restored_after_a_restart`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Index and slice operations in the streaming reader carry `RCA-EXC-2` expectations that state their proofs (a read returns at most the room it was given, `valid_up_to` is at most the block length, and so on), so no invented fallback remains for them. A byte total that does not fit `u64` refuses the file as too large. `unique_copy_name` returns `Option<PathBuf>`: `None` only if all four billion numbered names are taken, and an existing name is never handed back.

| ID | Failure | Declared fallback | Why it is correct |
| -- | ------- | ----------------- | ----------------- |
| `FOPS-F2` | The file size plus one does not fit a `usize` | capacity `0` | The capacity is only an allocation hint. |
| `FOPS-F3` | `max_bytes + 1` overflows | `u64::MAX` | The read limit is one past the cap only to detect a file that grew; no cap can be above `u64::MAX`. |

## User directories

`user_dirs` is the one place that resolves where Vix keeps the user's configuration (`<config dir>/<app>/<name>.toml`, `~/.config/vix/` on Linux and macOS) and data (`<data dir>/<app>`): `config_file`, `data_dir`, and `load` and `store` for the TOML files. Settings, the saved session, the DB history and saved queries, and everything derived from the settings path (undo, local history, hot-exit backups, snippets, scripts, plugins, themes, crash reports, IM history) go through it.

The `isolated-user-dirs` feature swaps the real directories for a per-process directory `vix-isolated-home/<pid>` under the system temporary directory; `is_isolated` reports it. The process holds an exclusive lock on the root's owner file (`.vix-owner.lock`, created locked under a staging name and renamed into place) for as long as it runs, and its first use of the root removes every other root under `vix-isolated-home/` whose owner lock it can take, because that process has ended; a root without an owner file is left alone. So test runs never pile up: each leaves at most its own root, which the next run removes. `temp_dir` is the directory for temporary files: the system temporary directory, or with the feature (and in this crate's own tests) the `tmp` directory inside the isolated root, so a test's scratch files go away with the root; `write_private_temp` writes there, and tests and the App make their temporary files and directories there rather than in `std::env::temp_dir()` (spec/test, "Scratch files go away"). Only dev-dependencies enable the feature (every crate whose tests can reach those directories declares it), so a normal build never has it and a test build can never read or write the real configuration. A test that writes configuration checks `is_isolated` first.
